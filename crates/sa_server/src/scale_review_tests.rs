//! # Regression tests for the M4 scale review (V-0010)
//!
//! An independent review (V-0010, 2026-12-16) stress-tested falling pieces and found bugs that only show at scale
//! or at the edges: a piece falling out of the world, players ending up inside pieces, a water trap. Each test here
//! is named for the symptom, was written to FAIL on the code before its fix (the failing line is recorded in the
//! fix build's progress file), and now guards the fix. The finding's id (H1, M3, ...) is in each test's comment so
//! the review note can be followed back.
//!
//! These are whole-server tests (a real `Server`, real ticks). Smaller unit tests sit next to the code they test.

use crate::tests::flat_world;
use crate::{PLAYER_H, PLAYER_W, Server};
use sa_net::{ClientMsg, DebugCmd};
use sa_world::{FIXED, Material, World};

/// Fill a rectangle of world pixels (ends excluded) with one pixel byte.
fn fill(w: &mut World, x0: i64, y0: i64, x1: i64, y1: i64, cell: u8) {
    for y in y0..y1 {
        for x in x0..x1 {
            w.set_cell(x, y, cell);
        }
    }
}

/// Is any player's box overlapping a piece's footprint right now?
pub(crate) fn player_in_piece(s: &Server) -> bool {
    let width = s.world().size().width_px();
    s.players().iter().any(|p| {
        let (x0, y0) = (p.x.floor() as i64, p.y.floor() as i64);
        s.pieces().values().any(|pc| {
            pc.footprint.iter().any(|&(x, y)| {
                (x - x0).rem_euclid(width) < PLAYER_W && y >= y0 && y < y0 + PLAYER_H
            })
        })
    })
}

/// A server for this world in the slice 2 world: settling OFF (a piece that lands stays a piece) and chips OFF (a hard
/// landing knocks nothing off). These tests look at pieces resting for a long time (on sand, on a player, on each
/// other), which slice 3 would otherwise turn back into pixels after half a second.
pub(crate) fn slice2_server(w: World) -> Server {
    let mut s = Server::new(w);
    crate::tests::slice2(&mut s);
    s
}

/// H2: a strong block that is part rock, part FIXED sand, inside a floating mass of fixed sand. Its rock breaks off;
/// the sand left behind used to keep the block solid for physics, so the piece started INSIDE solid terrain and fell
/// straight through two blocks of sand (or, on the planet, out of the world). Now the block is switched off in the
/// physics terrain while the piece covers it, and the piece stays where it was, resting on the sand under it.
/// Both the default hold line (32 rock + 32 sand) and a lower one (16 rock + 48 sand at `hold_px` 16).
#[test]
fn a_piece_never_starts_inside_a_still_solid_physics_block() {
    for (hold, rock_rows) in [(32i64, 4i64), (16, 2)] {
        let mut w = flat_world();
        let fixed_sand = Material::Sand as u8 | FIXED;
        // A 5 × 5 block mass of fixed sand floating in the air (blocks 28..33 × 8..13), the centre block (30, 10)
        // with stone in its top rows.
        fill(&mut w, 224, 64, 264, 104, fixed_sand);
        fill(&mut w, 240, 80, 248, 80 + rock_rows, Material::Stone as u8);
        let mut s = slice2_server(w);
        s.handle(ClientMsg::Debug(DebugCmd::SupportHoldPx(hold)));
        for _ in 0..300 {
            s.tick();
        }
        assert_eq!(s.pieces().len(), 1, "hold {hold}: the rock broke off");
        let (_, _, _, bottom) = s.pieces().values().next().unwrap().bounds();
        assert!(
            bottom <= 80 + rock_rows + 2,
            "hold {hold}: the piece stays in its hole (bottom {bottom}, was {})",
            80 + rock_rows
        );
    }
}

