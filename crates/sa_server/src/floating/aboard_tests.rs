//! # Tests for walking aboard, on a whole server (Spike 1 M3 slice B; outside review PH-02, GP-05)
//!
//! **What they check.** The tiny ship (56 × 40 px) stands on `flat_world`'s ground (top at y 200) at x 200..256, its
//! roof's top at y 160. Player 0 (the pilot) stands just left of it; player 1 (the guest) stands on its roof.
//!
//! - PH-02: the pilot gets in and thrusts at 1.3 g for a second. The guest must not pin the ship (before slice B a
//!   player's box was an immovable wall in the physics: the review's probe rose 0.34 px instead of 134), must ride up
//!   on the roof (never sinking into it or sliding off), and must weigh on it (it climbs less than with nobody on it).
//! - The handover: walking off a ship's end puts you back on the planet with no jump in your spot.
//! - The jump-off rule: stepping off a sliding ship keeps its speed (default), or not ("nothing").
//!
//! Run (from the project folder): `cargo test -p sa_server aboard_tests -- --nocapture` (prints the numbers).

use crate::Server;
use crate::place::Place;
use crate::player::{PLAYER_H, PLAYER_W};
use crate::ship::{ShipPlan, to_local};
use crate::tests::flat_world;
use sa_net::{ClientMsg, FloatingCmd, FloatingModel, JumpOff, PlayerInput, TestPath};

/// Top of `flat_world`'s ground, and of the tiny ship's roof.
const GROUND_Y: f64 = 200.0;
const ROOF_Y: f64 = 160.0;

/// The ship (with its crate) on the ground, the pilot beside it, and (if `guest`) player 1 on its roof `u` px right
/// of its middle, all settled for half a second. `model` = the floating rules.
fn ship_with_guest(model: FloatingModel, guest: bool) -> (Server, u32) {
    let mut s = Server::new(flat_world());
    s.tuning.floating.model = model;
    let plan = ShipPlan {
        top_left: (200, 160),
        with_crate: true,
        layout: Vec::new(),
    };
    let (ship, _) = s.add_ship(&plan).unwrap();
    s.add_player(0, 186.0, GROUND_Y - PLAYER_H as f64);
    if guest {
        s.add_player(
            1,
            228.0 + 10.0 - PLAYER_W as f64 / 2.0,
            ROOF_Y - PLAYER_H as f64,
        );
    }
    run(&mut s, PlayerInput::default(), PlayerInput::default(), 30);
    (s, ship)
}

