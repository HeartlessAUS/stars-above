//! Tests for the sky store (Spike 1 bridge K1, plan G-0025).
//!
//! **The required property test** (project-code.md 5: every incremental structure gets a full reference and a
//! proptest): random pixel writes, block fills, moves and whole-chunk writes are applied both to a small [`World`]
//! with a sky and to [`Dense`], a plain grid of bytes as tall as the sky and the planet together (test-only, written
//! as simply as possible). After EVERY step the two must agree byte for byte, chunk by chunk; the world's running
//! material counts must equal a full scan and the dense grid's counts; and the fingerprints must agree.
//!
//! **Mutation-checked** (the plan's three ways; done by hand once, recorded in the bridge run 2 report): leaving the
//! sky out of the running counts, out of the fingerprint, or out of `move_cell` each makes this test fail.

use crate::chunk::CHUNK;
use crate::coords::{BLOCK_PX, CHUNK_PX, wrap_x};
use crate::material::{ID_MASK, Material};
use crate::sky::SKY_ROWS;
use crate::world::{MATERIAL_IDS, World, WorldSize};
use proptest::prelude::*;

/// The small test planet: 4 × 2 chunks (256 × 128 px).
const SMALL: WorldSize = WorldSize {
    chunks_x: 4,
    chunks_y: 2,
};

/// The test sky's ceiling: 3 chunk rows (192 px) above y = 0, so the dense copy stays small.
const ROWS: i64 = 3;

/// The reference: the planet and the sky as ONE dense grid of bytes, row by row from the ceiling down.
struct Dense {
    width: i64,
    /// The ceiling's top pixel row (negative).
    top: i64,
    height: i64,
    cells: Vec<u8>,
}

impl Dense {
    /// The planet filled with `fill`, the sky air.
    fn new(fill: Material) -> Dense {
        let (width, height, top) = (SMALL.width_px(), SMALL.height_px(), -ROWS * CHUNK_PX);
        let mut cells = vec![Material::Air as u8; (width * (height - top)) as usize];
        for y in 0..height {
            for x in 0..width {
                cells[((y - top) * width + x) as usize] = fill as u8;
            }
        }
        Dense {
            width,
            top,
            height,
            cells,
        }
    }

    /// Where pixel (x, y) sits in `cells` (x wraps), or None above the ceiling or below the planet.
    fn idx(&self, x: i64, y: i64) -> Option<usize> {
        (self.top..self.height)
            .contains(&y)
            .then(|| ((y - self.top) * self.width + wrap_x(x, self.width)) as usize)
    }

    fn get(&self, x: i64, y: i64) -> u8 {
        match self.idx(x, y) {
            Some(i) => self.cells[i],
            None if y < 0 => Material::Air as u8,
            None => Material::Bedrock as u8,
        }
    }

    fn set(&mut self, x: i64, y: i64, c: u8) {
        if let Some(i) = self.idx(x, y) {
            self.cells[i] = c;
        }
    }

    /// The same rules as `World::move_cell`: both ends inside, not the same pixel, the target holds no material.
    fn mv(&mut self, a: (i64, i64), b: (i64, i64)) {
        let (Some(i), Some(j)) = (self.idx(a.0, a.1), self.idx(b.0, b.1)) else {
            return;
        };
        if i == j || Material::from_u8(self.cells[j]) != Material::Air {
            return;
        }
        self.cells[j] = self.cells[i];
        self.cells[i] = 0;
    }