/// H1: pieces spread right round the planet leave no gap of 2 × the seam margin, so the seam window couldn't move,
/// and a piece lying across the physics seam hung half over nothing and fell out of the bottom of the world (y 40,888
/// on a 2,048 px world). Now sleepers only need 1 px of room and, failing that, any chunk border no piece crosses will
/// do; every piece ends on the floor.
#[test]
fn crowded_pieces_round_the_planet_all_land_on_the_floor_even_across_the_seam() {
    let mut w = flat_world(); // 128 blocks round; the ground's top row is 200 (block row 25)
    for k in 0..6 {
        for bx in [10 + k * 20, 11 + k * 20] {
            w.fill_block(bx, 13, Material::Stone); // 2 × 1 islands every 160 px: no 2 × 128 px gap anywhere
        }
    }
    for bx in [125, 126, 127, 0] {
        w.fill_block(bx, 9, Material::Stone); // one lying across the wrap seam, mostly left of x = 0
    }
    let mut s = slice2_server(w);
    for _ in 0..600 {
        s.tick();
    }
    assert_eq!(s.pieces().len(), 7);
    for p in s.pieces().values() {
        let (_, _, _, bottom) = p.bounds();
        assert_eq!(
            bottom, 200,
            "piece {} rests on the floor: pose {:?}",
            p.id, p.pose
        );
    }
    assert_eq!(s.crumble_stats().lost_pieces, 0);
}

/// H1 safety net: whatever lets a piece through the ground, it must not fall for ever (sent to every client, every
/// tick). Here a shaft is cut right through the bedrock, so a piece really does drop out of the bottom of the world:
/// it's frozen at its last pose inside the world, counted, and the server carries on.
#[test]
fn a_piece_that_falls_out_of_the_world_is_frozen_and_counted() {
    let mut w = flat_world(); // 512 px tall
    fill(&mut w, 400, 200, 432, 512, 0); // a 32 px shaft from the ground to the bottom, through the bedrock
    for (bx, by) in [(51, 10), (52, 10)] {
        w.fill_block(bx, by, Material::Stone); // an island right over it
    }
    let mut s = slice2_server(w);
    for _ in 0..600 {
        s.tick();
    }
    let st = s.crumble_stats();
    assert_eq!(st.lost_pieces, 1);
    let p = s.pieces().values().next().unwrap();
    assert!(p.pose.y <= 512.0, "frozen inside the world: {:?}", p.pose);
    assert_eq!(st.awake, 0, "and no longer moving");
    let y = p.pose.y;
    for _ in 0..60 {
        s.tick();
    }
    assert_eq!(s.pieces().values().next().unwrap().pose.y, y);
}

/// The flat test world with a shaft 16 px wide and 32 deep dug into the ground at x 160..176, a player standing at
/// its bottom (x 163), and a 2 × 1 block stone slab hanging in the air right over it (blocks 20..22, row 10). With
/// `fringe`, a 4 × 6 px stalactite hangs under the slab's middle: weak blocks, so it goes with the piece.
fn shaft_under_a_slab(fringe: bool) -> Server {
    let mut w = flat_world();
    fill(&mut w, 160, 200, 176, 232, 0);
    w.fill_block(20, 10, Material::Stone);
    w.fill_block(21, 10, Material::Stone);
    if fringe {
        fill(&mut w, 164, 88, 168, 94, Material::Stone as u8);
    }
    let mut s = slice2_server(w);
    s.add_player(0, 163.0, (232 - PLAYER_H) as f64);
    s
}

/// H3: a piece's collider used to leave out any block under the hold line, so a stalactite hanging below a slab had no
/// collider at all. Dropped into a shaft onto a player, the slab rested on their head and the stalactite sat INSIDE
/// it (203 of 240 ticks in the review). Now every cell with pixels collides (a box round just its pixels), so the
/// stalactite rests on the head.
#[test]
fn a_hanging_fringe_rests_on_a_players_head_never_inside_it() {
    let mut s = shaft_under_a_slab(true);
    let mut inside = 0;
    for _ in 0..240 {
        s.tick();
        inside += player_in_piece(&s) as u32;
    }
    assert_eq!(s.pieces().len(), 1);
    assert_eq!(
        s.pieces().values().next().unwrap().bitmap.count(),
        128 + 24,
        "the stalactite went with the slab"
    );
    assert_eq!(inside, 0, "ticks with the player inside the piece");
    assert_eq!(
        s.crumble_stats().players_moved,
        0,
        "never had to be moved out"
    );
}

