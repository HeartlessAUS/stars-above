//! Tests for `room_down.rs`: the lag, the fade, the turn into the picture, the swing watch, and the pull a loaded ship's contents feel.

use super::*;
use crate::ship::ShipPlan;
use sa_world::{Material, World, WorldSize};

/// Wrap-up finding 1 (fail-first: the old blend `lag += (angle − lag) × share` fails it): a boat rolling past
/// upside down, 3.1 → −3.1 rad (0.08 rad apart the short way), barely moves its water's "down", and the lag
/// still closes on the ship the short way round. A plain roll (no wrap) blends exactly as before.
#[test]
fn the_slosh_lag_takes_the_short_way_round_past_upside_down() {
    let share = crate::TICK_DT / 0.3;
    let old = 3.1f64;
    let new = step_lag(old, -3.1, share);
    let (d0, d1) = (down_of(old), down_of(new));
    let moved = (((d1.0 - d0.0).pow(2) + (d1.1 - d0.1).pow(2)) as f64).sqrt();
    assert!(moved <= 2.0, "down moved {moved} /256: {d0:?} -> {d1:?}");
    // Sixty ticks on, the lag has caught up with the ship (within 0.01 rad), never swinging through 0.
    let mut lag = old;
    for _ in 0..120 {
        lag = step_lag(lag, -3.1, share);
        assert!(lag.abs() > 3.0, "swung the long way: {lag}");
    }
    assert!((lag - -3.1).abs() < 0.01, "{lag}");
    // No wrap: the same blend as before, to the last bit for small angles.
    let plain = 0.2 + (0.35 - 0.2) * share;
    assert!((step_lag(0.2, 0.35, share) - plain).abs() < 1e-15);
    assert!((wrap_angle(3.0 * std::f64::consts::PI) - std::f64::consts::PI).abs() < 1e-12);
}

/// The pull turned into a ship's picture and back is the same pull: upright it is straight down, on its side it points
/// at the wall that is lowest, and thrust along the ship's own up points at its floor at every angle.
#[test]
fn thrust_presses_to_the_floor_whichever_way_the_ship_points() {
    let g = ONE_G_PX;
    let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1) < 1e-9;
    assert!(near(into_picture(0.0, (0.0, g)), (0.0, g)));
    let quarter = std::f64::consts::FRAC_PI_2;
    assert!(near(into_picture(quarter, (0.0, g)), (g, 0.0)));
    for i in 0..16 {
        let angle = i as f64 * std::f64::consts::TAU / 16.0;
        // Free fall plus 1.6 g of thrust along the ship's up (sin, -cos): gravity cancels, the thrust's push stays.
        let accel = (1.6 * g * angle.sin(), g - 1.6 * g * angle.cos());
        let felt = into_picture(angle, (0.0 - accel.0, g - accel.1));
        assert!(near(felt, (0.0, 1.6 * g)), "{angle}: {felt:?}");
    }
}

/// A push fades in between the limit and twice it.
#[test]
fn a_push_fades_in_above_the_limit() {
    let cases = [
        (0.0, 0.0),
        (180.0, 0.0),
        (270.0, 0.5),
        (360.0, 1.0),
        (9e9, 1.0),
    ];
    for (a, want) in cases {
        assert_eq!(fade_in(a, 180.0), want, "{a}");
    }
}

/// A pull that leans one way and stays, or wobbles by less than 30°, never counts as swinging; one that goes to and fro
/// counts each turn, and is forgotten after 5 s.
#[test]
fn only_a_pull_thrown_to_and_fro_counts_as_swinging() {
    let turns = |deg: &dyn Fn(u64) -> f64, ticks: u64| {
        let mut w = SwingWatch::default();
        (0..ticks).map(|t| w.see(t, deg(t))).last().unwrap()
    };
    assert_eq!(turns(&|t| if t < 50 { 0.0 } else { 72.0 }, 400), 0);
    assert_eq!(turns(&|t| 14.0 * (t as f64 / 9.0).sin(), 600), 0);
    let swinging = |t: u64| 40.0 * (t as f64 * std::f64::consts::TAU / 60.0).sin();
    let n = turns(&swinging, 600);
    assert!((9..=11).contains(&n), "two turns a second for 5 s: {n}");
    assert_eq!(turns(&|t| if t < 300 { swinging(t) } else { 0.0 }, 700), 0);
}

/// A tiny ship in an empty sky with `water` px and `sand` px in its hold, let go; the pull its contents feel 50
/// ticks later (WHY not longer: near 1,000 px/s the game's speed limit holds the ship, and it no longer falls freely).
fn felt_falling(share: f64, water: u32, sand: u32) -> FeltIn {
    let size = WorldSize {
        chunks_x: 4,
        chunks_y: 32,
    };
    let mut s = Server::new(World::new_filled(size, 0, Material::Air));
    s.tuning.floating.room_water_feels_thrust = share;
    s.tuning.space.air_drag = 0.0;
    let plan = ShipPlan {
        top_left: (100, 100),
        with_crate: false,
        layout: Vec::new(),
    };
    let (id, _) = s.add_ship(&plan).unwrap();
    s.fill_room(0, 2, water);
    s.fill_cargo(0, 2, sa_net::CargoGrain::Sand, sand);
    for _ in 0..50 {
        s.tick();
    }
    s.felt_in(id, s.crumble.pieces()[&id].pose)
}

