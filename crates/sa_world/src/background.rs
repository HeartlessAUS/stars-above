//! # The background layer: a second pixel layer BEHIND the world (background walls, plan G-0039)
//!
//! **What it's for.** Hearty (21 Dec): "background blocks, its needed to ensure water, air (in space), wind, and other
//! things actually stay in or out of areas". Every world pixel now has a pixel behind it: a back wall. It is drawn
//! darker, behind everything; right click mines it once the pixel in front is gone; a back wall you BUILT holds up the
//! block in front (support); a room is only closed when its walls and its back wall close it.
//!
//! **One byte per pixel, like the foreground:** bits 0–5 are the material id (the same ids as the world), bit 7 is
//! [`BUILT`]: a back wall a player (or a scenario) built, as opposed to the planet's natural one. 0 = nothing behind
//! (open: the sky or space shows through).
//!
//! ```text
//!   natural back wall:  worked out from the seed, never stored (per pixel column: where the ground starts, where the
//!                       dirt ends, where the bedrock starts). Dirt behind dirt, stone behind stone, none in the sky.
//!   changed back wall:  a 64 × 64 chunk of bytes, stored only once something behind that chunk changed (mined,
//!                       built), filled from the natural one first. Most chunks never have one.
//! ```
//!
//! WHY the natural back wall isn't stored: the planet is 4,096 chunks; storing a back wall for each would double the
//! world's memory (16 MB more) for something the seed already says. Three numbers per pixel column (≈100 KB) give
//! it exactly, so a save or a guest only ever needs the CHANGED chunks (`!background` section, `ChunkBack` message),
//! the same rule as the foreground's "changed since generation".
//!
//! **Costs nothing while unchanged.** Reading a pixel is one map lookup per chunk (none stored = straight to the
//! column maths); nothing here runs per tick. Counts per material are kept up to date on every write, like the
//! foreground's ([`Background::counts`]), so the "nothing made or lost" check can count back walls for free.

use crate::chunk::CHUNK;
use crate::material::{ID_MASK, Material};
use std::collections::BTreeMap;

/// Flag bit of a background byte: a back wall someone BUILT (a player, or a scenario's structure). Only built back
/// walls hold up the block in front of them (Hearty's answer, G-0039: "only background you build"; caves' natural
/// back walls don't, so digging still collapses caves).
pub const BUILT: u8 = 0x80;

/// Is this background byte a built back wall (not the planet's natural one)?
pub fn is_built(cell: u8) -> bool {
    cell & BUILT != 0 && cell & ID_MASK != 0
}

/// The planet's natural back wall, per pixel column (see the file header). Empty lists = no natural back wall at all
/// (a world made with `World::new_filled`, as the tests and benches make).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NaturalBack {
    /// Per pixel column: the first row with ground (the top of the grass). Above it: nothing behind.
    pub top: Vec<i32>,
    /// Per pixel column: the first row below the dirt band (stone from here on).
    pub dirt_end: Vec<i32>,
    /// Per pixel column: the first row of bedrock.
    pub bedrock_top: Vec<i32>,
}

impl NaturalBack {
    /// The natural background byte at pixel (x, y), with x already wrapped into the strip.
    pub fn at(&self, x: usize, y: i64) -> u8 {
        let Some(&top) = self.top.get(x) else {
            return 0;
        };
        if y < top as i64 {
            0
        } else if y < self.dirt_end[x] as i64 {
            Material::Dirt as u8
        } else if y < self.bedrock_top[x] as i64 {
            Material::Stone as u8
        } else {
            Material::Bedrock as u8
        }
    }

    /// How many natural back-wall pixels of each material id the planet strip holds (rows 0..height).
    fn counts(&self, height: i64) -> [u64; 64] {
        let mut out = [0u64; 64];
        for x in 0..self.top.len() {
            let clamp = |v: i32| (v as i64).clamp(0, height) as u64;
            let (t, d, b) = (
                clamp(self.top[x]),
                clamp(self.dirt_end[x]),
                clamp(self.bedrock_top[x]),
            );
            out[Material::Dirt as usize] += d.saturating_sub(t);
            out[Material::Stone as usize] += b.saturating_sub(d.max(t));
            out[Material::Bedrock as usize] += (height as u64).saturating_sub(b.max(t));
        }
        out
    }
}

/// One stored (changed) back-wall chunk: its bytes and a change counter.
#[derive(Clone, Debug)]
struct BackChunk {
    cells: Box<[u8]>,
    /// Goes up on every real change. 0 = never changed since it was stored (only a natural chunk reads as 0).
    version: u32,
}

