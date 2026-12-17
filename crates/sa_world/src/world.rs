//! The whole planet strip: a grid of chunks, read and written by world-pixel position.
//!
//! [`World::get`] / [`World::set`] work with plain materials. [`World::get_cell`] / [`World::set_cell`] see the whole
//! pixel byte, including the loose/fixed flags the sand simulation uses (M3).
//!
//! **Nothing made or lost (Spike 1 M0, P-0016).** Two guards live here because every pixel write in the game ends up
//! here:
//! - [`World::move_cell`] moves a pixel from one place to another, or refuses (and leaves it where it was) if the
//!   target is outside the world or already holds something. Code that used to "set the target, then clear the
//!   source" lost the pixel when the target was outside, because [`World::set_cell`] quietly ignores such writes.
//! - A **running count of every material** ([`World::material_counts`]), updated on every write, so the exact totals
//!   are free to ask for every tick instead of a 16.8 MB scan. [`World::count_materials`] is the slow full scan that
//!   checks it (tests, and the harness every few ticks).

use crate::chunk::Chunk;
use crate::coords::{BLOCK_PX, BLOCKS_PER_CHUNK, CHUNK_PX, wrap_x};
use crate::material::{ID_MASK, Material};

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

/// A planet strip. x wraps round; y = 0 is the top. Above the top is air, below the bottom is bedrock, so code
/// that looks just outside the world never crashes.
#[derive(Clone, Debug)]
pub struct World {
    size: WorldSize,
    seed: u64,
    /// Row by row from the top-left: index = chunk_y * chunks_x + chunk_x.
    chunks: Vec<Chunk>,
    /// How many pixels of each material id the grid holds right now (flags ignored; index = material id). Kept up
    /// to date by every write ([`World::set_cell`], [`World::set_chunk_cells`]); see the file header.
    counts: [u64; MATERIAL_IDS],
}

