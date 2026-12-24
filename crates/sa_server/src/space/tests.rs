//! Server-level tests for Spike 1 M1 (plan G-0022): a real [`Server`] with a ship, ticking. The ring maths has its
//! own tests (`ring/tests.rs`), the settings theirs (`tuning.rs`); these check that the server uses them.
//!
//! The world is `flat_world` (ground top at y 200, 1,024 px round); the tiny ship (56 × 40 px) stands on it.

use crate::ship::to_local;
use crate::tests::flat_world;
use crate::{PLAYER_H, Server, ShipPlan};
use sa_net::{ClientMsg, DebugCmd, PlayerInput, SpaceCmd};
use sa_world::{Material, World, WorldSize};

/// Top of `flat_world`'s ground.
const GROUND_Y: f64 = 200.0;

/// Send `input` as player 0's and run `ticks` ticks.
fn run(s: &mut Server, input: PlayerInput, ticks: u32) {
    for _ in 0..ticks {
        s.handle(ClientMsg::Input(0, input));
        s.tick();
    }
}

fn keys(interact: bool, thrust: bool) -> PlayerInput {
    PlayerInput {
        interact,
        thrust,
        ..PlayerInput::default()
    }
}

/// A server on `flat_world` at `g` g with the tiny ship (no crate) on the ground and player 0 riding it.
fn riding_at(g: f64) -> (Server, u32) {
    let mut s = Server::new(flat_world());
    s.handle(ClientMsg::Debug(DebugCmd::Gravity(g)));
    let plan = ShipPlan {
        top_left: (200, 160),
        with_crate: false,
        layout: Vec::new(),
    };
    let (ship, _) = s.add_ship(&plan).unwrap();
    s.add_player(0, 186.0, GROUND_Y - PLAYER_H as f64);
    run(&mut s, PlayerInput::default(), 30);
    run(&mut s, keys(true, false), 1);
    run(&mut s, keys(false, false), 1);
    assert_eq!(s.riding(0), Some(ship), "aboard");
    (s, ship)
}

/// The ship's upward speed (px/s, up +) now.
fn climb_speed(s: &Server, ship: u32) -> f64 {
    -s.pieces()[&ship].velocity().1
}

/// Where piece `inner`'s middle is in piece `outer`'s own frame (px from its picture's centre).
fn in_frame_of(s: &Server, outer: u32, inner: u32) -> (f64, f64) {
    let (o, i) = (s.pieces()[&outer].pose, s.pieces()[&inner].pose);
    to_local(o, (i.x, i.y), s.world().size().width_px() as f64)
}

/// P-02 (outside review): a ship and its loose crate, put on the P5 orbit (lowest 2,000 px, highest 3,756) by
/// `SetOrbit`, coast one lap together: the crate ends within 2 px of where it started in the hold, the crate safety net
/// never fires, and the lap takes the maths' time (Kepler 24.59 s ± 5%). WHY it can: both keep their own angular
/// momentum (the ratio in `physics/ring.rs` is per body, nothing is shared or stored), and the crate, 8 px below the
/// ship's middle, is pressed onto the hold's floor by the orbit's tide, so it rides along.
#[test]
fn a_ship_and_its_crate_coast_one_orbit_together() {
    let mut s = Server::new(World::new_filled(WorldSize::SPIKE0, 0, Material::Air));
    s.tuning.space = s.tuning.space.with_spike1_atmosphere(); // flight track (G-0027 C): the P5 orbit's numbers
    let plan = ShipPlan {
        top_left: (4000, 100),
        with_crate: true,
        layout: Vec::new(),
    };
    let (ship, krate) = s.add_ship(&plan).unwrap();
    let krate = krate.expect("the tiny ship has a crate");
    s.tick();
    s.handle(ClientMsg::Debug(DebugCmd::Space(SpaceCmd::SetOrbit(
        2000.0, 3756.0,
    ))));
    s.tick();
    let start = in_frame_of(&s, ship, krate);
    let mut ticks = 0;
    while s.laps().is_empty() && ticks < 40 * 60 {
        s.tick();
        ticks += 1;
    }
    let end = in_frame_of(&s, ship, krate);
    let moved = (end.0 - start.0).hypot(end.1 - start.1);
    let lap = s.laps().first().copied().unwrap_or_default();
    println!("PROBE crate coast: start {start:?}, end {end:?}, moved {moved:.3} px, lap {lap:?}");
    assert_eq!(s.laps().len(), 1, "one lap flown");
    assert!(
        (23.4..=25.8).contains(&lap.seconds),
        "lap {:.2} s",
        lap.seconds
    );
    assert!(moved <= 2.0, "the crate moved {moved:.2} px in the hold");
    assert_eq!(
        s.ship_stats().crates_put_back,
        0,
        "the safety net never fired"
    );
}

