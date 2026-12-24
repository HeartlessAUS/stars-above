//! The wind on a small moon, and the one clock it goes by (Spike 1 M4, slice 1).
//!
//! WHY a moon: the planet today is 8,192 px round, and a formula with that width hidden in it would only go wrong on
//! the first world of another size. 2,048 px is a moon's width.

use super::tests::{hold, set};
use super::*;
use sa_net::TuneValue;
use sa_world::{Material, WorldSize};

/// Once round, in px.
const ROUND: f64 = 2048.0;

/// A moon in a storm that is already blowing: air over a stone floor, with a wall on both sides of the seam.
fn stormy_moon() -> Server {
    let size = WorldSize {
        chunks_x: 32,
        chunks_y: 16,
    };
    assert_eq!(size.width_px() as f64, ROUND);
    let mut w = World::new_filled(size, 5, Material::Air);
    for x in 0..size.width_px() {
        w.set(x, 1_000, Material::Stone);
    }
    for y in 900..1_000 {
        for x in 0..8 {
            w.set(x, y, Material::Stone);
            w.set(size.width_px() - 1 - x, y, Material::Stone);
        }
    }
    let mut s = Server::new(w);
    set(&mut s, "weather.change_s", TuneValue::Float(0.0));
    hold(&mut s, "Storm");
    s
}

/// Going once round comes back to the same wind, bit for bit, on any tick and with gusts wider than the moon; and the
/// wind has no step in it at the seam: from one px to the next it changes no more there than anywhere else.
#[test]
fn a_moons_wind_goes_round_without_a_seam() {
    let mut s = stormy_moon();
    for big in [512.0, 700.0, 4096.0] {
        set(&mut s, "wind.gust_big", TuneValue::Float(big));
        for tick in [1u64, 777, 54_321, 1_000_000] {
            s.tick = tick;
            s.wind_begin_tick();
            let f = s.wind_field();
            let gust = |x: f64| f.seed_part(x, 300.0).gust;
            let (mut elsewhere, mut least, mut most) = (0.0f64, f64::MAX, f64::MIN);
            for x in 0..ROUND as i64 - 1 {
                let (a, b) = (gust(x as f64), gust(x as f64 + 1.0));
                elsewhere = elsewhere.max((a - b).abs());
                (least, most) = (least.min(a), most.max(a));
            }
            let seam = (gust(ROUND - 1.0) - gust(ROUND)).abs();
            assert!(
                seam <= elsewhere,
                "{big}, tick {tick}: {seam} > {elsewhere}"
            );
            assert!(most - least > 0.1, "there are gusts: {least} to {most}");
            for k in 0..64 {
                let (x, y) = (k as f64 * 32.5, 200.0 + k as f64 * 12.0);
                let here = f.at(x, y);
                assert_eq!(here, f.at(x + ROUND, y), "{big}, tick {tick}, x {x}");
                assert_eq!(here, f.at(x - ROUND, y), "{big}, tick {tick}, x {x}");
            }
        }
    }
}

/// Shelter and local winds cross the moon's seam: the wall there shelters the side the wind blows to, whichever that
/// is, and a box over the seam blows on both sides of it.
#[test]
fn a_moons_walls_and_local_winds_cross_the_seam() {
    let mut s = stormy_moon();
    s.tick();
    let blows = s.wind_seen(0.0, 0.0).weather.base_px_s;
    let (lee, windward) = match blows > 0.0 {
        true => (32.0, ROUND - 32.0),
        false => (ROUND - 32.0, 32.0),
    };
    let share = |x: f64| s.wind_at(x, 950.0).shelter;
    assert!(
        (share(lee) - 0.25).abs() < 1e-9,
        "24 of 96 px: {}",
        share(lee)
    );
    assert_eq!(share(windward), 1.0);
    hold(&mut s, "Calm");
    s.wind_command(WindCmd::AddSource {
        x0: ROUND - 50.0,
        y0: 100.0,
        x1: ROUND + 50.0,
        y1: 200.0,
        vx: 0.0,
        vy: -30.0,
        edge_px: 0.0,
        strength: 1.0,
    });
    s.tick();
    let up = |x: f64| s.wind_at(x, 150.0).vy;
    assert_eq!([up(ROUND - 40.0), up(0.0), up(40.0)], [-30.0; 3]);
    assert_eq!([up(ROUND - 60.0), up(60.0), up(ROUND / 2.0)], [0.0; 3]);
}

/// Wind and weather ask `world_time` and never the tick, so a sleeping planet's weather can go on later by changing
/// that one function: it is the only place in the server's wind that reads the tick.
#[test]
fn only_world_time_reads_the_tick() {
    let count = |text: &str| text.matches("self.tick").count();
    assert_eq!(count(include_str!("../wind.rs")), 1, "world_time itself");
    assert_eq!(count(include_str!("tuning.rs")), 0);
    let mut s = stormy_moon();
    s.tick();
    assert_eq!(s.world_time(), s.tick_count(), "the same number today");
    assert_eq!(s.wind_seen(0.0, 0.0).time, s.world_time());
}
