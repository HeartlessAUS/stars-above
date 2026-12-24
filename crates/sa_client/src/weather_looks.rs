//! # What the wind and weather look like in this window: grass, rain, streaks, a dark storm sky
//!
//! **What it's for.** A storm should look like one, and the wind should be easy to read even where there is no grass.
//! Everything here is a picture: no drop is in the world, nothing is saved or sent.
//!
//! ```text
//!   Session (this window's own copy of the world, its own shelter map)
//!      │ own_wind()
//!      ▼
//!   WindLooks::follow, once a frame: works only when a tick has passed (or the view has moved off what was ready)
//!     ├─► grass.rs     shoots that sway, and are knocked by whoever passes
//!     ├─► rain.rs      drops falling along slanted lanes, each lane stopping at the first solid pixel or water, or at
//!     │     │          a ship, boat or piece where THIS frame draws it (that part runs every frame): how many, and
//!     │     │          how heavy, is the weather's `rain`
//!     │     ├─ drizzle.rs   light rain: only single drips, at random
//!     │     └─ bodies.rs    which pixels of a body stop rain, and where they are drawn
//!     ├─► streaks.rs   a few pale lines carried along by the wind where they are; they end at bodies too (bodies.rs)
//!     ├─► spray.rs     extra drops beside a wide ship that dives into water (fix run 22; not weather, the same clock)
//!     └─► SkyTint      the weather's `dark` (it eases with the weather): the sky, darker and greyer
//! ```
//!
//! The game window draws the results (`apps/mq_client/src/weather_view.rs`); the test harness runs the very same
//! [`WindLooks`] for its grass and rain checks.

pub mod bodies;
pub mod drizzle;
pub mod rain;
pub mod spray;
pub mod streaks;

pub use rain::Rain;
pub use spray::Spray;
pub use streaks::Streaks;

use crate::grass::{GrassField, GrassLook, Ground, ViewRect, passers};
use crate::look::Look;
use crate::session::Session;
pub use sa_sim::wind::WindSample; // what `Session::own_wind` answers with, for the harness

/// The colour a full storm pulls the sky towards, and how far a storm (dark = 1) pulls it.
const STORM_RGB: [f64; 3] = [58.0, 66.0, 82.0];
const STORM_PULL: f64 = 0.78;
/// How much light a storm takes from the ground and everyone on it, and how far down (px) that reaches.
const STORM_GLOOM: f64 = 0.22;
const GLOOM_DEPTH_PX: f64 = 300.0;
/// How dark a heavy storm (dark = 1.2) hangs at the top of the view.
const HEAVY_TOP: f64 = 0.5;
/// The darkest there is (the settings' own limit).
const DARKEST: f64 = 1.5;

/// How dark the sky is drawn: 0 = as ever, 1 = a storm's, 1.2 = a heavy storm's (`WeatherNow::dark` × your setting).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SkyTint(pub f64);

impl SkyTint {
    /// `rgb`, a colour of the clear sky, as it looks now. With no storm: exactly the same colour.
    pub fn of(self, rgb: [u8; 3]) -> [u8; 3] {
        // (At about 1.28 the sky has the storm's own colour all the way down; past that only the gloom deepens.)
        let k = (STORM_PULL * self.0.max(0.0)).min(1.0);
        std::array::from_fn(|i| {
            let clear = rgb[i] as f64;
            // Never lighter: high up the sky is already darker than any storm.
            (clear + (STORM_RGB[i] - clear).min(0.0) * k).round() as u8
        })
    }

    /// How much the storm takes from the light on everything (0 to 1): most at the ground, none deep underground or
    /// up where the air ends. `air` = how much air there is at the middle of the view, `depth_px` = how far that is
    /// under the planet's ground line.
    pub fn gloom(self, air: f64, depth_px: f64) -> f64 {
        let under = (1.0 - (depth_px / GLOOM_DEPTH_PX).max(0.0)).max(0.0);
        STORM_GLOOM * self.0.clamp(0.0, DARKEST) * air * under
    }

    /// Slice 4c: how much darker the sky is at the top of the view (0 to 1). Only what is past a storm's dark counts,
    /// so a storm's sky is exactly as it was. `air` as above: no clouds, no weight overhead.
    pub fn hangs(self, air: f64) -> f64 {
        HEAVY_TOP * ((self.0 - 1.0) / 0.2).clamp(0.0, 1.0) * air
    }
}

/// What this window wants to see (its own settings; `sa_settings` `grass.rs` and `weather_looks.rs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LookChoices {
    /// None = no grass shoots.
    pub grass: Option<GrassLook>,
    /// How much of the weather's rain you see, and how many streaks the wind has (1 = as made, 0 = none).
    pub rain: f64,
    pub streaks: f64,
    /// How much of the weather's dark sky you see (1 = as made, 0 = it stays clear).
    pub storm_sky: f64,
    /// Fix run 22: how much extra splash a wide ship's dive has (1 = as made, 0 = only the water that really moves).
    pub spray: f64,
}

impl Default for LookChoices {
    fn default() -> Self {
        LookChoices {
            grass: Some(GrassLook::default()),
            rain: 1.0,
            streaks: 1.0,
            storm_sky: 1.0,
            spray: 1.0,
        }
    }
}