/// The whole background layer of a world (see the file header). Owned by [`crate::World`]; reach it through the
/// world's `back_…` methods, which do the wrapping.
#[derive(Clone, Debug)]
pub struct Background {
    natural: NaturalBack,
    /// (cy, cx) → a stored chunk. (cy, cx) so the map's order is "top row first, then left to right".
    chunks: BTreeMap<(i64, i64), BackChunk>,
    /// Back-wall pixels per material id (natural ones included), kept up to date by every write.
    counts: [u64; 64],
    /// Pixel rows of the planet strip (for the natural counts).
    height: i64,
}

impl Background {
    /// No back wall anywhere, for a strip `height` pixels tall.
    pub(crate) fn empty(height: i64) -> Background {
        Background {
            natural: NaturalBack::default(),
            chunks: BTreeMap::new(),
            counts: [0; 64],
            height,
        }
    }

    /// Use this natural back wall (generation). Stored chunks are dropped: they were built on the old one.
    pub(crate) fn set_natural(&mut self, natural: NaturalBack) {
        self.counts = natural.counts(self.height);
        self.natural = natural;
        self.chunks.clear();
    }

    /// The natural back wall (columns).
    pub fn natural(&self) -> &NaturalBack {
        &self.natural
    }

    /// The byte at pixel (x, y), x wrapped. Stored chunk if any, else the natural one.
    pub(crate) fn get(&self, x: usize, y: i64) -> u8 {
        let (cx, cy) = (x as i64 / CHUNK as i64, y.div_euclid(CHUNK as i64));
        match self.chunks.get(&(cy, cx)) {
            Some(c) => c.cells[local(x as i64, y)],
            None => self.natural.at(x, y),
        }
    }

    /// Write the byte at pixel (x, y), x wrapped; the byte that was there before.
    pub(crate) fn swap(&mut self, x: usize, y: i64, cell: u8) -> u8 {
        let (cx, cy) = (x as i64 / CHUNK as i64, y.div_euclid(CHUNK as i64));
        let old = self.get(x, y);
        if old == cell {
            return old;
        }
        let chunk = self.store(cx, cy);
        chunk.cells[local(x as i64, y)] = cell;
        chunk.version = chunk.version.wrapping_add(1);
        self.count_change(old, cell);
        old
    }

    /// The stored chunk (cx, cy), storing it from the natural back wall first if needed.
    fn store(&mut self, cx: i64, cy: i64) -> &mut BackChunk {
        let natural = &self.natural;
        self.chunks.entry((cy, cx)).or_insert_with(|| BackChunk {
            cells: natural_chunk(natural, cx, cy).into_boxed_slice(),
            version: 0,
        })
    }

    /// Keep the counts right after one byte changed. Air (id 0, "nothing behind") isn't counted: it isn't matter.
    fn count_change(&mut self, old: u8, new: u8) {
        let (a, b) = ((old & ID_MASK) as usize, (new & ID_MASK) as usize);
        if a != b {
            if a != 0 {
                self.counts[a] -= 1;
            }
            if b != 0 {
                self.counts[b] += 1;
            }
        }
    }

    /// The change counter of chunk (cx, cy): 0 while it reads as the natural back wall and was never written.
    pub(crate) fn version(&self, cx: i64, cy: i64) -> u32 {
        self.chunks.get(&(cy, cx)).map_or(0, |c| c.version)
    }

    /// The stored bytes of chunk (cx, cy), if it has been stored.
    pub(crate) fn stored(&self, cx: i64, cy: i64) -> Option<&[u8]> {
        self.chunks.get(&(cy, cx)).map(|c| &c.cells[..])
    }

    /// All 4,096 bytes of chunk (cx, cy): the stored ones, or the natural back wall.
    pub(crate) fn chunk_cells(&self, cx: i64, cy: i64) -> Vec<u8> {
        match self.chunks.get(&(cy, cx)) {
            Some(c) => c.cells.to_vec(),
            None => natural_chunk(&self.natural, cx, cy),
        }
    }

    /// Replace all of chunk (cx, cy) (from a save or the server). True if anything differed.
    pub(crate) fn set_chunk(&mut self, cx: i64, cy: i64, cells: &[u8]) -> bool {
        let now = self.chunk_cells(cx, cy);
        if now == cells {
            return false;
        }
        for (&a, &b) in now.iter().zip(cells) {
            self.count_change(a, b);
        }
        let chunk = self.store(cx, cy);
        chunk.cells.copy_from_slice(cells);
        chunk.version = chunk.version.wrapping_add(1);
        true
    }

