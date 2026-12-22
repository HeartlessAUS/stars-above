//! # Falling water speeds up (Spike 1 M2, part C1; plan G-0023)
//!
//! **What it's for.** In Spike 0 a drop falls the same distance every tick (`fall_px` − ½ at 1 g: 3.5 px a tick =
//! 210 px/s), however far it has fallen, so a waterfall pours like syrup. Here a water pixel that fell its WHOLE
//! budget last step keeps a small counter (ticks spent falling), and its budget grows with it:
//!
//! ```text
//!   budget = Spike 0's budget  +  ticks fallen × accel × g        (accel: 0.25 px a tick, a tick = 900 px/s² at 1 g)
//!            capped at the top speed (water.fall_top_speed, 600 px/s = 10 px a tick), never below Spike 0's budget
//!   landed, slid or flowed sideways ──► the counter is dropped (it starts again from 0 next fall)
//!   blocked by water that is itself falling ──► the counter is kept (a falling lump falls together)
//! ```
//!
//! **Why a side table and not a flag in the pixel's byte:** the byte's two flag bits already mean "loose" or
//! "fixed" to about 26 files (review R-0007 warned about this). Falling water is rare (a stream, a splash), so a
//! small table of the pixels that are falling right now costs next to nothing: a bit set says which pixels have a
//! counter (two array reads, so pool water that can't fall pays nothing), and an ordered map holds the counters.
//! After every step, entries whose pixel isn't water any more (something else moved it) are dropped, so every entry
//! always sits on a water pixel (a proptest checks it).
//!
//! **Whole numbers only:** the extra fall is worked out in 1/256 px with a hashed roll for the fraction, like the
//! rest of the simulation, so runs repeat exactly on every PC.
//!
//! Chunks the simulation zone leaves out this tick (M0's far chunks) aren't stepped, so their pixels' counters simply
//! wait with them. With the switch off (or water model Spike 0) nothing here runs and the budget is Spike 0's exactly.

use crate::PixelMask;
use sa_world::{MaterialTable, World, WorldSize, noise::hash01};
use std::collections::BTreeMap;

/// A random salt for the extra fall's fraction roll (so it doesn't line up with the base budget's roll).
const ROLL_SALT: u64 = 0xfa11_5eed;

/// The falling water pixels and how many ticks each has fallen (see the file header).
#[derive(Clone, Debug)]
pub struct Falling {
    /// Which pixels have a counter (cheap to ask).
    has: PixelMask,
    /// The counters, by (y, x) so the order is the same on every run.
    ticks: BTreeMap<(i64, i64), u8>,
    /// The most pixels one drop fell in one step since the stats were last taken (for `FallSpeedPeak`).
    pub peak_px: i64,
    /// Run 2 (slice D2): drops that were falling and have just landed, (x, y where it landed, px it could fall that
    /// step), at most [`MAX_LANDINGS`] since the server last took them: the server kicks waves where they hit water.
    pub landings: Vec<(i64, i64, i64)>,
}

/// The most landings remembered between ticks (the rest are looks only, so they're simply not remembered).
const MAX_LANDINGS: usize = 256;

impl Falling {
    /// An empty table for a world this size.
    pub fn new(size: WorldSize) -> Falling {
        Falling {
            has: PixelMask::new(size),
            ticks: BTreeMap::new(),
            peak_px: 0,
            landings: Vec::new(),
        }
    }

    /// How many pixels are falling with a counter.
    pub fn len(&self) -> usize {
        self.ticks.len()
    }

    /// No pixel falling?
    pub fn is_empty(&self) -> bool {
        self.ticks.is_empty()
    }

    /// Which pixels of one chunk row have a counter: bit lx is pixel (x0 + lx, y), `x0` a chunk's left edge (run 5b,
    /// for skipping still rows in `motion.rs`). 0 = none of them.
    pub fn row_bits(&self, x0: i64, y: i64) -> u64 {
        if self.ticks.is_empty() {
            return 0;
        }
        self.has.row_bits(x0, y)
    }

