//! # Piece footprints for the pixel simulation (M4 slice 2)
//!
//! **What it's for.** A falling piece (a Rapier body, see `sa_server/src/physics.rs`) is never written into the
//! world's pixels while it moves (that left holes in other falling-sand games). Instead, each tick the server works
//! out which world pixels the piece covers (its **footprint**) and hands them to the simulation in a [`PixelMask`].
//! The simulation treats those pixels as solid: sand rests on a piece, water flows round it, neither ever moves into
//! it. Players' movement uses the same mask, so you can stand on a piece.
//!
//! **How it's stored.** One bit per pixel, kept only for the chunks a footprint touches (64 × 64 bits = 512 bytes a
//! chunk), found through a per-chunk slot number. Looking a pixel up is two array reads, so the simulation can ask for
//! every pixel it moves without slowing down; an empty mask is one check.
//!
//! **The sky** (Spike 1 bridge K5, G-0025; replaces M0's sky band). Since the bridge the sky above the planet strip is
//! stored world, so every mask holds pixels up there too, with no height limit: the planet's chunks are found through
//! a dense slot list as before; a sky chunk (y < 0, negative row numbers) through a small map, filled only when a
//! pixel up there goes in. So a ship anywhere in the sky is solid to particles and players, a search's "seen" set can
//! follow a particle into the sky, and an empty sky costs nothing. (M0's sky band was a dense band as tall as the
//! world, 2,048 px above y = 0 on the real planet; above it particles and players went through ships.)
//!
//! ```text
//!   sky:    (cy, cx) → slot, a map (only the chunks that hold a pixel)      rows −1, −2, … no limit
//!   ─────── y = 0, the old top edge
//!   planet: chunk index → slot, a dense list (as before)                     rows 0 … chunks_y − 1
//! ```

use sa_world::{CHUNK, CHUNK_PX, WorldSize};
use std::collections::BTreeMap;

/// Which chunk one entry of `bits` belongs to (so [`PixelMask::clear`] can empty the lookups quickly).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    /// A planet chunk, by its index (cy × chunks_x + cx).
    Planet(usize),
    /// A sky chunk, by (cy, cx) (cy < 0).
    Sky(i64, i64),
}

/// A set of world pixels (x wraps round the planet), one bit each, stored per chunk.
#[derive(Clone, Debug)]
pub struct PixelMask {
    chunks_x: i64,
    chunks_y: i64,
    width: i64,
    /// Per planet chunk (index = cy × chunks_x + cx): 0 = no pixels here, k = `bits[k − 1]`.
    slot: Vec<u32>,
    /// Per sky chunk that holds a pixel: (cy, cx) → k, as `slot` would hold it.
    sky: BTreeMap<(i64, i64), u32>,
    /// One 64 × 64 bit picture per chunk that holds any pixel: row ly is `bits[..][ly]`, bit lx is column lx.
    bits: Vec<[u64; CHUNK]>,
    /// The chunk of each entry in `bits`.
    owners: Vec<Owner>,
    /// How many pixels are set.
    count: usize,
}

impl PixelMask {
    /// An empty mask for a world this size: the planet strip and the sky above it (see the file header).
    pub fn new(size: WorldSize) -> PixelMask {
        PixelMask {
            chunks_x: size.chunks_x as i64,
            chunks_y: size.chunks_y as i64,
            width: size.width_px(),
            slot: vec![0; (size.chunks_x * size.chunks_y) as usize],
            sky: BTreeMap::new(),
            bits: Vec::new(),
            owners: Vec::new(),
            count: 0,
        }
    }

    /// No pixels at all? (The common case: then every lookup is this one check.)
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// How many pixels are in the mask.
    pub fn len(&self) -> usize {
        self.count
    }

    /// Remove every pixel (keeps the memory for the next tick).
    pub fn clear(&mut self) {
        for o in &self.owners {
            if let Owner::Planet(i) = *o {
                self.slot[i] = 0;
            }
        }
        self.sky.clear();
        self.bits.clear();
        self.owners.clear();
        self.count = 0;
    }

    /// The chunk and the bit position of pixel (x, y); None below the world. WHY `div_euclid`/`rem_euclid`: they
    /// round DOWN for negative y (row −1 is the sky chunk's bottom row), and for 64 they're a shift and a mask.
    fn locate(&self, x: i64, y: i64) -> Option<(Owner, usize, usize)> {
        let row = y.div_euclid(CHUNK_PX);
        if row >= self.chunks_y {
            return None;
        }
        let x = x.rem_euclid(self.width);
        let (cx, lx, ly) = (
            x / CHUNK_PX,
            (x % CHUNK_PX) as usize,
            y.rem_euclid(CHUNK_PX) as usize,
        );
        let owner = if row < 0 {
            Owner::Sky(row, cx)
        } else {
            Owner::Planet((row * self.chunks_x + cx) as usize)
        };
        Some((owner, lx, ly))
    }