/// H5, the fallback: a player caught inside a piece with rock on every side (a shaft too narrow to step out of and
/// too shallow to drop into, the slab across its top) isn't moved through the rock. The piece's pixels inside their
/// box are crushed into crumbs and pushed out beside it instead, and every pixel lands somewhere.
#[test]
fn a_trapped_player_has_the_piece_crushed_out_of_their_box_not_moved_through_rock() {
    let mut w = flat_world();
    fill(&mut w, 100, 200, 112, 220, 0); // the shaft: 12 px wide, 20 deep
    for bx in 12..16 {
        w.fill_block(bx, 22, Material::Stone); // a 4-block island 16 px above the ground, right over the shaft
    }
    let mut s = slice2_server(w);
    for _ in 0..180 {
        s.tick();
    }
    assert_eq!(s.pieces().len(), 1);
    let piece = s.pieces().values().next().unwrap();
    assert_eq!(
        piece.bounds().3,
        200,
        "the slab rests on the ground across the shaft"
    );
    let stone = |s: &Server| s.material_totals()[Material::Stone as usize];
    let before = stone(&s);
    // A player half in the slab, half in the shaft (how they got there doesn't matter: the safety rule must cope).
    s.players.push(crate::Player::new(1, 101.0, 196.0));
    let hold_px = s.tuning.support.hold_px;
    s.crumble.free_players(
        &mut s.world,
        &s.materials,
        &mut s.sim,
        &mut s.players,
        hold_px,
        &mut s.dirty,
    );
    let p = &s.players[0];
    assert_eq!(
        (p.x, p.y),
        (101.0, 196.0),
        "not moved through the shaft's walls"
    );
    assert!(!player_in_piece(&s), "the piece no longer overlaps the box");
    assert_eq!(s.crumble_stats().crushed_px, 40, "10 × 4 px crushed");
    assert_eq!(stone(&s), before, "every crushed pixel landed somewhere");
    // The physics body has the notched collider and the slab still rests (nothing explodes).
    for _ in 0..60 {
        s.tick();
    }
    assert_eq!(s.pieces().values().next().unwrap().bounds().3, 200);
    assert!(!player_in_piece(&s));
}

/// H4: walking into a resting piece. The old sideways move ploughed into it as if it were air (its pixels aren't in
/// the world), so the player's box went inside it and Rapier shoved the piece along: a 2 × 2 block crate was pushed
/// 140 px and a 1 × 1 crate was walked straight through. Now a piece ahead is a wall unless you can step up onto it.
#[test]
fn walking_into_a_resting_piece_stops_at_its_side_and_never_shoves_it() {
    for (name, blocks) in [
        ("2 × 2 crate", vec![(17, 22), (18, 22), (17, 23), (18, 23)]),
        ("1 × 1 crate", vec![(17, 23)]),
    ] {
        let mut w = flat_world();
        for &(bx, by) in &blocks {
            w.fill_block(bx, by, Material::Stone); // floating 8 px above the ground; it drops onto it
        }
        let mut s = slice2_server(w);
        s.add_player(0, 100.0, (200 - PLAYER_H) as f64);
        for _ in 0..120 {
            s.tick();
        }
        assert_eq!(s.pieces().len(), 1, "{name}: broke off");
        let pose = s.pieces().values().next().unwrap().pose;
        let left = s.pieces().values().next().unwrap().bounds().0;
        let walk = sa_net::PlayerInput {
            move_x: 1,
            ..Default::default()
        };
        s.handle(ClientMsg::Input(0, walk));
        let mut inside = 0;
        for _ in 0..180 {
            s.tick();
            inside += player_in_piece(&s) as u32;
        }
        let now = s.pieces().values().next().unwrap().pose;
        assert_eq!(inside, 0, "{name}: ticks with the player inside the crate");
        assert!(
            (now.x - pose.x).abs() < 1.0,
            "{name}: the crate stays put (x {} → {})",
            pose.x,
            now.x
        );
        let p = s.players()[0];
        assert!(
            (p.x + PLAYER_W as f64 - left as f64).abs() <= 1.0,
            "{name}: the player stops at its left side ({} vs {left})",
            p.x + PLAYER_W as f64
        );
    }
}

