//! The whole world: the planet strip (a grid of chunks) and the sky above it, read and written by world-pixel
//! position.
//!
//! [`World::get`] / [`World::set`] work with plain materials. [`World::get_cell`] / [`World::set_cell`] see the whole
//! pixel byte, including the loose/fixed flags the sand simulation uses (M3).
//!
//! **The sky is world too (Spike 1 bridge K1, G-0025).** Above y = 0 (the old top edge) there are ordinary chunks,
//! stored only when something is in them, up to a ceiling ([`SKY_ROWS`] chunk rows): see `sky.rs`. Every read and
//! write below sees them, so digging, placing, saving and sending work up there as on the ground. The planet strip is
//! stored exactly as before, and a pixel read at y ≥ 0 takes exactly the same path as before (the sky is only looked
//! at on the y < 0 branch, which already existed). An untouched sky changes nothing: no chunk stored, the same
//! fingerprint, the same counts.
//!
//! **Nothing made or lost (Spike 1 M0, P-0016).** Two guards live here because every pixel write in the game ends up
//! here:
//! - [`World::move_cell`] moves a pixel from one place to another, or refuses (and leaves it where it was) if the
//!   target is outside the world or already holds something. Code that used to "set the target, then clear the
//!   source" lost the pixel when the target was outside, because [`World::set_cell`] quietly ignores such writes.
//! - A **running count of every material** ([`World::material_counts`]), updated on every write, so the exact totals
//!   are free to ask for every tick instead of a 16.8 MB scan. [`World::count_materials`] is the slow full scan that
//!   checks it (tests, and the harness every few ticks). Stored sky chunks are counted too.

use crate::background::{Background, NaturalBack};
use crate::chunk::{CHUNK, Chunk};
use crate::coords::{BLOCK_PX, BLOCKS_PER_CHUNK, CHUNK_PX, wrap_x};
use crate::material::{ID_MASK, Material};
use crate::sky::{AIR_CHUNK, SKY_ROWS, Sky, all_air};

/// How many material ids a pixel byte can hold (6 id bits; see `material.rs`): the length of a per-material count.
pub const MATERIAL_IDS: usize = 64;

/// How big a planet strip is, in chunks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldSize {
    pub chunks_x: u32,
    pub chunks_y: u32,
}

impl WorldSize {
    /// Spike 0's planet: 128 × 32 chunks = 1024 × 256 blocks = 8192 × 2048 pixels (about 16 MB in memory).
    pub const SPIKE0: WorldSize = WorldSize {
        chunks_x: 128,
        chunks_y: 32,
    };

    pub fn width_px(self) -> i64 {
        self.chunks_x as i64 * CHUNK_PX
    }
    pub fn height_px(self) -> i64 {
        self.chunks_y as i64 * CHUNK_PX
    }
    pub fn width_blocks(self) -> i64 {
        self.chunks_x as i64 * BLOCKS_PER_CHUNK
    }
    pub fn height_blocks(self) -> i64 {
        self.chunks_y as i64 * BLOCKS_PER_CHUNK
    }
}

/// A planet strip and the sky above it. x wraps round; y = 0 is the top of the planet strip (the old top edge) and
/// y grows downwards. Above y = 0 is the sky (`sky.rs`): stored world up to the ceiling, air where nothing is stored
/// and above the ceiling. Below the bottom is bedrock, so code that looks just outside the world never crashes.
#[derive(Clone, Debug)]
pub struct World {
    size: WorldSize,
    seed: u64,
    /// The planet strip, row by row from the top-left: index = chunk_y * chunks_x + chunk_x.
    chunks: Vec<Chunk>,
    /// The sky's stored chunks (Spike 1 bridge K1; empty until something is written above y = 0).
    sky: Sky,
    /// Chunk rows of sky that can be stored ([`SKY_ROWS`]; tests use a lower ceiling so a dense copy stays small).
    sky_rows: i64,
    /// How many pixels of each material id the grid holds right now (flags ignored; index = material id), stored sky
    /// chunks included. Kept up to date by every write ([`World::set_cell`], [`World::set_chunk_cells`]); see the file
    /// header.
    counts: [u64; MATERIAL_IDS],
    /// The background layer behind every pixel (background walls, G-0039; `background.rs`). Natural back walls are
    /// worked out from columns; only changed chunks are stored.
    back: Background,
}

impl World {
    /// A world filled with one material (generation starts from all-air). The sky starts empty.
    pub fn new_filled(size: WorldSize, seed: u64, m: Material) -> World {
        assert!(
            size.chunks_x > 0 && size.chunks_y > 0,
            "a world needs at least one chunk"
        );
        let chunks = (0..size.chunks_x * size.chunks_y)
            .map(|_| Chunk::filled(m))
            .collect();
        let mut counts = [0; MATERIAL_IDS];
        counts[m as usize] = (size.width_px() * size.height_px()) as u64;
        World {
            size,
            seed,
            chunks,
            sky: Sky::default(),
            sky_rows: SKY_ROWS,
            counts,
            back: Background::empty(size.height_px()),
        }
    }