    /// The entry of chunk `o` in `bits`, counted from 1 (0 = it has none yet).
    fn entry(&self, o: Owner) -> u32 {
        match o {
            Owner::Planet(i) => self.slot[i],
            Owner::Sky(cy, cx) => self.sky.get(&(cy, cx)).copied().unwrap_or(0),
        }
    }

    /// Add pixel (x, y). Below the world it's ignored.
    pub fn insert(&mut self, x: i64, y: i64) {
        let Some((o, lx, ly)) = self.locate(x, y) else {
            return;
        };
        let mut k = self.entry(o);
        if k == 0 {
            self.bits.push([0; CHUNK]);
            self.owners.push(o);
            k = self.bits.len() as u32;
            match o {
                Owner::Planet(i) => self.slot[i] = k,
                Owner::Sky(cy, cx) => {
                    self.sky.insert((cy, cx), k);
                }
            }
        }
        let row = &mut self.bits[k as usize - 1][ly];
        if *row & (1 << lx) == 0 {
            *row |= 1 << lx;
            self.count += 1;
        }
    }

    /// Is pixel (x, y) in the mask? (x wraps.)
    pub fn contains(&self, x: i64, y: i64) -> bool {
        if self.count == 0 {
            return false;
        }
        match self.locate(x, y) {
            Some((o, lx, ly)) => {
                let k = self.entry(o);
                k != 0 && self.bits[k as usize - 1][ly] & (1 << lx) != 0
            }
            None => false,
        }
    }

    /// Take pixel (x, y) out of the mask (nothing happens if it isn't in it). The chunk's memory is kept until the
    /// next [`PixelMask::clear`]. (M4 slice 3: the simulation's "mining crumbs that may fade" set moves pixels in and
    /// out one at a time.)
    pub fn remove(&mut self, x: i64, y: i64) {
        let Some((o, lx, ly)) = self.locate(x, y) else {
            return;
        };
        let k = self.entry(o);
        if k == 0 {
            return;
        }
        let row = &mut self.bits[k as usize - 1][ly];
        if *row & (1 << lx) != 0 {
            *row &= !(1 << lx);
            self.count -= 1;
        }
    }

    /// Is any pixel of the rectangle x0..x1, y0..y1 (ends excluded; x wraps) in the mask?
    pub fn any_in(&self, x0: i64, y0: i64, x1: i64, y1: i64) -> bool {
        if self.count == 0 {
            return false;
        }
        (y0..y1).any(|y| (x0..x1).any(|x| self.contains(x, y)))
    }

    /// One chunk row's 64 bits at once: bit lx is pixel (x0 + lx, y), where `x0` is a chunk's left edge (a multiple
    /// of 64). 0 if none of them is in the mask. Spike 1 M3 run 5b: the simulation asks this once per row instead of
    /// 64 times per pixel ([`PixelMask::contains`]), to skip rows of still water (`motion.rs`).
    pub fn row_bits(&self, x0: i64, y: i64) -> u64 {
        if self.count == 0 {
            return 0;
        }
        match self.locate(x0, y) {
            Some((o, _, ly)) => match self.entry(o) {
                0 => 0,
                k => self.bits[k as usize - 1][ly],
            },
            None => 0,
        }
    }

    /// Fix run 13: the whole 64 × 64 bit picture of the chunk holding pixel (x, y) (row ly is `[ly]`, bit lx is column
    /// lx), or None when that chunk holds no pixel of the mask (or (x, y) is below the world). Lets a column read
    /// (`sa_server` `floating/column_read.rs`) find the chunk once per 64 rows instead of once per pixel; bit for bit
    /// the same answers as [`PixelMask::contains`].
    pub fn chunk_bits(&self, x: i64, y: i64) -> Option<&[u64; CHUNK]> {
        if self.count == 0 {
            return None;
        }
        let (o, _, _) = self.locate(x, y)?;
        match self.entry(o) {
            0 => None,
            k => Some(&self.bits[k as usize - 1]),
        }
    }

    /// Every chunk (cx, cy) that holds at least one pixel of the mask (cy < 0: in the sky), sorted by (cx, cy).
    pub fn chunks(&self) -> Vec<(i64, i64)> {
        let mut out: Vec<(i64, i64)> = self.owners.iter().map(|&o| self.chunk_at(o)).collect();
        out.sort();
        out
    }