/// H6: a pool shallower than the player (12–16 px at 1 g) between 24 px stone walls. After one exit jump (spent),
/// standing on the pool floor never re-armed it (the floor only re-armed with the body less than half wet, and a dunk
/// needs deeper water), and treading water overrode the normal ground jump: 8 s of walking and jumping at the wall
/// never got out. Now touching the ground re-arms the exit jump.
#[test]
fn a_shallow_pool_between_walls_can_always_be_jumped_out_of() {
    for depth in [12i64, 16] {
        let mut w = flat_world(); // the ground's top row is 200
        fill(&mut w, 400, 176, 408, 200, Material::Stone as u8);
        fill(&mut w, 528, 176, 536, 200, Material::Stone as u8);
        fill(&mut w, 408, 200 - depth, 528, 200, Material::Water as u8);
        let mut s = Server::new(w);
        s.add_player(0, 463.0, (200 - PLAYER_H) as f64);
        let input = |jump: bool, move_x: i8| {
            ClientMsg::Input(
                0,
                sa_net::PlayerInput {
                    jump,
                    move_x,
                    ..Default::default()
                },
            )
        };
        for _ in 0..120 {
            s.tick();
        }
        // Hold jump on the spot: the first exit jump (spent), land back in the pool.
        s.handle(input(true, 0));
        for _ in 0..240 {
            s.tick();
        }
        s.handle(input(false, 0));
        for _ in 0..120 {
            s.tick();
        }
        // Now get out: hold right, tapping jump (10 ticks held, 10 let go), for 8 s.
        let mut escaped_at = None;
        for k in 0..480 {
            s.handle(input((k / 10) % 2 == 0, 1));
            s.tick();
            if escaped_at.is_none() && s.players()[0].x > 536.0 {
                escaped_at = Some(k);
            }
        }
        assert!(
            escaped_at.is_some(),
            "pool {depth} px: still in the pool after 8 s (x {:.1})",
            s.players()[0].x
        );
    }
}

/// M6: four 2 × 1 block stones one above another with 2-block gaps fall at 5 g. The top ones hit the ones below at
/// up to 16 px a tick, twice the pieces' thickness, and passed through: the review saw two swap places. Now a fast
/// piece's step is split so it never moves more than half its thinnest side per substep, and the stack keeps its
/// order, each piece resting on the one below.
#[test]
fn a_stack_of_pieces_falling_at_5_g_keeps_its_order() {
    let mut w = flat_world(); // the ground's top row is 200 (block row 25)
    for k in 0..4 {
        for bx in [20, 21] {
            w.fill_block(bx, 22 - 3 * k, Material::Stone);
        }
    }
    let mut s = slice2_server(w);
    s.handle(ClientMsg::Debug(DebugCmd::Gravity(5.0)));
    let mut start: Vec<(u32, f64)> = Vec::new();
    for _ in 0..600 {
        s.tick();
        if start.is_empty() && s.pieces().len() == 4 {
            start = s.pieces().values().map(|p| (p.id, p.pose.y)).collect();
        }
    }
    assert_eq!(start.len(), 4, "all four broke off");
    let end = |id: u32| s.pieces()[&id].bounds();
    start.sort_by(|a, b| b.1.total_cmp(&a.1)); // lowest first
    let ids: Vec<u32> = start.iter().map(|p| p.0).collect();
    // (id, bounds x0 y0 x1 y1, angle) for each piece, lowest first: printed when a check fails.
    type Where = (u32, (i64, i64, i64, i64), f64);
    let all: Vec<Where> = ids
        .iter()
        .map(|&id| (id, end(id), s.pieces()[&id].pose.angle))
        .collect();
    assert_eq!(
        end(ids[0]).3,
        200,
        "the lowest rests on the ground: {all:?}"
    );
    for pair in ids.windows(2) {
        let (below, above) = (end(pair[0]), end(pair[1]));
        assert!(
            (above.3 - below.1).abs() <= 2,
            "piece {} rests on piece {} (bottom {} vs top {}): the order is kept. Lowest first (id, bounds, angle): \
             {all:?}",
            pair[1],
            pair[0],
            above.3,
            below.1
        );
    }
}

