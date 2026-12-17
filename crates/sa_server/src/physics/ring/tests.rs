//! Tests for the ring rule inside Rapier (Spike 1 M1, part B1; the plan's "riskiest number": f32 bodies, substeps
//! and the after-step correction). A piece flies in an empty Spike 0-sized world (8,192 px round, no terrain) with the
//! planet's real gravity, the seam window moving as in the game.

use super::*;
use crate::TICK_DT as DT;
use crate::physics::{Drive, SeamBody};
use crate::piece::{Bitmap, Pose as PiecePose};
use sa_world::{Material, MaterialTable, World, WorldSize, shortest_dx};

/// The test piece: 56 × 40 px of stone (the tiny ship's size).
fn slab() -> Bitmap {
    let mut b = Bitmap::new(56, 40);
    for y in 0..40 {
        for x in 0..56 {
            b.set(x, y, Material::Stone as u8);
        }
    }
    b
}

/// How the ring effects are done in a flight.
#[derive(Clone, Copy, PartialEq, Debug)]
enum How {
    /// The game's way: the ring rule (ring push + the (r_before ÷ r_after)² ratio).
    Ring,
    /// Mutation 1: the ring rule, but its ratio undone after every step (only the ring push left).
    RatioOff,
    /// Mutation 2: no ring rule; instead a plain force each tick, the centrifugal push up and a Coriolis force
    /// sideways (what a naive Rapier force would do; experiment 1's method B).
    PlainForce,
    /// Orbit maths off: nothing but gravity.
    Off,
}

/// What a flight measured, lap by lap.
#[derive(Debug, Default)]
struct Flight {
    lap_times: Vec<f64>,
    lows: Vec<f64>,
    highs: Vec<f64>,
    /// The lowest height reached (px above the average ground), and the angular momentum (read off the body) at the
    /// start and the end.
    lowest: f64,
    l_start: f64,
    l_end: f64,
}

impl Flight {
    /// The biggest change of a lap's lowest or highest point from lap 1's, as a fraction.
    fn drift(&self) -> f64 {
        let d = |v: &[f64]| {
            v.iter()
                .map(|x| (x - v[0]).abs() / v[0])
                .fold(0.0, f64::max)
        };
        d(&self.lows).max(d(&self.highs))
    }
    fn mean_lap(&self) -> f64 {
        self.lap_times.iter().sum::<f64>() / self.lap_times.len().max(1) as f64
    }
}

/// Piece 1's angular momentum per unit mass right now (px²/s), read off its body.
fn l_now(p: &Physics, ring: &Ring) -> f64 {
    let (pose, _) = p.piece_pose(1).unwrap();
    ring.l_of(ring.height(pose.y), p.piece_motion(1).unwrap().vx)
}

/// Undo the ring rule's ratio on piece 1 for a step that started at height `h_before` (mutation 1).
fn undo_ratio(p: &mut Physics, ring: &Ring, h_before: f64) {
    let (pose, _) = p.piece_pose(1).unwrap();
    let back = (ring.radius(ring.height(pose.y)) / ring.radius(h_before)).powi(2);
    let rb = p.world.bodies.get_mut(p.pieces[&1]).unwrap();
    let v = rb.linvel();
    rb.set_linvel(Vector::new((v.x as f64 * back) as f32, v.y), false);
}

/// A plain force on piece 1 for this tick: centrifugal up, Coriolis sideways (mutation 2).
fn plain_force(p: &mut Physics, ring: &Ring) {
    let (pose, _) = p.piece_pose(1).unwrap();
    let m = p.piece_motion(1).unwrap();
    let (h, vh) = (ring.height(pose.y), -m.vy);
    let r = ring.radius(h);
    let up = m.vx * m.vx * r / (ring.r * ring.r);
    let side = -2.0 * m.vx * vh / r;
    let at = (pose.x, pose.y);
    p.drive_piece(
        1,
        Drive {
            push: (side, -up),
            at,
            turn: 0.0,
        },
    );
}