    /// Chunk (cx, cy) of owner `o`.
    fn chunk_at(&self, o: Owner) -> (i64, i64) {
        match o {
            Owner::Planet(i) => (i as i64 % self.chunks_x, i as i64 / self.chunks_x),
            Owner::Sky(cy, cx) => (cx, cy),
        }
    }

    /// Every pixel in the mask (x wrapped into the strip), chunk by chunk, top row first, then left to right (so the
    /// sky comes before the planet, as M0's band did), row by row within a chunk. So the same mask always gives the
    /// same list (M6 saves the simulation's fading crumbs this way).
    pub fn pixels(&self) -> Vec<(i64, i64)> {
        let mut order: Vec<((i64, i64), usize)> = (self.owners.iter().enumerate())
            .map(|(k, &o)| {
                let (cx, cy) = self.chunk_at(o);
                ((cy, cx), k)
            })
            .collect();
        order.sort();
        let mut out = Vec::with_capacity(self.count);
        for ((cy, cx), k) in order {
            for (ly, row) in self.bits[k].iter().enumerate() {
                let mut bits = *row;
                while bits != 0 {
                    let lx = bits.trailing_zeros() as i64;
                    bits &= bits - 1;
                    out.push((cx * CHUNK_PX + lx, cy * CHUNK_PX + ly as i64));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size() -> WorldSize {
        WorldSize {
            chunks_x: 4,
            chunks_y: 2,
        }
    }

    #[test]
    fn pixels_go_in_and_come_out_and_x_wraps() {
        let mut m = PixelMask::new(size());
        assert!(m.is_empty() && !m.contains(5, 5));
        m.insert(5, 5);
        m.insert(5, 5); // twice counts once
        m.insert(-1, 70); // wraps to x 255
        m.insert(9, 128); // below the floor: ignored
        assert_eq!(m.len(), 2);
        assert!(m.contains(5, 5) && m.contains(255, 70) && m.contains(-1, 70));
        assert!(!m.contains(6, 5));
        assert!(m.any_in(0, 0, 10, 10) && !m.any_in(10, 10, 20, 20));
        assert_eq!(m.chunks(), vec![(0, 0), (3, 1)]);
        assert_eq!(
            m.pixels(),
            vec![(5, 5), (255, 70)],
            "every pixel, x wrapped"
        );
        m.remove(5, 5);
        m.remove(5, 5); // twice takes it out once
        m.remove(9, 9); // never in: nothing happens
        assert_eq!(m.len(), 1);
        assert!(!m.contains(5, 5) && m.contains(255, 70));
        m.insert(5, 5);
        m.clear();
        assert!(m.is_empty() && !m.contains(5, 5) && m.chunks().is_empty());
    }

    /// Spike 1 bridge K5 (rewrites M0's `a_sky_mask_holds_pixels_above_the_top_edge`): every mask holds pixels in the
    /// sky, with no height limit (M0's band stopped as many rows up as the world has: 2 chunk rows here, 2,048 px on
    /// the real planet); `pixels` lists top row first, so the sky comes before the planet; clearing empties the sky
    /// part too.
    #[test]
    fn a_mask_holds_sky_pixels_with_no_height_limit() {
        let mut m = PixelMask::new(size());
        m.insert(3, -4);
        m.insert(-1, -128); // x wraps to 255
        m.insert(3, -100_000); // far above M0's band: kept now
        m.insert(9, 100); // on the planet, as before
        m.insert(9, 128); // below the floor: ignored
        assert_eq!(m.len(), 4);
        assert!(m.contains(3, -4) && m.contains(255, -128) && m.contains(3, -100_000));
        assert!(!m.contains(3, -3) && !m.contains(3, -129) && m.contains(9, 100));
        assert!(
            m.any_in(0, -10, 8, 0) && !m.any_in(0, 0, 8, 10),
            "a rectangle crossing y = 0"
        );
        assert_eq!(m.chunks(), vec![(0, -1563), (0, -1), (0, 1), (3, -2)]);
        assert_eq!(
            m.pixels(),
            vec![(3, -100_000), (255, -128), (3, -4), (9, 100)]
        );
        m.remove(3, -4);
        assert!(!m.contains(3, -4) && m.len() == 3);
        m.clear();
        assert!(m.is_empty() && !m.contains(255, -128) && !m.contains(3, -100_000));
        m.insert(3, -100_000);
        assert_eq!(
            m.chunks(),
            vec![(0, -1563)],
            "a cleared mask starts again cleanly"
        );
    }
}