/// Run `ticks` ticks with these inputs for players 0 and 1.
fn run(s: &mut Server, p0: PlayerInput, p1: PlayerInput, ticks: u32) {
    for _ in 0..ticks {
        s.handle(ClientMsg::Input(0, p0));
        s.handle(ClientMsg::Input(1, p1));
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

/// Player `id`'s feet in ship `ship`'s own frame, from what clients are told (world spot + the ship's pose).
fn feet_on(s: &Server, id: u32, ship: u32) -> (f64, f64) {
    let p = s.players().into_iter().find(|p| p.id == id).unwrap();
    let width = s.world().size().width_px() as f64;
    let feet = (p.x + PLAYER_W as f64 / 2.0, p.y + PLAYER_H as f64);
    to_local(s.pieces()[&ship].pose, feet, width)
}

/// The pilot gets in and thrusts for one second; how far the ship rose, and the guest's feet (u, v) on it every tick.
fn fly(s: &mut Server, ship: u32) -> (f64, Vec<(f64, f64)>) {
    let start = s.pieces()[&ship].pose.y;
    let idle = PlayerInput::default();
    run(s, keys(true, false), idle, 1);
    run(s, keys(false, false), idle, 1);
    let mut feet = Vec::new();
    for _ in 0..60 {
        run(s, keys(false, true), idle, 1);
        if s.players().iter().any(|p| p.id == 1) {
            feet.push(feet_on(s, 1, ship));
        }
    }
    (start - s.pieces()[&ship].pose.y, feet)
}

/// PH-02: a guest standing on a ship doesn't pin it; they ride up on its roof and weigh on it.
#[test]
fn a_guest_standing_on_a_ship_does_not_pin_it() {
    let (mut s, ship) = ship_with_guest(FloatingModel::Spike1, true);
    assert_eq!(
        s.player_place(1),
        Some(Place::Ship(ship)),
        "the guest on the roof is aboard"
    );
    let (rise, feet) = fly(&mut s, ship);
    let (mut alone, ship_alone) = ship_with_guest(FloatingModel::Spike1, false);
    let (rise_alone, _) = fly(&mut alone, ship_alone);
    let (mut old, ship_old) = ship_with_guest(FloatingModel::Spike0, true);
    let (rise_old, feet_old) = fly(&mut old, ship_old);
    let worst = |f: &[(f64, f64)]| f.iter().map(|(_, v)| (v + 20.0).abs()).fold(0.0, f64::max);
    let slid = |f: &[(f64, f64)]| {
        f.iter()
            .map(|(u, _)| (u - f[0].0).abs())
            .fold(0.0, f64::max)
    };
    println!(
        "PH-02 server: rose {rise:.2} px with a guest (feet off the roof by at most {:.3} px, slid {:.3} px), \
         {rise_alone:.2} px alone; Spike 0 with a guest: {rise_old:.2} px (feet off the roof by {:.2} px)",
        worst(&feet),
        slid(&feet),
        worst(&feet_old)
    );
    assert!(rise >= 50.0, "pinned? rose only {rise:.2} px");
    assert!(
        rise < rise_alone - 0.5,
        "the guest weighs on it: {rise:.2} vs {rise_alone:.2}"
    );
    assert_eq!(feet.len(), 60);
    assert!(
        worst(&feet) < 1.0,
        "the guest stays on the roof, never in it"
    );
    assert!(slid(&feet) < 1.0, "and doesn't slide along it");
    assert_eq!(s.player_place(1), Some(Place::Ship(ship)), "still aboard");
}

/// Walking off the end of a ship standing on the ground hands you back to the planet without moving you, and you
/// land on the ground.
#[test]
fn walking_off_a_ship_hands_you_back_to_the_planet_without_a_jump() {
    let (mut s, ship) = ship_with_guest(FloatingModel::Spike1, true);
    assert_eq!(s.player_place(1), Some(Place::Ship(ship)));
    let right = PlayerInput {
        move_x: 1,
        ..PlayerInput::default()
    };
    run(&mut s, PlayerInput::default(), right, 40);
    run(&mut s, PlayerInput::default(), PlayerInput::default(), 60);
    assert_eq!(s.player_place(1), Some(Place::Planet), "back on the planet");
    let st = s.aboard_stats();
    assert_eq!((st.boarded, st.left), (1, 1), "{st:?}");
    assert!(
        st.handover_jump_max_px < 1e-6,
        "no jump at the handovers: {st:?}"
    );
    let me = s.players().into_iter().find(|p| p.id == 1).unwrap();
    assert!(
        me.on_ground && (me.y + PLAYER_H as f64 - GROUND_Y).abs() < 1.0,
        "{me:?}"
    );
}

/// A save made while standing on a ship hovering on a test path: the `players` record holds the world spot, the
/// `aboard` section puts the player back aboard in the ship's frame, and the load carries on exactly (the ship is
/// moved by the path, so Rapier's contact memory plays no part). A save with nobody aboard has no `aboard` section.
#[test]
fn a_save_made_aboard_loads_back_aboard_exactly() {
    let mut s = Server::new(flat_world());
    let plan = ShipPlan {
        top_left: (200, 160),
        with_crate: false,
        layout: Vec::new(),
    };
    let (ship, _) = s.add_ship(&plan).unwrap();
    s.add_player(0, 100.0, GROUND_Y - PLAYER_H as f64);
    let idle = PlayerInput::default();
    let bytes = s.snapshot(false).to_bytes().unwrap();
    let names = sa_save::sections_in(&bytes).unwrap();
    assert!(
        !names.iter().any(|n| n.0 == "aboard"),
        "nobody aboard: no section ({names:?})"
    );
    let floating = |c| ClientMsg::Debug(sa_net::DebugCmd::Floating(c));
    s.handle(floating(FloatingCmd::TestPath(TestPath::Hover {
        lift_px: 60.0,
    })));
    s.handle(floating(FloatingCmd::PutOnDeck { ship: 0, u: 6.0 }));
    run(&mut s, idle, idle, 40);
    assert_eq!(s.player_place(0), Some(Place::Ship(ship)));
    let file = s.snapshot(false);
    assert_eq!(file.aboard.players.len(), 1);
    let saved = &file.players[0];
    let world = s.players()[0];
    assert!(
        (saved.x - world.x).abs() < 1e-9 && (saved.y - world.y).abs() < 1e-9,
        "players: the world spot"
    );
    let bytes = file.to_bytes().unwrap();
    let (file, warnings) = sa_save::SaveFile::from_bytes(&bytes).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let (mut back, warnings) =
        Server::restore(flat_world(), sa_world::MaterialTable::builtin(), &file).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(back.player_place(0), Some(Place::Ship(ship)), "back aboard");
    assert_eq!(back.players(), s.players(), "the same spot and speed");
    // Carry on (the test path isn't saved: hold the ship with a fresh hover on both, then walk a little).
    for srv in [&mut s, &mut back] {
        srv.handle(floating(FloatingCmd::TestPath(TestPath::Hover {
            lift_px: 0.0,
        })));
    }
    let right = PlayerInput {
        move_x: 1,
        ..PlayerInput::default()
    };
    run(&mut s, right, idle, 10);
    run(&mut back, right, idle, 10);
    assert_eq!(back.players(), s.players(), "tick for tick the same");
    assert_eq!(back.player_place(0), s.player_place(0));
}

/// Stepping off a sliding ship at 300 px/s: by default you keep its speed (you fly on beside it); with the
/// jump-off rule "nothing" you leave at your own speed and it slides away from you.
#[test]
fn stepping_off_a_sliding_ship_keeps_its_speed_unless_set_not_to() {
    let world_vx = |rule: JumpOff| {
        let mut s = Server::new(flat_world());
        s.tuning.floating.aboard.jump_off = rule;
        let plan = ShipPlan {
            top_left: (200, 160),
            with_crate: false,
            layout: Vec::new(),
        };
        s.add_ship(&plan).unwrap();
        s.add_player(0, 100.0, GROUND_Y - PLAYER_H as f64);
        let floating = |c| ClientMsg::Debug(sa_net::DebugCmd::Floating(c));
        s.handle(floating(FloatingCmd::TestPath(TestPath::SlideRoll {
            lift_px: 80.0,
            speed: 300.0,
            roll_deg: 0.0,
            period_s: 2.0,
        })));
        s.handle(floating(FloatingCmd::PutOnDeck { ship: 0, u: -20.0 }));
        let left = PlayerInput {
            move_x: -1,
            ..PlayerInput::default()
        };
        let idle = PlayerInput::default();
        run(&mut s, idle, idle, 90); // hover, then slide for half a second
        assert!(matches!(s.player_place(0), Some(Place::Ship(_))));
        for _ in 0..30 {
            run(&mut s, left, idle, 1); // walk off its left end
            if s.player_place(0) == Some(Place::Planet) {
                break;
            }
        }
        assert_eq!(
            s.player_place(0),
            Some(Place::Planet),
            "{rule:?}: stepped off"
        );
        s.players()[0].vx
    };
    let keep = world_vx(JumpOff::Keep);
    let nothing = world_vx(JumpOff::Nothing);
    println!("stepping off at 300 px/s: keep {keep:.1} px/s, nothing {nothing:.1} px/s");
    assert!(keep > 150.0, "keeps the ship's speed: {keep:.1}");
    assert!(nothing < 0.0, "only your own (walking left): {nothing:.1}");
}

/// Fix run 3 (E-0013): a player aboard presses their whole weight on a ship below the edge of space and only
/// `floating.aboard.player_weight_space` of it above (Hearty: "about 5% of today's tilt"); 0 there = none at all.
#[test]
fn a_player_weighs_only_a_share_on_a_ship_in_space() {
    use super::aboard_tick::aboard_weight_kg;
    use crate::physics::PLAYER_MASS_KG;
    let mut t = crate::tuning::Tuning::default();
    let ring = t.ring();
    let edge = t.space.atmosphere_top_px;
    let (below, above) = (ring.y_at(edge - 10.0), ring.y_at(edge + 10.0));
    assert_eq!(
        aboard_weight_kg(&t, below),
        PLAYER_MASS_KG,
        "on water: as before"
    );
    let share = aboard_weight_kg(&t, above) / PLAYER_MASS_KG;
    assert!((share - 0.05).abs() < 1e-12, "in space: 5%: {share}");
    t.floating.aboard.player_weight_space = 0.0;
    assert_eq!(aboard_weight_kg(&t, above), 0.0);
    t.floating.aboard.player_weight = 2.0;
    assert_eq!(aboard_weight_kg(&t, below), 2.0 * PLAYER_MASS_KG);
}

/// Fix run 3 (E-0008): water resting on a ship's roof beside a player aboard is a body of water (held up by the
/// hull, a piece), as it would be on the planet's ground. Before the fix the aboard water rule knew nothing of
/// pieces, so the hull under it was air and the water "fell": 0 wet rows.
#[test]
fn water_resting_on_a_deck_is_a_body_for_a_player_aboard() {
    let (mut s, ship) = ship_with_guest(FloatingModel::Spike1, true);
    assert_eq!(s.player_place(1), Some(Place::Ship(ship)));
    // 12 rows of water from the guest's right side to the roof's right end (x 256), resting on the roof (top at
    // y 160). The box's world spot is what the aboard water rule reads.
    let me = s.players().into_iter().find(|p| p.id == 1).unwrap();
    let right = me.x.floor() as i64 + PLAYER_W;
    let water = sa_world::Material::Water as u8;
    for y in 148..160 {
        for x in right..256 {
            s.world.set_cell(x, y, water);
        }
    }
    let view = s.player_view(1).unwrap();
    assert_eq!(view.wet_rows, 12, "{view:?}");
    assert!(
        view.swimming,
        "more than half the box is beside held-up water"
    );
}

/// Fix run 11 (E-0072): put guest (player 1, aboard) at ship-frame (-5, -120): about 98 px above the tiny ship's
/// picture. Returns their box's world top-left there, in whole pixels.
fn guest_far_above(s: &mut Server) -> (i64, i64) {
    let i = s.players.iter().position(|p| p.id == 1).unwrap();
    (s.players[i].x, s.players[i].y) = (-5.0, -120.0);
    (s.players[i].vx, s.players[i].vy) = (0.0, 0.0);
    let (x, y) = s.players[i].world_pos(s.crumble.places());
    (x.floor() as i64, y.floor() as i64)
}

/// Fix run 11 (E-0072): fill world columns `xs` × rows `ys` with bedrock.
fn rock(s: &mut Server, xs: std::ops::Range<i64>, ys: std::ops::Range<i64>) {
    for y in ys {
        for x in xs.clone() {
            s.world.set(x, y, sa_world::Material::Bedrock);
        }
    }
}

/// Fix run 11 (E-0072, Hearty's "fell through floor"): a player the game still counts aboard but far outside their
/// ship's picture, whose spot in the world is deep in rock with nothing free near, is put back on the planet (and
/// counted, so the flight log says so). With `floating.aboard.lost_px` 0 they stay aboard, refused, as before the fix
/// (Hearty was kept aboard 456 px from the boat until they fell through the floor).
#[test]
fn a_player_lost_far_from_their_ship_in_rock_is_put_back_on_the_planet() {
    for lost_px in [32, 0] {
        let (mut s, ship) = ship_with_guest(FloatingModel::Spike1, true);
        s.tuning.floating.aboard.lost_px = lost_px;
        assert_eq!(s.player_place(1), Some(Place::Ship(ship)));
        let (x, y) = guest_far_above(&mut s);
        rock(&mut s, x - 40..x + 50, y - 40..y + 60); // nothing free within 16 px of the box
        run(&mut s, PlayerInput::default(), PlayerInput::default(), 1);
        let st = s.aboard_stats();
        if lost_px > 0 {
            assert_eq!(s.player_place(1), Some(Place::Planet), "put back");
            assert_eq!((st.lost_put_back, st.stepped_to_free), (1, 0), "{st:?}");
        } else {
            assert_eq!(s.player_place(1), Some(Place::Ship(ship)), "kept aboard");
            assert_eq!((st.lost_put_back, st.refused), (0, 1), "{st:?}");
        }
    }
}

/// Fix run 11 (E-0072): a player who has left their ship's outline but whose spot in the world is blocked steps off
/// onto the nearest free spot within `floating.aboard.leave_search_px` (here 13 px to the left of a rock block), and
/// the move doesn't count as a handover jump (detector #5's number stays 0). With the search off (0) they stay
/// aboard, refused, until room opens (`lost_px` is off here too).
#[test]
fn leaving_with_the_spot_blocked_steps_off_onto_the_nearest_free_spot() {
    for search in [16, 0] {
        let (mut s, ship) = ship_with_guest(FloatingModel::Spike1, true);
        s.tuning.floating.aboard.leave_search_px = search;
        s.tuning.floating.aboard.lost_px = 0;
        let (x, y) = guest_far_above(&mut s);
        // Rock from 3 px left of the box to well right of it, and well above and below: free 13 px to the left.
        rock(&mut s, x - 3..x + 30, y - 40..y + 60);
        run(&mut s, PlayerInput::default(), PlayerInput::default(), 1);
        let st = s.aboard_stats();
        if search > 0 {
            assert_eq!(s.player_place(1), Some(Place::Planet), "stepped off");
            assert_eq!(st.stepped_to_free, 1, "{st:?}");
            let me = s.players().into_iter().find(|p| p.id == 1).unwrap();
            // The box's whole pixels end just left of the rock (the spot keeps the old spot's fraction of a pixel).
            let edge = (x - 3 - PLAYER_W) as f64;
            assert!(
                me.x.floor() <= edge && me.x >= edge - 2.0,
                "{} vs {edge}",
                me.x
            );
            assert!(st.handover_check_max_px < 1e-6, "{st:?}");
        } else {
            assert_eq!(s.player_place(1), Some(Place::Ship(ship)), "kept aboard");
            assert_eq!((st.stepped_to_free, st.refused), (0, 1), "{st:?}");
        }
    }
}
