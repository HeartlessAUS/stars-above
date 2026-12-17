//! # Where a slow physics tick comes from (Spike 1 M1 run 2: run 1 saw one 54 ms tick in `orbit-holds`)
//!
//! **What it's for.** A measurement, not a pass mark (`#[ignore]`): play a script tick by tick, time each tick, and
//! for the slowest ticks print what the physics step did then (substeps, seam moves, ghost terrain, terrain edits,
//! pieces awake). Run 1 measured one 54 ms physics step in `orbit-holds` (ten laps of the tiny ship) and didn't find
//! why. Run 2's answer (measured twice, 16,632 ticks of `orbit-holds` each): it did NOT come back. The slowest tick is
//! the first (22–23 ms for the whole tick, 2.3–2.8 ms of it the physics step: everything is built then); after that
//! the slowest physics steps are the 20 ticks where the seam window moves (0.8–1.4 ms each, about 1.1 ms on average;
//! 25–60 µs on average without a move). Three full harness runs gave `orbit-holds` a worst physics step of 1.7–2.7 ms.
//! So the 54 ms was a one-off stall outside the step's own work (most likely the PC busy elsewhere: run 1 built in
//! parallel while measuring). Run 2 ran it in
//! the dev profile (this workspace optimises it: opt-level 1, dependencies 3); for release timings:
//!
//! ```text
//! cargo test --release --target-dir target/agent -p sa_harness --test tick_spikes -- --ignored --nocapture
//! ```
//!
//! It reads `scripts/` and `scenarios/` and writes nothing.

use sa_harness::{Advance, Runner, load, start_session};
use std::path::PathBuf;
use std::time::Instant;

/// One tick's numbers (printed with `{:?}`, which the dead-code check doesn't count as reading them).
#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
struct TickCost {
    tick: u64,
    /// The whole tick (server, sessions, the script's checks), µs.
    tick_us: u128,
    /// The physics step alone, µs, and its substeps.
    step_us: u64,
    substeps: u32,
    /// Seam moves and terrain edits since the tick before (0 or more), ghost columns now, pieces awake.
    seam_moves: u64,
    terrain_edits: u64,
    ghosts: usize,
    awake: usize,
}

/// Play script `name` to its end, one tick at a time, and return every tick's numbers.
fn play(name: &str) -> Vec<TickCost> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = load(&root.join("scripts"), name).expect("the script loads");
    let mut s = start_session(&script, &root.join("scenarios")).expect("the session starts");
    let mut runner = Runner::new(script);
    let mut out = Vec::new();
    let mut last = s.crumble_stats().physics;
    loop {
        let started = Instant::now();
        let step = runner.advance(&mut s);
        let tick_us = started.elapsed().as_micros();
        if step == Advance::Done {
            break;
        }
        if step != Advance::Ticked {
            continue;
        }
        let c = s.crumble_stats();
        let ph = c.physics;
        out.push(TickCost {
            tick: s.tick_count(),
            tick_us,
            step_us: ph.step_us,
            substeps: ph.substeps,
            seam_moves: ph.seam_moves - last.seam_moves,
            terrain_edits: ph.terrain_edits - last.terrain_edits,
            ghosts: ph.ghost_columns,
            awake: c.awake,
        });
        last = ph;
    }
    out
}

/// Print the slowest ticks of `orbit-holds` (by physics step) with what happened in them, and how often the seam
/// moved, so a slow step can be matched with its cause.
#[test]
#[ignore]
fn slowest_physics_ticks_in_orbit_holds() {
    for name in ["orbit-holds"] {
        let ticks = play(name);
        let mut by_step = ticks.clone();
        by_step.sort_by_key(|t| std::cmp::Reverse(t.step_us));
        let moves: u64 = ticks.iter().map(|t| t.seam_moves).sum();
        let with_move: Vec<u64> = (ticks.iter())
            .filter(|t| t.seam_moves > 0)
            .map(|t| t.step_us)
            .collect();
        let without: Vec<u64> = (ticks.iter())
            .filter(|t| t.seam_moves == 0)
            .map(|t| t.step_us)
            .collect();
        let avg = |v: &[u64]| v.iter().sum::<u64>() as f64 / v.len().max(1) as f64;
        println!(
            "TICKS {name}: {} ticks; seam moved {moves} times; physics step average {:.0} µs on ticks with a seam move, {:.0} µs without",
            ticks.len(),
            avg(&with_move),
            avg(&without)
        );
        for t in by_step.iter().take(12) {
            println!("SLOW {name}: {t:?}");
        }
    }
}
