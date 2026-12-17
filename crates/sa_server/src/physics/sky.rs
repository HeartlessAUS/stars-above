//! # Physics terrain in the sky (Spike 1 bridge K6, plan G-0025)
//!
//! **What it's for.** Since the bridge the sky above the planet strip is stored world (`sa_world`'s `sky.rs`), so a
//! platform built up there must be solid to falling pieces and ships, like the ground. The planet's physics terrain
//! (`physics.rs`) is a dense list of per-block bits and one collider per chunk; the sky gets the same, but sparse:
//!
//! ```text
//!   sky:    (cy, cx) → 64 bits (8 × 8 blocks: solid or not)    only chunks that ever held a solid block
//!           (cy, cx) → its collider (a parry `Voxels`, linked to its neighbours like a planet chunk's)
//!           (cy, cx) → the world's change counter when it was last counted (so changes are found here)
//!   ─────── y = 0
//!   planet: the dense lists in `physics.rs`, exactly as before
//! ```
//!
//! Everything else (switching blocks on and off, linking neighbours, carving, seam moves, ghost columns, the reach
//! check) goes through the same code as the planet, via the small routing helpers below ([`Physics::solid_at`],
//! [`Physics::chunk_collider`]…). An untouched sky has empty maps: nothing is built, nothing is checked, and every
//! planet collider is made in exactly the same order as before, so every result is identical.
//!
//! **Why changes are found here** and not in `crumble.rs`'s change list: that list is per planet chunk (dense). Each
//! sync looks at the sky's stored chunks' change counters instead (none stored = nothing to look at).
//!
//! **Order rule:** sky chunks are always walked by (cy, cx), never by when they were stored, so Rapier gets the same
//! colliders in the same order every run.

use super::{BLOCK_M, Physics};
use rapier2d::parry::shape::Voxels;
use rapier2d::prelude::*;
use sa_world::{BLOCKS_PER_CHUNK, World};
use std::collections::BTreeMap;

/// The sky's physics terrain (see the file header). Empty until a solid block is stored in the sky.
#[derive(Default)]
pub(super) struct SkyTerrain {
    /// Per sky chunk (cy, cx): bit `ly × 8 + lx` set = block (lx, ly) of the chunk is solid.
    solid: BTreeMap<(i64, i64), u64>,
    /// Per sky chunk (cy, cx) with at least one solid block: its terrain collider.
    colliders: BTreeMap<(i64, i64), ColliderHandle>,
    /// Per stored sky chunk (cy, cx): the world's change counter when its blocks were last counted.
    versions: BTreeMap<(i64, i64), u32>,
}

/// The bit of block (bx, by) inside its sky chunk.
fn bit(bx: i64, by: i64) -> u64 {
    let (lx, ly) = (
        bx.rem_euclid(BLOCKS_PER_CHUNK),
        by.rem_euclid(BLOCKS_PER_CHUNK),
    );
    1 << (ly * BLOCKS_PER_CHUNK + lx)
}

impl Physics {
    /// The sky chunk (cy, cx) holding block (bx, by) (by < 0), cx wrapped.
    fn sky_chunk_of(&self, bx: i64, by: i64) -> (i64, i64) {
        (
            by.div_euclid(BLOCKS_PER_CHUNK),
            bx.div_euclid(BLOCKS_PER_CHUNK).rem_euclid(self.chunks_x()),
        )
    }

    /// Is block (bx, by) solid for physics? The planet's dense list for by ≥ 0, the sky's bits above (bx wraps).
    pub(super) fn solid_at(&self, bx: i64, by: i64) -> bool {
        if by >= 0 {
            return self.solid[self.block_index(bx, by)];
        }
        let key = self.sky_chunk_of(bx, by);
        self.sky
            .solid
            .get(&key)
            .is_some_and(|b| b & bit(bx, by) != 0)
    }

    /// Mark block (bx, by) solid or not (the planet's list, or the sky's bits).
    pub(super) fn set_solid(&mut self, bx: i64, by: i64, on: bool) {
        if by >= 0 {
            let i = self.block_index(bx, by);
            self.solid[i] = on;
            return;
        }
        let key = self.sky_chunk_of(bx, by);
        let bits = self.sky.solid.entry(key).or_insert(0);
        if on {
            *bits |= bit(bx, by);
        } else {
            *bits &= !bit(bx, by);
        }
    }

    /// The terrain collider of chunk (cx, cy) (cx wraps), if it has one: the planet's list, or the sky's map.
    pub(super) fn chunk_collider(&self, cx: i64, cy: i64) -> Option<ColliderHandle> {
        let cx = cx.rem_euclid(self.chunks_x());
        if cy < 0 {
            return self.sky.colliders.get(&(cy, cx)).copied();
        }
        if cy >= self.size.chunks_y as i64 {
            return None;
        }
        self.chunks[(cy * self.chunks_x() + cx) as usize]
    }