    /// The counter of the pixel at (x, y): ticks it has fallen (0 = none). `x` is wrapped by the bit set.
    pub fn ticks_at(&self, x: i64, y: i64, width: i64) -> u8 {
        if self.ticks.is_empty() || !self.has.contains(x, y) {
            return 0;
        }
        self.ticks
            .get(&(y, x.rem_euclid(width)))
            .copied()
            .unwrap_or(0)
    }

    fn take(&mut self, x: i64, y: i64, width: i64) -> u8 {
        if self.ticks.is_empty() || !self.has.contains(x, y) {
            return 0;
        }
        self.has.remove(x, y);
        self.ticks.remove(&(y, x.rem_euclid(width))).unwrap_or(0)
    }

    fn put(&mut self, x: i64, y: i64, width: i64, n: u8) {
        self.has.insert(x, y);
        self.ticks.insert((y, x.rem_euclid(width)), n);
    }

    /// The budget for the drop at (x, y): Spike 0's `base` budget plus its speed-up, capped at the top speed but
    /// never below `base` (see the file header). `speed` = (acceleration, top speed), both in 1/256 px a tick.
    pub fn budget(
        &self,
        x: i64,
        y: i64,
        width: i64,
        base: i64,
        tick: u64,
        speed: (i64, i64),
    ) -> i64 {
        let (accel_q8, top_q8) = speed;
        let n = self.ticks_at(x, y, width) as i64;
        if n == 0 {
            return base;
        }
        let roll = (hash01(tick ^ ROLL_SALT, x, y) * 256.0) as i64; // 0..255: the fraction, rolled
        let extra = (n * accel_q8 + roll) >> 8;
        (base + extra).min(top_q8 >> 8).max(base)
    }

    /// The drop at (x, y) had `budget` and fell `fell` px (0 = didn't fall). Its counter goes with it: +1 if it fell
    /// the whole budget; kept as it is if it was stopped by falling water just under it (`stopped_by_falling`);
    /// otherwise dropped (it landed). Also notes the step's fastest drop.
    pub fn fell(
        &mut self,
        x: i64,
        y: i64,
        width: i64,
        fell: i64,
        budget: i64,
        stopped_by_falling: bool,
    ) {
        self.peak_px = self.peak_px.max(fell);
        let n = self.take(x, y, width);
        if fell > 0 && fell == budget {
            self.put(x, y + fell, width, n.saturating_add(1));
        } else if stopped_by_falling && n > 0 {
            self.put(x, y + fell, width, n);
        } else if n > 0 && self.landings.len() < MAX_LANDINGS {
            self.landings.push((x.rem_euclid(width), y + fell, budget)); // it was falling and has landed
        }
    }

    /// The drop at (x, y) slid or flowed sideways (or something else took it): its counter is dropped.
    pub fn stopped(&mut self, x: i64, y: i64, width: i64) {
        self.take(x, y, width);
    }

    /// After a step: drop every entry whose pixel isn't a liquid any more (a player, a piece or a tool moved it).
    pub fn prune(&mut self, world: &World, table: &MaterialTable) {
        if self.ticks.is_empty() {
            return;
        }
        let gone: Vec<(i64, i64)> = (self.ticks.keys())
            .filter(|&&(y, x)| table.kind(world.get_cell(x, y)) != sa_world::Behaviour::Liquid)
            .copied()
            .collect();
        for (y, x) in gone {
            self.has.remove(x, y);
            self.ticks.remove(&(y, x));
        }
    }

    /// Forget every counter (water model switched to Spike 0, or speed-up off): the pixels stay where they are.
    pub fn clear(&mut self) {
        self.has.clear();
        self.ticks.clear();
        self.landings.clear();
    }

