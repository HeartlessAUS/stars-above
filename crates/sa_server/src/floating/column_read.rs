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

    /// M3 close-out (P1 speed): the first row from `from` (included) down to `end` (excluded) that ISN'T open air,
    /// or None if they all are. The same answer as asking [`ColumnRead::air`] row by row (the test below compares
    /// them), but each chunk's 64 rows are read in one tight loop over its bytes and mask picture: the sea-top scan
    /// walks ~200 rows of air in every column it samples, tens of columns a tick.
    pub(crate) fn first_not_air(&mut self, from: i64, end: i64) -> Option<i64> {
        let mut y = from;
        while y < end {
            let cy = y.div_euclid(CHUNK_PX);
            if self.cy != Some(cy) {
                self.fetch(cy, y);
            }
            let stop = ((cy + 1) * CHUNK_PX).min(end); // this chunk's rows still to read
            if self.cells.is_empty() && cy >= 0 {
                return Some(y); // below the planet's bottom: bedrock, never air
            }
            for row in y..stop {
                let ly = row.rem_euclid(CHUNK_PX) as usize;
                // An empty slice here is above the sky's ceiling: air, so only a piece pixel can stop the scan.
                let cell = self.cells.get(ly * CHUNK + self.lx).copied().unwrap_or(0);
                let masked = self.bits.is_some_and(|b| b[ly] >> self.lx & 1 != 0);
                if cell != 0 || masked {
                    return Some(row);
                }
            }
            y = stop;
        }
        None
    }

    /// Fetch chunk row `cy`'s bytes and mask picture for this column (`y` is any row inside it).
    fn fetch(&mut self, cy: i64, y: i64) {
        self.cy = Some(cy);
        self.cells = self.world.chunk_cells(self.cx, cy);
        self.bits = self.mask.chunk_bits(self.x, y);
    }
}

/// M3 close-out (P1 speed): reads world pixels one at a time like `World::get_cell`, but remembers the last chunk,
/// so a walk over a body's footprint (mostly inside one or two chunks) skips the chunk look-up for nearly every
/// pixel. The depth watch reads 4 neighbours of each of a boat's ~3,000 footprint pixels every tick.
///
/// WHY it gives exactly `World::get_cell`'s answer: the same bytes (`World::chunk_cells`), and the cases that aren't
/// a stored chunk spelt out the same way (above the sky's ceiling: air; below the planet's bottom: bedrock). The
/// test below compares every pixel of a messy world both ways.
pub(crate) struct CellCursor<'a> {
    world: &'a World,
    width: i64,
    /// The chunk (column wrapped, row) `cells` belongs to.
    at: Option<(i64, i64)>,
    cells: &'a [u8],
}

impl<'a> CellCursor<'a> {
    /// A cursor over `world` (nothing fetched yet).
    pub(crate) fn new(world: &'a World) -> CellCursor<'a> {
        CellCursor {
            world,
            width: world.size().width_px(),
            at: None,
            cells: &[],
        }
    }

    /// The byte at world pixel (x, y), as `World::get_cell` gives it (any x: it wraps).
    pub(crate) fn get(&mut self, x: i64, y: i64) -> u8 {
        let wx = wrap(x, self.width);
        let (cx, cy) = (wx / CHUNK_PX, y.div_euclid(CHUNK_PX));
        if self.at != Some((cx, cy)) {
            self.at = Some((cx, cy));
            self.cells = self.world.chunk_cells(cx, cy);
        }
        let (lx, ly) = ((wx % CHUNK_PX) as usize, y.rem_euclid(CHUNK_PX) as usize);
        match self.cells.get(ly * CHUNK + lx) {
            Some(&c) => c,
            None if cy < 0 => Material::Air as u8,
            None => Material::Bedrock as u8,
        }
    }
}

/// M3 close-out (P1 speed): `PixelMask::contains` one pixel at a time, remembering the last chunk's picture (see
/// [`CellCursor`]; the same bits, so the same answers; tested below).
pub(crate) struct MaskCursor<'a> {
    mask: &'a PixelMask,
    width: i64,
    at: Option<(i64, i64)>,
    bits: Option<&'a [u64; CHUNK]>,
}