    /// Remember chunk (cx, cy)'s terrain collider (None: it has none now).
    pub(super) fn set_chunk_collider(&mut self, cx: i64, cy: i64, h: Option<ColliderHandle>) {
        if cy < 0 {
            match h {
                Some(h) => self.sky.colliders.insert((cy, cx), h),
                None => self.sky.colliders.remove(&(cy, cx)),
            };
            return;
        }
        let i = (cy * self.chunks_x() + cx) as usize;
        self.chunks[i] = h;
    }

    /// How many sky chunks have a terrain collider.
    pub(super) fn sky_colliders(&self) -> usize {
        self.sky.colliders.len()
    }

    /// Count every stored sky chunk's blocks (the terrain is being built), and add a `Voxels` shape for each that
    /// has a solid block to `shapes` (linked and made into colliders with the planet's in `build_terrain`).
    pub(super) fn count_sky(&mut self, world: &World, shapes: &mut BTreeMap<(i64, i64), Voxels>) {
        self.sky = SkyTerrain::default();
        let stored: Vec<(i64, i64)> = world.sky_chunks().map(|(cx, cy, _)| (cx, cy)).collect();
        for (cx, cy) in stored {
            self.count_sky_chunk(world, cx, cy);
            let keys = self.chunk_keys(cx, cy);
            if !keys.is_empty() {
                shapes.insert((cx, cy), Voxels::new(Vector::splat(BLOCK_M), &keys));
            }
        }
    }

    /// Count sky chunk (cx, cy)'s blocks from the world into its bits, and note its change counter.
    fn count_sky_chunk(&mut self, world: &World, cx: i64, cy: i64) {
        for ly in 0..BLOCKS_PER_CHUNK {
            for lx in 0..BLOCKS_PER_CHUNK {
                let (bx, by) = (cx * BLOCKS_PER_CHUNK + lx, cy * BLOCKS_PER_CHUNK + ly);
                let on = self.count_solid(world, bx, by);
                self.set_solid(bx, by, on);
            }
        }
        (self.sky.versions).insert((cy, cx), world.chunk_version(cx, cy));
    }

    /// The stored sky chunks whose pixels changed since physics last looked, as (cx, cy), top row first (their
    /// counters are noted as seen). `sync_chunks` brings these up to date with the planet chunks it's given.
    pub(super) fn sky_changed(&mut self, world: &World) -> Vec<(i64, i64)> {
        let mut out = Vec::new();
        for (cx, cy, _) in world.sky_chunks() {
            let now = world.chunk_version(cx, cy);
            if self.sky.versions.insert((cy, cx), now) != Some(now) {
                out.push((cx, cy));
            }
        }
        out
    }

    /// Take every sky collider out of the terrain's books (the terrain is about to be rebuilt).
    pub(super) fn take_sky_colliders(&mut self) -> Vec<ColliderHandle> {
        std::mem::take(&mut self.sky.colliders)
            .into_values()
            .collect()
    }

    /// The sky chunk rows of column `cx` that have a terrain collider, top row first (seam moves and ghost columns
    /// carry them like the planet's).
    pub(super) fn sky_rows_in(&self, cx: i64) -> Vec<i64> {
        (self.sky.colliders.keys())
            .filter(|&&(_, c)| c == cx)
            .map(|&(cy, _)| cy)
            .collect()
    }

    /// Is any solid sky block inside blocks bx0..=bx1 (bx not wrapped, at most once round), by0..=by1 (by1 < 0)?
    /// Walks only the sky's stored chunks, so an empty sky answers at once (the reach check, `reach.rs`).
    pub(super) fn sky_touches(&self, bx0: i64, bx1: i64, by0: i64, by1: i64) -> bool {
        if self.sky.solid.is_empty() || by0 > by1 {
            return false;
        }
        let wb = self.size.width_blocks();
        (self.sky.solid.iter()).any(|(&(cy, cx), &bits)| {
            bits != 0
                && (0..BLOCKS_PER_CHUNK * BLOCKS_PER_CHUNK).any(|k| {
                    let (lx, ly) = (k % BLOCKS_PER_CHUNK, k / BLOCKS_PER_CHUNK);
                    let (bx, by) = (cx * BLOCKS_PER_CHUNK + lx, cy * BLOCKS_PER_CHUNK + ly);
                    let in_x = (bx - bx0).rem_euclid(wb) <= bx1 - bx0;
                    bits & (1 << k) != 0 && in_x && (by0..=by1).contains(&by)
                })
        })
    }
}

#[cfg(test)]
mod tests;