/// A frame that covers more ticks than this doesn't work them all out: after a hitch, grass goes on from where it was.
const MOST_TICKS: u64 = 4;
/// The gameplay log gets one line of numbers this often (10 s).
const LOG_TICKS: u64 = 600;
/// Rain is worked out this far (px) outside the view, so a camera gliding between two ticks shows no dry edge.
const RAIN_MARGIN_PX: f64 = 24.0;

/// This window's grass, rain, streaks and sky (see the file header).
#[derive(Clone, Debug, Default)]
pub struct WindLooks {
    pub grass: GrassField,
    pub rain: Rain,
    pub streaks: Streaks,
    pub sky: SkyTint,
    /// Fix run 22: the extra splash of wide ships diving.
    pub spray: Spray,
    /// Slice 4c: drops drawn in or under a body so far, over all ticks (detector #37: it should stay 0).
    pub rain_inside: u64,
    /// The pictures of the bodies rain can land on.
    pictures: bodies::Pictures,
    /// The world (`Session::generation`) and tick these were last worked out for.
    at: Option<(u32, u64)>,
    /// The stretch of [`LOG_TICKS`] the gameplay log last got a line for.
    logged: Option<u64>,
}

impl WindLooks {
    /// Bring everything up to the session's latest tick, for the part of the world in `view`. `look` is how the window
    /// draws moving things, so that rain lands on a ship where the window shows it.
    pub fn follow(&mut self, s: &mut Session, view: ViewRect, choices: &LookChoices, look: &Look) {
        s.follow_wind();
        let wind = s.own_wind();
        let ticks = match self.at.replace((s.generation, wind.time)) {
            Some((world, tick)) if world == s.generation && tick <= wind.time => wind.time - tick,
            _ => {
                // Another world: its bodies' numbers start again, too.
                (self.rain, self.streaks) = Default::default();
                self.spray = Default::default();
                self.pictures = Default::default();
                1
            }
        };
        self.sky = SkyTint(wind.weather.dark * choices.storm_sky);
        self.spray.step(s, ticks.min(MOST_TICKS), choices.spray);
        let ground = Ground {
            world: &s.world,
            materials: &s.materials,
            generation: s.generation,
            materials_version: s.materials_version,
        };
        match choices.grass {
            None => self.grass = GrassField::default(),
            Some(look) => {
                self.grass.set_look(look);
                if ticks > 0 {
                    let passing = passers(s);
                    for _ in 0..ticks.min(MOST_TICKS) {
                        self.grass.step(view, ground, &wind, &passing);
                    }
                } else if !self.grass.covers(&view) {
                    self.grass.cover(view, ground, &wind);
                }
            }
        }
        let area = view.grown(RAIN_MARGIN_PX);
        let rains = wind.weather.rain > 0.0 && choices.rain > 0.0;
        let streaks = wind.blows() && choices.streaks > 0.0 || !self.streaks.list.is_empty();
        let bodies = if rains || streaks {
            (self.pictures).drawn(s, look, area, rain::LOOK_UP_PX)
        } else {
            Vec::new()
        };
        if ticks == 0 {
            self.rain.show_between(&bodies); // the drops stand still between ticks, but a ship is drawn moving
            self.streaks.show_past(&bodies); // … and so do the streaks
            return;
        }
        match s.own_shelter() {
            Some(map) => {
                (self.rain).step_over(&bodies, area, &s.world, map, &wind, choices.rain);
                self.rain_inside += self.rain.inside(&bodies) as u64;
            }
            None => self.rain = Rain::default(), // no weather blows at all
        }
        for _ in 0..ticks.min(MOST_TICKS) {
            (self.streaks).step_past(&bodies, view, &s.world, &wind, choices.streaks);
        }
    }

    /// The line for the gameplay log (so a bug report says what the window drew): once every [`LOG_TICKS`] while grass
    /// moves or rain falls, else None. Call it once a frame.
    pub fn log_line(&mut self) -> Option<String> {
        let (_, tick) = self.at?;
        let part = tick / LOG_TICKS;
        let quiet = self.grass.stats.moved == 0 && self.rain.drops.is_empty();
        if quiet || self.logged == Some(part) {
            return None;
        }
        self.logged = Some(part);
        Some(self.line())
    }

    /// One line of numbers, for F3 and reports.
    pub fn line(&self) -> String {
        let g = self.grass.stats;
        let broken = match g.resets {
            0 => String::new(),
            n => format!(" ({n} broke)"),
        };
        let inside = match self.rain_inside {
            0 => String::new(),
            n => format!(", {n} seen inside a body"),
        };
        format!(
            "Grass: {} shoots, {} moving{broken} | rain: {} drops, {} splashes ({} on bodies){inside} | streaks: {} | ship spray: {} | storm sky {:.0}%",
            g.shoots,
            g.moved,
            self.rain.drops.len(),
            self.rain.splashes.len(),
            self.rain.on_bodies,
            self.streaks.list.len(),
            self.spray.drops.len(),
            100.0 * self.sky.0
        )
    }
}

#[cfg(test)]
mod rain_tests; // slice 4c: rain on bodies, drizzle, storms unchanged
#[cfg(test)]
mod tests;
