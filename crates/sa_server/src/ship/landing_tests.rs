//! fix-crate-jam: hard, tilted landings keep the loose crate in the hold. Found by Spike 1 M1 run 4: landings at
//! about 60–300 px/s sometimes left the crate jammed in the hull floor, or the safety net had to put it back. Cause
//! and fix: `physics/cargo.rs` (Rapier's continuous collision held the hull back at the ground; the crate wasn't held
//! back with it and went on into the floor).
//!
//! Each test puts the tiny ship, its crate resting in the hold, a little above `flat_world`'s ground (top at y 200),
//! moving and turning as set, and follows the crate every tick in the ship's own frame: how far its deepest corner
//! goes past the hold's walls (the hold is u 4..20, v −12..12 from the picture's middle; a crate resting on the floor
//! reads 0.35 px (measured): both outlines are pulled in by 1 cm, 0.16 px each, `physics.rs` INSET_M).
//!
//! Run (from the project folder): `cargo test -p sa_server landing_tests`; the 360-landing grid, not run by default:
//! `cargo test -p sa_server landing_grid -- --ignored --nocapture`. Everything happens in memory: no files, no
//! network.

use super::*;
use crate::tests::flat_world;

/// Top of `flat_world`'s ground.
const GROUND_Y: f64 = 200.0;
/// How far (px) the hull's bottom starts above the ground: a few ticks of falling before it lands.
const DROP_PX: f64 = 30.0;
/// The tiny ship's hold, in its own frame (px from its picture's middle): x from, x to, y from, y to.
const HOLD: (f64, f64, f64, f64) = (4.0, 20.0, -12.0, 12.0);

/// One landing: the ship's tilt (degrees, clockwise +), speed (px/s, y down) and spin (degrees/s, clockwise +).
#[derive(Clone, Copy, Debug)]
struct Landing {
    tilt: f64,
    vx: f64,
    vy: f64,
    spin: f64,
}

/// What happened to the crate during a landing.
#[derive(Clone, Copy, Debug, Default)]
struct Outcome {
    /// The deepest any corner of the crate went past the hold's walls (px), and at which tick.
    deepest: f64,
    deepest_tick: u32,
    /// Ticks the crate's middle was NOT in a hollow of the ship's picture (in the hull, or outside the ship).
    not_in_hold: u32,
    /// Times the safety net put the crate back.
    put_back: u64,
    /// Times the crate was carried back with its hull (`physics/cargo.rs`).
    carried: u64,
}

/// The tiny ship with its crate, standing on the ground, settled for half a second (no rider).
fn settled_ship() -> (Server, u32, u32) {
    // Still air: the numbers below were measured in it.
    let mut s = Server::new(flat_world()).in_calm();
    // Flight track (G-0027 C): these landings were measured in Spike 1's thinner air (its scale height 400 px); the
    // taller default atmosphere's thicker air near the ground changes the drop a little, so they pin Spike 1's.
    s.tuning.space = s.tuning.space.with_spike1_atmosphere();
    let plan = ShipPlan {
        top_left: (200, 160),
        with_crate: true,
        layout: Vec::new(),
    };
    let (ship, crate_id) = s.add_ship(&plan).unwrap();
    for _ in 0..30 {
        s.tick();
    }
    (s, ship, crate_id.unwrap())
}

/// Lift the ship (and its crate, where it rests in the hold) to `DROP_PX` above the ground, tilted, moving and turning
/// as `l` says; the crate moves with the hull as one rigid body would.
fn launch(s: &mut Server, ship: u32, crate_id: u32, l: Landing) {
    let width = s.world().size().width_px() as f64;
    let (sp, cp) = (s.pieces()[&ship].pose, s.pieces()[&crate_id].pose);
    let in_hold = to_local(sp, (cp.x, cp.y), width);
    let half_h = s.pieces()[&ship].bitmap.h as f64 / 2.0;
    let pose = Pose {
        x: sp.x,
        y: GROUND_Y - half_h - DROP_PX,
        angle: l.tilt.to_radians(),
    };
    let (cx, cy) = to_world(pose, in_hold);
    let crate_pose = Pose {
        x: cx,
        y: cy,
        angle: pose.angle + (cp.angle - sp.angle),
    };
    // A point of a body turning at w (clockwise on screen, y down) moves at w × (−ry, rx) on top of the body's speed.
    let w = l.spin.to_radians();
    let (rx, ry) = (cx - pose.x, cy - pose.y);
    s.crumble.place(ship, pose, (l.vx, l.vy, w));
    s.crumble
        .place(crate_id, crate_pose, (l.vx - w * ry, l.vy + w * rx, w));
}