/// B3 (V-0012 #8): a ridden ship meets a ceiling at the lost-above line (its upward speed removed, never frozen, the
/// rider still aboard, and it falls again when the thrust stops); an empty ship flying past the line is frozen there
/// and counted in `lost_above`.
#[test]
fn a_ridden_ship_stops_at_the_lost_above_line() {
    let height = |s: &Server, ship: u32| s.tuning.ring().height(s.pieces()[&ship].pose.y);
    let up_fast = |s: &mut Server| {
        s.handle(ClientMsg::Debug(DebugCmd::Space(SpaceCmd::LostAbove(
            4000.0,
        ))));
        s.handle(ClientMsg::Debug(DebugCmd::Space(SpaceCmd::PlaceShip(
            3900.0, 0.0, -600.0,
        ))));
    };
    let (mut s, ship) = riding_at(1.0);
    up_fast(&mut s);
    let mut highest: f64 = 0.0;
    for _ in 0..60 {
        run(&mut s, keys(false, true), 1);
        highest = highest.max(height(&s, ship));
    }
    assert!(
        highest <= 4000.0 + 1e-3,
        "the ceiling held: highest {highest:.3}"
    );
    assert!(
        highest > 3999.0,
        "it reached the line: highest {highest:.3}"
    );
    assert_eq!(
        (s.crumble_stats().lost_above, s.riding(0)),
        (0, Some(ship)),
        "not lost, still aboard"
    );
    run(&mut s, keys(false, false), 60);
    assert!(
        height(&s, ship) < 3990.0,
        "no thrust: it falls again ({:.1})",
        height(&s, ship)
    );

    let mut s = Server::new(flat_world());
    let plan = ShipPlan {
        top_left: (200, 160),
        with_crate: false,
        layout: Vec::new(),
    };
    let (ship, _) = s.add_ship(&plan).unwrap();
    s.tick();
    up_fast(&mut s);
    run(&mut s, PlayerInput::default(), 60);
    let frozen_at = height(&s, ship);
    run(&mut s, PlayerInput::default(), 60);
    assert_eq!(
        s.crumble_stats().lost_above,
        1,
        "the empty ship is lost above"
    );
    assert_eq!(height(&s, ship), frozen_at, "frozen there");
    assert!(frozen_at > 4000.0, "past the line: {frozen_at:.1}");
}

/// Driftmail (I-0104 option 1, run 2): with an outbox set, the empty ship flying past the lost-above line is written
/// there as one RON file (its pixels by material name, the world's name) and taken out of the world, and the
/// conservation check still adds up (its pixels are on the "exported" line). With `LostToSpace(KeepFrozen)` it stays
/// frozen and nothing is written (run 1's rule). The outbox is a fresh temp folder; the test removes its one file.
/// Fail-first: before `send_driftmail` was called from `space_after_physics`, this failed at "one file written"
/// (0 files, the ship still frozen at the line).
#[test]
fn a_piece_past_the_lost_above_line_leaves_as_driftmail() {
    let dir = std::env::temp_dir().join(format!("sa-driftmail-test-{}", std::process::id()));
    let fly = |keep: bool| {
        let mut s = Server::new(flat_world());
        s.set_driftmail(Some(crate::space::DriftmailOut {
            dir: dir.clone(),
            origin: "test world".into(),
        }));
        if keep {
            s.handle(ClientMsg::Debug(DebugCmd::Space(SpaceCmd::LostToSpace(
                sa_net::LostToSpace::KeepFrozen,
            ))));
        }
        let plan = ShipPlan {
            top_left: (200, 160),
            with_crate: false,
            layout: Vec::new(),
        };
        let (ship, _) = s.add_ship(&plan).unwrap();
        s.tick();
        s.handle(ClientMsg::Debug(DebugCmd::Space(SpaceCmd::LostAbove(
            4000.0,
        ))));
        s.handle(ClientMsg::Debug(DebugCmd::Space(SpaceCmd::PlaceShip(
            3900.0, 0.0, -600.0,
        ))));
        run(&mut s, PlayerInput::default(), 120);
        s.post_mail(); // HS-0: the folder's owner writes the files, after the ticks
        (s, ship)
    };
    let files = || -> Vec<std::path::PathBuf> {
        std::fs::read_dir(&dir)
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default()
    };

    let (s, ship) = fly(true);
    assert!(s.pieces().contains_key(&ship), "kept frozen");
    assert_eq!(files().len(), 0, "nothing written when kept frozen");

    let (s, ship) = fly(false);
    let written = files();
    assert_eq!(written.len(), 1, "one file written: {written:?}");
    let text = std::fs::read_to_string(&written[0]).unwrap();
    for f in &written {
        std::fs::remove_file(f).unwrap(); // one file, by name: never a folder
    }
    assert!(
        !s.pieces().contains_key(&ship),
        "the ship has left the world"
    );
    assert_eq!(s.ship_stats().ships, 0, "and isn't a ship any more");
    assert_eq!(
        (s.space_stats().exported, s.crumble_stats().lost_above),
        (1, 1)
    );
    assert!(
        s.conservation().mismatches.is_empty(),
        "{:?}",
        s.conservation().mismatches
    );
    assert!(text.contains("origin: \"test world\""), "{text}");
    assert!(text.contains("version: 1"), "{text}");
    let exported: i64 = s.conservation().exported.iter().sum();
    assert_eq!(
        -exported as u64,
        s.space_stats().exported_px,
        "the ledger line counts every pixel"
    );
}