    /// Chunk (cx, cy)'s bytes, row by row (empty outside, as `World::chunk_cells`).
    fn chunk(&self, cx: i64, cy: i64) -> Vec<u8> {
        if !(self.top..self.height).contains(&(cy * CHUNK_PX)) {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(CHUNK * CHUNK);
        for ly in 0..CHUNK_PX {
            for lx in 0..CHUNK_PX {
                out.push(self.get(cx * CHUNK_PX + lx, cy * CHUNK_PX + ly));
            }
        }
        out
    }

    fn set_chunk(&mut self, cx: i64, cy: i64, cells: &[u8]) {
        if !(self.top..self.height).contains(&(cy * CHUNK_PX)) {
            return;
        }
        for (k, &c) in cells.iter().enumerate() {
            let (lx, ly) = (k as i64 % CHUNK_PX, k as i64 / CHUNK_PX);
            self.set(cx * CHUNK_PX + lx, cy * CHUNK_PX + ly, c);
        }
    }

    /// Pixels of each material id (flags ignored).
    fn counts(&self) -> [u64; MATERIAL_IDS] {
        let mut out = [0; MATERIAL_IDS];
        for &c in &self.cells {
            out[(c & ID_MASK) as usize] += 1;
        }
        out
    }

    /// The fingerprint as the world defines it, worked out from the dense grid: every planet chunk in chunk order,
    /// then every sky chunk that isn't all air (top row first, then left to right) with its coordinates.
    fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut add = |bytes: &[u8]| {
            for &b in bytes {
                h ^= b as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        let cxs = SMALL.chunks_x as i64;
        for cy in 0..SMALL.chunks_y as i64 {
            for cx in 0..cxs {
                add(&self.chunk(cx, cy));
            }
        }
        for cy in -ROWS..0 {
            for cx in 0..cxs {
                let cells = self.chunk(cx, cy);
                if cells.iter().any(|&c| c != 0) {
                    add(&cx.to_le_bytes());
                    add(&cy.to_le_bytes());
                    add(&cells);
                }
            }
        }
        h
    }
}

/// One random write.
#[derive(Clone, Debug)]
enum Op {
    Set(i64, i64, u8),
    Move((i64, i64), (i64, i64)),
    Block(i64, i64, u8),
    /// A chunk of mixed bytes (as a server message or a save brings).
    Chunk(i64, i64, u8),
    /// A chunk of plain air (an unstored sky chunk must stay unstored, a stored one becomes air).
    AirChunk(i64, i64),
}

/// A pixel byte: one of the materials, sometimes with flag bits (air with a flag is a real, stored byte too).
fn any_cell() -> impl Strategy<Value = u8> {
    (0u8..10, prop_oneof![Just(0u8), Just(0x40u8), Just(0x80u8)]).prop_map(|(m, f)| m | f)
}

/// Any write, over the whole sky and planet. x runs well past both ends (it wraps); moves and chunk writes may point
/// above the ceiling or below the planet (they must refuse); plain writes stay inside (a material written outside
/// stops a debug build: `world.rs`'s test).
fn any_op() -> impl Strategy<Value = Op> {
    let (w, h, top) = (SMALL.width_px(), SMALL.height_px(), -ROWS * CHUNK_PX);
    let cys = SMALL.chunks_y as i64;
    prop_oneof![
        4 => (-w..2 * w, top..h, any_cell()).prop_map(|(x, y, c)| Op::Set(x, y, c)),
        6 => ((-w..2 * w, top - 8..h + 8), (-w..2 * w, top - 8..h + 8))
            .prop_map(|(a, b)| Op::Move(a, b)),
        1 => (-4i64..40, top / BLOCK_PX..h / BLOCK_PX, any_cell()).prop_map(|(x, y, c)| Op::Block(x, y, c)),
        1 => (-1i64..5, -ROWS - 1..cys + 1, any_cell()).prop_map(|(x, y, c)| Op::Chunk(x, y, c)),
        1 => (-1i64..5, -ROWS - 1..cys + 1).prop_map(|(x, y)| Op::AirChunk(x, y)),
    ]
}

/// The mixed bytes of an `Op::Chunk`.
fn mixed_chunk(c: u8) -> Vec<u8> {
    (0..CHUNK_PX * CHUNK_PX)
        .map(|k| if k % 3 == 0 { c } else { (k % 10) as u8 })
        .collect()
}

/// Apply `op` to both worlds.
fn apply(w: &mut World, d: &mut Dense, op: &Op) {
    match *op {
        Op::Set(x, y, c) => {
            w.set_cell(x, y, c);
            d.set(x, y, c);
        }
        Op::Move(a, b) => {
            w.move_cell(a, b);
            d.mv(a, b);
        }
        Op::Block(bx, by, c) => {
            w.fill_block_cells(bx, by, c);
            for dy in 0..BLOCK_PX {
                for dx in 0..BLOCK_PX {
                    d.set(bx * BLOCK_PX + dx, by * BLOCK_PX + dy, c);
                }
            }
        }
        Op::Chunk(cx, cy, c) => {
            let cells = mixed_chunk(c);
            w.set_chunk_cells(cx, cy, &cells);
            d.set_chunk(cx, cy, &cells);
        }
        Op::AirChunk(cx, cy) => {
            let cells = vec![0u8; CHUNK * CHUNK];
            w.set_chunk_cells(cx, cy, &cells);
            d.set_chunk(cx, cy, &cells);
        }
    }
}

/// Everything the property test compares after one step; Err names the first difference.
fn agree(w: &World, d: &Dense) -> Result<(), String> {
    let cys = SMALL.chunks_y as i64;
    for cy in -ROWS - 1..cys + 1 {
        for cx in 0..SMALL.chunks_x as i64 {
            if w.chunk_cells(cx, cy) != d.chunk(cx, cy).as_slice() {
                return Err(format!("chunk ({cx}, {cy}) differs"));
            }
        }
    }
    if w.material_counts() != w.count_materials() {
        return Err("the running counts differ from a full scan".into());
    }
    if w.material_counts()[1..] != d.counts()[1..] {
        return Err("the counts differ from the dense grid's (air aside)".into());
    }
    if w.fingerprint() != d.fingerprint() {
        return Err("the fingerprints differ".into());
    }
    Ok(())
}

proptest! {
    /// The required K1 proptest (see the file header).
    #[test]
    fn the_sky_store_equals_a_dense_tall_grid(ops in prop::collection::vec(any_op(), 1..120)) {
        let mut w = World::new_filled(SMALL, 1, Material::Stone).with_sky_rows(ROWS);
        let mut d = Dense::new(Material::Stone);
        prop_assert_eq!(agree(&w, &d), Ok(()));
        for op in &ops {
            apply(&mut w, &mut d, op);
            prop_assert_eq!(agree(&w, &d), Ok(()), "after {:?}", op);
        }
    }
}

/// An untouched sky stores nothing and the fingerprint is the planet's alone, hashed exactly as before the sky
/// existed (the old function, written out here), for the planets of seeds 1–10. The generator writes no sky.
#[test]
fn seeds_1_to_10_generate_no_sky_and_their_old_fingerprints() {
    for seed in 1..=10 {
        let w = crate::generate(seed, WorldSize::SPIKE0);
        assert_eq!(w.sky().len(), 0, "seed {seed}: no sky chunk stored");
        let mut old: u64 = 0xcbf2_9ce4_8422_2325;
        for cy in 0..WorldSize::SPIKE0.chunks_y as i64 {
            for cx in 0..WorldSize::SPIKE0.chunks_x as i64 {
                for &b in w.chunk_cells(cx, cy) {
                    old ^= b as u64;
                    old = old.wrapping_mul(0x0000_0100_0000_01b3);
                }
            }
        }
        assert_eq!(
            w.fingerprint(),
            old,
            "seed {seed}: the fingerprint is unchanged"
        );
    }
}

/// Sky chunks are stored only when something is written; a dug-out one stays stored but fingerprints (and saves) as
/// no chunk at all; slots come after the planet's in the order chunks were first stored, and iteration goes by
/// coordinates (top row first), never by slot.
#[test]
fn sky_chunks_are_stored_on_first_write_and_listed_by_coordinates() {
    let mut w = World::new_filled(SMALL, 1, Material::Air);
    let planet = w.chunk_count();
    let empty = w.fingerprint();
    assert_eq!((w.slot_count(), w.slot(1, -1)), (planet, None));
    w.set(70, -10, Material::Stone); // chunk (1, -1): stored first
    w.set(5, -200, Material::Dirt); // chunk (0, -4): stored second, but above the first
    assert_eq!(w.slot_count(), planet + 2);
    assert_eq!(
        (w.slot(1, -1), w.slot(0, -4)),
        (Some(planet), Some(planet + 1))
    );
    assert_eq!(w.slot(1 + 4, -1), Some(planet), "cx wraps");
    assert_eq!(
        (w.slot_coords(planet), w.slot_coords(planet + 1)),
        ((1, -1), (0, -4))
    );
    assert_eq!(w.slot_coords(5), (1, 1), "planet slots as before");
    let order: Vec<(i64, i64)> = w.sky_chunks().map(|(cx, cy, _)| (cx, cy)).collect();
    assert_eq!(
        order,
        vec![(0, -4), (1, -1)],
        "top row first, not slot order"
    );
    assert_eq!((w.chunk_version(1, -1), w.chunk_version(2, -1)), (1, 0));
    assert_ne!(w.fingerprint(), empty);
    w.set(70, -10, Material::Air);
    w.set(5, -200, Material::Air);
    assert_eq!(w.sky().len(), 2, "nothing is un-stored");
    assert_eq!(w.sky_chunks_with_matter().count(), 0);
    assert_eq!(
        w.fingerprint(),
        empty,
        "an all-air sky chunk is the same world as none"
    );
    assert_eq!(
        w.chunk_cells(3, -9).len(),
        CHUNK * CHUNK,
        "an unstored sky chunk reads as air"
    );
    assert!(
        w.chunk_cells(3, -SKY_ROWS - 1).is_empty(),
        "above the ceiling: nothing"
    );
    assert!(!w.set_chunk_cells(3, -SKY_ROWS - 1, &[0; CHUNK * CHUNK]));
    assert!(
        w.set_chunk_cells(3, -9, &[0; CHUNK * CHUNK]),
        "all air: accepted"
    );
    assert_eq!(w.sky().len(), 2, "and nothing stored for it");
}

/// K1: the generator writes nothing in the sky: seeds 1–10, with and without a sea, store no sky chunk (so every
/// generated world's fingerprint and counts are exactly as before the sky existed).
#[test]
fn generated_planets_store_no_sky() {
    let size = crate::WorldSize {
        chunks_x: 16,
        chunks_y: 8,
    };
    let sea = crate::PlanetRecipe {
        sea_level_px: Some(64),
    };
    for seed in 1..=10 {
        assert_eq!(crate::generate(seed, size).sky().len(), 0, "seed {seed}");
        assert_eq!(
            crate::generate_with(seed, size, &sea).sky().len(),
            0,
            "seed {seed}, sea"
        );
    }
}
