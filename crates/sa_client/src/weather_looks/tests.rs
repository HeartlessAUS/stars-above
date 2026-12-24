//! Tests for the weather's looks: a storm's darkness, where rain falls and stops, streaks that go with the wind, and
//! the window's own wind being the server's.

use super::rain::SPLASH_TICKS;
use super::*;
use crate::session::Session;
use sa_net::PlayerInput;
use sa_server::Tuning;
use sa_server::wind::WeatherForce;
use sa_sim::wind::{ShelterMap, WindField};
use sa_world::{Material, World, WorldSize};

pub(super) const SEED: u64 = 4;
pub(super) const TOP: i64 = 700;

/// Flat stone ground at `TOP`, a roof over x 300 to 400, and a pool from x 500 to 560.
pub(super) fn world() -> World {
    let size = WorldSize {
        chunks_x: 32,
        chunks_y: 16,
    };
    let mut w = World::new_filled(size, SEED, Material::Air);
    for x in 0..size.width_px() {
        for y in TOP..TOP + 40 {
            w.set(x, y, Material::Stone);
        }
    }
    for x in 300..400 {
        for y in TOP - 60..TOP - 52 {
            w.set(x, y, Material::Stone);
        }
    }
    for x in 500..560 {
        for y in TOP..TOP + 10 {
            w.set(x, y, Material::Water);
        }
    }
    w
}

pub(super) fn tuning(weather: WeatherForce) -> Tuning {
    let mut t = Tuning::default();
    t.weather.start_with(weather);
    t.planet.ground_y_px = TOP as f64;
    t
}

pub(super) fn wind<'a>(t: &Tuning, w: &World, tick: u64, map: &'a ShelterMap) -> WindField<'a> {
    WindField {
        rules: t.field_rules(SEED, w.size()),
        weather: t.weather_at(SEED, tick),
        time: tick,
        sources: &[],
        shelter: Some(map),
    }
}

pub(super) const VIEW: ViewRect = ViewRect {
    x0: 200.0,
    y0: TOP as f64 - 200.0,
    x1: 700.0,
    y1: TOP as f64 + 60.0,
};

/// With no storm the sky is exactly the colour it always was; a storm only ever darkens it; and half-way through a
/// change it is in between.
#[test]
fn only_a_storm_darkens_the_sky() {
    for rgb in [[150, 196, 236], [13, 15, 26], [80, 100, 130]] {
        assert_eq!(SkyTint(0.0).of(rgb), rgb);
        let (half, full) = (SkyTint(0.5).of(rgb), SkyTint(1.0).of(rgb));
        for c in 0..3 {
            assert!(full[c] <= half[c] && half[c] <= rgb[c], "{rgb:?}");
        }
    }
    // Slice 4b: a drizzle a little, a heavy storm more than a storm, in the sky and on the ground, up to the darkest.
    let of = |f| tuning(f).weather_at(SEED, 9).dark;
    assert_eq!(of(WeatherForce::Storm), 1.0);
    assert_eq!(of(WeatherForce::Windy) + of(WeatherForce::Calm), 0.0);
    let day = [150, 196, 236];
    let looks = |f| (SkyTint(of(f)).of(day), SkyTint(of(f)).gloom(1.0, 0.0));
    let [drizzle, storm, heavy] = [
        WeatherForce::Drizzle,
        WeatherForce::Storm,
        WeatherForce::HeavyStorm,
    ]
    .map(looks);
    for c in 0..3 {
        assert!(day[c] > drizzle.0[c] && drizzle.0[c] > storm.0[c] && storm.0[c] > heavy.0[c]);
        assert!(SkyTint(9.0).of(day)[c] <= heavy.0[c]);
    }
    assert!(0.0 < drizzle.1 && drizzle.1 < storm.1 && storm.1 < heavy.1);
    assert!(SkyTint(9.0).gloom(1.0, 0.0) < 0.35, "you can always see");
    // The ground's shade: in a storm, not far underground, not in space.
    assert!(SkyTint(1.0).gloom(1.0, 0.0) > 0.1);
    assert_eq!(SkyTint(0.0).gloom(1.0, 0.0), 0.0);
    assert_eq!(SkyTint(1.0).gloom(1.0, 900.0), 0.0);
    assert_eq!(SkyTint(1.0).gloom(0.0, -2000.0), 0.0);
}

