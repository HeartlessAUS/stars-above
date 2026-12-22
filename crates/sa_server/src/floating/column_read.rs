//! # Reading one world column fast (fix run 13, item A)
//!
//! **What it's for.** The sea-top scan (`floating/beside_ceiling.rs` `column_top_open`) reads a column of the world
//! from 256 px above a body's bottom row down to the sea: about 200 rows of air in every sampled column, 32 columns
//! round every floating body and 16 round every player, each tick. Read one pixel at a time
//! (`World::get_cell` + `PixelMask::contains`), every pixel finds its chunk again (a wrap, a division, a look-up),
//! and that look-up was most of the harbour's floating work (~0.3 ms of ~0.75 ms a tick, measured).
//!
//! [`ColumnRead`] finds the column's chunk once per 64 rows and then reads plain arrays:
//!
//! ```text
//!   row y ──► chunk row cy = y ÷ 64 ── same as last time? ── yes ──► cells[ly × 64 + lx], mask row ly bit lx
//!                                    └─ no: fetch the chunk's bytes (World::chunk_cells) and its mask picture
//!                                          (PixelMask::chunk_bits) once, for the next 64 rows
//! ```
//!
//! WHY it gives exactly the same answers as the pixel-by-pixel read: it reads the same bytes. The only cases that
//! aren't a stored chunk are spelt out the way `World::get_cell` answers them: above the sky's ceiling is air,
//! below the planet's bottom is bedrock. A unit test below compares every pixel of a messy test world both ways.

use sa_sim::PixelMask;
use sa_world::{CHUNK, CHUNK_PX, Material, World};

/// One world column (`x`) read top to bottom or bottom to top, a chunk at a time (see the file header).
pub(crate) struct ColumnRead<'a> {
    world: &'a World,
    mask: &'a PixelMask,
    /// The column as given (the mask wraps it itself).
    x: i64,
    /// The column's chunk (x wrapped into the strip, ÷ 64) and its place inside the chunk.
    cx: i64,
    lx: usize,
    /// The chunk row the two fields below belong to (None: nothing fetched yet).
    cy: Option<i64>,
    /// That chunk's bytes (empty: outside the world, above the ceiling or below the bottom).
    cells: &'a [u8],
    /// That chunk's mask picture (None: no piece pixel in it).
    bits: Option<&'a [u64; CHUNK]>,
}

impl<'a> ColumnRead<'a> {
    /// A reader for column `x` (any x: it wraps round the planet like every other read).
    pub(crate) fn new(world: &'a World, mask: &'a PixelMask, x: i64) -> ColumnRead<'a> {
        let wx = x.rem_euclid(world.size().width_px());
        ColumnRead {
            world,
            mask,
            x,
            cx: wx / CHUNK_PX,
            lx: (wx % CHUNK_PX) as usize,
            cy: None,
            cells: &[],
            bits: None,
        }
    }

    /// The pixel at row `y`: its byte (what `World::get_cell` gives) and whether a piece covers it (what
    /// `PixelMask::contains` gives).
    pub(crate) fn at(&mut self, y: i64) -> (u8, bool) {
        let cy = y.div_euclid(CHUNK_PX);
        if self.cy != Some(cy) {
            self.fetch(cy, y);
        }
        let ly = y.rem_euclid(CHUNK_PX) as usize;
        let cell = match self.cells.get(ly * CHUNK + self.lx) {
            Some(&c) => c,
            // WHY: `World::get_cell` reads air above the sky's ceiling and bedrock below the planet's bottom.
            None if cy < 0 => Material::Air as u8,
            None => Material::Bedrock as u8,
        };
        let masked = self.bits.is_some_and(|b| b[ly] >> self.lx & 1 != 0);
        (cell, masked)
    }

    /// Water (by `lut`) not covered by a piece at row `y`? The scan's "wet".
    pub(crate) fn wet(&mut self, lut: &sa_sim::water::LiquidLut, y: i64) -> bool {
        let (cell, masked) = self.at(y);
        lut[cell as usize] && !masked
    }

    /// Open air (no world pixel, no piece) at row `y`? The scan's "air".
    pub(crate) fn air(&mut self, y: i64) -> bool {
        let (cell, masked) = self.at(y);
        cell == 0 && !masked
    }

    /// Fetch chunk row `cy`'s bytes and mask picture for this column (`y` is any row inside it).
    fn fetch(&mut self, cy: i64, y: i64) {
        self.cy = Some(cy);
        self.cells = self.world.chunk_cells(self.cx, cy);
        self.bits = self.mask.chunk_bits(self.x, y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::flat_world;
    use sa_world::SKY_ROWS;

    /// Every pixel read through [`ColumnRead`] is exactly `World::get_cell` + `PixelMask::contains`: planet, stored
    /// and unstored sky chunks, the sky's ceiling, below the planet's bottom, columns past both ends of the strip, and
    /// piece pixels in the planet and in the sky, read downwards and upwards.
    #[test]
    fn the_column_read_matches_the_pixel_read() {
        let mut w = flat_world();
        let width = w.size().width_px();
        let mut mask = PixelMask::new(w.size());
        for x in (0..width).step_by(3) {
            w.set(x, -10 - x % 90, Material::Water); // sky chunks get stored
            w.set(x, 100 + x % 70, Material::Sand);
            mask.insert(x, 60 + x % 50);
            mask.insert(x + 1, -70 - x % 30);
        }
        let ceiling = -SKY_ROWS * CHUNK_PX;
        let rows: Vec<i64> = ((ceiling - 130)..(ceiling + 130))
            .chain(-300..(w.size().height_px() + 130))
            .collect();
        let mut seen = 0;
        for x in [
            -width - 5,
            -1,
            0,
            1,
            63,
            64,
            65,
            200,
            301,
            width - 1,
            width,
            width + 66,
        ] {
            for reverse in [false, true] {
                let mut col = ColumnRead::new(&w, &mask, x);
                let order: Box<dyn Iterator<Item = &i64>> = if reverse {
                    Box::new(rows.iter().rev())
                } else {
                    Box::new(rows.iter())
                };
                for &y in order {
                    let want = (w.get_cell(x, y), mask.contains(x, y));
                    assert_eq!(col.at(y), want, "column {x}, row {y}");
                    seen += (want.0 != 0) as u32 + want.1 as u32;
                }
            }
        }
        assert!(seen > 1000, "the test world has things in it ({seen})");
    }
}
