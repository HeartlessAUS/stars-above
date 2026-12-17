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
//! **The sky band** (Spike 1 M0, part C3; V-0012 #3). The pieces' mask is made [`PixelMask::with_sky`]: it also has
//! chunk rows ABOVE the world's top edge (y < 0), as many as the world has, so a ship flying up there is still solid
//! to particles and players (before M0 the mask dropped every pixel above row 0, and they passed through). Chunks up
//! there have negative row numbers. A plain [`PixelMask::new`] (the searches' "seen" sets, the fading crumbs) has no
//! band: nothing in the sky ever needs one, and it keeps those small.
//!
//! ```text
//!   row  -chunks_y ┐
//!        …         ├ sky band (with_sky only)
//!   row  -1        ┘
//!   ─────────────── y = 0, the world's top edge
//!   row  0 … chunks_y − 1   the world
//! ```

use sa_world::{CHUNK, CHUNK_PX, WorldSize};

/// A set of world pixels (x wraps round the planet), one bit each, stored per chunk.
#[derive(Clone, Debug)]
pub struct PixelMask {
    chunks_x: i64,
    chunks_y: i64,
    /// Chunk rows kept above the world's top edge (0, or `chunks_y` for [`PixelMask::with_sky`]).
    sky_rows: i64,
    width: i64,
    /// Per chunk (index = (cy + sky_rows) × chunks_x + cx): 0 = no pixels here, k = `bits[k − 1]`.
    slot: Vec<u32>,
    /// One 64 × 64 bit picture per chunk that holds any pixel: row ly is `bits[..][ly]`, bit lx is column lx.
    bits: Vec<[u64; CHUNK]>,
    /// The chunk index of each entry in `bits` (to clear `slot` quickly).
    owners: Vec<usize>,
    /// How many pixels are set.
    count: usize,
}

impl PixelMask {
    /// An empty mask for a world this size (inside the world only).
    pub fn new(size: WorldSize) -> PixelMask {
        PixelMask::with_rows_above(size, 0)
    }

    /// An empty mask for a world this size that also holds a sky band as tall as the world, above its top edge (the
    /// pieces' mask; see the file header).
    pub fn with_sky(size: WorldSize) -> PixelMask {
        PixelMask::with_rows_above(size, size.chunks_y as i64)
    }

    fn with_rows_above(size: WorldSize, sky_rows: i64) -> PixelMask {
        let rows = size.chunks_y as i64 + sky_rows;
        PixelMask {
            chunks_x: size.chunks_x as i64,
            chunks_y: size.chunks_y as i64,
            sky_rows,
            width: size.width_px(),
            slot: vec![0; (size.chunks_x as i64 * rows) as usize],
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
        for &i in &self.owners {
            self.slot[i] = 0;
        }
        self.bits.clear();
        self.owners.clear();
        self.count = 0;
    }

    /// The chunk index and the bit position of pixel (x, y); None below the world, or above it (above the sky band,
    /// for a mask that has one). WHY `div_euclid`/`rem_euclid`: they round DOWN for negative y (row −1 is the sky
    /// chunk's bottom row), and for 64 they're a shift and a mask, as cheap as before.
    fn locate(&self, x: i64, y: i64) -> Option<(usize, usize, usize)> {
        let row = y.div_euclid(CHUNK_PX) + self.sky_rows;
        if row < 0 || row >= self.chunks_y + self.sky_rows {
            return None;
        }
        let x = x.rem_euclid(self.width);
        let i = (row * self.chunks_x + x / CHUNK_PX) as usize;
        Some((i, (x % CHUNK_PX) as usize, y.rem_euclid(CHUNK_PX) as usize))
    }

    /// Add pixel (x, y). Outside the world vertically (and outside the sky band, if any) it's ignored.
    pub fn insert(&mut self, x: i64, y: i64) {
        let Some((i, lx, ly)) = self.locate(x, y) else {
            return;
        };
        if self.slot[i] == 0 {
            self.bits.push([0; CHUNK]);
            self.owners.push(i);
            self.slot[i] = self.bits.len() as u32;
        }
        let row = &mut self.bits[self.slot[i] as usize - 1][ly];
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
            Some((i, lx, ly)) => {
                let s = self.slot[i];
                s != 0 && self.bits[s as usize - 1][ly] & (1 << lx) != 0
            }
            None => false,
        }
    }