/// Rain falls in storms and drizzles only, never inside anything, never under the roof, and stops on the water; the same
/// tick gives the same rain; drops fall by the same step each tick. (In a storm, and in a heavy storm's downpour.)
#[test]
fn rain_stops_at_roofs_ground_and_water() {
    rain_stops(WeatherForce::Storm);
    rain_stops(WeatherForce::HeavyStorm);
}

fn rain_stops(weather: WeatherForce) {
    let w = world();
    let map = ShelterMap::of(&w);
    let mut rain = Rain::default();
    let t = tuning(weather);
    let (mut drops, mut splashes, mut on_roof) = (0, 0, 0);
    for tick in 0..400 {
        rain.step(VIEW, &w, &map, &wind(&t, &w, tick, &map), 1.0);
        drops += rain.drops.len();
        splashes += rain.splashes.len();
        for d in &rain.drops {
            let (x, y) = (d.x.floor() as i64, d.y.floor() as i64);
            assert_eq!(w.get(x, y), Material::Air, "a drop inside something");
            // Leaning rain does reach in at the open side: look only at the middle, under the roof.
            let under = (340..360).contains(&x) && (TOP - 52..TOP - 30).contains(&y);
            assert!(!under, "a drop under the roof at {x}, {y}");
        }
        for s in &rain.splashes {
            assert!((0.0..SPLASH_TICKS).contains(&s.age));
            assert_ne!(w.get(s.x, s.y + 1), Material::Air, "a splash on nothing");
            on_roof += (s.y < TOP - 52) as i32;
        }
    }
    assert!(drops > 400 * 40 && splashes > 400 && on_roof > 50);
    let once = rain.clone();
    rain.step(VIEW, &w, &map, &wind(&t, &w, 399, &map), 1.0);
    assert_eq!((once.drops, once.splashes), (rain.drops, rain.splashes));
    let mut dry = Rain::default();
    dry.step(VIEW, &w, &map, &wind(&t, &w, 5, &map), 0.0);
    let windy = tuning(WeatherForce::Windy);
    assert!(dry.drops.is_empty(), "switched off");
    dry.step(VIEW, &w, &map, &wind(&windy, &w, 5, &map), 1.0);
    assert!(dry.drops.is_empty(), "windy is dry");
}

/// Slice 4b: how much water is in the air (drops × their length) over many ticks. A heavy storm has about three times a
/// storm's, though not many more drops: they are longer and fall faster. Both have a storm's own drops too, and only the
/// heavy storm has the downpour's. Slice 4c: a drizzle was a third of a storm; Hearty wanted "only a few drips", so now
/// it is a few hundredths.
#[test]
fn a_heavy_storm_pours_and_a_drizzle_spits() {
    let w = world();
    let map = ShelterMap::of(&w);
    let water = |f: WeatherForce| {
        let mut t = tuning(f);
        // The same wind in all three, so that only the rain differs.
        let v = &mut t.weather;
        (v.storm, v.heavy, v.drizzle_least, v.drizzle_most) = (100.0, 100.0, 100.0, 100.0);
        let (mut rain, mut drops, mut pour, mut px) = (Rain::default(), 0, 0, 0);
        for tick in 0..600 {
            rain.step(VIEW, &w, &map, &wind(&t, &w, tick, &map), 1.0);
            drops += rain.drops.len();
            pour += rain.drops.iter().filter(|d| d.pour).count();
            px += rain.drops.iter().map(|d| d.len).sum::<i64>();
        }
        (drops as f64, pour, px as f64)
    };
    let drizzle = water(WeatherForce::Drizzle);
    let storm = water(WeatherForce::Storm);
    let heavy = water(WeatherForce::HeavyStorm);
    println!("drizzle {drizzle:?}, storm {storm:?}, heavy storm {heavy:?}");
    assert!((0.003..0.06).contains(&(drizzle.2 / storm.2)));
    assert!((2.6..3.6).contains(&(heavy.2 / storm.2)));
    assert!(heavy.0 / storm.0 < 2.2, "fewer, longer drops");
    assert_eq!((drizzle.1, storm.1), (0, 0));
    assert!(heavy.1 > 0);
}

