//! Tests for ships (M5, G-0019): getting in and out with E, thrust and tilt, mouse steering, the crate in the hold,
//! a ship that never settles or chips, and a save made in flight carrying on exactly.
//!
//! The world is `flat_world` (ground top at y 200); the tiny ship (56 × 40 px) stands on it at x 200..256, its
//! crate in the hold, and player 0 just left of it.

use super::*;
use crate::tests::flat_world;
use sa_net::{ClientMsg, DebugCmd, ShipCmd};
use sa_save::SaveFile;
use sa_world::{Material, MaterialTable};

/// Top of `flat_world`'s ground.
const GROUND_Y: f64 = 200.0;

/// The ship on the ground with its crate, player 0 beside it, everything settled for half a second.
fn ship_world() -> (Server, u32, u32) {
    let mut s = Server::new(flat_world());
    let plan = ShipPlan {
        top_left: (200, 160),
        with_crate: true,
        layout: Vec::new(),
    };
    let (ship, crate_id) = s.add_ship(&plan).unwrap();
    s.add_player(0, 186.0, GROUND_Y - PLAYER_H as f64);
    run(&mut s, PlayerInput::default(), 30);
    (s, ship, crate_id.unwrap())
}

/// Send `input` as player 0's and run `ticks` ticks.
fn run(s: &mut Server, input: PlayerInput, ticks: u32) {
    for _ in 0..ticks {
        s.handle(ClientMsg::Input(0, input));
        s.tick();
    }
}

fn keys(interact: bool, thrust: bool, tilt: i8) -> PlayerInput {
    PlayerInput {
        interact,
        thrust,
        tilt,
        ..PlayerInput::default()
    }
}

/// Press E for one tick, then let go for one.
fn tap_e(s: &mut Server) {
    run(s, keys(true, false, 0), 1);
    run(s, keys(false, false, 0), 1);
}

fn pose(s: &Server, id: u32) -> Pose {
    s.pieces()[&id].pose
}

/// Is the crate's middle inside the ship's hold (the cell box x 32..48, y 8..32 of the picture), with its own
/// half-size (4 px) of room? Measured in the ship's own frame, so it holds however the ship is turned.
fn crate_in_hold(s: &Server, ship: u32, crate_id: u32) -> bool {
    let width = s.world().size().width_px() as f64;
    let c = pose(s, crate_id);
    let (u, v) = to_local(pose(s, ship), (c.x, c.y), width);
    // Picture centre (28, 20): the hold is u 4..20, v -12..12; the crate's middle stays 4 px inside its walls.
    (4.0 + 3.0..=20.0 - 3.0).contains(&u) && (-12.0 + 3.0..=12.0 - 3.0).contains(&v)
}

#[test]
fn e_gets_you_in_holding_it_does_nothing_more_and_e_again_gets_you_out_beside_the_ship() {
    let (mut s, ship, _) = ship_world();
    assert_eq!(
        s.players()[0].can_board,
        Some(ship),
        "the seat is within reach"
    );
    run(&mut s, keys(true, false, 0), 30); // press and HOLD E for half a second
    assert_eq!(s.riding(0), Some(ship), "one press boards");
    run(&mut s, keys(false, false, 0), 1); // let go
    let me = s.players()[0];
    assert_eq!(
        (me.riding, me.id),
        (Some(ship), 0),
        "riders are still players"
    );
    let seat = to_world(pose(&s, ship), (-14.0, 0.0));
    assert!((me.x + 5.0 - seat.0).abs() < 1e-6 && (me.y + 11.0 - seat.1).abs() < 1e-6);
    tap_e(&mut s);
    assert_eq!(s.riding(0), None, "a second press gets you out");
    let me = s.players()[0];
    assert!(
        me.x + PLAYER_W as f64 <= 200.0,
        "out on the seat's side, left of the hull: x {}",
        me.x
    );
    assert!(!box_blocked(s.world(), me.x, me.y));
    assert!(
        !box_in_piece(&s.crumble.mask(), me.x, me.y),
        "never inside the hull"
    );
    let st = s.ship_stats();
    assert_eq!((st.boarded, st.left, st.riders), (1, 1, 0));
}

#[test]
fn too_far_from_the_seat_e_does_nothing() {
    let (mut s, _, _) = ship_world();
    s.handle(ClientMsg::Debug(DebugCmd::Ship(ShipCmd::BoardReach(10.0))));
    tap_e(&mut s);
    assert_eq!(s.riding(0), None);
    assert_eq!(s.players()[0].can_board, None);
}

