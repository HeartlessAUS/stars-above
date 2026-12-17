//! # Water bodies: which water belongs together (Spike 1 M2, part B1; plan G-0023)
//!
//! **What it's for.** To level a U-bend, a tank or a sea as ONE thing, the leveller (`level.rs`) needs to know which
//! water pixels belong together (a "body"), where each body's highest surface is, and where its lowest open spot is.
//! The connected-cells machinery (regions per chunk, links, walks, the capped rescan queue) is the generic engine in
//! `regions.rs`; this file is the WATER rule for it, plus the water-only questions (surface above, pressure).
//!
//! ```text
//!   WaterRule says:  member   = a liquid pixel with something other than air right under it
//!                               (FALLING water joins no body, so a waterfall never joins the basin above to the
//!                                pool below, and the leveller can't skip the fall by teleporting water down it)
//!                    a region = its highest surface (water with air above) and its lowest open spot (air touching
//!                               it, above or beside), with one example pixel of each
//!                    a body   = the highest surface and lowest open spot over its regions (ties: smallest key)
//!   Bodies = Regions<WaterRule> (regions.rs): built once, then only changed chunks are rescanned, ≤ a cap a tick
//! ```
//!
//! **Proof** (the project's rule for incremental code): the proptests at the bottom make random edits (water added
//! and removed, walls built and cut, at chunk edges and across the wrap seam) on a small wrapping world and check
//! after EVERY step that the incremental bodies equal a fresh build: regions, labels, links and bodies. The
//! mutation checks are listed on `incremental_equals_a_full_rebuild`.

use crate::regions::{BodyInfo, Cell, Key, Regions, Rule};
use sa_world::{Behaviour, CHUNK_PX, MaterialTable, World};

/// For every pixel byte: is it a liquid? (From the material table: only water today, but materials are data.)
pub type LiquidLut = [bool; 256];

/// Build the liquid lookup from a material table.
pub fn liquid_lut(table: &MaterialTable) -> LiquidLut {
    let mut lut = [false; 256];
    for (c, slot) in lut.iter_mut().enumerate() {
        *slot = table.kind(c as u8) == Behaviour::Liquid;
    }
    lut
}

/// The water rule for the region engine (see the file header).
#[derive(Clone, Debug)]
pub struct WaterRule {
    pub lut: LiquidLut,
}

/// What a water region keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaterRegion {
    /// The highest surface: the smallest world y of a water pixel with air right above it (`i64::MAX` = none, the
    /// region is covered).
    pub top_y: i64,
    /// One water pixel on that surface (x inside the strip, y).
    pub top_at: (i64, i64),
    /// The lowest open spot: the largest world y of an air pixel touching this water, above or beside it
    /// (`i64::MIN` = none, the region is sealed in).
    pub low_y: i64,
    /// One air pixel at that open spot.
    pub low_at: (i64, i64),
    /// Which rows hold any of this region's open spots: bit 0 = the row just above the chunk (an open spot over its
    /// top row), bit `ly + 1` = the chunk's own row `ly`. WHY (run 1's open issue 2): the lowest open spot can be the
    /// air pocket a submerged swimmer's box keeps dry; the leveller may never fill that, so it looks for the next open
    /// row up (`level.rs`), and this says which rows to look at without scanning the whole chunk.
    pub open_rows: u128,
    /// Does any of its water rest on something solid (not air, not water)? A lump of water falling through the air
    /// has water in it that isn't "falling" by the member rule (only its bottom row has air under it), but none of it
    /// rests on anything. WHY it matters: the leveller spread falling lumps sideways in mid-air, and on the Moon they
    /// spilled over a basin's wall (`moon-water-levels-slower`).
    pub rests: bool,
}

/// What a water body keeps: its highest surface and lowest open spot, the region holding each, and whether any of
/// it rests on something solid (a body that doesn't is a lump in mid-air: the leveller leaves it alone).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaterBody {
    pub top_y: i64,
    pub top_key: Key,
    pub low_y: i64,
    pub low_key: Key,
    pub rests: bool,
}

impl WaterBody {
    /// Has the body a surface, somewhere to pour into, and something it rests on (not a lump in mid-air)?
    pub fn open(&self) -> bool {
        self.top_y != i64::MAX && self.low_y != i64::MIN && self.rests
    }
}

impl Rule for WaterRule {
    type Summary = WaterRegion;
    type Total = WaterBody;

    fn member(&self, here: u8, below: u8) -> bool {
        self.lut[here as usize] && below != 0
    }

    fn start(&self) -> WaterRegion {
        WaterRegion {
            top_y: i64::MAX,
            top_at: (0, 0),
            low_y: i64::MIN,
            low_at: (0, 0),
            open_rows: 0,
            rests: false,
        }
    }

