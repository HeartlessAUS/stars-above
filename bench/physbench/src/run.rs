//! The harness: run one scene on one engine, time every step, and check the results with the same rules.

use crate::backend::{Backend, BodyState};
use crate::scene::{Action, BLOCK_M, Kind, Scene};
use std::collections::HashSet;
use std::time::Instant;

/// Everything measured for one scene on one engine.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub scene: String,
    pub engine: String,
    pub threads: usize,
    pub bodies: usize,
    pub steps: u32,
    /// Milliseconds per 60 Hz step: average, 95th percentile (all but the worst 5%), worst.
    pub ms_mean: f64,
    pub ms_p95: f64,
    pub ms_max: f64,
    /// Seconds until every body moves slower than 0.1 m/s for good (None = never within the test).
    pub settled_s: Option<f64>,
    /// Percentage of bodies asleep at the end (sleeping bodies cost almost nothing).
    pub asleep_pct: f64,
    /// Bodies whose centre ended up inside solid terrain (tunnelled into the ground).
    pub in_ground: usize,
    /// Bodies that fell out of the world entirely.
    pub fell_out: usize,
    /// Any NaN/infinite numbers (an exploded simulation).
    pub broken: usize,
    /// Scene-specific checks, as (name, value).
    pub checks: Vec<(String, String)>,
    /// A fingerprint of the final state (for the determinism check).
    pub hash: u64,
}

/// Run `scene` on `backend` from start to finish.
pub fn run(scene: &Scene, backend: &mut dyn Backend, threads: usize) -> Outcome {
    backend.build(scene);
    let start = backend.states();
    let mut terrain = scene.terrain.clone();
    let mut times = Vec::with_capacity(scene.steps as usize);
    let mut last_moving_step = None;
    let mut escaped: HashSet<u32> = HashSet::new();
    let mut first_escape: Option<u32> = None;
    let mut peak_spin = 0.0f32;
    let mut states = start.clone();

    for step in 0..scene.steps {
        let actions = scene.actions(step);
        for a in &actions {
            if let Action::Dig(v) = a {
                for voxel in v {
                    terrain.remove(voxel);
                }
            }
        }
        let t0 = Instant::now();
        backend.apply(&actions);
        backend.step();
        times.push(t0.elapsed().as_secs_f64() * 1000.0);

        states = backend.states();
        if states.iter().any(|s| s.speed() >= 0.1) {
            last_moving_step = Some(step);
        }
        if let Some(hold) = scene.hold {
            check_hold(scene, &states, hold, &mut escaped);
            if !escaped.is_empty() && first_escape.is_none() {
                first_escape = Some(step);
            }
            peak_spin = peak_spin.max(states[0].spin.abs());
        }
    }

    let mut sorted = times.clone();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len().max(1);
    let in_terrain = |s: &BodyState| {
        terrain.contains(&[
            (s.x / BLOCK_M).floor() as i32,
            (s.y / BLOCK_M).floor() as i32,
        ])
    };
    let mut checks = Vec::new();
    match scene.name.as_str() {
        "stack" => {
            let drift = start
                .iter()
                .zip(&states)
                .map(|(a, b)| ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt())
                .fold(0.0f32, f32::max);
            checks.push(("max drift".into(), format!("{:.3} m", drift)));
        }
        "heavy-on-light" => {
            let slab_sink = start[6].y - states[6].y;
            let ejected = states[..6]
                .iter()
                .filter(|s| (s.x - start[s.id as usize].x).abs() > 1.0)
                .count();
            checks.push(("slab sank".into(), format!("{:.3} m", slab_sink)));
            checks.push(("crates squeezed out".into(), ejected.to_string()));
        }
        "ship-flight" | "ship-crash" => {
            checks.push((
                "crates left the hold".into(),
                format!("{} of 12", escaped.len()),
            ));
            if let Some(f) = first_escape {
                checks.push(("first at".into(), format!("{:.2} s", f as f64 / 60.0)));
            }
            checks.push((
                "peak spin".into(),
                format!("{:.1} turns/s", peak_spin / std::f32::consts::TAU),
            ));
            let ship = states[0];
            checks.push((
                "ship ended at".into(),
                format!(
                    "x {:.1} y {:.1} m, {:.0} deg",
                    ship.x,
                    ship.y,
                    ship.angle.to_degrees()
                ),
            ));
        }
        n if n.starts_with("bullets") => {
            let through = states.iter().filter(|s| s.x > 121.0 * BLOCK_M).count();
            checks.push((
                "passed through the wall".into(),
                format!("{through} of {}", states.len()),
            ));
        }
        "dig-under-pile" => {
            // The physical check: wake everything, run 1 more second, count bodies that drop > 0.25 m.
            // Anything that drops was floating (asleep in mid-air after the ground under it was dug).
            backend.wake_all();
            for _ in 0..60 {
                backend.apply(&[]);
                backend.step();
            }
            let after = backend.states();
            let dropped = states
                .iter()
                .zip(&after)
                .filter(|(a, b)| a.y - b.y > 0.25)
                .count();
            checks.push(("floating (dropped once woken)".into(), dropped.to_string()));
        }
        _ => {}
    }
    let in_ground = states
        .iter()
        .filter(|s| scene.bodies[s.id as usize].kind != Kind::Bullet && in_terrain(s))
        .count();

    Outcome {
        scene: scene.name.clone(),
        engine: backend.name().into(),
        threads,
        bodies: scene.bodies.len(),
        steps: scene.steps,
        ms_mean: times.iter().sum::<f64>() / n as f64,
        ms_p95: sorted[(n * 95 / 100).min(n - 1)],
        ms_max: *sorted.last().unwrap_or(&0.0),
        settled_s: match last_moving_step {
            None => Some(0.0),
            Some(s) if s + 1 < scene.steps => Some((s + 1) as f64 / 60.0),
            Some(_) => None,
        },
        asleep_pct: 100.0 * states.iter().filter(|s| s.sleeping).count() as f64
            / states.len().max(1) as f64,
        in_ground,
        fell_out: states.iter().filter(|s| s.y < -5.0).count(),
        broken: states
            .iter()
            .filter(|s| !(s.x.is_finite() && s.y.is_finite() && s.angle.is_finite()))
            .count(),
        checks,
        hash: fingerprint(&states),
    }
}