impl World {
    /// A world filled with one material (generation starts from all-air).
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
            counts,
        }
    }

    pub fn size(&self) -> WorldSize {
        self.size
    }

    /// The seed this world was generated from.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// Find which chunk holds pixel (x, y), and where inside it. `None` above or below the world.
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

    /// The material at world pixel (x, y). Any x works (it wraps).
    pub fn get(&self, x: i64, y: i64) -> Material {
        match self.locate(x, y) {
            Some((i, lx, ly)) => self.chunks[i].get(lx, ly),
            None if y < 0 => Material::Air,
            None => Material::Bedrock,
        }
    }

    /// Change one pixel. Returns true if something changed (false if same material or outside the world).
    pub fn set(&mut self, x: i64, y: i64, m: Material) -> bool {
        self.set_cell(x, y, m as u8)
    }

    /// The whole pixel byte at (x, y): material id plus flags. Above the world: air (0); below: bedrock.
    pub fn get_cell(&self, x: i64, y: i64) -> u8 {
        match self.locate(x, y) {
            Some((i, lx, ly)) => self.chunks[i].get_cell(lx, ly),
            None if y < 0 => Material::Air as u8,
            None => Material::Bedrock as u8,
        }
    }

    /// Change one pixel's whole byte (material id plus flags). Returns true if something changed.
    ///
    /// Outside the world nothing is written (false). Writing AIR there is harmless (nothing is lost), but writing a
    /// material there would silently delete it, so debug builds (tests, the harness) stop with a message: that's a
    /// "nothing made or lost" bug in the caller. Use [`World::move_cell`] to move a pixel safely.
    pub fn set_cell(&mut self, x: i64, y: i64, cell: u8) -> bool {
        match self.locate(x, y) {
            Some((i, lx, ly)) => {
                let old = self.chunks[i].swap_cell(lx, ly, cell);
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
    /// nothing, if either end is outside the world, both ends are the same pixel, or `to` already holds a material:
    /// a move never deletes anything (see the file header). Flags travel with the pixel.
    pub fn move_cell(&mut self, from: (i64, i64), to: (i64, i64)) -> bool {
        let (Some(src), Some(dst)) = (self.locate(from.0, from.1), self.locate(to.0, to.1)) else {
            return false;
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
    /// Spike 0 planet). The reference the running counts are checked against.
    pub fn count_materials(&self) -> [u64; MATERIAL_IDS] {
        let mut out = [0; MATERIAL_IDS];
        for chunk in &self.chunks {
            for &c in chunk.cells() {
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

    /// How many chunks there are in total. The sand simulation keeps per-chunk flags in plain lists of this length,
    /// indexed by [`World::chunk_index`].
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// The change counter of a chunk (chunk coordinates; x wraps; outside vertically → 0).
    pub fn chunk_version(&self, cx: i64, cy: i64) -> u32 {
        if cy < 0 || cy >= self.size.chunks_y as i64 {
            return 0;
        }
        let cx = wrap_x(cx, self.size.chunks_x as i64);
        self.chunks[(cy * self.size.chunks_x as i64 + cx) as usize].version()
    }

    /// Index of chunk (cx, cy) in the list (cx wraps), or None outside vertically.
    pub fn chunk_index(&self, cx: i64, cy: i64) -> Option<usize> {
        if cy < 0 || cy >= self.size.chunks_y as i64 {
            return None;
        }
        Some((cy * self.size.chunks_x as i64 + wrap_x(cx, self.size.chunks_x as i64)) as usize)
    }

    /// A chunk's raw bytes (to send to clients). Empty outside the world vertically.
    pub fn chunk_cells(&self, cx: i64, cy: i64) -> &[u8] {
        match self.chunk_index(cx, cy) {
            Some(i) => self.chunks[i].cells(),
            None => &[],
        }
    }

    /// Replace a chunk's bytes (received from the server). False if outside the world or the wrong size.
    pub fn set_chunk_cells(&mut self, cx: i64, cy: i64, cells: &[u8]) -> bool {
        let Some(i) = self.chunk_index(cx, cy) else {
            return false;
        };
        if cells.len() != self.chunks[i].cells().len() {
            return false;
        }
        // Count out what's there now and count in what replaces it (4 KB each: cheap next to sending a chunk).
        // WHY the counts are borrowed on their own: `self.chunks[i]` is being read, so `self.count_change` (which
        // borrows all of `self`) can't be called inside this loop.
        let counts = &mut self.counts;
        for (&old, &new) in self.chunks[i].cells().iter().zip(cells) {
            let (a, b) = ((old & ID_MASK) as usize, (new & ID_MASK) as usize);
            if a != b {
                counts[a] -= 1;
                counts[b] += 1;
            }
        }
        self.chunks[i].replace_cells(cells)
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

    /// The y of the first solid pixel from the top in column x (the ground surface). Height if none.
    pub fn surface_y(&self, x: i64) -> i64 {
        (0..self.size.height_px())
            .find(|&y| self.get(x, y).is_solid())
            .unwrap_or(self.size.height_px())
    }

    /// A short number that summarises every pixel. Two worlds with the same fingerprint are (practically
    /// certainly) identical. Used by tests now, and by the save → load check in M6.
    pub fn fingerprint(&self) -> u64 {
        // FNV-1a: a simple, well-known hash. Fine for comparisons, not for security.
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for chunk in &self.chunks {
            for &b in chunk.cells() {
                h ^= b as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        h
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

    #[test]
    fn outside_the_world_is_air_above_and_bedrock_below() {
        let mut w = World::new_filled(SMALL, 1, Material::Dirt);
        assert_eq!(w.get(0, -5), Material::Air);
        assert_eq!(w.get(0, SMALL.height_px()), Material::Bedrock);
        assert!(!w.set(0, -5, Material::Air)); // writing air outside is ignored, not a crash
    }

    /// Spike 1 M0 (A1): writing a MATERIAL outside the world would delete it, so debug builds stop right there.
    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "outside the world")]
    fn writing_a_material_outside_the_world_stops_a_debug_build() {
        let mut w = World::new_filled(SMALL, 1, Material::Air);
        w.set(0, -5, Material::Stone);
    }

    #[test]
    fn move_cell_moves_a_pixel_with_its_flags_and_refuses_unsafe_moves() {
        let mut w = World::new_filled(SMALL, 1, Material::Air);
        let loose = Material::Dirt as u8 | crate::material::LOOSE;
        w.set_cell(10, 10, loose);
        assert!(w.move_cell((10, 10), (11, 12)), "into air inside the world");
        assert_eq!((w.get_cell(10, 10), w.get_cell(11, 12)), (0, loose));
        assert!(!w.move_cell((11, 12), (11, -1)), "above the world: refused");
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
        /// A1's proof: any number of moves, anywhere (outside the world, onto rock, across the seam), never changes
        /// how much of any material there is.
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
                prop_assert_eq!(w.count_materials(), before);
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
}
