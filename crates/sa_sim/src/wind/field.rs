//! # The one sampler: how hard does the wind blow at (x, y) this tick?
//!
//! ```text
//!   wind(x, y) = every source's wind there                                   (sources.rs; ignores shelter)
//!              + base × height(y) × gust(x) × shelter(x, y)                  (+ = blowing right, px/s)
//!
//!   base     the weather now, the same everywhere                            (weather.rs)
//!   height   less near the ground: ground_share there, all of it at full_height px up and above
//!   gust     1 ± how much this weather gusts; the gusts roll downwind
//!   shelter  0 under a roof or right behind a wall, 1 in the open            (shelter.rs)
//! ```
//!
//! The first three need only the seed, the tick and the settings, so every player's window gets exactly the server's
//! number ([`WindField::seed_part`]). Shelter also needs the world's pixels, which a guest's copy may get a moment
//! later than the host's.
//!
//! The field itself doesn't thin out with height: how hard the wind *pushes* does (it goes with the planet's own air,
//! `sa_server` `space/air.rs`), and in space there's nothing to push with.

use super::{ShelterMap, ShelterReach, WeatherNow, WindSource};

/// The settings and planet numbers the sampler needs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldRules {
    pub seed: u64,
    /// Once round the planet (px).
    pub width_px: f64,
    /// The planet's average ground line (world y, px).
    pub ground_y_px: f64,
    /// The wind at the ground compared with higher up (0 to 1), and how high (px) it blows fully.
    pub ground_share: f64,
    pub full_height_px: f64,
    /// The size of the big and the small gusts (px).
    pub gust_big_px: f64,
    pub gust_small_px: f64,
    /// How far walls, hills and roofs shelter (px).
    pub shelter: ShelterReach,
}

/// The wind at one spot, and what it is made of (for F3, logs and sails).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindSample {
    /// The wind (px/s, x right, y DOWN).
    pub vx: f64,
    pub vy: f64,
    /// The weather's own wind up high (px/s, + = right), and the three shares it's multiplied by here.
    pub base_px_s: f64,
    pub height: f64,
    pub gust: f64,
    pub shelter: f64,
}

impl WindSample {
    /// No wind.
    pub const NONE: WindSample = WindSample {
        vx: 0.0,
        vy: 0.0,
        base_px_s: 0.0,
        height: 1.0,
        gust: 1.0,
        shelter: 1.0,
    };

    /// How fast the air moves here, whichever way (px/s).
    pub fn speed(&self) -> f64 {
        (self.vx * self.vx + self.vy * self.vy).sqrt()
    }

    /// The part of `vx` that is the weather's (px/s); the rest of `vx`, and all of `vy`, is local winds'.
    pub fn weather_px_s(&self) -> f64 {
        self.base_px_s * self.height * self.gust * self.shelter
    }
}

/// The wind on one tick. Cheap to make; ask it about as many places as you like. It only reads, so the answer never
/// depends on the order of the questions.
#[derive(Clone, Copy, Debug)]
pub struct WindField<'a> {
    pub rules: FieldRules,
    pub weather: WeatherNow,
    /// The world's time in ticks (the caller's `world_time`: its weather clock, not its simulation's tick).
    pub time: u64,
    pub sources: &'a [WindSource],
    /// None = nothing shelters (the setting is off, or no map has been made yet).
    pub shelter: Option<&'a ShelterMap>,
}