#[test]
fn thrust_lifts_the_ship_and_it_lands_again_whole_never_settling_or_chipping() {
    let (mut s, ship, crate_id) = ship_world();
    let hull_px = s.pieces()[&ship].bitmap.count();
    let start = pose(&s, ship);
    tap_e(&mut s);
    run(&mut s, keys(false, true, 0), 60); // one second of thrust at 1.3 g
    let up = start.y - pose(&s, ship).y;
    assert!(up > 60.0, "rose {up:.1} px in a second");
    assert!(
        s.players()[0].flame.is_some(),
        "the flame shows while thrusting"
    );
    let me = s.players()[0];
    assert!(
        (me.y + 11.0 - to_world(pose(&s, ship), (-14.0, 0.0)).1).abs() < 1e-6,
        "the rider rides along"
    );
    run(&mut s, keys(false, false, 0), 600); // fall, land, rest
    let end = pose(&s, ship);
    assert!(
        (end.y - start.y).abs() < 3.0,
        "back on the ground: y {:.1} (was {:.1})",
        end.y,
        start.y
    );
    assert!(s.players()[0].flame.is_none());
    assert_eq!(
        s.pieces()[&ship].bitmap.count(),
        hull_px,
        "no chips off the hull"
    );
    assert!(
        s.pieces()[&ship].kind() == crate::BodyKind::Ship && s.pieces().contains_key(&crate_id),
        "never settles"
    );
    assert!(
        crate_in_hold(&s, ship, crate_id),
        "the crate is still in the hold"
    );
    assert_eq!(s.crumble_stats().settled, 0);
}

#[test]
fn the_tilt_keys_turn_the_ship_both_ways_and_its_spin_dies_down() {
    let (mut s, ship, _) = ship_world();
    s.handle(ClientMsg::Debug(DebugCmd::Ship(ShipCmd::Thrust(1.1)))); // a gentle climb: room to turn
    tap_e(&mut s);
    run(&mut s, keys(false, true, 0), 20);
    run(&mut s, keys(false, true, 1), 20); // D: tilt right (clockwise)
    let right = pose(&s, ship).angle;
    assert!(right > 0.1, "D tilts right: angle {right:.3}");
    run(&mut s, keys(false, true, -1), 40); // A: tilt left
    let left = pose(&s, ship).angle;
    assert!(left < right - 0.1, "A tilts left: {right:.3} → {left:.3}");
    run(&mut s, keys(false, true, 0), 60); // hands off: the spin damping stops it turning
    let spin = s.pieces()[&ship].velocity().2;
    assert!(spin.abs() < 0.3, "the spin died down: {spin:.3} rad/s");
}

#[test]
fn mouse_steering_turns_the_ship_up_towards_the_pointer() {
    let (mut s, ship, _) = ship_world();
    s.handle(ClientMsg::Debug(DebugCmd::Ship(ShipCmd::Thrust(1.1))));
    tap_e(&mut s);
    run(&mut s, keys(false, true, 0), 20); // off the ground first
    for _ in 0..90 {
        // The pointer stays up and to the right of the ship at 45°: its "up" should swing round to face it.
        let p = pose(&s, ship);
        let input = PlayerInput {
            thrust: true,
            ship_controls: ShipControls::Mouse,
            aim_x: p.x + 100.0,
            aim_y: p.y - 100.0,
            ..PlayerInput::default()
        };
        run(&mut s, input, 1);
    }
    let a = pose(&s, ship).angle;
    assert!(
        (a - PI / 4.0).abs() < 0.15,
        "faces the pointer: {a:.3} rad (want {:.3})",
        PI / 4.0
    );
}

#[test]
fn the_mouse_turn_is_a_damped_spring_capped_at_the_tilt_strength() {
    let t = ShipTuning::default();
    let at = |angle| Pose {
        x: 100.0,
        y: 100.0,
        angle,
    };
    // Pointer straight up: no turn. To the right: clockwise (positive), capped at the tilt keys' strength.
    assert_eq!(aim_turn(at(0.0), 0.0, (100.0, 0.0), &t, 1024.0), 0.0);
    assert_eq!(aim_turn(at(0.0), 0.0, (200.0, 100.0), &t, 1024.0), t.tilt);
    assert_eq!(aim_turn(at(0.0), 0.0, (0.0, 100.0), &t, 1024.0), -t.tilt);
    // Nearly there and already turning towards it: the damper brakes (a negative turn).
    let near = aim_turn(at(0.7), 2.0, (200.0, 0.0), &t, 1024.0);
    assert!(near < 0.0, "brakes before arriving: {near}");
    // Round the planet's seam: the ship at x 1020, the pointer at x 5 (9 px to its right, across the seam), level
    // with it: to the right, so a clockwise turn.
    let by_seam = Pose {
        x: 1020.0,
        y: 100.0,
        angle: 0.0,
    };
    assert!(aim_turn(by_seam, 0.0, (5.0, 100.0), &t, 1024.0) > 0.0);
    // Pointer on the ship's middle: nothing to face.
    assert_eq!(aim_turn(at(0.3), 0.0, (100.0, 100.0), &t, 1024.0), 0.0);
}