    /// WHY ties keep the earlier pixel: cells arrive in a fixed order, so a fresh build and a rescan pick the same
    /// example pixel.
    fn add(&self, r: &mut WaterRegion, c: &Cell) {
        // A member never has air under it, so "not water under it" means something solid.
        r.rests |= !self.lut[c.down as usize];
        // The open-row bits count from the row just above this cell's chunk (see `WaterRegion::open_rows`).
        let row_bit = |y: i64| 1u128 << (y - c.y.div_euclid(CHUNK_PX) * CHUNK_PX + 1);
        if c.up == 0 {
            if c.y < r.top_y {
                (r.top_y, r.top_at) = (c.y, (c.x, c.y));
            }
            if c.y - 1 > r.low_y {
                (r.low_y, r.low_at) = (c.y - 1, (c.x, c.y - 1));
            }
            r.open_rows |= row_bit(c.y - 1);
        }
        for (cell, ax) in [(c.left, c.x - 1), (c.right, c.x + 1)] {
            if cell == 0 {
                r.open_rows |= row_bit(c.y);
                if c.y > r.low_y {
                    (r.low_y, r.low_at) = (c.y, (ax, c.y));
                }
            }
        }
    }

    fn total(&self) -> WaterBody {
        WaterBody {
            top_y: i64::MAX,
            top_key: 0,
            low_y: i64::MIN,
            low_key: 0,
            rests: false,
        }
    }

    /// Regions arrive in key order, so a strict comparison keeps the smallest key on a tie.
    fn fold(&self, b: &mut WaterBody, k: Key, r: &WaterRegion) {
        b.rests |= r.rests;
        if r.top_y < b.top_y {
            (b.top_y, b.top_key) = (r.top_y, k);
        }
        if r.low_y > b.low_y {
            (b.low_y, b.low_key) = (r.low_y, k);
        }
    }
}

/// Every body of water on the planet (see the file header).
pub type Bodies = Regions<WaterRule>;

/// One body as [`Regions::infos`] lists it.
pub type Body = BodyInfo<WaterBody>;

impl Regions<WaterRule> {
    /// Build every body of water from scratch (a world load, or the water model switched back to Spike 1).
    pub fn water(world: &World, table: &MaterialTable) -> Bodies {
        let rule = WaterRule {
            lut: liquid_lut(table),
        };
        Regions::build(rule, world)
    }

    /// Is this byte a liquid?
    pub fn is_liquid(&self, cell: u8) -> bool {
        self.rule().lut[cell as usize]
    }

    // ---- B4: hooks for M3 (floating) and walls that burst (unused in M2) ----

    /// The surface over the water pixel (x, y): straight up its column through water to the first air (the y of the
    /// top water pixel); or, if the column is roofed over (rock above the water), the body's highest surface, which
    /// is what presses on water under a ceiling. None if (x, y) isn't in a body.
    pub fn surface_above(&self, world: &World, x: i64, y: i64) -> Option<i64> {
        let id = self.body_at(x, y)?;
        let mut top = y;
        while top > 0 && self.is_liquid(world.get_cell(x, top - 1)) {
            top -= 1;
        }
        if world.get_cell(x, top - 1) == 0 {
            Some(top)
        } else {
            self.infos().get(&id).map(|b| b.total.top_y)
        }
    }