/// A fresh empty Spike 0-sized physics world with the test piece at height `h0` moving over the ground at `vx0`.
fn launch(ring: &Ring, h0: f64, vx0: f64) -> Physics {
    let w = World::new_filled(WorldSize::SPIKE0, 0, Material::Air);
    let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
    let start = PiecePose {
        x: 4000.0,
        y: ring.y_at(h0),
        angle: 0.0,
    };
    p.add_piece(1, &slab(), start, 32, 10.0);
    p.set_max_substeps(4); // the game's default (`piece_substeps`): a 960 px/s top speed
    p.place_piece(1, start, (vx0, 0.0, 0.0));
    p
}

/// One tick of a flight, `How` it says.
fn tick(p: &mut Physics, ring: &Ring, how: How) {
    let rule = RingRule {
        ring: *ring,
        scaled: true,
    };
    p.set_ring_rule(matches!(how, How::Ring | How::RatioOff).then_some(rule));
    let (pose, _) = p.piece_pose(1).unwrap();
    let body = SeamBody {
        x0: pose.x - 28.0,
        x1: pose.x + 28.0,
        awake: true,
    };
    p.keep_seam_clear(&[body], 128.0);
    if how == How::PlainForce {
        plain_force(p, ring);
    }
    p.step_in(DT, &|y| ring.gravity_at_y(y));
    if how == How::RatioOff {
        undo_ratio(p, ring, ring.height(pose.y));
    }
}

/// Fly the test piece from height `h0` (px above the average ground) at ground speed `vx0`, `How` it says, until
/// `laps` laps are done, `max_ticks` pass, or it falls below the ground.
fn fly(how: How, h0: f64, vx0: f64, laps: usize, max_ticks: u32) -> Flight {
    let ring = Ring::spike0(1000.0);
    let mut p = launch(&ring, h0, vx0);
    let width = ring.width();
    let mut f = Flight {
        lowest: h0,
        l_start: ring.l_of(h0, vx0),
        ..Flight::default()
    };
    let (mut travelled, mut t, mut lap_start) = (0.0, 0.0, 0.0);
    let (mut lo, mut hi) = (h0, h0);
    let mut last_x = p.piece_pose(1).unwrap().0.x;
    for _ in 0..max_ticks {
        tick(&mut p, &ring, how);
        let (pose, _) = p.piece_pose(1).unwrap();
        let h = ring.height(pose.y);
        let x0 = travelled;
        travelled += shortest_dx(last_x, pose.x, width);
        last_x = pose.x;
        t += DT;
        (lo, hi, f.lowest) = (lo.min(h), hi.max(h), f.lowest.min(h));
        let lap = (f.lap_times.len() + 1) as f64 * width;
        if x0 < lap && travelled >= lap {
            let when = t - DT + DT * (lap - x0) / (travelled - x0);
            f.lap_times.push(when - lap_start);
            lap_start = when;
            f.lows.push(lo);
            f.highs.push(hi);
            (lo, hi) = (h, h);
        }
        if f.lap_times.len() >= laps || h < 0.0 {
            break;
        }
    }
    f.l_end = l_now(&p, &ring);
    f
}

/// Print one flight's numbers for the report (`cargo test … -- --nocapture`).
fn report(name: &str, f: &Flight) {
    println!(
        "PROBE {name}: laps {}, lows {:?}, highs {:?}, mean lap {:.3} s, drift {:.5}%, L {:.1} → {:.1} ({:.5}%), lowest {:.1}",
        f.lap_times.len(),
        f.lows.iter().map(|v| v.round()).collect::<Vec<_>>(),
        f.highs.iter().map(|v| v.round()).collect::<Vec<_>>(),
        f.mean_lap(),
        100.0 * f.drift(),
        f.l_start,
        f.l_end,
        100.0 * (f.l_end - f.l_start) / f.l_start,
        f.lowest
    );
}