    /// Every stored chunk as (cx, cy, bytes), top row first, then left to right.
    pub(crate) fn stored_chunks(&self) -> impl Iterator<Item = (i64, i64, &[u8])> + '_ {
        self.chunks
            .iter()
            .map(|(&(cy, cx), c)| (cx, cy, &c.cells[..]))
    }

    /// The stored chunks that differ from the natural back wall (what a save keeps and the fingerprint hashes).
    pub(crate) fn changed_chunks(&self) -> impl Iterator<Item = (i64, i64, &[u8])> + '_ {
        self.stored_chunks()
            .filter(|(cx, cy, cells)| *cells != natural_chunk(&self.natural, *cx, *cy).as_slice())
    }

    /// Back-wall pixels per material id (index = id; flags ignored). Free: kept up to date.
    pub(crate) fn counts(&self) -> [u64; 64] {
        self.counts
    }

    /// The same numbers found the slow way (natural columns plus a scan of the stored chunks): the check.
    pub(crate) fn count_slow(&self) -> [u64; 64] {
        let mut out = self.natural.counts(self.height);
        for (&(cy, cx), c) in &self.chunks {
            let natural = natural_chunk(&self.natural, cx, cy);
            for (&n, &s) in natural.iter().zip(c.cells.iter()) {
                let (a, b) = ((n & ID_MASK) as usize, (s & ID_MASK) as usize);
                if a != b {
                    if a != 0 {
                        out[a] -= 1;
                    }
                    if b != 0 {
                        out[b] += 1;
                    }
                }
            }
        }
        out
    }
}

/// Index of pixel (x, y) inside its chunk.
fn local(x: i64, y: i64) -> usize {
    (y.rem_euclid(CHUNK as i64) as usize) * CHUNK + x.rem_euclid(CHUNK as i64) as usize
}

/// The natural back wall of chunk (cx, cy) as 4,096 bytes.
fn natural_chunk(natural: &NaturalBack, cx: i64, cy: i64) -> Vec<u8> {
    let mut out = vec![0u8; CHUNK * CHUNK];
    if natural.top.is_empty() {
        return out;
    }
    for ly in 0..CHUNK {
        let y = cy * CHUNK as i64 + ly as i64;
        for lx in 0..CHUNK {
            let x = (cx * CHUNK as i64) as usize + lx;
            out[ly * CHUNK + lx] = natural.at(x, y);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2-column natural back wall: ground from row 10, dirt to 20, stone to 30, bedrock below.
    fn natural() -> NaturalBack {
        NaturalBack {
            top: vec![10; 128],
            dirt_end: vec![20; 128],
            bedrock_top: vec![30; 128],
        }
    }

    #[test]
    fn the_natural_back_wall_is_dirt_then_stone_then_bedrock_and_nothing_above() {
        let n = natural();
        assert_eq!(n.at(3, 9), 0);
        assert_eq!(n.at(3, 10), Material::Dirt as u8);
        assert_eq!(n.at(3, 20), Material::Stone as u8);
        assert_eq!(n.at(3, 30), Material::Bedrock as u8);
        assert_eq!(NaturalBack::default().at(3, 50), 0, "no natural back wall");
    }

    #[test]
    fn writing_stores_one_chunk_and_the_counts_follow() {
        let mut b = Background::empty(64);
        b.set_natural(natural());
        let before = b.counts();
        assert_eq!(before, b.count_slow());
        assert_eq!(b.version(0, 0), 0);
        assert_eq!(b.swap(5, 12, 0), Material::Dirt as u8, "mined");
        assert_eq!(b.get(5, 12), 0);
        assert_eq!(b.version(0, 0), 1);
        assert_eq!(b.stored_chunks().count(), 1);
        assert_eq!(b.counts(), b.count_slow());
        assert_eq!(b.counts()[Material::Dirt as usize], before[2] - 1);
        b.swap(5, 12, Material::Dirt as u8); // put back: same as natural again
        assert_eq!(b.changed_chunks().count(), 0, "stored but unchanged");
        assert_eq!(b.counts(), before);
    }

    #[test]
    fn built_is_a_flag_beside_the_material() {
        let stone_built = Material::Stone as u8 | BUILT;
        assert!(is_built(stone_built));
        assert!(!is_built(Material::Stone as u8));
        assert!(!is_built(BUILT), "nothing with the flag is still nothing");
    }

    #[test]
    fn a_whole_chunk_replaces_and_counts() {
        let mut b = Background::empty(64);
        b.set_natural(natural());
        let cells = vec![Material::Stone as u8 | BUILT; CHUNK * CHUNK];
        assert!(b.set_chunk(1, 0, &cells));
        assert!(!b.set_chunk(1, 0, &cells), "the same again: no change");
        assert_eq!(b.counts(), b.count_slow());
        assert_eq!(b.chunk_cells(1, 0), cells);
    }
}