/// How far the crate's deepest corner is past the hold's walls (px; negative = clear of them).
fn depth_past_walls(s: &Server, ship: u32, crate_id: u32) -> f64 {
    let width = s.world().size().width_px() as f64;
    let (sp, cp) = (s.pieces()[&ship].pose, s.pieces()[&crate_id].pose);
    let (u, v) = to_local(sp, (cp.x, cp.y), width);
    let half = BLOCK_PX as f64 / 2.0;
    let (sin, cos) = (cp.angle - sp.angle).sin_cos();
    let mut deepest = f64::NEG_INFINITY;
    for (dx, dy) in [(-half, -half), (half, -half), (half, half), (-half, half)] {
        let (x, y) = (u + dx * cos - dy * sin, v + dx * sin + dy * cos);
        let past = (HOLD.0 - x).max(x - HOLD.1).max(HOLD.2 - y).max(y - HOLD.3);
        deepest = deepest.max(past);
    }
    deepest
}

/// Drop the ship as `l` says and follow the crate for two seconds. `carry` off = the bug (the mutation check).
fn land(l: Landing, carry: bool) -> Outcome {
    let (mut s, ship, crate_id) = settled_ship();
    s.crumble.set_carry_cargo(carry);
    launch(&mut s, ship, crate_id, l);
    let width = s.world().size().width_px() as f64;
    let mut out = Outcome::default();
    for tick in 1..=120 {
        s.tick();
        let depth = depth_past_walls(&s, ship, crate_id);
        if depth > out.deepest || tick == 1 {
            (out.deepest, out.deepest_tick) = (depth, tick);
        }
        let cp = s.pieces()[&crate_id].pose;
        if !in_hollow(&s.pieces()[&ship], (cp.x, cp.y), width) {
            out.not_in_hold += 1;
        }
    }
    out.put_back = s.ship_stats().crates_put_back;
    out.carried = s.crumble_stats().physics.crates_carried;
    out
}

/// Five landings that jam the crate without the fix, all picked from the 360-landing grid below (`landing_grid`):
/// run 4's crate-in-hold landing (280 px/s down, tilted −10°, drifting right), tilted the other way, nearly flat and
/// spinning (the safety net fired), fast and sideways, and a slow one (120 px/s).
const HARD_LANDINGS: [Landing; 5] = [
    Landing {
        tilt: -10.0,
        vx: 55.0,
        vy: 280.0,
        spin: -9.0,
    },
    Landing {
        tilt: 12.0,
        vx: -60.0,
        vy: 260.0,
        spin: 20.0,
    },
    Landing {
        tilt: 0.0,
        vx: -150.0,
        vy: 360.0,
        spin: 20.0,
    },
    Landing {
        tilt: 0.0,
        vx: 200.0,
        vy: 300.0,
        spin: -20.0,
    },
    Landing {
        tilt: -3.0,
        vx: 0.0,
        vy: 120.0,
        spin: 0.0,
    },
];

/// The nearly flat, spinning landing, the fast sideways one and the slow one that stood last in [`HARD_LANDINGS`] until
/// I-0161 run 2 S1's finish. With fast pieces stepping apart (`physics/apart.rs`) they no longer jam with the carry off
/// (1.1, 2.6 and 1.1 px deep), so they can't show the bug any more and the grid's nearest jamming ones took their
/// places; the crate must still stay in the hold in them.
const NO_LONGER_JAM: [Landing; 3] = [
    Landing {
        tilt: -8.0,
        vx: 60.0,
        vy: 120.0,
        spin: 0.0,
    },
    Landing {
        tilt: -3.0,
        vx: 0.0,
        vy: 240.0,
        spin: 20.0,
    },
    Landing {
        tilt: 0.0,
        vx: 200.0,
        vy: 360.0,
        spin: -20.0,
    },
];