/// Falling freely, what's aboard feels nothing however much there is of it. Fail-first (share 0, the pull as it was
/// worked out before): a full hold's weight makes the ship fall faster than 1 g and its water "feels" pulled up, by
/// 0.09 g here and over the 0.1 g under which it counts as weightless once the smoothing has caught up.
#[test]
fn a_loaded_ship_in_free_fall_is_weightless_inside() {
    for (water, sand) in [(380, 0), (0, 380), (120, 200)] {
        let felt = felt_falling(1.0, water, sand).pull_g;
        assert!(felt < 0.05, "{water} px water, {sand} px sand: {felt} g");
    }
    let before = felt_falling(0.0, 380, 0).pull_g;
    assert!(before > 0.08, "uncorrected: {before} g");
}

/// The tiny ship with 100 px of water, coasting for a second and a half from 2,000 px over the average ground at ground
/// speed `vx`. Returns what its water feels (g), what a player standing aboard feels with all of the ship's motion felt (g,
/// at the ship's middle), and how fast the planet pulls there (g).
fn felt_coasting(vx: f64) -> (f64, f64, f64) {
    use crate::player::aboard::{ShipMotion, felt_acceleration};
    let mut s = Server::new(World::new_filled(WorldSize::SPIKE0, 0, Material::Air));
    s.tuning.space.air_drag = 0.0;
    let plan = ShipPlan {
        top_left: (100, 100),
        with_crate: false,
        layout: Vec::new(),
    };
    let (id, _) = s.add_ship(&plan).unwrap();
    s.fill_room(0, 2, 100);
    s.space_action(sa_net::SpaceCmd::PlaceShip(2000.0, vx, 0.0));
    for _ in 0..90 {
        s.tick();
    }
    let pose = s.crumble.pieces()[&id].pose;
    let g = s.tuning.gravity_px_at(pose.y);
    let m = ShipMotion {
        accel: s.floating.felt_accel(id),
        ..ShipMotion::default()
    };
    let aboard = felt_acceleration(&m, (0.0, 0.0), (0.0, 0.0), g, 1.0);
    (
        s.felt_in(id, pose).pull_g,
        aboard.0.hypot(aboard.1) / ONE_G_PX,
        g / ONE_G_PX,
    )
}

/// On a circular orbit nothing pulls on what's aboard, though on the screen the ship neither falls nor speeds up.
/// Fail-first (`felt_push` = `acceleration`, the measured change of speed, as it was read before): 1.00 g for the water and
/// 0.99 g for the player, as if the ship stood on the ground up there.
#[test]
fn in_a_steady_orbit_everything_aboard_is_weightless() {
    let ring = crate::Tuning::default().ring();
    let vx = ring.vx_of(2000.0, ring.orbit_through(2000.0, 2000.0).unwrap());
    let (water, player, planet) = felt_coasting(vx);
    assert!(planet > 0.3, "the planet still pulls there: {planet} g");
    assert!(water < 0.02, "water: {water} g");
    assert!(player < 0.05, "player: {player} g"); // 0.03: the ship's load pulls it down a little, as a force
}

/// A save made in the middle of a hard brake carries on as if it had never been made: after it, the saved game and the
/// loaded one hold the same water and sand, under the same roll, tick for tick (the push itself is a test tool, so
/// it isn't saved: the loaded game gets the rest of it again). Fail-first (`room_pull_from_save` left out): the loaded
/// ship's water is 1° off on the very first tick.
#[test]
fn a_save_in_the_middle_of_a_brake_carries_on_exactly() {
    let size = WorldSize {
        chunks_x: 128,
        chunks_y: 16,
    };
    let sky = || World::new_filled(size, 0, Material::Air);
    let mut s = Server::new(sky());
    s.tuning.space.air_drag = 0.0;
    let plan = ShipPlan {
        top_left: (400, 100),
        with_crate: false,
        layout: Vec::new(),
    };
    let (id, _) = s.add_ship(&plan).unwrap();
    s.fill_room(0, 2, 200);
    s.fill_cargo(0, 2, sa_net::CargoGrain::Sand, 150);
    s.open_hole(0, 4, 0);
    s.open_hole(0, 5, 0);
    s.floating.push_ship(id, (0.0, -1.0), 40);
    for _ in 0..40 {
        s.tick();
    }
    s.floating.push_ship(id, (-3.0, -1.0), 30);
    // WHY 6 ticks: the water must not have reached the hatch yet. A ship that hits a drop (its own spilled water too) pays
    // for it on the next tick, and what it still owes isn't saved (a known gap, not this test's business).
    for _ in 0..6 {
        s.tick();
    }
    let bytes = s.snapshot(false).to_bytes().unwrap();
    let (file, warnings) = sa_save::SaveFile::from_bytes(&bytes).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(!file.room_pull.is_empty());
    let table = sa_world::MaterialTable::builtin();
    let (mut loaded, warnings) = Server::restore(sky(), table, &file).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    loaded.floating.push_ship(id, (-3.0, -1.0), 24);
    let mut leant: f64 = 0.0;
    for t in 0..90 {
        s.tick();
        loaded.tick();
        let (a, b) = (
            s.room_water_down(id).unwrap(),
            loaded.room_water_down(id).unwrap(),
        );
        assert!(
            (a.0 - b.0).abs() < 1e-4,
            "tick {t}: roll {} or {}",
            a.0,
            b.0
        );
        assert_eq!(s.room_water(id), loaded.room_water(id), "tick {t}");
        let grains = |s: &Server| s.floating.cargo_grid(id).map(|g| g.count());
        assert_eq!(grains(&s), grains(&loaded), "tick {t}");
        leant = leant.max(a.0.abs());
    }
    assert!(leant > 0.3, "it really braked: {leant}");
    assert_eq!(s.material_totals(), loaded.material_totals());
}
