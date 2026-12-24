//! What the wind costs (Spike 1 M4, slice 1). A measurement, not a gate (times differ between PCs), so it only runs
//! when asked: `cargo test --release -p sa_server --lib what_the_wind_costs -- --ignored --nocapture`.

use super::tests::{hold, planet, set};
use super::*;
use sa_net::TuneValue;
use sa_world::Material;
use std::hint::black_box;

/// The average time of one `f(k)` over `n` calls, in nanoseconds.
fn each(n: u64, mut f: impl FnMut(u64)) -> f64 {
    let started = Instant::now();
    (0..n).for_each(&mut f);
    started.elapsed().as_nanos() as f64 / n as f64
}

#[test]
#[ignore = "a measurement: run it by hand in release"]
fn what_the_wind_costs() {
    let mut s = Server::new(planet(4));
    let tick = |s: &mut Server, k: u64| {
        s.tick = k + 1;
        s.wind_begin_tick();
    };
    println!("calm tick: {:.0} ns", each(5_000, |k| tick(&mut s, k)));
    // The weather's formula by itself, which every awake planet works out once a tick (slice 4b): held; from the seed;
    // and from the seed in the slot after a heavy storm was let go, the most there is to look back at.
    let weather = |t: &Tuning| {
        each(200_000, |k| {
            black_box(t.weather_at(4, 40_000 + k % 9_000));
        })
    };
    print!("weather alone: calm {:.0} ns", weather(&s.tuning));
    let mut t = s.tuning;
    t.weather.force = WeatherForce::Auto;
    print!(", auto {:.0} ns", weather(&t));
    t.weather.force = WeatherForce::HeavyStorm;
    let now = t.weather_at(4, 35_000);
    t.weather.change = t.weather_rules().changed(4, 35_000, &now, None);
    t.weather.force = WeatherForce::Auto;
    println!(", auto after a heavy storm {:.0} ns", weather(&t));
    set(&mut s, "weather.change_s", TuneValue::Float(0.0));
    hold(&mut s, "Storm");
    println!("map from scratch: {:.0} ns", each(1, |k| tick(&mut s, k)));
    println!(
        "storm tick, nothing changed: {:.0} ns",
        each(5_000, |k| tick(&mut s, k))
    );
    // 100 chunks change every tick: a big heap of sand pouring somewhere.
    let mut busy = 0.0;
    for k in 0..200u64 {
        for c in 0..100i64 {
            let m = [Material::Stone, Material::Air][(k % 2) as usize];
            s.world.set(c * 64 + 5, 100, m);
        }
        busy += each(1, |_| tick(&mut s, k));
    }
    println!(
        "storm tick, 100 chunks changed: {:.0} ns ({} chunks)",
        busy / 200.0,
        s.wind.stats.shelter_chunks
    );
    let ground = s.tuning.planet.ground_y_px;
    let ask = |s: &Server| {
        let f = s.wind_field();
        each(1_000_000, |k| {
            let y = ground - 20.0 - (k % 700) as f64;
            black_box(f.at((k * 131) as f64 * 0.77, y));
        })
    };
    println!("one sample: {:.0} ns", ask(&s));
    for k in 0..10 {
        s.wind_command(WindCmd::AddSource {
            x0: k as f64 * 500.0,
            y0: 0.0,
            x1: k as f64 * 500.0 + 200.0,
            y1: 900.0,
            vx: 50.0,
            vy: 0.0,
            edge_px: 8.0,
            strength: 1.0,
        });
    }
    println!("one sample, 10 sources: {:.0} ns", ask(&s));
}

/// Slice 2: what pushing costs a tick, piece by piece, on a planet with 50 blocks in the air, and what a whole tick
/// costs with the wind off, calm and in a storm; then 1,000 drops flying. Run by hand like the one above.
#[test]
#[ignore = "a measurement: run it by hand in release"]
fn what_the_push_costs() {
    use crate::particles::Particle;
    use crate::piece::Bitmap;
    let blocks = |weather: &str, model: &str| {
        let mut s = Server::new(planet(4));
        set(&mut s, "weather.change_s", TuneValue::Float(0.0));
        set(&mut s, "wind.model", TuneValue::Choice(model.into()));
        hold(&mut s, weather);
        for k in 0..50i64 {
            let mut b = Bitmap::new(16, 16);
            b.cells.fill(Material::Crate as u8);
            s.crumble.add_body(
                b,
                (400 + k * 40, 100 + (k % 7) * 20),
                crate::BodyKind::Debris,
                &s.materials,
                &s.tuning,
                &s.world,
            );
        }
        s.tick();
        s
    };
    for (weather, model) in [("Storm", "Off"), ("Calm", "On"), ("Storm", "On")] {
        let mut s = blocks(weather, model);
        let push = each(20_000, |_| {
            let mut plans = std::collections::BTreeMap::new();
            s.wind_loads(&mut plans, &Default::default());
            black_box(&plans);
        });
        s.wind.stats = WindStats::default();
        let mut s = blocks(weather, model);
        let whole = each(40, |_| {
            s.tick();
        });
        println!(
            "50 falling blocks, {weather}, wind {model}: the push {push:.0} ns; a whole tick {:.1} us; {} looks, {} pushed",
            whole / 1_000.0,
            s.wind.stats.samples,
            s.wind.stats.bodies
        );
    }
    // 1,000 drops in a cloud 250 px wide and 160 high, as a big splash is; and spread over 4,000 px, the worst case.
    for wide in [250.0, 4_000.0] {
        for (weather, model) in [("Storm", "Off"), ("Calm", "On"), ("Storm", "On")] {
            let mut s = Server::new(planet(4));
            set(&mut s, "weather.change_s", TuneValue::Float(0.0));
            set(&mut s, "wind.model", TuneValue::Choice(model.into()));
            hold(&mut s, weather);
            s.wind_begin_tick();
            let particles = (0..1_000)
                .map(|k| {
                    let x = 500.0 + (k as f64 * 0.618_034).fract() * wide;
                    let y = 200.0 + (k as f64 * 0.414_214).fract() * 160.0;
                    Particle::new(Material::Water as u8, x, y, 0.0, -60.0)
                })
                .collect();
            s.pending_spawns.push(crate::particles::Spawn {
                kind: crate::particles::BurstKind::Splash,
                particles,
            });
            s.step_particles();
            let ns = each(20, |_| {
                s.wind.stats.samples = 0;
                s.step_particles();
            });
            println!(
                "{} drops over {wide} px, {weather}, wind {model}: their step {:.1} us, {} looks",
                s.particles.len(),
                ns / 1_000.0,
                s.wind.stats.samples
            );
        }
    }
}

/// A save from before the wind has no `wind` or `weather`: it gets the defaults, weather from the seed.
#[test]
fn an_older_save_gets_the_seeds_weather() {
    let (t, dropped, warnings) = Tuning::read_lenient("(jump_speed: 200.0)");
    assert!(dropped.is_empty() && warnings.is_empty(), "{warnings:?}");
    assert_eq!(t.weather.force, WeatherForce::Auto);
    assert_eq!(t.wind, WindTuning::default());
}