/// P5 inside Rapier (B1): the piece's lowest point 2,000 px up at 1.1 × circular speed (highest 3,756 px); over 10
/// laps every lap's lowest and highest points stay within 1% of the first lap's, the mean lap is within 5% of Kepler
/// (24.59 s → 23.4–25.8 s), and its angular momentum doesn't drift past 1%. Then the mutations: the same flight with
/// the ratio undone, and with a plain sideways force instead of the ring rule, both fail the 1% check. And with orbit
/// maths off the piece just falls back (no lap).
#[test]
fn a_rapier_piece_holds_ten_orbits() {
    let ring = Ring::spike0(1000.0);
    let vx = 1.1 * ring.circular_vx(2000.0);
    let ten = 10 * 26 * 60;
    let f = fly(How::Ring, 2000.0, vx, 10, ten);
    report("ring rule", &f);
    assert_eq!(f.lap_times.len(), 10, "ten laps flown");
    assert!(
        f.drift() < 0.01,
        "lowest/highest drifted {:.4}%",
        100.0 * f.drift()
    );
    // Tighter than P5 on purpose: measured 0.010%; without the look-ahead it's 0.78% and without the per-substep
    // refresh 2.2% (both still "orbits", so P5's 1% alone wouldn't catch the first breaking).
    assert!(
        f.drift() < 0.001,
        "look-ahead guard: drifted {:.4}%",
        100.0 * f.drift()
    );
    assert!(
        (23.4..=25.8).contains(&f.mean_lap()),
        "mean lap {:.2} s",
        f.mean_lap()
    );
    let l_drift = (f.l_end - f.l_start).abs() / f.l_start;
    assert!(
        l_drift < 0.01,
        "angular momentum drifted {:.4}%",
        100.0 * l_drift
    );
    for how in [How::RatioOff, How::PlainForce] {
        let m = fly(how, 2000.0, vx, 10, ten);
        report(&format!("{how:?}"), &m);
        assert!(
            m.lap_times.len() < 10 || m.drift() > 0.01,
            "{how:?} should fail the 1% check: drift {:.4}%",
            100.0 * m.drift()
        );
    }
    let off = fly(How::Off, 2000.0, vx, 1, 26 * 60);
    assert!(
        off.lap_times.is_empty() && off.lowest < 0.0,
        "orbit maths off: {off:?}"
    );
}

/// What a crowd of orbiting pieces did to the seam window (B4).
#[derive(Debug, Default)]
struct Crowd {
    seam_moves: u64,
    seam_fallbacks: u64,
    worst_step_us: u64,
    total_step_us: u64,
    ticks: u32,
    lowest: f64,
}

/// `n` pieces on circular orbits from 1,700 to 3,000 px up, spread evenly round the planet, flown for `ticks` ticks
/// with the seam window kept clear of every one of them (margin 128 px, the default), as `crumble.rs` does. WHY 16
/// heights at most (87 px apart, the pieces are 40 px tall): pieces at different heights go round at different speeds
/// and pass each other; closer heights would collide and knock pieces out of orbit (a first try with 64 heights 20 px
/// apart sent one falling out of the empty test world). Pieces sharing a height share a speed, so never meet.
fn orbit_crowd(n: u32, ticks: u32) -> Crowd {
    orbit_crowd_in(
        World::new_filled(WorldSize::SPIKE0, 0, Material::Air),
        n,
        ticks,
    )
}