/// A4 (V-0012 #12): "1.3 × the ship's weight" means its weight on THIS planet, so at 0.38 g a thrusting ship climbs
/// at (1.3 − 1) × 0.38 g = 102.6 px/s², as it does at 1 g (270 px/s² there). Failed on Spike 0's rule (thrust × 1 g:
/// it shot up at 828 px/s²). With `thrust_reference` = 1 g, the old rule comes back.
#[test]
fn thrust_is_1_3_times_the_weight_at_0_38_g() {
    let accel = |s: &mut Server, ship: u32| {
        run(s, keys(false, true), 30); // off the ground
        let v1 = climb_speed(s, ship);
        run(s, keys(false, true), 30);
        (climb_speed(s, ship) - v1) / 0.5
    };
    let (mut s, ship) = riding_at(0.38);
    // Air drag (slice C) slows a climbing ship too; this test is about the thrust alone.
    s.handle(ClientMsg::Debug(DebugCmd::Space(SpaceCmd::AirDrag(0.0))));
    let a = accel(&mut s, ship);
    let want = 0.3 * 0.38 * 900.0;
    assert!(
        (a - want).abs() / want < 0.02,
        "climbs at {a:.1} px/s², want {want:.1}"
    );
    let (mut s, ship) = riding_at(0.38);
    s.handle(ClientMsg::Debug(DebugCmd::Space(SpaceCmd::AirDrag(0.0))));
    s.handle(ClientMsg::Debug(DebugCmd::Space(
        sa_net::SpaceCmd::ThrustReference(sa_net::ThrustReference::OneG),
    )));
    let a = accel(&mut s, ship);
    let old = 1.3 * 900.0 - 0.38 * 900.0;
    assert!(
        (a - old).abs() / old < 0.02,
        "1 g rule: {a:.1} px/s², want {old:.1}"
    );
}

/// C3 (V-0012 #9): a 64 × 64 px stone slab thrown sideways at 900 px/s through thick air (air drag 3×, density 1,
/// nothing to hit: the world is all air) slows by about 30 px/s a tick. That's a change of speed gravity didn't cause,
/// worth ~320 kg·m/s (over the 150 chip line), so the old landing check read it as a hit and chipped the slab.
/// Now the check takes away the expected change (drag, ring push, ratio, pushes) first: no chips. Failed first:
/// chipped pixels on the old rule.
#[test]
fn a_rock_piece_slowing_in_thick_air_never_chips() {
    let mut s = Server::new(World::new_filled(WorldSize::SPIKE0, 0, Material::Air));
    s.handle(ClientMsg::Debug(DebugCmd::Space(SpaceCmd::AirDrag(3.0))));
    s.handle(ClientMsg::Debug(DebugCmd::Space(SpaceCmd::DragOn(
        sa_net::DragOn::EveryPiece,
    ))));
    let mut slab = crate::piece::Bitmap::new(64, 64);
    for (x, y) in (0..64).flat_map(|x| (0..64).map(move |y| (x, y))) {
        slab.set(x, y, Material::Stone as u8);
    }
    let t = s.tuning;
    let id = (s.crumble).add_body(
        slab,
        (4000, 900),
        crate::BodyKind::Debris,
        &s.materials,
        &t,
        &s.world,
    );
    s.tick();
    let pose = s.pieces()[&id].pose;
    s.crumble.place(id, pose, (900.0, 0.0, 0.0));
    let before = s.material_totals();
    let mut slowest = f64::INFINITY;
    for _ in 0..30 {
        s.tick();
        slowest = slowest.min(s.pieces()[&id].velocity().0);
    }
    assert!(slowest < 600.0, "the air slowed it: {slowest:.0} px/s");
    assert_eq!(s.crumble_stats().chipped_px, 0, "no chips without a hit");
    assert_eq!(s.material_totals(), before);
}