#[test]
fn getting_out_with_no_room_beside_the_ship_keeps_you_in() {
    let (mut s, ship, _) = ship_world();
    tap_e(&mut s);
    // Box the ship in with rock: both sides and the roof (blocks 23..34 across, 17..25 down).
    for by in 17..25 {
        for bx in 23..34 {
            let inside = (25..32).contains(&bx) && (20..25).contains(&by);
            if !inside {
                s.world.fill_block(bx, by, Material::Stone);
            }
        }
    }
    tap_e(&mut s);
    assert_eq!(s.riding(0), Some(ship), "no room: still in");
    assert_eq!(s.ship_stats().exits_refused, 1);
}

#[test]
fn a_player_who_leaves_the_game_while_riding_is_gone() {
    let (mut s, _, _) = ship_world();
    tap_e(&mut s);
    assert!(s.remove_player(0));
    assert!(s.players().is_empty());
    assert_eq!(s.ship_stats().riders, 0);
}

#[test]
fn a_save_made_in_flight_loads_exactly_with_the_rider_in_the_seat_and_lands() {
    let (mut s, ship, crate_id) = ship_world();
    // Press E to get in and keep holding it through the save: after loading, the held key mustn't count as a new
    // press (which would get the rider out).
    run(&mut s, keys(true, false, 0), 1);
    run(&mut s, keys(true, true, 1), 25);
    let bytes = s.snapshot(false).to_bytes().unwrap();
    let (file, warnings) = SaveFile::from_bytes(&bytes).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(file.ships.riders, vec![(0, ship)]);
    let (mut back, warnings) =
        Server::restore(flat_world(), MaterialTable::builtin(), &file).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(back.riding(0), Some(ship));
    assert_eq!(back.crates(), vec![crate_id]);
    // Spike 1 M3 A4: the save only says "kept body"; the ships section names the ship and its crate again.
    let kinds = |s: &Server| (s.pieces()[&ship].kind(), s.pieces()[&crate_id].kind());
    assert_eq!(kinds(&back), (BodyKind::Ship, BodyKind::Crate));
    assert_eq!(kinds(&back), kinds(&s));
    assert_eq!(back.fingerprint(), s.fingerprint(), "pixels, poses: exact");
    assert_eq!(back.players(), s.players(), "the rider in the same seat");
    // WHY not tick-for-tick the same from here: Rapier's memory of which bodies touched isn't saved
    // (`physics/snapshot.rs`), and the crate rests against the hull, so the two runs drift a hair apart. What must
    // hold: the held E doesn't get them out, and the ship comes down and rests with its crate still in the hold.
    run(&mut back, keys(true, true, -1), 30);
    assert_eq!(back.riding(0), Some(ship), "the held E didn't get them out");
    run(&mut back, keys(false, false, 0), 600);
    let p = &back.pieces()[&ship];
    let bottom = p.bounds().3;
    assert!(
        (198..=201).contains(&bottom),
        "landed on the ground (row 200): bottom {bottom}, {:?}",
        p.pose
    );
    assert!(p.velocity().0.hypot(p.velocity().1) < 1.0, "and at rest");
    assert!(crate_in_hold(&back, ship, crate_id));
    assert_eq!(back.riding(0), Some(ship));
}

#[test]
fn ships_and_crates_climb_a_guests_queue_faster() {
    let (s, ship, crate_id) = ship_world();
    let boost = s.ships.net_boost(s.tuning.ship.net_weight);
    assert_eq!(boost.len(), 2);
    assert_eq!(boost[&ship], 4.0);
    assert_eq!(boost[&crate_id], 4.0);
    assert!(
        s.piece_ccd(crate_id),
        "the crate never passes through a wall"
    );
}
