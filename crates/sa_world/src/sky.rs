//! # The sky: chunks above the planet strip, stored only when something is in them (Spike 1 bridge K1, G-0025)
//!
//! **What it's for.** Before the bridge, the world ended at y = 0 (the old top edge): reads above it were air and
//! writes were refused. Hearty chose to make the sky real world (Q-0022: "players will build or leave wreckage in
//! orbit"), so building, digging and things coming to rest work up there as on the ground. The planet strip stays
//! exactly as it was (a dense list of chunks); the sky sits beside it as a **sparse** store: a sky chunk exists only
//! once something other than empty air has been written into it.
//!
//! ```text
//!   row −SKY_ROWS ── the ceiling: nothing is stored above (102,400 px above y = 0); writes up there are refused
//!      …             the lost-above line (default 20,000 px above the ground) is far below the ceiling
//!   row −1           the sky: (cy, cx) → a chunk, only where something was written
//!   ─────────── y = 0, the old top edge (now just a row number)
//!   row 0 …          the planet strip: dense, exactly as before (world.rs)
//! ```
//!
//! WHY sparse and not a taller dense grid (the plan's "How the sky is stored"): the lost-above line is about 300
//! chunk rows up, and some per-chunk side lists (support, about 26 bytes a block) would cost tens of MB for a sky
//! that's nearly always empty. A sparse sky costs nothing until touched, and the planet's hot path (a pixel read at
//! y ≥ 0) doesn't change at all.
//!
//! **Slots.** Every stored chunk has a slot number for per-chunk side lists: planet chunk (cx, cy) is cy × chunks_x +
//! cx as before; a sky chunk gets the next number after the planet's the first time it's stored and keeps it until
//! the world is loaded again. **Order rule:** anything that loops over sky chunks goes by coordinates (top row first,
//! then left to right: [`Sky::iter`]), never by slot, because a save → load numbers the slots afresh.
//!
//! **Nothing is un-stored.** A sky chunk that's dug back to air stays stored (4 KB) until the next load; saves and
//! the fingerprint skip all-air sky chunks, so such a chunk is the same world as no chunk at all.

use crate::chunk::{CHUNK, Chunk};
use crate::material::Material;
use std::collections::BTreeMap;

/// How many chunk rows of sky can be stored above y = 0: 1,600 rows = 102,400 px. Not a setting: it only has to be
/// above the lost-above slider's maximum (100,000 px above the ground) for any planet whose ground is at most
/// 2,400 px below y = 0, so moving that slider never strands anything. A planet that breaks that rule (Spike 2)
/// raises this.
pub const SKY_ROWS: i64 = 1600;

/// The bytes of an unstored sky chunk: all air. Handed out by `World::chunk_cells` so code that reads a whole
/// chunk sees an unstored sky chunk exactly as it reads (a client's delta is applied to it, a save compares it).
pub(crate) static AIR_CHUNK: [u8; CHUNK * CHUNK] = [Material::Air as u8; CHUNK * CHUNK];

/// The stored sky chunks (see the file header).
#[derive(Clone, Debug, Default)]
pub struct Sky {
    /// (cy, cx) → position in `chunks`. cy is negative (−1 = the row just above y = 0); cx is wrapped into the strip.
    /// WHY (cy, cx) and not (cx, cy): a BTreeMap iterates in key order, so this order is "top row first, then left
    /// to right", the order rule's coordinates.
    index: BTreeMap<(i64, i64), usize>,
    /// The stored chunks, in the order they were first stored (position k has slot `planet chunks + k`).
    chunks: Vec<Chunk>,
    /// The (cx, cy) of each stored chunk, by position (slot → coordinates).
    coords: Vec<(i64, i64)>,
}

impl Sky {
    /// How many sky chunks are stored.
    pub fn len(&self) -> usize {
        self.chunks.len()
    }

    /// No sky chunk stored at all (the untouched sky: costs nothing, changes nothing).
    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// The stored chunk at (cx wrapped, cy), if any.
    pub fn get(&self, cx: i64, cy: i64) -> Option<&Chunk> {
        self.index.get(&(cy, cx)).map(|&k| &self.chunks[k])
    }

    /// The stored chunk at (cx wrapped, cy) to change, if any.
    pub fn get_mut(&mut self, cx: i64, cy: i64) -> Option<&mut Chunk> {
        self.index.get(&(cy, cx)).map(|&k| &mut self.chunks[k])
    }

    /// Store an all-air chunk at (cx wrapped, cy) unless one is there, and give its position. Returns
    /// `(position, newly stored)`; the world adds a new chunk's 4,096 air pixels to its running counts.
    pub fn store(&mut self, cx: i64, cy: i64) -> (usize, bool) {
        if let Some(&k) = self.index.get(&(cy, cx)) {
            return (k, false);
        }
        let k = self.chunks.len();
        self.index.insert((cy, cx), k);
        self.chunks.push(Chunk::filled(Material::Air));
        self.coords.push((cx, cy));
        (k, true)
    }

    /// The chunk at position `k` (see [`Sky::store`]).
    pub fn at(&self, k: usize) -> &Chunk {
        &self.chunks[k]
    }

    /// The chunk at position `k`, to change.
    pub fn at_mut(&mut self, k: usize) -> &mut Chunk {
        &mut self.chunks[k]
    }

    /// The position of the chunk at (cx wrapped, cy), if stored.
    pub fn position(&self, cx: i64, cy: i64) -> Option<usize> {
        self.index.get(&(cy, cx)).copied()
    }

    /// The (cx, cy) of the chunk at position `k`.
    pub fn coords_of(&self, k: usize) -> (i64, i64) {
        self.coords[k]
    }

    /// Every stored sky chunk as (cx, cy, chunk), **top row first, then left to right** (the order rule: never by
    /// slot, see the file header).
    pub fn iter(&self) -> impl Iterator<Item = (i64, i64, &Chunk)> + '_ {
        self.index
            .iter()
            .map(|(&(cy, cx), &k)| (cx, cy, &self.chunks[k]))
    }

    /// The lowest chunk row (nearest y = 0, the largest cy) holding a stored sky chunk, if any. Bridge run 3 (L2):
    /// support builds its band once a sky chunk below the edge of space is stored.
    pub fn lowest_row(&self) -> Option<i64> {
        self.index.keys().next_back().map(|&(cy, _)| cy)
    }

    /// The highest chunk row (farthest from y = 0, the smallest cy) holding a stored sky chunk, if any. Spike 1 M3
    /// run 5b: support's band reaches no higher than the air just above it (`sa_sim` `support/band.rs`).
    pub fn highest_row(&self) -> Option<i64> {
        self.index.keys().next().map(|&(cy, _)| cy)
    }
}

/// Is every byte of `cells` air with no flags (what an unstored sky chunk reads as)?
pub(crate) fn all_air(cells: &[u8]) -> bool {
    cells.iter().all(|&c| c == Material::Air as u8)
}

// The required property test (a dense reference world) and the sky's own tests.
#[cfg(test)]
mod tests;