    /// Every entry, for tests: ((x, y), ticks fallen).
    #[cfg(test)]
    pub(crate) fn entries(&self) -> Vec<((i64, i64), u8)> {
        self.ticks.iter().map(|(&(y, x), &n)| ((x, y), n)).collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::test_world::{count, fill};
    use crate::{Sim, SimTuning, WaterRules};
    use proptest::prelude::*;
    use sa_world::{Material, MaterialTable, World, WorldSize};

    const WATER: u8 = Material::Water as u8;

    /// A 2 × 8 chunk world (128 × 512 px) with a stone floor at y 440 and a 4 × 4 lump of water at y 20..24.
    fn drop_world() -> World {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 2,
                chunks_y: 8,
            },
            0,
            Material::Air,
        );
        fill(&mut w, 0, 440, 128, 512, Material::Stone as u8);
        fill(&mut w, 60, 20, 64, 24, WATER);
        w
    }

    /// Ticks until every pixel of the lump has landed (all 16 within 8 px of the floor), and the fastest step seen.
    fn land_time(g: f64, rules: WaterRules) -> (u64, i64) {
        let mut w = drop_world();
        let mut sim = Sim::new(w.size());
        sim.set_water(rules);
        sim.wake_rect(0, 0, 128, 512);
        let t = SimTuning {
            gravity_g: g,
            ..SimTuning::default()
        };
        let table = MaterialTable::builtin();
        let mut peak = 0;
        for tick in 1..2000 {
            sim.step(&mut w, &table, &t, &[], tick);
            peak = peak.max(sim.take_fall_peak_px());
            assert_eq!(
                count(&w, 0, 0, 128, 512, |c| c == WATER),
                16,
                "nothing made or lost"
            );
            if count(&w, 0, 432, 128, 440, |c| c == WATER) == 16 {
                return (tick, peak);
            }
        }
        panic!("never landed");
    }

    /// The plan's numbers (C1): a 400 px drop lands at least 40% sooner than Spike 0's at 1 g (the maths says about
    /// 57%), never faster than the top speed; slower on the Moon; Spike 0's rules give Spike 0's time exactly.
    #[test]
    fn a_long_drop_lands_sooner_and_never_beats_the_top_speed() {
        let (old, _) = land_time(1.0, WaterRules::default());
        let (new, peak) = land_time(1.0, WaterRules::spike1());
        println!(
            "400 px drop at 1 g: Spike 0 {old} ticks, Spike 1 {new} ticks (fastest step {peak} px)"
        );
        assert!(new * 10 <= old * 6, "at least 40% sooner: {new} vs {old}");
        assert!(
            peak <= 10,
            "never above the top speed (10 px a tick = 600 px/s): {peak}"
        );
        let (moon, _) = land_time(0.165, WaterRules::spike1());
        assert!(moon > new * 2, "slower on the Moon: {moon} vs {new}");
        let top = WaterRules {
            fall_top_q8: 1024,
            ..WaterRules::spike1()
        };
        let (_, capped) = land_time(1.0, top);
        assert!(capped <= 4, "a lower top speed holds: {capped}");
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

        /// After every step, every entry in the side table sits on a water pixel, and no water is made or lost.
        #[test]
        fn every_entry_sits_on_water(
            lumps in prop::collection::vec((0i64..128, 0i64..300, 1i64..8, 1i64..8), 1..6),
            ledges in prop::collection::vec((0i64..128, 100i64..430, 1i64..40), 0..5),
            g in prop_oneof![Just(1.0f64), Just(0.165), Just(2.5)],
        ) {
            let mut w = drop_world();
            for (x, y, wd) in ledges { fill(&mut w, x, y, x + wd, y + 2, Material::Stone as u8); }
            for (x, y, wd, h) in lumps { fill(&mut w, x, y, x + wd, y + h, WATER); }
            let start = count(&w, 0, 0, 128, 512, |c| c == WATER);
            let mut sim = Sim::new(w.size());
            sim.set_water(WaterRules::spike1());
            sim.wake_rect(0, 0, 128, 512);
            let t = SimTuning { gravity_g: g, ..SimTuning::default() };
            let table = MaterialTable::builtin();
            for tick in 1..150 {
                sim.step(&mut w, &table, &t, &[], tick);
                for ((x, y), n) in sim.falling.entries() {
                    prop_assert_eq!(w.get_cell(x, y), WATER, "entry ({}, {}) ticks {}", x, y, n);
                }
            }
            prop_assert_eq!(count(&w, 0, 0, 128, 512, |c| c == WATER), start);
        }
    }
}