/// What one collapse run cost the physics step (outside review P-03 / PH-04).
#[derive(Debug, Default)]
struct StepCost {
    worst_us: u64,
    total_us: u64,
    ticks: u64,
    /// Ticks the step was split into 1, 2, 3 and 4 substeps (index = substeps; 0 unused).
    substeps: [u64; 5],
    broken_off: u64,
}

/// A collapse on a Spike 0-sized world: a stone floor at y 640 and ten 4 × 4-block stone islands floating 160 px above
/// it, which break off after the grace time and fall; the tiny ship parked on the floor, or (`orbit`) circling 2,000
/// px up. Measures the physics step tick by tick for 600 ticks, with the substep rule `from` (PH-04).
fn collapse_with_a_ship(orbit: bool, from: sa_net::SubstepsFrom) -> StepCost {
    let mut w = World::new_filled(WorldSize::SPIKE0, 0, Material::Air);
    // The floor reaches the bottom of the world: a floor floating in air would itself be unsupported and fall.
    let bottom = WorldSize::SPIKE0.height_blocks();
    for (bx, by) in (440..600).flat_map(|bx| (80..bottom).map(move |by| (bx, by))) {
        w.fill_block(bx, by, Material::Stone);
    }
    for (i, dx, dy) in
        (0..10).flat_map(|i| (0..4).flat_map(move |dx| (0..4).map(move |dy| (i, dx, dy))))
    {
        w.fill_block(480 + 6 * i + dx, 60 + dy, Material::Stone);
    }
    let mut s = Server::new(w);
    let plan = ShipPlan {
        top_left: (4400, 600),
        with_crate: false,
        layout: Vec::new(),
    };
    s.add_ship(&plan).unwrap();
    s.handle(ClientMsg::Debug(DebugCmd::Space(SpaceCmd::SubstepsFrom(
        from,
    ))));
    s.tick();
    if orbit {
        s.handle(ClientMsg::Debug(DebugCmd::Space(SpaceCmd::SetOrbit(
            2000.0, 2000.0,
        ))));
    }
    let mut c = StepCost::default();
    for _ in 0..600 {
        s.tick();
        let ph = s.crumble_stats().physics;
        (c.worst_us, c.total_us, c.ticks) = (
            c.worst_us.max(ph.step_us),
            c.total_us + ph.step_us,
            c.ticks + 1,
        );
        c.substeps[ph.substeps.min(4) as usize] += 1;
    }
    c.broken_off = s.crumble_stats().broken_off;
    c
}

/// Outside review P-03 / PH-04, a measurement (no pass mark): the physics step's cost and substep counts during a
/// collapse with one ship in orbit versus parked, by each substep rule. PH-04: with Spike 0's rule the substep count is
/// one number for the whole world, so a fast ship anywhere makes every piece step 2–4 times; with the reach rule
/// (`physics/reach.rs`) only pieces that can hit something count. Run: `cargo test --release -p sa_server --
/// --ignored --nocapture ph04_collapse_with_a_ship_in_orbit_or_parked`.
#[test]
#[ignore]
fn ph04_collapse_with_a_ship_in_orbit_or_parked() {
    use sa_net::SubstepsFrom;
    for round in 0..3 {
        for from in [SubstepsFrom::FastestAnywhere, SubstepsFrom::CanHitSomething] {
            for orbit in [false, true] {
                let c = collapse_with_a_ship(orbit, from);
                println!(
                    "PH04 round {round} {from:?} ship {}: {} pieces broke off; step worst {} µs, average {} µs; ticks at 1/2/3/4 substeps {:?}",
                    if orbit { "in orbit" } else { "parked" },
                    c.broken_off,
                    c.worst_us,
                    c.total_us / c.ticks.max(1),
                    &c.substeps[1..]
                );
            }
        }
    }
}