/// M3: a 20 × 20 block stone slab (160 px square) drops into a bay of water 40 px deep and 64 px wider than it on
/// each side. Water inside its footprint used to be pushed only sideways-then-up within 64 px, so most of what it
/// covered (6,259 px in the review) stayed hidden under it, retried every time it moved. Now what `find_room` can't
/// place goes to the nearest free spots found by one search outward through water and sand (capped by cells, not
/// distance): nothing hides, nothing is made or lost.
#[test]
fn a_big_slab_sinking_into_water_hides_none_of_it() {
    let mut w = flat_world(); // the ground's top row is 200
    for by in 2..22 {
        for bx in 40..60 {
            w.fill_block(bx, by, Material::Stone);
        }
    }
    fill(&mut w, 256, 200, 544, 240, Material::Water as u8);
    let mut s = slice2_server(w);
    s.wake_rect(256, 200, 544, 240);
    let water = |s: &Server| s.material_totals()[Material::Water as usize];
    let before = water(&s);
    let mut slowest = 0;
    for _ in 0..900 {
        s.tick();
        slowest = slowest.max(s.crumble_stats().step_us);
    }
    // Timing only printed, not checked (machines differ): the fix build's report has the numbers.
    eprintln!("slab into water: slowest piece step {slowest} us");
    assert_eq!(s.pieces().len(), 1);
    let hidden = s
        .pieces()
        .values()
        .flat_map(|p| p.footprint.iter())
        .filter(|&&(x, y)| s.world().get(x, y) == Material::Water)
        .count();
    assert_eq!(hidden, 0, "water hidden under the slab");
    assert_eq!(water(&s), before, "no water made or lost");
    assert_eq!(
        s.pieces().values().next().unwrap().bounds().3,
        240,
        "on the bay's floor"
    );
}

/// M4: more floating islands than `max_pieces`. Once the limit is reached the rest wait, and every tick all of them
/// were grouped into islands again (2,800 waiting blocks: 1.1 ms a tick, for ever). Now, while nothing changes, they
/// aren't looked at again: the count of islands grouped stays put.
#[test]
fn waiting_islands_are_not_regrouped_while_nothing_changes() {
    let mut w = flat_world();
    for k in 0..20 {
        w.fill_block(4 + k * 6, 10, Material::Stone); // 20 one-block islands, 48 px apart
    }
    let mut s = slice2_server(w);
    s.handle(ClientMsg::Debug(DebugCmd::MaxPieces(5)));
    for _ in 0..240 {
        s.tick();
    }
    assert_eq!(s.pieces().len(), 5, "the limit");
    assert_eq!(s.crumble_stats().waiting, 15, "the rest wait");
    let floods = s.crumble_stats().island_floods;
    for _ in 0..120 {
        s.tick();
    }
    assert_eq!(
        s.crumble_stats().island_floods,
        floods,
        "islands grouped again while nothing changed"
    );
    // Raising the limit lets the waiting ones go at once (they have waited their grace time).
    s.handle(ClientMsg::Debug(DebugCmd::MaxPieces(200)));
    s.tick();
    assert_eq!(s.pieces().len(), 20);
}

/// M8: the lowest hold line (`hold_px` 1: a block with a single rock pixel holds things up) on the real seed 1
/// planet, everything as loaded breaking off. The review saw 143 one-pixel pieces with whole-block colliders and
/// pieces dropping out of the world. Now (with H1-H3) none ends below the world.
#[test]
fn the_lowest_hold_line_on_a_real_planet_loses_no_piece() {
    let world = sa_world::generate(1, sa_world::WorldSize::SPIKE0);
    let height = world.size().height_px() as f64;
    let mut s = Server::new(world);
    s.handle(ClientMsg::Debug(DebugCmd::SupportHoldPx(1)));
    for _ in 0..300 {
        s.tick();
    }
    let lowest = s
        .pieces()
        .values()
        .map(|p| p.pose.y)
        .fold(f64::MIN, f64::max);
    assert!(
        lowest <= height,
        "{} pieces; the lowest centre is at y {lowest:.0} (the world is {height} tall)",
        s.pieces().len()
    );
    assert_eq!(
        s.crumble_stats().lost_pieces,
        0,
        "pieces that fell through the ground (caught by the safety net)"
    );
}

