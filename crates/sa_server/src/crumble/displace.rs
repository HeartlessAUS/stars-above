//! # Pushing pixels far out of a piece (review V-0010, M3)
//!
//! **What it's for.** A piece that moves pushes the sand, gravel, water and crumbs it newly covers out of its way
//! (`push_aside` in `crumble.rs`). The quick rule, `find_room`, only looks sideways out of the footprint and then up,
//! at most `PUSH_REACH_PX` (64 px) away: fine for a small piece, but a big slab sinking into water covers pixels
//! 80 px from its nearest side. Those used to stay where they were, HIDDEN inside the piece (6,259 water pixels under
//! a 20 × 20 block slab in the review).
//!
//! **The rule here.** Every pixel the quick rule couldn't place this tick is placed by ONE search that starts from
//! all of them at once and spreads outward, a pixel at a time, through anything that isn't rock: the piece itself,
//! water, sand, crumbs and air. The free spots it reaches first (air, no piece, no player) are the homes, nearest
//! first; the stuck pixels move there. For a slab in water that's the water's surface beside the slab: the water
//! rises round it, as it should, and the simulation levels it out.
//!
//! **Limits.** The search looks at most `push_search_cells` cells (a setting, F5 Crumble tab; default 65,536). WHY a
//! cell count, not a distance: the cost is the cells looked at. A pixel the search couldn't place stays where it is
//! (nothing is ever made or lost).

use super::movable;
use crate::player::{PLAYER_H, PLAYER_W};
use sa_sim::{PixelMask, Sim};
use sa_world::{BLOCK_PX, MaterialTable, World};
use std::collections::{BTreeSet, VecDeque};

/// Move each `stuck` pixel (x, y, its byte; inside a footprint, where `find_room` found no spot) to one of the nearest
/// free spots ([`nearest_free`]). `mask` is every piece's footprint now, `boxes` every player's box (top-left). Every
/// changed pixel wakes the simulation and goes into `dirty`. Returns how many pixels moved.
#[allow(clippy::too_many_arguments)]
pub(super) fn push_far(
    world: &mut World,
    table: &MaterialTable,
    mask: &PixelMask,
    boxes: &[(i64, i64)],
    stuck: &[(i64, i64, u8)],
    cap: usize,
    sim: &mut Sim,
    dirty: &mut BTreeSet<(i64, i64)>,
) -> u64 {
    let homes = nearest_free(world, table, mask, boxes, stuck, cap);
    let mut moved = 0;
    for (&(x, y, _), &(tx, ty)) in stuck.iter().zip(&homes) {
        // `move_cell` (Spike 1 M0) carries the pixel's byte as it is now and refuses rather than lose it; every home
        // is a free cell inside the world, so in practice it always moves.
        if !world.move_cell((x, y), (tx, ty)) {
            continue;
        }
        moved += 1;
        for (px, py) in [(x, y), (tx, ty)] {
            sim.wake_around(px, py);
            dirty.insert(world.chunk_of(px, py));
        }
    }
    moved
}

/// Spike 1 M0 (A2, V-0012 #15): free spots OUTSIDE block cell `block` (bx, by) for every liquid pixel in `stuck`
/// (all inside that cell), found by the same search as [`push_far`]: through the block itself, water, sand, crumbs,
/// pieces and air, never rock or a player's box (`boxes`: top-left corners). The block's own pixels are never a
/// home (they're about to be filled). Some(homes, nearest first, one per stuck pixel) only if EVERY pixel has one;
/// None means there's no room, and the caller refuses to place the block (nothing is ever deleted).
pub(crate) fn homes_outside_block(
    world: &World,
    table: &MaterialTable,
    pieces: Option<&PixelMask>,
    boxes: &[(i64, i64)],
    block: (i64, i64),
    stuck: &[(i64, i64, u8)],
    cap: usize,
) -> Option<Vec<(i64, i64)>> {
    // The block cell joins the pieces' footprints for this search: passable, but never a home.
    let mut keep_out = pieces
        .cloned()
        .unwrap_or_else(|| PixelMask::new(world.size()));
    let (x0, y0) = (block.0 * BLOCK_PX, block.1 * BLOCK_PX);
    for y in y0..y0 + BLOCK_PX {
        for x in x0..x0 + BLOCK_PX {
            keep_out.insert(x, y);
        }
    }
    let homes = nearest_free(world, table, &keep_out, boxes, stuck, cap);
    (homes.len() == stuck.len()).then_some(homes)
}

/// Up to `stuck.len()` free spots (air, no piece, no player, inside the world), nearest first: one search outward from
/// every stuck pixel at once, through piece pixels, anything loose (sand, gravel, water, crumbs) and air, never rock
/// or a player's box. Looks at most `cap` cells. Up is tried first at each step, so of two spots equally near, the
/// higher wins (displaced water rises).
fn nearest_free(
    world: &World,
    table: &MaterialTable,
    mask: &PixelMask,
    boxes: &[(i64, i64)],
    stuck: &[(i64, i64, u8)],
    cap: usize,
) -> Vec<(i64, i64)> {
    let width = world.size().width_px();
    let in_player = |x: i64, y: i64| {
        boxes
            .iter()
            .any(|&(bx, by)| (x - bx).rem_euclid(width) < PLAYER_W && y >= by && y < by + PLAYER_H)
    };
    // Positions are kept unwrapped (like footprints); the mask wraps x itself, so the seam is one place. WHY a
    // PixelMask for "seen": one bit per pixel, stored only for chunks the search reaches, two array reads a lookup;
    // a hash set made this search most of a big slab's tick (6 ms).
    let mut seen = PixelMask::new(world.size());
    for &(x, y, _) in stuck {
        seen.insert(x, y);
    }
    let mut queue: VecDeque<(i64, i64)> = stuck.iter().map(|&(x, y, _)| (x, y)).collect();
    let mut homes = Vec::new();
    while let Some((x, y)) = queue.pop_front() {
        if homes.len() >= stuck.len() || seen.len() >= cap {
            break;
        }
        for (nx, ny) in [(x, y - 1), (x - 1, y), (x + 1, y), (x, y + 1)] {
            if !world.holds_row(ny) || seen.contains(nx, ny) {
                continue; // the sky counts (Spike 1 bridge K5); past its ceiling or the bottom: no room
            }
            seen.insert(nx, ny);
            let cell = world.get_cell(nx, ny);
            let piece = mask.contains(nx, ny);
            if cell == 0 && !piece {
                if !in_player(nx, ny) {
                    homes.push((nx, ny));
                    queue.push_back((nx, ny)); // on through the air, for the next homes
                }
            } else if piece || movable(table, cell) {
                queue.push_back((nx, ny));
            }
        }
    }
    homes.truncate(stuck.len());
    homes
}