/// Crates whose centre is outside the ship's hold (in the ship's own frame, with a small margin).
fn check_hold(scene: &Scene, states: &[BodyState], hold: [f32; 4], escaped: &mut HashSet<u32>) {
    let ship = states[0];
    let (sin, cos) = ship.angle.sin_cos();
    for s in &states[1..] {
        if scene.bodies[s.id as usize].kind != Kind::Crate {
            continue;
        }
        let (dx, dy) = (s.x - ship.x, s.y - ship.y);
        let (lx, ly) = (dx * cos + dy * sin, -dx * sin + dy * cos); // rotate into the ship's frame
        let m = 0.15;
        if lx < hold[0] - m || lx > hold[2] + m || ly < hold[1] - m || ly > hold[3] + m {
            escaped.insert(s.id);
        }
    }
}

/// FNV-1a over every number of every body: identical runs give identical fingerprints.
pub fn fingerprint(states: &[BodyState]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for s in states {
        for v in [s.x, s.y, s.angle, s.vx, s.vy, s.spin] {
            for b in v.to_bits().to_le_bytes() {
                h ^= b as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    h
}

#[cfg(all(test, feature = "avian"))]
mod tests {
    use super::*;
    use crate::{avian_backend::AvianBackend, rapier_backend::RapierBackend, scene};

    /// Both engines must pass the basics on a small scene: nothing breaks, falls out, or sinks into the ground,
    /// and Avian runs exactly one physics step per update.
    #[test]
    fn both_engines_handle_a_small_pile() {
        let s = scene::rubble(60);
        let mut r = RapierBackend::new(1);
        let o = run(&s, &mut r, 1);
        assert_eq!(
            (o.broken, o.fell_out, o.in_ground),
            (0, 0, 0),
            "rapier: {o:?}"
        );
        let mut a = AvianBackend::new(1);
        let o = run(&s, &mut a, 1);
        assert_eq!(
            (o.broken, o.fell_out, o.in_ground),
            (0, 0, 0),
            "avian: {o:?}"
        );
        assert_eq!(
            a.step_count(),
            s.steps as u64,
            "avian must step exactly once per update"
        );
    }
}
