//! # Crumbs only count as landed on real ground (outside review WS-02)
//!
//! **The bug.** Every 30 ticks the crumb pass looks at each 8 × 8 cell holding loose crumbs: if enough of them have
//! "landed", they are firmed into rock where they lie. "Landed" meant "anything solid straight below", and a falling
//! crumb counts as solid, so a clump of crumbs that happened to be in the air (falling, resting on a player's head or
//! on a falling piece) turned into floating rock, which the support rule then broke off as a tumbling block.
//!
//! **What these tests hold the crumb pass to:** a crumb has landed only if the column under it reaches still ground
//! (rock, or sand that is held or fixed) through nothing but other crumbs or sand. Air, water, a player's box or a
//! falling piece under the column means it hasn't, so nothing in mid-air is ever firmed.
//!
//! Run: `cargo test -p sa_sim --test crumbs_landing`.

use sa_sim::{Obstacle, PixelMask, Sim, SimTuning};
use sa_world::{LOOSE, Material, MaterialTable, World, WorldSize};
use std::sync::Arc;

const DIRT: u8 = Material::Dirt as u8;
const SAND: u8 = Material::Sand as u8;

/// A 4 × 4-chunk world (256 × 256 px) with a stone floor in its bottom 16 rows.
fn floor_world() -> World {
    let size = WorldSize {
        chunks_x: 4,
        chunks_y: 4,
    };
    let mut w = World::new_filled(size, 0, Material::Air);
    for y in 240..256 {
        for x in 0..256 {
            w.set(x, y, Material::Stone);
        }
    }
    w
}

fn fill(w: &mut World, (x0, x1): (i64, i64), (y0, y1): (i64, i64), cell: u8) {
    for y in y0..y1 {
        for x in x0..x1 {
            w.set_cell(x, y, cell);
        }
    }
}

/// Firm (no longer loose) dirt pixels in rows y0..y1.
fn firm_dirt(w: &World, (y0, y1): (i64, i64)) -> usize {
    (y0..y1)
        .flat_map(|y| (0..256).map(move |x| (x, y)))
        .filter(|&(x, y)| w.get_cell(x, y) == DIRT)
        .count()
}

/// One crumb pass over the chunk holding (x, y), as the server runs it every 30 ticks.
fn crumb_pass_at(w: &mut World, sim: &mut Sim, obstacles: &[Obstacle], (x, y): (i64, i64)) {
    sim.add_crumb(x, y); // the crumbs were put there by hand: register their chunk
    let t = SimTuning::default();
    sim.crumb_pass(w, &MaterialTable::builtin(), &t, obstacles, 30);
}

#[test]
fn a_clump_of_crumbs_in_mid_air_never_turns_to_rock() {
    // The review's probe: a 16 × 16 clump of loose dirt high in the air.
    let mut w = floor_world();
    fill(&mut w, (96, 112), (104, 120), DIRT | LOOSE);
    let mut sim = Sim::new(w.size());
    crumb_pass_at(&mut w, &mut sim, &[], (100, 110));
    assert_eq!(firm_dirt(&w, (0, 200)), 0, "crumbs firmed in mid-air");
    // And they all fall to the floor.
    sim.wake_rect(0, 0, 256, 256);
    let (table, t) = (MaterialTable::builtin(), SimTuning::default());
    for tick in 31..400 {
        sim.step(&mut w, &table, &t, &[], tick);
    }
    let still_up = (0..200)
        .flat_map(|y| (0..256).map(move |x| (x, y)))
        .filter(|&(x, y)| w.get_cell(x, y) & 0x3f == DIRT)
        .count();
    assert_eq!(still_up, 0, "dirt left hanging above the floor");
}

#[test]
fn crumbs_on_a_players_head_are_not_firmed() {
    // A heap of crumbs poured onto a player's head (box x 120..130, y 218..240). The cells above the box don't
    // overlap the box, so "a player is in the cell" doesn't stop them; only the new landing rule does.
    let mut w = floor_world();
    fill(&mut w, (120, 128), (202, 218), DIRT | LOOSE);
    let me = Obstacle {
        id: 0,
        x: 120,
        y: 218,
        w: 10,
        h: 22,
    };
    let mut sim = Sim::new(w.size());
    crumb_pass_at(&mut w, &mut sim, &[me], (120, 210));
    assert_eq!(
        firm_dirt(&w, (0, 240)),
        0,
        "crumbs firmed on a player's head"
    );
}

#[test]
fn crumbs_on_a_falling_piece_are_not_firmed() {
    let mut w = floor_world();
    fill(&mut w, (120, 128), (192, 208), DIRT | LOOSE);
    let mut piece = PixelMask::new(w.size());
    for y in 208..216 {
        for x in 112..136 {
            piece.insert(x, y); // a falling slab right under the crumbs (not in the world's pixels)
        }
    }
    let mut sim = Sim::new(w.size());
    sim.set_pieces(Arc::new(piece));
    crumb_pass_at(&mut w, &mut sim, &[], (120, 200));
    assert_eq!(
        firm_dirt(&w, (0, 240)),
        0,
        "crumbs firmed on a falling piece"
    );
}

#[test]
fn crumbs_on_the_ground_or_on_settled_sand_still_pack() {
    // On the floor: packs as before.
    let mut w = floor_world();
    fill(&mut w, (104, 112), (234, 240), DIRT | LOOSE);
    let mut sim = Sim::new(w.size());
    crumb_pass_at(&mut w, &mut sim, &[], (104, 236));
    assert_eq!(firm_dirt(&w, (232, 240)), 48, "on the floor");
    // On a sand bed resting on the floor (sand is loose, but the column under it reaches the floor).
    let mut w = floor_world();
    fill(&mut w, (96, 120), (224, 240), SAND);
    fill(&mut w, (104, 112), (218, 224), DIRT | LOOSE);
    let mut sim = Sim::new(w.size());
    crumb_pass_at(&mut w, &mut sim, &[], (104, 220));
    assert_eq!(firm_dirt(&w, (216, 224)), 48, "on settled sand");
}

#[test]
fn crumbs_on_a_dune_deeper_than_a_chunk_still_pack() {
    // The walk down gives up after a chunk's height (64 px) of crumbs and sand: so deep a column is resting on
    // something, and treating it as ground keeps crumbs on deep sand packing (and fading) as they always have.
    let mut w = floor_world();
    fill(&mut w, (64, 160), (136, 240), SAND); // a 104 px deep sand bed
    fill(&mut w, (104, 112), (130, 136), DIRT | LOOSE); // 48 crumbs in block cell 104..112 × 128..136
    let mut sim = Sim::new(w.size());
    crumb_pass_at(&mut w, &mut sim, &[], (104, 132));
    assert_eq!(firm_dirt(&w, (128, 136)), 48);
}