impl<'a> MaskCursor<'a> {
    /// A cursor over `mask` for a world `width` px round.
    pub(crate) fn new(mask: &'a PixelMask, width: i64) -> MaskCursor<'a> {
        MaskCursor {
            mask,
            width,
            at: None,
            bits: None,
        }
    }

    /// Is world pixel (x, y) a piece's (what `PixelMask::contains` says; any x: it wraps)?
    pub(crate) fn contains(&mut self, x: i64, y: i64) -> bool {
        let wx = wrap(x, self.width);
        let (cx, cy) = (wx / CHUNK_PX, y.div_euclid(CHUNK_PX));
        if self.at != Some((cx, cy)) {
            self.at = Some((cx, cy));
            self.bits = self.mask.chunk_bits(x, y);
        }
        let (lx, ly) = (wx % CHUNK_PX, y.rem_euclid(CHUNK_PX) as usize);
        self.bits.is_some_and(|b| b[ly] >> lx & 1 != 0)
    }
}

/// `x` wrapped into the planet strip 0..width: `x.rem_euclid(width)`, but without the division when x is already
/// inside it (nearly always: the division was most of a cursor read's cost). Same number either way.
fn wrap(x: i64, width: i64) -> i64 {
    if (0..width).contains(&x) {
        x
    } else {
        x.rem_euclid(width)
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

    /// M3 close-out: [`ColumnRead::first_not_air`] finds the same row as reading [`ColumnRead::air`] row by row, from
    /// many starts and ends, across chunk edges, the sky's ceiling and the planet's bottom, with piece pixels about.
    #[test]
    fn first_not_air_matches_the_row_by_row_read() {
        let mut w = flat_world();
        let width = w.size().width_px();
        let mut mask = PixelMask::new(w.size());
        for x in (0..width).step_by(5) {
            w.set(x, -10 - x % 90, Material::Water);
            mask.insert(x + 2, 40 + x % 50);
            mask.insert(x + 3, -70 - x % 30);
        }
        let ceiling = -SKY_ROWS * CHUNK_PX;
        let bottom = w.size().height_px();
        let starts = [
            ceiling - 100,
            ceiling - 1,
            ceiling,
            -130,
            -64,
            -1,
            0,
            30,
            63,
            64,
            150,
            bottom - 70,
            bottom - 1,
        ];
        let mut found = 0;
        for x in [
            -width - 3,
            0,
            2,
            3,
            5,
            64,
            65,
            202,
            203,
            width - 1,
            width + 7,
        ] {
            for &from in &starts {
                for len in [0, 1, 63, 64, 65, 200, 600] {
                    let end = from + len;
                    let mut col = ColumnRead::new(&w, &mask, x);
                    let old = (from..end).find(|&y| !col.air(y));
                    let mut fresh = ColumnRead::new(&w, &mask, x);
                    assert_eq!(
                        fresh.first_not_air(from, end),
                        old,
                        "column {x}, rows {from}..{end}"
                    );
                    found += old.is_some() as u32;
                }
            }
        }
        assert!(found > 100, "the scans found things ({found})");
    }

    /// M3 close-out: [`CellCursor`] and [`MaskCursor`] give `World::get_cell` and `PixelMask::contains` for every
    /// pixel of a messy world, walked in an order that jumps between chunks, across both ends of the strip, the sky,
    /// its ceiling and below the planet's bottom.
    #[test]
    fn the_cursors_match_the_pixel_reads() {
        let mut w = flat_world();
        let width = w.size().width_px();
        let mut mask = PixelMask::new(w.size());
        for x in (0..width).step_by(3) {
            w.set(x, -10 - x % 90, Material::Water);
            w.set(x, 100 + x % 70, Material::Sand);
            mask.insert(x, 60 + x % 50);
            mask.insert(x + 1, -70 - x % 30);
        }
        let ceiling = -SKY_ROWS * CHUNK_PX;
        let (mut cells, mut bits) = (CellCursor::new(&w), MaskCursor::new(&mask, width));
        let mut seen = 0;
        for y in ((ceiling - 70)..(w.size().height_px() + 70)).step_by(7) {
            for x in (-width - 70..2 * width + 70).step_by(13) {
                for (dx, dy) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1), (64, 0), (0, -64)] {
                    let (px, py) = (x + dx, y + dy);
                    let want = (w.get_cell(px, py), mask.contains(px, py));
                    assert_eq!(
                        (cells.get(px, py), bits.contains(px, py)),
                        want,
                        "({px}, {py})"
                    );
                    seen += (want.0 != 0) as u32 + want.1 as u32;
                }
            }
        }
        assert!(seen > 1000, "the test world has things in it ({seen})");
    }
}