/// However far out the view, there are never more than a few thousand drops; and high above the clouds there are none.
#[test]
fn rain_is_never_more_than_can_be_drawn() {
    let w = world();
    let map = ShelterMap::of(&w);
    let mut t = tuning(WeatherForce::HeavyStorm);
    t.weather.heavy_rain = 5.0;
    let mut heavy = Rain::default();
    let far = ViewRect {
        x0: -3000.0,
        y0: -900.0,
        x1: 6000.0,
        y1: 1100.0,
    };
    heavy.step(far, &w, &map, &wind(&t, &w, 77, &map), 3.0);
    let n = heavy.drops.len();
    assert!((300..4_900).contains(&n), "{n} in the heaviest storm");
    let t = tuning(WeatherForce::Storm);
    let mut rain = Rain::default();
    let all = ViewRect {
        x0: -3000.0,
        y0: -900.0,
        x1: 6000.0,
        y1: 1100.0,
    };
    rain.step(all, &w, &map, &wind(&t, &w, 77, &map), 3.0);
    let n = rain.drops.len();
    assert!((300..2_600).contains(&n), "{n}");
    let space = ViewRect {
        y0: -2900.0,
        y1: -2400.0,
        ..VIEW
    };
    rain.step(space, &w, &map, &wind(&t, &w, 78, &map), 1.0);
    assert!(rain.drops.is_empty());
}

/// Streaks go with the wind, more of them in a stronger one, never through anything solid, and none in calm.
#[test]
fn streaks_go_with_the_wind() {
    let w = world();
    let map = ShelterMap::of(&w);
    let most = |f: WeatherForce| {
        let (t, mut s) = (tuning(f), Streaks::default());
        let mut most = 0;
        for tick in 0..300 {
            let now = wind(&t, &w, tick, &map);
            s.step(VIEW, &w, &now, 1.0);
            most = most.max(s.list.len());
            for k in &s.list {
                assert!(k.speed * now.weather.base_px_s > 0.0, "against the wind");
                let here = w.get(k.x.floor() as i64, k.row_at(k.x));
                assert_eq!(here, Material::Air, "a streak inside something");
                assert!((0.0..=1.0).contains(&k.shows()));
            }
        }
        most
    };
    let (calm, windy, storm) = (
        most(WeatherForce::Calm),
        most(WeatherForce::Windy),
        most(WeatherForce::Storm),
    );
    assert_eq!(calm, 0);
    assert!(windy > 0 && storm > windy, "{windy} and {storm}");
}

/// The window's own wind is the server's, shelter and all, tick for tick, also while the player digs.
#[test]
fn the_windows_own_wind_is_the_servers() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
    let mut s = Session::start(dir, "storm-hill").0;
    let (mut sheltered, before) = (0, s.world.fingerprint());
    for tick in 0..240 {
        let me = s.me();
        let (cx, cy) = (
            me.x + sa_server::PLAYER_W as f64 / 2.0,
            me.y + sa_server::PLAYER_H as f64 / 2.0,
        );
        s.step(PlayerInput {
            dig: tick > 60,
            aim_x: cx,
            aim_y: cy + 16.0,
            ..Default::default()
        });
        s.follow_wind();
        let me = s.me();
        let (cx, cy) = (
            me.x + sa_server::PLAYER_W as f64 / 2.0,
            me.y + sa_server::PLAYER_H as f64 / 2.0,
        );
        for (dx, dy) in [(0.0, 0.0), (90.0, -40.0), (-120.0, 12.0), (0.0, 200.0)] {
            let own = s.own_wind().at(cx + dx, cy + dy);
            let theirs = s.wind_from_player(dx, dy).expect("our own server");
            assert_eq!(own, theirs, "tick {tick}, ({dx}, {dy})");
            sheltered += (own.shelter > 0.0 && own.shelter < 1.0) as i32;
        }
    }
    assert!(sheltered > 0, "shelter was part of it");
    assert_ne!(before, s.world.fingerprint(), "and so was the digging");
}