    /// How hard the water presses at (x, y), in pixels of water at 1 g: its depth under
    /// [`Regions::surface_above`] (counting its own pixel) times the planet's gravity (`gravity_q10` = g × 1,024).
    /// None if (x, y) isn't in a body.
    pub fn pressure_px(&self, world: &World, x: i64, y: i64, gravity_q10: i64) -> Option<i64> {
        let surface = self.surface_above(world, x, y)?;
        Some(((y - surface + 1).max(0) * gravity_q10) >> 10)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use sa_world::{Material, WorldSize};

    const WATER: u8 = Material::Water as u8;

    fn table() -> MaterialTable {
        MaterialTable::builtin()
    }

    fn size(chunks_x: u32, chunks_y: u32) -> WorldSize {
        WorldSize { chunks_x, chunks_y }
    }

    fn sizes(b: &Bodies) -> Vec<u64> {
        let mut v: Vec<u64> = b.infos().values().map(|i| i.cells).collect();
        v.sort_unstable();
        v
    }

    /// Spike 002's second test, kept: a wall of water cut in two splits the body, and joining it again merges it.
    #[test]
    fn splitting_and_joining_a_body() {
        let mut world = World::new_filled(size(4, 2), 0, Material::Stone);
        for x in 10..200 {
            for y in 20..30 {
                world.set(x, y, Material::Water);
            }
        }
        let mut b = Bodies::water(&world, &table());
        assert_eq!(sizes(&b), vec![1900]);
        for y in 20..30 {
            world.set(100, y, Material::Stone);
        }
        b.note_changes(&world, 1);
        b.rescan(&world, 24, 1);
        assert_eq!(sizes(&b), vec![900, 990]);
        for y in 20..30 {
            world.set(100, y, Material::Water);
        }
        b.note_changes(&world, 2);
        b.rescan(&world, 24, 2);
        assert_eq!(sizes(&b), vec![1900]);
    }

    /// Falling water (air right under it) belongs to no region: a drop over a puddle doesn't join it.
    #[test]
    fn falling_pixels_join_nothing() {
        let mut w = World::new_filled(size(2, 2), 0, Material::Air);
        for x in 0..128 {
            w.set(x, 120, Material::Stone);
        }
        for x in 10..20 {
            w.set(x, 119, Material::Water); // a puddle on the floor
        }
        w.set(15, 100, Material::Water); // a drop falling above it
        let b = Bodies::water(&w, &table());
        assert_eq!(b.infos().len(), 1);
        assert_eq!(b.region_at(15, 100), None, "falling");
        assert!(b.region_at(15, 119).is_some());
        let puddle = b.infos().values().next().unwrap();
        let got = (puddle.cells, puddle.total.top_y, puddle.total.low_y);
        assert_eq!(got, (10, 119, 119));
    }

    /// The edges count: a region on a chunk's top row sees the air in the chunk above (a surface), and the lowest
    /// open spot can be across a chunk's side.
    #[test]
    fn surfaces_and_open_spots_across_chunk_edges() {
        let mut w = World::new_filled(size(2, 2), 0, Material::Stone);
        for x in 10..64 {
            w.set(x, 63, Material::Air);
            for y in 64..70 {
                w.set(x, y, Material::Water);
            }
        }
        w.set(64, 68, Material::Air); // beside the water, across the chunk edge
        let b = Bodies::water(&w, &table());
        let body = b.infos().values().next().unwrap().total;
        assert_eq!(body.top_y, 64, "a surface on the chunk's top row");
        assert_eq!(body.low_y, 68, "the open spot across the side edge");
        assert_eq!(b.region(body.low_key).summary.low_at, (64, 68));
    }

    // ---- B4 hooks ----

    #[test]
    fn pressure_in_a_tank_is_depth_times_g() {
        let mut w = World::new_filled(size(2, 2), 0, Material::Stone);
        for x in 10..40 {
            for y in 20..30 {
                w.set(x, y, Material::Air);
            }
            for y in 30..60 {
                w.set(x, y, Material::Water);
            }
        }
        let b = Bodies::water(&w, &table());
        assert_eq!(b.surface_above(&w, 20, 50), Some(30));
        assert_eq!(b.pressure_px(&w, 20, 30, 1024), Some(1), "the top row");
        assert_eq!(b.pressure_px(&w, 20, 59, 1024), Some(30), "30 px down");
        assert_eq!(b.pressure_px(&w, 20, 59, 512), Some(15), "half g");
        assert_eq!(b.pressure_px(&w, 5, 5, 1024), None, "not water");
    }

    /// In a U-bend, water under the stone between the arms is pressed by the body's highest surface.
    #[test]
    fn pressure_under_a_ceiling_comes_from_the_highest_surface() {
        let mut w = World::new_filled(size(2, 2), 0, Material::Stone);
        for y in 20..80 {
            for x in 10..20 {
                w.set(x, y, Material::Water); // left arm, surface at 20
            }
            for x in 40..50 {
                let m = if y < 60 {
                    Material::Air
                } else {
                    Material::Water
                };
                w.set(x, y, m); // right arm, surface at 60
            }
        }
        for y in 70..80 {
            for x in 20..40 {
                w.set(x, y, Material::Water); // the tunnel under the stone
            }
        }
        for x in 10..20 {
            w.set(x, 19, Material::Air);
        }
        let b = Bodies::water(&w, &table());
        assert_eq!(b.infos().len(), 1, "one body");
        assert_eq!(b.surface_above(&w, 30, 75), Some(20), "under the ceiling");
        assert_eq!(
            b.surface_above(&w, 45, 75),
            Some(60),
            "in the open right arm"
        );
        assert_eq!(b.pressure_px(&w, 30, 75, 1024), Some(56));
    }

    // ---- the required proptests ----

    /// One random edit: a rectangle (often 1 px) set to water, air or stone; x may cross the wrap seam.
    fn any_edit() -> impl Strategy<Value = (i64, i64, i64, i64, u8)> {
        (
            -10i64..202,
            0i64..192,
            prop_oneof![3 => Just(1i64), 1 => 1i64..30],
            prop_oneof![3 => Just(1i64), 1 => 1i64..30],
            prop_oneof![Just(WATER), Just(0u8), Just(Material::Stone as u8)],
        )
    }

    fn apply(w: &mut World, (x0, y0, ww, hh, cell): (i64, i64, i64, i64, u8)) {
        for y in y0..(y0 + hh).min(192) {
            for x in x0..x0 + ww {
                w.set_cell(x, y, cell);
            }
        }
    }

    /// A small wrapping world (3 × 3 chunks) with a stone floor, water and some walls to start from.
    fn start_world() -> World {
        let s = size(3, 3);
        let mut w = World::new_filled(s, 0, Material::Air);
        for x in 0..s.width_px() {
            for y in 180..192 {
                w.set(x, y, Material::Stone);
            }
            for y in 120..180 {
                let m = if x % 50 < 4 {
                    Material::Stone
                } else {
                    Material::Water
                };
                w.set(x, y, m);
            }
        }
        w
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

        /// THE required test (plan B1; spike 002's first test as a proptest): after EVERY random edit, the
        /// incremental bodies equal a fresh build (regions, labels, links and bodies).
        ///
        /// Mutation-checked three ways (each break made this test or the next one fail, then was undone):
        /// (1) drop the left-edge relink in `Regions::relink`; (2) skip the re-walk of seeds in `Regions::apply`;
        /// (3) forget one dirty chunk in `Regions::note_changes`.
        #[test]
        fn incremental_equals_a_full_rebuild(edits in prop::collection::vec(any_edit(), 1..25)) {
            let mut w = start_world();
            let mut b = Bodies::water(&w, &table());
            for (t, e) in edits.into_iter().enumerate() {
                apply(&mut w, e);
                let tick = t as u64 + 1;
                b.note_changes(&w, tick);
                while b.waiting_chunks() > 0 {
                    b.rescan(&w, usize::MAX, tick);
                }
                prop_assert_eq!(b.canonical(), Bodies::water(&w, &table()).canonical());
            }
        }

        /// The same with the cap on (1–3 chunks a tick) and edits landing while chunks still wait: once the queue
        /// empties (within a bounded number of ticks: nothing waits for ever), the bodies equal a fresh build.
        #[test]
        fn a_capped_queue_catches_up(edits in prop::collection::vec(any_edit(), 1..12), cap in 1usize..4) {
            let mut w = start_world();
            let mut b = Bodies::water(&w, &table());
            let mut tick = 0;
            for e in edits {
                apply(&mut w, e);
                tick += 1;
                b.note_changes(&w, tick);
                b.rescan(&w, cap, tick);
            }
            for _ in 0..200 {
                if b.waiting_chunks() == 0 { break; }
                tick += 1;
                b.rescan(&w, cap, tick);
            }
            prop_assert_eq!(b.waiting_chunks(), 0);
            prop_assert_eq!(b.canonical(), Bodies::water(&w, &table()).canonical());
        }

        /// Run 2 (open issue 3): the server tells the bodies only which chunks changed (`note_changes_in`, from its
        /// changed-chunk news) instead of every chunk's counter being looked at. Given the chunks each edit touched,
        /// the bodies still equal a fresh build after every step. Also exercises `apply`'s same-links way (most
        /// 1-px edits keep a chunk's links) against its slow way: mutation-checked by making `try_same_links` skip
        /// the link comparison, and by skipping `refold` (each break made this test fail, then was undone).
        #[test]
        fn listed_changes_equal_a_full_rebuild(edits in prop::collection::vec(any_edit(), 1..25)) {
            let mut w = start_world();
            let mut b = Bodies::water(&w, &table());
            for (t, e) in edits.into_iter().enumerate() {
                apply(&mut w, e);
                let (x0, y0, ww, hh, _) = e;
                let mut chunks = Vec::new();
                for cy in y0.div_euclid(64)..=(y0 + hh - 1).min(191).div_euclid(64) {
                    for cx in x0.div_euclid(64)..=(x0 + ww - 1).div_euclid(64) {
                        chunks.push((cx, cy));
                    }
                }
                let tick = t as u64 + 1;
                b.note_changes_in(&w, chunks, tick);
                while b.waiting_chunks() > 0 {
                    b.rescan(&w, usize::MAX, tick);
                }
                prop_assert_eq!(b.canonical(), Bodies::water(&w, &table()).canonical());
            }
        }
    }
}