/// L4: switching F5 "crumble" off and on rebuilt the whole physics terrain inside `handle` (about 40 ms on the
/// planet, a visible hitch). The terrain keeps up with every changed chunk by itself, so only a new hold line needs a
/// rebuild.
#[test]
fn switching_crumble_off_and_on_does_not_rebuild_the_physics_terrain() {
    let mut s = Server::new(flat_world());
    let builds = |s: &Server| s.crumble.physics().unwrap().stats.terrain_builds;
    assert_eq!(builds(&s), 1, "built once at load");
    s.handle(ClientMsg::Debug(DebugCmd::Crumble(false)));
    s.tick();
    s.handle(ClientMsg::Debug(DebugCmd::Crumble(true)));
    s.tick();
    assert_eq!(builds(&s), 1, "toggling crumble");
    s.handle(ClientMsg::Debug(DebugCmd::SupportHoldPx(16)));
    assert_eq!(builds(&s), 2, "a new hold line counts every block again");
    // Spike 1 bridge T2: the same through the settings table's `Set` (the row's `after` effect).
    s.handle(ClientMsg::Debug(DebugCmd::Set {
        key: "support.hold_px".into(),
        value: sa_net::TuneValue::Int(24),
    }));
    assert_eq!(builds(&s), 3, "Set rebuilds for a new hold line too");
    s.handle(ClientMsg::Debug(DebugCmd::Set {
        key: "support.hold_px".into(),
        value: sa_net::TuneValue::Int(24),
    }));
    assert_eq!(
        builds(&s),
        3,
        "the same hold line again: nothing to rebuild"
    );
}

/// Hearty's Q-0019 test (review V-0010, L6): seed 1 with break-off at load (the game's default), 3,600 ticks. With
/// the generated sand held, the caves' sandfalls never start, so the world goes quiet. (Before: a cave sandfall kept
/// 6 to 14 chunks awake for about 3.5 minutes.) What still wakes a chunk now and then: a loose crumb fading (the crumb
/// pass every 30 ticks, `crumb_fade_s`) lets a few grains of sand next to it slide, for a tick or two.
#[test]
fn seed_1_goes_quiet_within_a_minute_with_generated_sand_held() {
    let mut s = Server::new(sa_world::generate(1, sa_world::WorldSize::SPIKE0));
    assert!(s.tuning.break_off_at_load);
    let (mut busy_ticks, mut quiet_at_end) = (0, false);
    for t in 1..=3600 {
        s.tick();
        let active = s.active_chunk_count();
        if t > 3000 && active > 0 {
            busy_ticks += 1;
        }
        if t > 3570 && active == 0 {
            quiet_at_end = true;
        }
    }
    assert!(quiet_at_end, "active chunks reach 0 at the end");
    assert!(
        busy_ticks <= 60,
        "ticks with anything awake in the last 10 s: {busy_ticks} of 600"
    );
}

/// Pixels of the world under any piece's footprint that aren't air (what a piece is hiding).
fn hidden_under_pieces(s: &Server) -> usize {
    s.pieces()
        .values()
        .flat_map(|p| p.footprint.iter())
        .filter(|&&(x, y)| s.world().get_cell(x, y) != 0)
        .count()
}

/// L5: pouring sand onto a resting piece put the pixels INSIDE it (pour only looked at the world's pixels, and a
/// piece's aren't in the world). Now a piece's pixels count as taken, so nothing poured hides under it.
#[test]
fn pouring_onto_a_resting_piece_puts_nothing_inside_it() {
    let mut w = flat_world();
    for (bx, by) in [(17, 22), (18, 22), (17, 23), (18, 23)] {
        w.fill_block(bx, by, Material::Stone); // a 2 × 2 crate floating 8 px up: it drops onto the ground
    }
    let mut s = slice2_server(w);
    s.add_player(0, 100.0, (200 - PLAYER_H) as f64);
    for _ in 0..120 {
        s.tick();
    }
    assert_eq!(s.pieces().len(), 1);
    let pour = sa_net::PlayerInput {
        place: true,
        place_tool: sa_net::PlaceTool::Pour,
        place_material: Material::Sand as u8,
        aim_x: 144.0,
        aim_y: 190.0, // the middle of the crate
        ..Default::default()
    };
    s.handle(ClientMsg::Input(0, pour));
    for _ in 0..60 {
        s.tick();
    }
    assert_eq!(hidden_under_pieces(&s), 0, "poured pixels inside the crate");
}