    /// This world with a lower sky ceiling (`rows` chunk rows above y = 0). For tests only: a dense copy of a world
    /// with the real ceiling would be 1,600 rows tall.
    #[cfg(test)]
    pub(crate) fn with_sky_rows(mut self, rows: i64) -> World {
        assert!(self.sky.is_empty(), "set the ceiling before writing");
        self.sky_rows = rows;
        self
    }

    pub fn size(&self) -> WorldSize {
        self.size
    }

    /// The seed this world was generated from.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// The highest pixel row that can hold anything (the ceiling's top row, negative: above y = 0).
    pub fn top_px(&self) -> i64 {
        -self.sky_rows * CHUNK_PX
    }

    /// Can pixel row `y` hold anything: from the sky's ceiling down to the planet's bottom row (−SKY_ROWS × 64 ≤ y <
    /// height)? Edits, landing particles and searches use this instead of "y ≥ 0" (Spike 1 bridge K5).
    pub fn holds_row(&self, y: i64) -> bool {
        y >= self.top_px() && y < self.size.height_px()
    }

    /// The stored sky chunks (see `sky.rs`): how many, and each one top row first, then left to right.
    pub fn sky(&self) -> &Sky {
        &self.sky
    }

    /// Every stored sky chunk as (cx, cy, its bytes), top row first, then left to right (the order rule: never by
    /// slot). All-air chunks included; [`World::sky_chunks_with_matter`] skips them.
    pub fn sky_chunks(&self) -> impl Iterator<Item = (i64, i64, &[u8])> + '_ {
        self.sky.iter().map(|(cx, cy, c)| (cx, cy, c.cells()))
    }

    /// The stored sky chunks that hold anything but plain air, in the same order: what a save writes (all-air sky
    /// chunks are the same world as no chunk at all).
    pub fn sky_chunks_with_matter(&self) -> impl Iterator<Item = (i64, i64, &[u8])> + '_ {
        self.sky_chunks().filter(|(_, _, cells)| !all_air(cells))
    }

    /// The slot of chunk (cx, cy) (cx wraps) for per-chunk side lists: planet chunks cy × chunks_x + cx, stored sky
    /// chunks the planet's count + the order they were first stored in. None for an unstored sky chunk and outside
    /// the world. Slots are renumbered by a load: never loop in slot order (see `sky.rs`).
    pub fn slot(&self, cx: i64, cy: i64) -> Option<usize> {
        if cy >= 0 {
            return self.chunk_index(cx, cy);
        }
        let cx = wrap_x(cx, self.size.chunks_x as i64);
        self.sky.position(cx, cy).map(|k| self.chunks.len() + k)
    }

    /// How many slots there are now: planet chunks plus stored sky chunks (grows when a sky chunk is first stored).
    pub fn slot_count(&self) -> usize {
        self.chunks.len() + self.sky.len()
    }

    /// The (cx, cy) of `slot` (see [`World::slot`]).
    pub fn slot_coords(&self, slot: usize) -> (i64, i64) {
        let cxs = self.size.chunks_x as usize;
        if slot < self.chunks.len() {
            ((slot % cxs) as i64, (slot / cxs) as i64)
        } else {
            self.sky.coords_of(slot - self.chunks.len())
        }
    }

    /// Find which chunk holds pixel (x, y), and where inside it. `None` above or below the planet strip (the sky is
    /// looked up on its own branch, so this, the hot path, is exactly as it was before the sky).
    fn locate(&self, x: i64, y: i64) -> Option<(usize, usize, usize)> {
        if y < 0 || y >= self.size.height_px() {
            return None;
        }
        // Most lookups are already inside the strip; only wrap (a slow division) when needed. The sand simulation
        // reads millions of pixels a second, so this matters.
        let width = self.size.width_px();
        let x = if (0..width).contains(&x) {
            x
        } else {
            wrap_x(x, width)
        };
        let (cx, cy) = (x / CHUNK_PX, y / CHUNK_PX);
        let index = (cy * self.size.chunks_x as i64 + cx) as usize;
        Some((index, (x % CHUNK_PX) as usize, (y % CHUNK_PX) as usize))
    }

    /// The sky chunk (cx wrapped, cy) holding pixel (x, y) and the pixel inside it, or None if (x, y) isn't a sky row
    /// below the ceiling.
    fn sky_spot(&self, x: i64, y: i64) -> Option<((i64, i64), usize, usize)> {
        if y >= 0 || y < self.top_px() {
            return None;
        }
        let x = wrap_x(x, self.size.width_px());
        let key = (x / CHUNK_PX, y.div_euclid(CHUNK_PX));
        Some((
            key,
            (x % CHUNK_PX) as usize,
            y.rem_euclid(CHUNK_PX) as usize,
        ))
    }

    /// The byte at sky pixel (x, y): what's stored there, or air (an unstored chunk, or above the ceiling).
    fn sky_cell(&self, x: i64, y: i64) -> u8 {
        match self.sky_spot(x, y) {
            Some(((cx, cy), lx, ly)) => self.sky.get(cx, cy).map_or(0, |c| c.get_cell(lx, ly)),
            None => Material::Air as u8,
        }
    }

    /// Write `cell` at sky pixel (x, y), storing its chunk first if this is the first byte other than plain air
    /// written into it. Returns the byte that was there, or None above the ceiling (nothing written).
    fn swap_sky_cell(&mut self, x: i64, y: i64, cell: u8) -> Option<u8> {
        let ((cx, cy), lx, ly) = self.sky_spot(x, y)?;
        let k = match self.sky.position(cx, cy) {
            Some(k) => k,
            // Writing plain air into an unstored chunk changes nothing: it reads as air already.
            None if cell == Material::Air as u8 => return Some(cell),
            None => self.store_sky_chunk(cx, cy),
        };
        Some(self.sky.at_mut(k).swap_cell(lx, ly, cell))
    }

    /// Store an all-air sky chunk at (cx wrapped, cy) and count its 4,096 air pixels; its position.
    fn store_sky_chunk(&mut self, cx: i64, cy: i64) -> usize {
        let (k, new) = self.sky.store(cx, cy);
        if new {
            self.counts[Material::Air as usize] += (CHUNK * CHUNK) as u64;
        }
        k
    }

    /// The material at world pixel (x, y). Any x works (it wraps). Sky pixels included.
    pub fn get(&self, x: i64, y: i64) -> Material {
        match self.locate(x, y) {
            Some((i, lx, ly)) => self.chunks[i].get(lx, ly),
            None if y < 0 => Material::from_u8(self.sky_cell(x, y)),
            None => Material::Bedrock,
        }
    }

    /// Change one pixel. Returns true if something changed (false if same material or outside the world).
    pub fn set(&mut self, x: i64, y: i64, m: Material) -> bool {
        self.set_cell(x, y, m as u8)
    }

    /// The whole pixel byte at (x, y): material id plus flags. In the sky: what's stored there, else air (0, also
    /// above the ceiling); below the world: bedrock.
    pub fn get_cell(&self, x: i64, y: i64) -> u8 {
        match self.locate(x, y) {
            Some((i, lx, ly)) => self.chunks[i].get_cell(lx, ly),
            None if y < 0 => self.sky_cell(x, y),
            None => Material::Bedrock as u8,
        }
    }

    /// Change one pixel's whole byte (material id plus flags). Returns true if something changed. A write into the
    /// sky stores its chunk the first time (see `sky.rs`).
    ///
    /// Outside the world (above the sky's ceiling, below the bottom) nothing is written (false). Writing AIR there is
    /// harmless (nothing is lost), but writing a material there would silently delete it, so debug builds (tests, the
    /// harness) stop with a message: that's a "nothing made or lost" bug in the caller. Use [`World::move_cell`] to
    /// move a pixel safely.
    pub fn set_cell(&mut self, x: i64, y: i64, cell: u8) -> bool {
        let old = match self.locate(x, y) {
            Some((i, lx, ly)) => Some(self.chunks[i].swap_cell(lx, ly, cell)),
            None if y < 0 => self.swap_sky_cell(x, y, cell),
            None => None,
        };
        match old {
            Some(old) => {
                self.count_change(old, cell);
                old != cell
            }
            None => {
                debug_assert!(
                    Material::from_u8(cell) == Material::Air,
                    "a {:?} pixel was written outside the world at ({x}, {y}) and would be lost",
                    Material::from_u8(cell)
                );
                false
            }
        }
    }

    /// Move the pixel at `from` to `to` (the source becomes air). Returns true if it moved. Refuses, changing
    /// nothing, if either end is outside the world (above the sky's ceiling or below the bottom), both ends are the
    /// same pixel, or `to` already holds a material: a move never deletes anything (see the file header). Flags
    /// travel with the pixel. Moves into, out of and within the sky work like any other.
    pub fn move_cell(&mut self, from: (i64, i64), to: (i64, i64)) -> bool {
        let (Some(src), Some(dst)) = (self.locate(from.0, from.1), self.locate(to.0, to.1)) else {
            // At least one end isn't in the planet strip: the general path (the sky, or outside the world).
            return self.move_cell_outside_strip(from, to);
        };
        if src == dst
            || Material::from_u8(self.chunks[dst.0].get_cell(dst.1, dst.2)) != Material::Air
        {
            return false;
        }
        let cell = self.chunks[src.0].get_cell(src.1, src.2);
        self.set_cell(to.0, to.1, cell);
        self.set_cell(from.0, from.1, 0);
        true
    }

    /// [`World::move_cell`] when an end is in the sky or outside the world: the same rules, through
    /// [`World::get_cell`] and [`World::set_cell`] (slower, but only the sky takes this path).
    fn move_cell_outside_strip(&mut self, from: (i64, i64), to: (i64, i64)) -> bool {
        if !self.holds_row(from.1) || !self.holds_row(to.1) {
            return false;
        }
        let width = self.size.width_px();
        if (wrap_x(from.0, width), from.1) == (wrap_x(to.0, width), to.1)
            || Material::from_u8(self.get_cell(to.0, to.1)) != Material::Air
        {
            return false;
        }
        let cell = self.get_cell(from.0, from.1);
        self.set_cell(to.0, to.1, cell);
        self.set_cell(from.0, from.1, 0);
        true
    }

    /// Keep the running counts right after one pixel changed from byte `old` to byte `new`.
    fn count_change(&mut self, old: u8, new: u8) {
        let (a, b) = ((old & ID_MASK) as usize, (new & ID_MASK) as usize);
        if a != b {
            self.counts[a] -= 1;
            self.counts[b] += 1;
        }
    }

    /// How many pixels of each material id are in the grid now (index = material id, flags ignored). Free: kept up
    /// to date by every write. Pieces and flying particles aren't in the grid; the server adds those.
    pub fn material_counts(&self) -> [u64; MATERIAL_IDS] {
        self.counts
    }

    /// The same numbers as [`World::material_counts`], found the slow way: by reading every pixel (16.8 MB on the
    /// Spike 0 planet, plus every stored sky chunk). The reference the running counts are checked against.
    pub fn count_materials(&self) -> [u64; MATERIAL_IDS] {
        let mut out = [0; MATERIAL_IDS];
        let planet = self.chunks.iter().map(Chunk::cells);
        for cells in planet.chain(self.sky.iter().map(|(_, _, c)| c.cells())) {
            for &c in cells {
                out[(c & ID_MASK) as usize] += 1;
            }
        }
        out
    }

    /// Fill one whole 8×8 block (block coordinates: pixel / 8).
    pub fn fill_block(&mut self, bx: i64, by: i64, m: Material) {
        self.fill_block_cells(bx, by, m as u8);
    }

    /// Fill one whole 8×8 block with a pixel byte (material plus flags, e.g. fixed sand).
    pub fn fill_block_cells(&mut self, bx: i64, by: i64, cell: u8) {
        for dy in 0..BLOCK_PX {
            for dx in 0..BLOCK_PX {
                self.set_cell(bx * BLOCK_PX + dx, by * BLOCK_PX + dy, cell);
            }
        }
    }

    /// How many chunks the PLANET STRIP has (the sky not included; see [`World::slot_count`]). The sand simulation
    /// keeps per-chunk flags in plain lists of this length, indexed by [`World::chunk_index`].
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// The change counter of a chunk (chunk coordinates; x wraps). An unstored sky chunk, and anything outside the
    /// world vertically, → 0.
    pub fn chunk_version(&self, cx: i64, cy: i64) -> u32 {
        if cy < 0 {
            let cx = wrap_x(cx, self.size.chunks_x as i64);
            return self.sky.get(cx, cy).map_or(0, Chunk::version);
        }
        if cy >= self.size.chunks_y as i64 {
            return 0;
        }
        let cx = wrap_x(cx, self.size.chunks_x as i64);
        self.chunks[(cy * self.size.chunks_x as i64 + cx) as usize].version()
    }

    /// Index of PLANET chunk (cx, cy) in the planet's list (cx wraps), or None outside the strip vertically (the sky
    /// included: sky chunks have slots, [`World::slot`]).
    pub fn chunk_index(&self, cx: i64, cy: i64) -> Option<usize> {
        if cy < 0 || cy >= self.size.chunks_y as i64 {
            return None;
        }
        Some((cy * self.size.chunks_x as i64 + wrap_x(cx, self.size.chunks_x as i64)) as usize)
    }

    /// Is chunk row `cy` a sky row under the ceiling (−SKY_ROWS ≤ cy < 0)?
    fn is_sky_row(&self, cy: i64) -> bool {
        (-self.sky_rows..0).contains(&cy)
    }

    /// A chunk's raw bytes (to send to clients, to save). An unstored sky chunk reads as all air (4,096 zero bytes);
    /// empty above the sky's ceiling and below the world.
    pub fn chunk_cells(&self, cx: i64, cy: i64) -> &[u8] {
        if self.is_sky_row(cy) {
            let cx = wrap_x(cx, self.size.chunks_x as i64);
            return self.sky.get(cx, cy).map_or(&AIR_CHUNK[..], Chunk::cells);
        }
        match self.chunk_index(cx, cy) {
            Some(i) => self.chunks[i].cells(),
            None => &[],
        }
    }

    /// Replace a chunk's bytes (received from the server, or laid from a save). False if outside the world (above the
    /// sky's ceiling, below the bottom) or the wrong size. A sky chunk is stored the first time it's given anything
    /// but plain air; giving an unstored one all air changes nothing (true).
    pub fn set_chunk_cells(&mut self, cx: i64, cy: i64, cells: &[u8]) -> bool {
        if cells.len() != CHUNK * CHUNK {
            return false;
        }
        let chunk = if self.is_sky_row(cy) {
            let cx = wrap_x(cx, self.size.chunks_x as i64);
            match self.sky.position(cx, cy) {
                Some(k) => self.sky.at_mut(k),
                None if all_air(cells) => return true,
                None => {
                    let k = self.store_sky_chunk(cx, cy);
                    self.sky.at_mut(k)
                }
            }
        } else {
            let Some(i) = self.chunk_index(cx, cy) else {
                return false;
            };
            &mut self.chunks[i]
        };
        // Count out what's there now and count in what replaces it (4 KB each: cheap next to sending a chunk).
        // WHY the counts are changed here and not through `self.count_change`: `chunk` borrows part of `self`, so a
        // method that borrows all of `self` can't be called while it's held.
        for (&old, &new) in chunk.cells().iter().zip(cells) {
            let (a, b) = ((old & ID_MASK) as usize, (new & ID_MASK) as usize);
            if a != b {
                self.counts[a] -= 1;
                self.counts[b] += 1;
            }
        }
        chunk.replace_cells(cells)
    }

    /// Which chunk holds pixel (x, y): (chunk x wrapped, chunk y).
    pub fn chunk_of(&self, x: i64, y: i64) -> (i64, i64) {
        (
            wrap_x(x, self.size.width_px()) / CHUNK_PX,
            y.div_euclid(CHUNK_PX),
        )
    }

    /// Is any pixel in the rectangle solid? (x0..x1, y0..y1, ends excluded; x wraps.) Used for collisions.
    pub fn any_solid(&self, x0: i64, y0: i64, x1: i64, y1: i64) -> bool {
        (y0..y1).any(|y| (x0..x1).any(|x| self.get(x, y).is_solid()))
    }

    /// The y of the first solid pixel from the top of the planet strip in column x (the ground surface). Height if
    /// none. Starts at y = 0 on purpose: a platform built in the sky (Spike 1 bridge) isn't the ground.
    pub fn surface_y(&self, x: i64) -> i64 {
        (0..self.size.height_px())
            .find(|&y| self.get(x, y).is_solid())
            .unwrap_or(self.size.height_px())
    }

    /// A short number that summarises every pixel. Two worlds with the same fingerprint are (practically
    /// certainly) identical. Used by tests now, and by the save → load check in M6.
    ///
    /// The planet strip is hashed exactly as before the sky existed; then each sky chunk that holds anything but plain
    /// air, top row first, then left to right, with its coordinates (Spike 1 bridge K1). So an untouched sky hashes
    /// exactly as before, and a dug-out sky chunk (stored but all air) hashes the same as no chunk: the fingerprint
    /// depends only on what's where, never on what happens to be stored.
    pub fn fingerprint(&self) -> u64 {
        // FNV-1a: a simple, well-known hash. Fine for comparisons, not for security.
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut add = |bytes: &[u8]| {
            for &b in bytes {
                h ^= b as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        for chunk in &self.chunks {
            add(chunk.cells());
        }
        for (cx, cy, cells) in self.sky_chunks_with_matter() {
            add(&cx.to_le_bytes());
            add(&cy.to_le_bytes());
            add(cells);
        }
        // Background walls (G-0039): only chunks whose back wall differs from the natural one, after everything
        // else, so a world whose back walls were never changed hashes exactly as before the layer existed.
        for (cx, cy, cells) in self.back.changed_chunks() {
            add(b"back");
            add(&cx.to_le_bytes());
            add(&cy.to_le_bytes());
            add(cells);
        }
        h
    }

    // ---- Background walls (G-0039, `background.rs`) ----

    /// Use this natural back wall (generation; see `background.rs`). Any stored back-wall chunks are dropped.
    pub fn set_natural_back(&mut self, natural: NaturalBack) {
        self.back.set_natural(natural);
    }

    /// The background byte behind pixel (x, y): material id + [`crate::BUILT`]; 0 = nothing behind. Any x (wraps);
    /// outside the rows the world holds: nothing.
    pub fn back_cell(&self, x: i64, y: i64) -> u8 {
        if !self.holds_row(y) {
            return 0;
        }
        self.back.get(wrap_x(x, self.size.width_px()) as usize, y)
    }

    /// The material behind pixel (x, y) (flags ignored).
    pub fn back(&self, x: i64, y: i64) -> Material {
        Material::from_u8(self.back_cell(x, y))
    }

    /// Change the background byte behind pixel (x, y). Returns the byte that was there (equal to `cell` = nothing
    /// changed), or None outside the rows the world holds (nothing written).
    pub fn swap_back_cell(&mut self, x: i64, y: i64, cell: u8) -> Option<u8> {
        if !self.holds_row(y) {
            return None;
        }
        Some(
            self.back
                .swap(wrap_x(x, self.size.width_px()) as usize, y, cell),
        )
    }

    /// The back wall's change counter for chunk (cx wraps, cy): 0 while it is the natural back wall, never written.
    pub fn back_version(&self, cx: i64, cy: i64) -> u32 {
        self.back.version(wrap_x(cx, self.size.chunks_x as i64), cy)
    }

    /// The stored back-wall bytes of chunk (cx wraps, cy), if anything behind it was ever written.
    pub fn back_stored(&self, cx: i64, cy: i64) -> Option<&[u8]> {
        self.back.stored(wrap_x(cx, self.size.chunks_x as i64), cy)
    }

    /// All 4,096 back-wall bytes of chunk (cx wraps, cy): stored, or the natural back wall.
    pub fn back_chunk_cells(&self, cx: i64, cy: i64) -> Vec<u8> {
        self.back
            .chunk_cells(wrap_x(cx, self.size.chunks_x as i64), cy)
    }

    /// Replace the back wall of chunk (cx wraps, cy) (a save, a message from the server). False if the chunk row is
    /// outside the world or the size is wrong; true otherwise (changed or not).
    pub fn set_back_chunk_cells(&mut self, cx: i64, cy: i64, cells: &[u8]) -> bool {
        if cells.len() != CHUNK * CHUNK || !self.holds_row(cy * CHUNK_PX) {
            return false;
        }
        self.back
            .set_chunk(wrap_x(cx, self.size.chunks_x as i64), cy, cells);
        true
    }

    /// Every stored back-wall chunk as (cx, cy, bytes), top row first, then left to right.
    pub fn back_stored_chunks(&self) -> impl Iterator<Item = (i64, i64, &[u8])> + '_ {
        self.back.stored_chunks()
    }

    /// The stored back-wall chunks that differ from the natural back wall (what a save keeps).
    pub fn back_changed_chunks(&self) -> impl Iterator<Item = (i64, i64, &[u8])> + '_ {
        self.back.changed_chunks()
    }

    /// Back-wall pixels per material id (natural ones included). Free: kept up to date by every write.
    pub fn back_counts(&self) -> [u64; MATERIAL_IDS] {
        self.back.counts()
    }

    /// The same as [`World::back_counts`], found the slow way (the check).
    pub fn count_back(&self) -> [u64; MATERIAL_IDS] {
        self.back.count_slow()
    }

    /// The natural back wall's columns (a guest or a loaded save rebuilds them from the seed; tests compare).
    pub fn natural_back(&self) -> &NaturalBack {
        self.back.natural()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const SMALL: WorldSize = WorldSize {
        chunks_x: 4,
        chunks_y: 2,
    };

    #[test]
    fn sizes_add_up() {
        let s = WorldSize::SPIKE0;
        assert_eq!((s.width_px(), s.height_px()), (8192, 2048));
        assert_eq!((s.width_blocks(), s.height_blocks()), (1024, 256));
    }

    #[test]
    fn reading_and_writing_wraps_round_the_strip() {
        let mut w = World::new_filled(SMALL, 1, Material::Air);
        let width = SMALL.width_px();
        assert!(w.set(width + 3, 10, Material::Stone)); // one lap to the right = x 3
        assert_eq!(w.get(3, 10), Material::Stone);
        assert_eq!(w.get(3 - width, 10), Material::Stone); // one lap to the left
        assert_eq!(w.get(-1, 10), w.get(width - 1, 10));
    }

    /// Spike 1 bridge K1 (rewrites `outside_the_world_is_air_above_and_bedrock_below`): the sky above y = 0 holds
    /// pixels like the ground, up to the ceiling; above the ceiling is air and writes are refused; below the planet is
    /// bedrock. An untouched sky stores nothing.
    #[test]
    fn the_sky_holds_pixels_up_to_the_ceiling() {
        let mut w = World::new_filled(SMALL, 1, Material::Dirt);
        assert_eq!(w.get(0, -5), Material::Air, "an unstored sky chunk is air");
        assert_eq!(w.sky().len(), 0);
        assert!(
            !w.set(0, -5, Material::Air),
            "air into the empty sky: nothing to do"
        );
        assert_eq!(w.sky().len(), 0, "and nothing stored");
        assert!(
            w.set(0, -5, Material::Stone),
            "stone 5 px above the old top edge"
        );
        assert_eq!(w.get(0, -5), Material::Stone);
        assert_eq!(w.sky().len(), 1);
        let top = -SKY_ROWS * CHUNK_PX;
        assert_eq!(
            (w.top_px(), w.holds_row(top), w.holds_row(top - 1)),
            (top, true, false)
        );
        assert!(
            w.set(3, top, Material::Stone),
            "the ceiling's top row holds pixels"
        );
        assert_eq!(w.get(3, top), Material::Stone);
        assert!(
            !w.set(0, top - 1, Material::Air),
            "above the ceiling: refused"
        );
        assert_eq!(w.get(0, top - 1), Material::Air);
        assert_eq!(w.get(0, SMALL.height_px()), Material::Bedrock);
        assert_eq!(w.material_counts(), w.count_materials());
    }

    /// Spike 1 M0 (A1): writing a MATERIAL outside the world would delete it, so debug builds stop right there. Since
    /// the bridge (K1) the sky holds pixels, so "outside" is above the ceiling.
    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "outside the world")]
    fn writing_a_material_outside_the_world_stops_a_debug_build() {
        let mut w = World::new_filled(SMALL, 1, Material::Air);
        w.set(0, -SKY_ROWS * CHUNK_PX - 1, Material::Stone);
    }

    #[test]
    fn move_cell_moves_a_pixel_with_its_flags_and_refuses_unsafe_moves() {
        let mut w = World::new_filled(SMALL, 1, Material::Air);
        let loose = Material::Dirt as u8 | crate::material::LOOSE;
        w.set_cell(10, 10, loose);
        assert!(w.move_cell((10, 10), (11, 12)), "into air inside the world");
        assert_eq!((w.get_cell(10, 10), w.get_cell(11, 12)), (0, loose));
        let above = -SKY_ROWS * CHUNK_PX - 1;
        assert!(
            !w.move_cell((11, 12), (11, above)),
            "above the ceiling: refused"
        );
        assert!(
            !w.move_cell((11, 12), (11, SMALL.height_px())),
            "below: refused"
        );
        assert_eq!(w.get_cell(11, 12), loose, "the source is untouched");
        w.set(20, 20, Material::Stone);
        assert!(!w.move_cell((11, 12), (20, 20)), "onto stone: refused");
        assert_eq!(w.get(20, 20), Material::Stone);
        assert!(
            !w.move_cell((11, 12), (11 + SMALL.width_px(), 12)),
            "onto itself (wrapped): refused"
        );
        assert_eq!(w.get_cell(11, 12), loose);
        assert!(w.move_cell((11, 12), (-1, 12)), "across the seam");
        assert_eq!(w.get_cell(SMALL.width_px() - 1, 12), loose);
        // Spike 1 bridge K1: into the sky and back (before the bridge, a move above y = 0 was refused).
        assert!(w.move_cell((-1, 12), (5, -1)), "up into the sky");
        assert_eq!((w.get_cell(5, -1), w.get_cell(-1, 12)), (loose, 0));
        assert!(
            w.move_cell((5, -1), (5, -70)),
            "within the sky, across a chunk row"
        );
        assert!(w.move_cell((5, -70), (5, 0)), "back down onto the planet");
        assert_eq!(w.get_cell(5, 0), loose);
        assert_eq!(w.material_counts(), w.count_materials());
    }

    #[test]
    fn the_running_counts_follow_every_kind_of_write() {
        let mut w = World::new_filled(SMALL, 1, Material::Air);
        assert_eq!(w.material_counts(), w.count_materials());
        w.fill_block(1, 1, Material::Stone);
        w.set_cell(3, 3, Material::Sand as u8 | crate::material::FIXED);
        w.set_cell(3, 3, Material::Sand as u8); // a flag change: same material, counts unchanged
        let cells = vec![Material::Water as u8; CHUNK_PX as usize * CHUNK_PX as usize];
        assert!(w.set_chunk_cells(2, 1, &cells));
        assert_eq!(w.material_counts(), w.count_materials());
        assert_eq!(w.material_counts()[Material::Stone as usize], 64);
        assert_eq!(w.material_counts()[Material::Water as usize], 4096);
    }

    /// One random write for the property tests below.
    #[derive(Clone, Debug)]
    enum Op {
        Set(i64, i64, u8),
        Move((i64, i64), (i64, i64)),
        Block(i64, i64, u8),
        Chunk(i64, i64, u8),
    }

    /// A pixel byte: one of the materials, sometimes with flag bits.
    fn any_cell() -> impl Strategy<Value = u8> {
        (0u8..10, prop_oneof![Just(0u8), Just(0x40u8), Just(0x80u8)]).prop_map(|(m, f)| m | f)
    }

    /// Any write. x runs well past both ends (it wraps); moves may point outside the world vertically (they must
    /// refuse); plain writes stay inside it (a material written outside stops a debug build, tested above).
    fn any_op() -> impl Strategy<Value = Op> {
        let (w, h) = (SMALL.width_px(), SMALL.height_px());
        prop_oneof![
            4 => (-w..2 * w, 0..h, any_cell()).prop_map(|(x, y, c)| Op::Set(x, y, c)),
            6 => ((-w..2 * w, -8..h + 8), (-w..2 * w, -8..h + 8)).prop_map(|(a, b)| Op::Move(a, b)),
            1 => (-4i64..40, 0..SMALL.height_blocks(), any_cell()).prop_map(|(x, y, c)| Op::Block(x, y, c)),
            1 => (-1i64..5, 0i64..2, any_cell()).prop_map(|(x, y, c)| Op::Chunk(x, y, c)),
        ]
    }

    fn apply(w: &mut World, op: &Op) {
        match *op {
            Op::Set(x, y, c) => {
                w.set_cell(x, y, c);
            }
            Op::Move(a, b) => {
                w.move_cell(a, b);
            }
            Op::Block(bx, by, c) => w.fill_block_cells(bx, by, c),
            Op::Chunk(cx, cy, c) => {
                // A chunk of mixed bytes, as a server message would bring.
                let cells: Vec<u8> = (0..CHUNK_PX * CHUNK_PX)
                    .map(|k| if k % 3 == 0 { c } else { (k % 10) as u8 })
                    .collect();
                w.set_chunk_cells(cx, cy, &cells);
            }
        }
    }

    proptest! {
        /// A1's proof: any number of moves, anywhere (outside the world, onto rock, across the seam, into the sky),
        /// never changes how much of any material there is. Air (index 0) aside since the bridge (K1): a move into
        /// the sky stores that chunk, which adds its 4,096 air cells to the store (air isn't matter; the server's
        /// conservation check leaves it out too).
        #[test]
        fn random_moves_keep_every_material_total(
            seed_ops in prop::collection::vec(any_op(), 0..40),
            moves in prop::collection::vec(((-300i64..600, -8i64..140), (-300i64..600, -8i64..140)), 1..200),
        ) {
            let mut w = World::new_filled(SMALL, 1, Material::Air);
            for op in seed_ops.iter().filter(|o| !matches!(o, Op::Move(..))) {
                apply(&mut w, op);
            }
            let before = w.count_materials();
            for (a, b) in moves {
                w.move_cell(a, b);
                prop_assert_eq!(&w.count_materials()[1..], &before[1..]);
            }
        }

        /// A3's proof (the incremental rule, project-code.md 5): after EVERY write of a random sequence, the running
        /// counts equal a fresh full scan.
        #[test]
        fn the_running_counts_always_equal_a_full_scan(ops in prop::collection::vec(any_op(), 1..120)) {
            let mut w = World::new_filled(SMALL, 1, Material::Stone);
            for op in &ops {
                apply(&mut w, op);
                prop_assert_eq!(w.material_counts(), w.count_materials(), "after {:?}", op);
            }
        }
    }

    #[test]
    fn changes_bump_only_their_own_chunk() {
        let mut w = World::new_filled(SMALL, 1, Material::Air);
        w.fill_block(9, 0, Material::Stone); // pixels 72..80 → chunk x 1
        assert_eq!(w.chunk_version(1, 0), 64);
        assert_eq!(w.chunk_version(0, 0), 0);
        assert_eq!(w.chunk_version(1 + 4, 0), 64); // chunk x wraps too
    }

    #[test]
    fn surface_and_fingerprint() {
        let mut a = World::new_filled(SMALL, 1, Material::Air);
        a.fill_block(0, 3, Material::Dirt);
        assert_eq!(a.surface_y(5), 24);
        assert_eq!(a.surface_y(40), SMALL.height_px());
        let b = a.clone();
        assert_eq!(a.fingerprint(), b.fingerprint());
        a.set(0, 0, Material::Sand);
        assert_ne!(a.fingerprint(), b.fingerprint());
    }

    #[test]
    fn cells_with_flags_read_back_and_count_in_the_fingerprint() {
        let mut w = World::new_filled(SMALL, 1, Material::Air);
        let before = w.fingerprint();
        let loose = Material::Dirt as u8 | crate::material::LOOSE;
        assert!(w.set_cell(SMALL.width_px() + 5, 7, loose)); // wraps like everything else
        assert_eq!(w.get_cell(5, 7), loose);
        assert_eq!(w.get(5, 7), Material::Dirt, "get ignores the flag");
        let flagged = w.fingerprint();
        assert_ne!(flagged, before);
        w.set(5, 7, Material::Dirt);
        assert_ne!(
            w.fingerprint(),
            flagged,
            "same material, different flag: a different world"
        );
        assert_eq!(w.get_cell(0, -1), 0);
        assert_eq!(w.get_cell(0, SMALL.height_px()), Material::Bedrock as u8);
    }

    /// Background walls (G-0039): a back-wall write changes the fingerprint; writing it back restores it (a stored
    /// chunk equal to the natural back wall hashes as no chunk). Writes outside the world are refused.
    #[test]
    fn back_walls_count_in_the_fingerprint_only_when_changed() {
        let mut w = World::new_filled(SMALL, 1, Material::Air);
        let before = w.fingerprint();
        let built = Material::Stone as u8 | crate::BUILT;
        assert_eq!(w.swap_back_cell(SMALL.width_px() + 3, 9, built), Some(0));
        assert_eq!(w.back_cell(3, 9), built, "x wraps");
        assert_eq!(w.back_version(0, 0), 1);
        assert_ne!(w.fingerprint(), before);
        assert_eq!(w.back_counts(), w.count_back());
        w.swap_back_cell(3, 9, 0);
        assert_eq!(w.fingerprint(), before, "back as it was");
        assert_eq!(w.swap_back_cell(3, SMALL.height_px(), built), None);
        assert_eq!(w.back_cell(3, SMALL.height_px()), 0);
    }
}