/// fix-crate-jam: in every hard landing the crate's middle stays in the hold every tick, the safety net never fires,
/// and no corner goes 2 px past the hold's walls (measured 0.35–1.05 px; without the fix 4.3–13.0 px: 4 px puts a
/// level crate's middle in the floor, 12 px is through it). Failed first: with the carry off these are the numbers
/// `the_jam_comes_back_without_the_carry` checks.
#[test]
fn hard_tilted_landings_keep_the_crate_in_the_hold() {
    for l in HARD_LANDINGS.into_iter().chain(NO_LONGER_JAM) {
        let o = land(l, true);
        assert!(
            o.not_in_hold == 0 && o.put_back == 0 && o.deepest < 2.0,
            "{l:?}: {o:?}"
        );
    }
}

/// The mutation check (and a guard that these landings still show the bug Rapier causes): with the carry off (Spike 1
/// M1's behaviour) every one of them puts the crate's middle in the hull or fires the safety net.
#[test]
fn the_jam_comes_back_without_the_carry() {
    for l in HARD_LANDINGS {
        let o = land(l, false);
        assert!(o.not_in_hold > 0 || o.put_back > 0, "{l:?}: {o:?}");
    }
}

/// The carry only ever acts on a hull CCD held back: a ship and its crate coasting fast through open sky (nothing to
/// hit, nothing clamped) end bit for bit where they do with the carry off.
#[test]
fn the_carry_changes_nothing_in_open_sky() {
    let flight = |carry: bool| {
        let (mut s, ship, crate_id) = settled_ship();
        s.crumble.set_carry_cargo(carry);
        let fast = Landing {
            tilt: 20.0,
            vx: 400.0,
            vy: -350.0,
            spin: 40.0,
        };
        launch(&mut s, ship, crate_id, fast);
        for _ in 0..20 {
            s.tick();
        }
        let bits = |id: u32| {
            let p = s.pieces()[&id].pose;
            [p.x, p.y, p.angle].map(f64::to_bits)
        };
        (bits(ship), bits(crate_id))
    };
    assert_eq!(flight(true), flight(false));
}

/// Not a check: 360 landings (tilt −14…10°, falling 120–360 px/s, sideways −150…200 px/s, spin ±20°/s) with the carry
/// on and off; prints the ones that jam or go deep, and the totals. Measured: off 102 of 360 jam or fire the safety
/// net (deepest 13.2 px), on 0 (deepest 3.7 px: what's left is a crate floating just clear of the floor when the hull
/// stops dead, see `physics/cargo.rs`). With fast pieces stepping apart (24 Dec): off 87 (12.9 px), on 0 (3.8 px).
/// Run with
/// `cargo test -p sa_server -- --ignored --nocapture landing_grid`.
#[test]
#[ignore]
fn landing_grid() {
    let bad = |o: &Outcome| o.not_in_hold > 0 || o.put_back > 0;
    let (mut jam_off, mut jam_on, mut runs) = (0, 0, 0);
    let (mut worst_on, mut worst_off) = (0.0f64, 0.0f64);
    for tilt in [-14.0, -8.0, -3.0, 0.0, 5.0, 10.0] {
        for vy in [120.0, 180.0, 240.0, 300.0, 360.0] {
            for vx in [-150.0, 0.0, 60.0, 200.0] {
                for spin in [-20.0, 0.0, 20.0] {
                    let l = Landing { tilt, vx, vy, spin };
                    let (on, off) = (land(l, true), land(l, false));
                    runs += 1;
                    jam_off += bad(&off) as u32;
                    jam_on += bad(&on) as u32;
                    worst_on = worst_on.max(on.deepest);
                    worst_off = worst_off.max(off.deepest);
                    if bad(&off) || bad(&on) || on.deepest > 2.0 {
                        println!("{l:?}\n  on  {on:?}\n  off {off:?}");
                    }
                }
            }
        }
    }
    println!(
        "{runs} landings: jammed or put back with the carry off {jam_off}, on {jam_on}; deepest off {worst_off:.2} px, \
         on {worst_on:.2} px"
    );
}