/// [`orbit_crowd`] in world `w` (Spike 1 bridge run 3, L3: with a platform in the sky, whose collider the physics
/// terrain then holds).
fn orbit_crowd_in(w: World, n: u32, ticks: u32) -> Crowd {
    let ring = Ring::spike0(1000.0);
    let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
    p.sync_chunks(&w, [], |_, _| false); // the sky's chunks (a no-op in an empty sky)
    p.set_max_substeps(4);
    let levels = n.min(16);
    for i in 0..n {
        let h = 1700.0 + 1300.0 * (i % levels) as f64 / (levels - 1).max(1) as f64;
        let x = ring.width() * i as f64 / n as f64;
        let pose = PiecePose {
            x,
            y: ring.y_at(h),
            angle: 0.0,
        };
        p.add_piece(i + 1, &slab(), pose, 32, 10.0);
        p.place_piece(i + 1, pose, (ring.circular_vx(h), 0.0, 0.0));
    }
    let rule = RingRule { ring, scaled: true };
    let mut c = Crowd {
        lowest: f64::MAX,
        ..Crowd::default()
    };
    for _ in 0..ticks {
        let bodies: Vec<SeamBody> = (1..=n)
            .filter_map(|id| p.piece_pose(id))
            .map(|(pose, asleep)| SeamBody {
                x0: pose.x - 28.0,
                x1: pose.x + 28.0,
                awake: !asleep,
            })
            .collect();
        p.keep_seam_clear(&bodies, 128.0);
        p.set_ring_rule(Some(rule));
        p.step_in(DT, &|y| ring.gravity_at_y(y));
        c.worst_step_us = c.worst_step_us.max(p.stats.step_us);
        c.total_step_us += p.stats.step_us;
        c.ticks += 1;
        for id in 1..=n {
            c.lowest = c.lowest.min(ring.height(p.piece_pose(id).unwrap().0.y));
        }
    }
    (c.seam_moves, c.seam_fallbacks) = (p.stats.seam_moves, p.stats.seam_fallbacks);
    c
}

/// B4 (V-0012 #10): 16 pieces orbiting round the planet for one lap never force the seam window into ghost terrain
/// (`seam_fallbacks` 0), and none of them falls (lowest stays above 1,650 px).
#[test]
fn orbiting_pieces_need_no_ghost_terrain() {
    let c = orbit_crowd(16, 26 * 60);
    println!("PROBE 16 orbiting: {c:?}");
    assert_eq!(c.seam_fallbacks, 0, "{c:?}");
    assert!(c.lowest > 1650.0, "{c:?}");
}

/// B4's measurement (V-0012 #10), a bench: 64 rock pieces in orbits 1,700–3,000 px up, spread round the planet, for
/// 10 laps of the slowest (35 s each at 3,000 px): seam moves, ghost-terrain fallbacks, worst and average step time.
/// Run it in a release build: `cargo test --release -p sa_server -- --ignored --nocapture orbit_crowd_bench`.
#[test]
#[ignore]
fn orbit_crowd_bench() {
    let c = orbit_crowd(64, 10 * 35 * 60);
    println!(
        "BENCH orbit_crowd (64 pieces, {} ticks): seam moves {}, fallbacks {}, worst step {} µs, average {} µs, lowest {:.0} px",
        c.ticks,
        c.seam_moves,
        c.seam_fallbacks,
        c.worst_step_us,
        c.total_step_us / c.ticks.max(1) as u64,
        c.lowest
    );
    assert!(c.lowest > 1650.0, "a piece fell out of orbit: {c:?}");
}

/// Spike 1 bridge run 3 (L3): the same bench with a stone platform in the sky (sky-lab's, 24 × 2 blocks, its top 1,616
/// px up, under the lowest orbits at 1,700 px), so the physics terrain holds a sky chunk collider while the crowd
/// passes over it: worst and average step time (the plan's target: ≤ 1 ms average in a release build). Run it with
/// `cargo test --release -p sa_server -- --ignored --nocapture orbit_crowd_bench_with_a_platform`.
#[test]
#[ignore]
fn orbit_crowd_bench_with_a_platform() {
    let ring = Ring::spike0(1000.0);
    let mut w = World::new_filled(WorldSize::SPIKE0, 0, Material::Air);
    let top = ring.y_at(1616.0).round() as i64;
    for y in top..top + 16 {
        for x in 1000..1192 {
            w.set(x, y, Material::Stone);
        }
    }
    assert!(!w.sky().is_empty(), "the platform is in the sky");
    let c = orbit_crowd_in(w, 64, 10 * 35 * 60);
    println!(
        "BENCH orbit_crowd with a platform (64 pieces, {} ticks): seam moves {}, fallbacks {}, worst step {} µs, average {} µs, lowest {:.0} px",
        c.ticks,
        c.seam_moves,
        c.seam_fallbacks,
        c.worst_step_us,
        c.total_step_us / c.ticks.max(1) as u64,
        c.lowest
    );
    assert!(c.lowest > 1650.0, "a piece fell out of orbit: {c:?}");
}