impl WindField<'_> {
    /// Does the air move anywhere at all? (Calm with no sources: every sample is exactly 0, so callers can skip.)
    pub fn blows(&self) -> bool {
        self.weather.base_px_s != 0.0 || !self.sources.is_empty()
    }

    /// The weather's steady wind over (x, y) (px/s, + = right): no gusts, no height, no shelter. Today it is the same
    /// everywhere; it takes a place because weather will become local.
    pub fn steady(&self, _x: f64, _y: f64) -> f64 {
        self.weather.base_px_s
    }

    /// A speed (px/s) no wind anywhere on the planet is above this tick: the weather with every gust at its strongest,
    /// and every source on top. For skipping what not even that would move, without a look at the wind.
    pub fn strongest(&self) -> f64 {
        let gusts: f64 = self.weather.gusts.iter().map(|g| g.amount.max(0.0)).sum();
        let sources = self
            .sources
            .iter()
            .map(|s| s.vx.hypot(s.vy) * s.strength.abs());
        self.weather.base_px_s.abs() * (1.0 + gusts) + sources.sum::<f64>()
    }

    /// The wind at world pixel (x, y); any x (it wraps). A place that isn't a number has no wind.
    pub fn at(&self, x: f64, y: f64) -> WindSample {
        let mut s = self.seed_part(x, y);
        if !(x.is_finite() && y.is_finite()) {
            return s;
        }
        if s.vx != 0.0
            && let Some(map) = self.shelter
        {
            s.shelter = map.open_share(x, y, s.vx, self.rules.shelter);
            s.vx *= s.shelter;
        }
        for source in self.sources {
            let (vx, vy) = source.at(x, y, self.rules.width_px);
            s.vx += vx;
            s.vy += vy;
        }
        s
    }

    /// The part of the wind that comes from the seed, the tick and the settings alone: no shelter, no sources. Bit for
    /// bit the same on the server and on every player's window.
    pub fn seed_part(&self, x: f64, y: f64) -> WindSample {
        let base = self.weather.base_px_s;
        if base == 0.0 || !x.is_finite() || !y.is_finite() {
            return WindSample::NONE;
        }
        // Wrapped first, so a place and the same place once round the planet get the same bits (without this the last
        // bit differed: the bigger number rounds differently).
        let x = x.rem_euclid(self.rules.width_px);
        let (height, gust) = (self.height_share(y), self.gust(x));
        WindSample {
            vx: base * height * gust,
            vy: 0.0,
            base_px_s: base,
            height,
            gust,
            shelter: 1.0,
        }
    }

    /// The share of the wind that blows at height `y`.
    fn height_share(&self, y: f64) -> f64 {
        let r = &self.rules;
        let up = (r.ground_y_px - y).max(0.0);
        let climbed = if up >= r.full_height_px {
            1.0
        } else {
            up / r.full_height_px
        };
        r.ground_share + (1.0 - r.ground_share) * climbed
    }

    /// 1 on average; up to 1 ± the weather's gustiness.
    fn gust(&self, x: f64) -> f64 {
        let r = &self.rules;
        let sizes = (r.gust_big_px, r.gust_small_px);
        let mut gust = 1.0;
        for layer in self.weather.gusts.iter().filter(|g| g.amount > 0.0) {
            gust += layer.amount * layer.at(r.seed, x, self.time, r.width_px, sizes);
        }
        gust.max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wind::{WeatherRules, WeatherState};
    use sa_world::{Material, World, WorldSize};

    /// The hardest weather there is: a heavy storm, 200 px/s and gusts of ± 45%.
    fn storm() -> WeatherRules {
        WeatherRules {
            held: Some(WeatherState::HeavyStorm),
            ..crate::wind::weather::tests::rules()
        }
    }

    const RULES: FieldRules = FieldRules {
        seed: 5,
        width_px: 256.0,
        ground_y_px: 100.0,
        ground_share: 0.6,
        full_height_px: 400.0,
        gust_big_px: 512.0,
        gust_small_px: 96.0,
        shelter: ShelterReach {
            wall_px: 96.0,
            roof_px: 256.0,
        },
    };

    fn field(weather: WeatherNow) -> WindField<'static> {
        WindField {
            rules: RULES,
            weather,
            time: 1_234,
            sources: &[],
            shelter: None,
        }
    }

    /// 60% at (and under) the ground, 80% half-way up, all of it at 400 px and above; "full height 0" is full wind
    /// everywhere above the ground line.
    #[test]
    fn the_wind_grows_with_height() {
        let f = field(storm().at(5, 1_234));
        let share = |up: f64| f.at(10.0, 100.0 - up).height;
        assert_eq!((share(0.0), share(-500.0)), (0.6, 0.6));
        assert!((share(200.0) - 0.8).abs() < 1e-12);
        assert_eq!((share(400.0), share(9_000.0)), (1.0, 1.0));
        let low = WindField {
            rules: FieldRules {
                full_height_px: 0.0,
                ..RULES
            },
            ..f
        };
        assert_eq!(low.at(10.0, 99.0).height, 1.0);
    }

    /// The parts multiply up to the answer, gusts stay inside ± the storm's 45%, and calm is exactly zero everywhere.
    #[test]
    fn the_parts_make_the_whole_and_calm_is_zero() {
        let f = field(storm().at(5, 1_234));
        for k in 0..500 {
            let s = f.at(k as f64 * 3.7 - 600.0, 90.0 - k as f64);
            assert_eq!(s.vx, s.base_px_s * s.height * s.gust * s.shelter);
            assert!((0.55..=1.45).contains(&s.gust), "{}", s.gust);
        }
        let calm = WeatherRules {
            held: Some(WeatherState::Calm),
            ..storm()
        };
        let f = field(calm.at(5, 1_234));
        assert!(!f.blows());
        assert_eq!(f.at(50.0, 20.0), WindSample::NONE);
        assert_eq!(f.at(50.0, 20.0).vx.to_bits(), 0.0f64.to_bits());
    }

    /// A source adds its wind on top, also under a roof where the weather's can't reach; the seed part ignores both.
    /// Places that aren't numbers have no wind instead of breaking anything.
    #[test]
    fn sources_blow_indoors() {
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 2,
        };
        let mut w = World::new_filled(size, 5, Material::Air);
        for x in 0..256 {
            w.set(x, 60, Material::Stone);
        }
        let map = ShelterMap::of(&w);
        let fan = [WindSource {
            id: 0,
            x0: 90.0,
            y0: 70.0,
            x1: 110.0,
            y1: 90.0,
            vx: 0.0,
            vy: -300.0,
            edge_px: 0.0,
            strength: 1.0,
        }];
        let f = WindField {
            sources: &fan,
            shelter: Some(&map),
            ..field(storm().at(5, 1_234))
        };
        let indoors = f.at(100.0, 80.0);
        assert_eq!(
            (indoors.vx, indoors.vy, indoors.shelter),
            (0.0, -300.0, 0.0)
        );
        assert_eq!(indoors.speed(), 300.0);
        assert_eq!(indoors.weather_px_s(), 0.0);
        let roof = f.at(100.0, 40.0);
        assert_eq!(roof.weather_px_s(), roof.vx);
        assert_eq!(f.at(50.0, 80.0).speed(), 0.0, "beside the fan, indoors");
        assert!(f.at(100.0, 40.0).vx != 0.0, "on the roof");
        assert!(f.seed_part(100.0, 80.0).vx != 0.0);
        assert_eq!(f.at(f64::NAN, 80.0), WindSample::NONE);
        assert_eq!(f.at(100.0, f64::NEG_INFINITY), WindSample::NONE);
    }
}
