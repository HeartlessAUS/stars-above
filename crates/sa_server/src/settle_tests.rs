//! # Whole-server tests for M4 slices 3–4: settling, particles, chips, splashes (G-0015)
//!
//! Real `Server`, real ticks. Each test is named for what must happen. Smaller unit tests sit next to the code
//! (`shear.rs`, `particles.rs`, `crumble/settle.rs`, `crumble/chips.rs`, `splash.rs`).

use crate::Server;
use crate::tests::flat_world;
use sa_net::{ClientMsg, DebugCmd, ParticleCmd};
use sa_world::Material;

/// Every material's total, as a short list of (material id, count) for the ones that aren't air.
fn totals(s: &Server) -> Vec<(usize, u64)> {
    s.material_totals()
        .iter()
        .enumerate()
        .filter(|&(i, &n)| i != 0 && n > 0)
        .map(|(i, &n)| (i, n))
        .collect()
}

#[test]
fn a_landed_island_settles_back_into_pixels_and_nothing_is_made_or_lost() {
    let mut world = flat_world();
    for (bx, by) in [(30, 10), (31, 10), (30, 11), (31, 11)] {
        world.fill_block(bx, by, Material::Stone);
    }
    let mut s = Server::new(world);
    let before = totals(&s);
    let mut settled_at = None;
    for t in 0..600 {
        s.tick();
        assert_eq!(
            totals(&s),
            before,
            "tick {t}: pixels conserved (world + pieces + particles)"
        );
        if settled_at.is_none() && s.crumble_stats().settled > 0 {
            settled_at = Some(t);
        }
    }
    assert!(settled_at.is_some(), "it settled");
    assert!(s.pieces().is_empty() && s.particles().is_empty());
    // The 2 × 2 blocks lie on the ground, square and on the block grid (rows 184..200, x 240..256); the few pixels
    // its landing chipped off lie as stone crumbs close by.
    let firm = (184..200)
        .flat_map(|y| (240..256).map(move |x| (x, y)))
        .filter(|&(x, y)| s.world().get_cell(x, y) == Material::Stone as u8)
        .count();
    let chipped = s.crumble_stats().chipped_px as usize;
    assert_eq!(
        firm + chipped,
        256,
        "all 4 blocks are ground again, where they landed"
    );
    assert!(chipped <= 12, "a few chips: {chipped}");
    let stone_near = (150..200)
        .flat_map(|y| (200..300).map(move |x| (x, y)))
        .filter(|&(x, y)| s.world().get(x, y) == Material::Stone)
        .count();
    assert_eq!(stone_near, 256, "the chips landed close by");
    assert!(s.unsupported_blocks().is_empty());
}

#[test]
fn with_settling_off_a_landed_piece_stays_a_piece() {
    let mut world = flat_world();
    world.fill_block(30, 10, Material::Stone);
    let mut s = Server::new(world);
    s.handle(ClientMsg::Debug(DebugCmd::Particles(ParticleCmd::Settle(
        false,
    ))));
    for _ in 0..600 {
        s.tick();
    }
    assert_eq!(s.pieces().len(), 1);
    assert_eq!(s.crumble_stats().settled, 0);
}

/// Send one F5 Particles tab change.
fn particles(s: &mut Server, c: ParticleCmd) {
    s.handle(ClientMsg::Debug(DebugCmd::Particles(c)));
}

/// Point (2) of the fix build: a cell that is already taken when a piece settles (here a rock pixel under the
/// resting piece, as where stacked pieces share a row, V-0010 M6) gets ONE owner; the piece's pixel for it flies as
/// a clash particle and lands elsewhere. Nothing is made or lost. Then `land_all_particles` (what a save calls first)
/// puts any particle still flying into the grid at once.
#[test]
fn a_taken_cell_is_a_clash_the_pixel_flies_and_land_all_puts_every_particle_down() {
    let mut world = flat_world();
    world.fill_block(30, 10, Material::Stone); // one block floating; it falls onto the ground at x 240..248
    let mut s = Server::new(world).in_calm(); // straight down
    particles(&mut s, ParticleCmd::Settle(false));
    particles(&mut s, ParticleCmd::ChipMaxPx(0));
    for _ in 0..240 {
        s.tick();
    }
    let piece = s.pieces().values().next().expect("it broke off and landed");
    assert_eq!(
        piece.bounds(),
        (240, 192, 248, 200),
        "on the ground, on the grid"
    );
    // A dirt pixel appears under the resting piece, where its bottom-left pixel will settle.
    s.world.set_cell(240, 199, Material::Dirt as u8);
    let before = totals(&s);
    particles(&mut s, ParticleCmd::ClashSpeed(0.0)); // the clash pixel stays put in the air: still flying next tick
    particles(&mut s, ParticleCmd::Settle(true));
    let mut flying = 0;
    for t in 0..60 {
        s.tick();
        assert_eq!(totals(&s), before, "tick {t}: nothing made or lost");
        if s.crumble_stats().settled > 0 {
            flying = s.particles().len();
            break;
        }
    }
    assert_eq!(s.crumble_stats().clash_px, 1, "one pixel had nowhere to go");
    assert_eq!(
        s.world().get_cell(240, 199),
        Material::Dirt as u8,
        "the dirt pixel kept its cell"
    );
    assert_eq!(flying, 1, "the stone pixel flies instead");
    assert_eq!(s.particle_news().len(), 1, "one burst of news this tick");
    // A save: every particle lands at once, nothing made or lost.
    assert_eq!(s.land_all_particles(), 1);
    assert!(s.particles().is_empty());
    assert_eq!(totals(&s), before);
    for _ in 0..120 {
        s.tick();
    }
    assert_eq!(totals(&s), before);
    assert!(s.pieces().is_empty() && s.particles().is_empty());
}