/// What the looks cost a window, part by part, in a storm with long grass everywhere (the median of many ticks):
/// `cargo test --release -p sa_client --lib what_the_looks_cost -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a check"]
fn what_the_looks_cost() {
    use std::time::Instant;
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
    for zoom in [3.0, 1.0, 0.5] {
        let mut s = Session::start(dir.clone(), "storm-hill").0;
        let mut looks = WindLooks::default();
        looks.grass.set_look(GrassLook {
            long_share: 1.0,
            ..Default::default()
        });
        let mut times = vec![Vec::new(); 5];
        for tick in 0..600 {
            s.step(PlayerInput::default());
            let me = s.me();
            let (w, h) = (640.0 / zoom, 360.0 / zoom);
            let view = ViewRect {
                x0: me.x - w,
                y0: me.y - h,
                x1: me.x + w,
                y1: me.y + h,
            };
            let mut clock = Instant::now();
            let mut lap = |k: usize| {
                if tick > 100 {
                    times[k].push(clock.elapsed().as_nanos() as f64 / 1000.0);
                }
                clock = Instant::now();
            };
            s.follow_wind();
            lap(0);
            let wind = s.own_wind();
            let passing = passers(&s);
            lap(1);
            let ground = Ground {
                world: &s.world,
                materials: &s.materials,
                generation: 1,
                materials_version: 0,
            };
            looks.grass.step(view, ground, &wind, &passing);
            lap(2);
            let map = s.own_shelter().expect("a storm blows");
            looks.rain.step(view, &s.world, map, &wind, 1.0);
            lap(3);
            looks.streaks.step(view, &s.world, &wind, 1.0);
            lap(4);
        }
        let mut line = format!("zoom {zoom}: {}; us:", looks.line());
        for (name, t) in ["map", "passers", "grass", "rain", "streaks"]
            .iter()
            .zip(&mut times)
        {
            t.sort_by(f64::total_cmp);
            line += &format!(" {name} {:.1}", t[t.len() / 2]);
        }
        println!("{line}");
    }
}

/// The gameplay log gets a line every 10 s of wind (a report shows what was drawn), and none when all is still.
#[test]
fn the_log_gets_a_line_every_ten_seconds_of_wind() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
    let mut s = Session::start(dir, "storm-hill").0;
    let mut looks = WindLooks::default();
    assert_eq!(looks.log_line(), None, "nothing drawn yet");
    let mut lines = Vec::new();
    for _ in 0..1_300 {
        s.step(PlayerInput::default());
        let me = s.me();
        let view = ViewRect {
            x0: me.x - 200.0,
            y0: me.y - 120.0,
            x1: me.x + 200.0,
            y1: me.y + 120.0,
        };
        looks.follow(&mut s, view, &LookChoices::default(), &Look::default());
        lines.extend(looks.log_line());
    }
    assert_eq!(lines.len(), 3, "{lines:?}"); // the start, 600 and 1,200
    assert!(lines[1].contains("storm sky 100%"), "{lines:?}"); // a plain start of storm-hill is a storm
    looks.grass.stats.moved = 0;
    looks.rain.drops.clear();
    looks.logged = None;
    assert_eq!(looks.log_line(), None, "all still");
}