    /// Take pixel (x, y) out of the mask (nothing happens if it isn't in it). The chunk's memory is kept until the
    /// next [`PixelMask::clear`]. (M4 slice 3: the simulation's "mining crumbs that may fade" set moves pixels in and
    /// out one at a time.)
    pub fn remove(&mut self, x: i64, y: i64) {
        let Some((i, lx, ly)) = self.locate(x, y) else {
            return;
        };
        let s = self.slot[i];
        if s == 0 {
            return;
        }
        let row = &mut self.bits[s as usize - 1][ly];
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

    /// Every chunk (cx, cy) that holds at least one pixel of the mask (cy < 0: in the sky band).
    pub fn chunks(&self) -> Vec<(i64, i64)> {
        let mut out: Vec<(i64, i64)> = self.owners.iter().map(|&i| self.chunk_at(i)).collect();
        out.sort();
        out
    }

    /// Chunk (cx, cy) of slot index `i` (cy < 0 in the sky band).
    fn chunk_at(&self, i: usize) -> (i64, i64) {
        (
            i as i64 % self.chunks_x,
            i as i64 / self.chunks_x - self.sky_rows,
        )
    }

    /// Every pixel in the mask (x wrapped into the strip), chunk by chunk in chunk order (the sky band first, top
    /// down), row by row (so the same mask always gives the same list; M6 saves the simulation's fading crumbs this
    /// way).
    pub fn pixels(&self) -> Vec<(i64, i64)> {
        let mut order: Vec<(usize, usize)> = (self.owners.iter().enumerate())
            .map(|(k, &i)| (i, k))
            .collect();
        order.sort();
        let mut out = Vec::with_capacity(self.count);
        for (i, k) in order {
            let (cx, cy) = self.chunk_at(i);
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
        m.insert(3, -4); // above the world: ignored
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

    /// Spike 1 M0 (C3, V-0012 #3): a mask made [`PixelMask::with_sky`] also holds pixels in a band ABOVE the world's
    /// top edge (as tall as the world), so ships up there are solid to particles and players. Rows above the band, and
    /// any row in a plain mask, are still ignored. Chunks above the top edge have negative row numbers.
    #[test]
    fn a_sky_mask_holds_pixels_above_the_top_edge() {
        let mut plain = PixelMask::new(size());
        plain.insert(3, -4);
        assert!(plain.is_empty(), "a plain mask ignores the sky, as before");

        let mut m = PixelMask::with_sky(size());
        m.insert(3, -4);
        m.insert(-1, -128); // the top row of the band (2 chunk rows = 128 px), x wraps to 255
        m.insert(3, -129); // above the band: ignored
        m.insert(9, 100); // inside the world, as before
        m.insert(9, 128); // below the floor: ignored
        assert_eq!(m.len(), 3);
        assert!(m.contains(3, -4) && m.contains(255, -128) && m.contains(9, 100));
        assert!(!m.contains(3, -3) && !m.contains(3, -129));
        assert!(
            m.any_in(0, -10, 8, 0) && !m.any_in(0, 0, 8, 10),
            "a rectangle crossing the top edge"
        );
        assert_eq!(m.chunks(), vec![(0, -1), (0, 1), (3, -2)]);
        assert_eq!(m.pixels(), vec![(255, -128), (3, -4), (9, 100)]);
        m.remove(3, -4);
        assert!(!m.contains(3, -4) && m.len() == 2);
        m.clear();
        assert!(m.is_empty() && !m.contains(255, -128));
    }
}