/// The settle budget (after the M7 C–D merge, `net-many-pieces`): pieces at rest settle LOWEST first, then NEAREST a
/// player, at most `settle_px_per_tick` pixels a tick (the first one always goes, so nothing waits for ever); 0 = no
/// limit. Four one-block islands land: A, B, C on the ground (far, middle, near the player) and D on a raised step
/// right next to the player. One block a tick: C, B, A, then D (it rests highest, so it goes last although it is the
/// nearest: a piece must not settle before the one it might rest on).
#[test]
fn the_settle_budget_takes_the_lowest_then_the_nearest_pieces_a_few_pixels_a_tick() {
    let mut world = flat_world(); // ground from row 200
    for by in 20..25 {
        for bx in 80..83 {
            world.fill_block(bx, by, Material::Dirt); // a step, top at row 160
        }
    }
    for bx in [10, 30, 60, 81] {
        world.fill_block(bx, 10, Material::Stone);
    }
    let mut s = Server::new(world);
    s.add_player(0, 600.0, 170.0); // on the ground just left of the step
    particles(&mut s, ParticleCmd::Settle(false));
    particles(&mut s, ParticleCmd::ChipMaxPx(0)); // whole blocks: 64 px each
    for _ in 0..240 {
        s.tick();
    }
    let at: Vec<(u32, i64, i64)> = (s.pieces().values())
        .map(|p| (p.id, p.bounds().0, p.bounds().3))
        .collect();
    assert_eq!(at.len(), 4, "all four broke off and landed: {at:?}");
    let name = |x0: i64| match x0 / 8 {
        10 => 'A',
        30 => 'B',
        60 => 'C',
        81 => 'D',
        _ => '?',
    };
    assert!(
        at.iter().any(|&(_, x0, y1)| name(x0) == 'D' && y1 == 160),
        "D rests on the step: {at:?}"
    );
    particles(&mut s, ParticleCmd::SettlePxPerTick(64));
    particles(&mut s, ParticleCmd::Settle(true));
    let mut order = String::new();
    let mut waiting = Vec::new();
    for _ in 0..10 {
        s.tick();
        for &(id, x0, _) in &at {
            if !s.pieces().contains_key(&id) && !order.contains(name(x0)) {
                order.push(name(x0));
            }
        }
        waiting.push(s.crumble_stats().settle_waiting);
        if order.len() == 4 {
            break;
        }
    }
    assert_eq!(order, "CBAD", "lowest first, then nearest the player");
    assert_eq!(
        waiting,
        [3, 2, 1, 0],
        "one a tick; the rest wait their turn"
    );
    assert_eq!(s.crumble_stats().max_settle_waiting, 3);
}

/// With the settle budget off (0), every piece at rest settles in the same tick (the slices 3–4 behaviour).
#[test]
fn with_no_settle_budget_every_piece_at_rest_settles_at_once() {
    let mut world = flat_world();
    for bx in [10, 30, 60] {
        world.fill_block(bx, 10, Material::Stone);
    }
    let mut s = Server::new(world);
    particles(&mut s, ParticleCmd::Settle(false));
    particles(&mut s, ParticleCmd::ChipMaxPx(0));
    for _ in 0..240 {
        s.tick();
    }
    assert_eq!(s.pieces().len(), 3);
    particles(&mut s, ParticleCmd::SettlePxPerTick(0));
    particles(&mut s, ParticleCmd::Settle(true));
    s.tick();
    assert!(s.pieces().is_empty(), "all three in one tick");
    assert_eq!(s.crumble_stats().settle_waiting, 0);
}
