//! **Still rows**: skipping a row of water that can only stay put this step (Spike 1 M3 run 5b, the sea tick's speed).
//!
//! In a sea most awake water is deep inside the body: water above it, water or rock round it. The per-pixel rules in
//! `liquid.rs` already end such a pixel quickly ("the inside of a pool"), but only after asking about currents, its
//! fall budget and its fall counter, about 10 pixel reads each. On the sea that was most of a 5 ms tick.
//!
//! This file answers the same question for a whole row at once, BEFORE any pixel in it runs: if every pixel in the row
//! would do nothing at all, the row is skipped. Nothing changes but the time:
//!
//! ```text
//!   row y can be skipped when, for x from the chunk's left edge − 1 to its right edge + 1:
//!     · no pixel in rows y and y + 1 is air        → nothing can fall, slide or flow anywhere (and no surge: that
//!                                                    needs air above)
//!     · every water pixel in row y has water above → each is "under pressure", the quick way out in `liquid.rs`
//!     · no sand or other powder in row y           → powder may sink into the water below, so it must run
//!     · no water in the row has a fall counter     → dropping or keeping a counter is a change
//!     · no player's box near rows y − 1 .. y + 1   → water beside a player remembers its chunk for that player
//! ```
//!
//! Each line mirrors one rule of [`Pass::liquid`](super::Pass); if one of those rules changes, this check must change
//! with it. The test `still_rows_change_nothing` steps worlds with and without the skip and compares every byte.

use super::Pass;
use sa_world::{Behaviour, CHUNK, CHUNK_PX};

impl Pass<'_> {
    /// Can every pixel in row `ly` of planet chunk (cx, cy) only stay put this step? (See the file header for the
    /// rules.) False whenever in doubt: then the row runs pixel by pixel as before.
    pub(super) fn row_stays_put(&self, cx: i64, cy: i64, ly: usize) -> bool {
        if !self.sim.shortcuts {
            return false;
        }
        let (x0, y) = (cx * CHUNK_PX, cy * CHUNK_PX + ly as i64);
        if self.sim.falling.row_bits(x0, y) != 0 {
            return false; // a fall counter in the row: `liquid` would drop or keep it
        }
        if self.t.water_displace && self.player_near(x0, y) {
            return false; // `hold_if_beside_player` looks at rows y − 1 ..= y + 1, `beside_player_px` either side
        }
        // The neighbour columns either side (in the next chunks): only "not air" matters there.
        for x in [x0 - 1, x0 + CHUNK_PX] {
            if self.world.get_cell(x, y) == 0 || self.world.get_cell(x, y + 1) == 0 {
                return false;
            }
        }
        if ly == 0 || ly == CHUNK - 1 {
            // The row above or below is in another chunk: ask pixel by pixel (rare: 2 rows in 64).
            return (x0..x0 + CHUNK_PX).all(|x| self.column_stays_put(x, y));
        }
        // WHY the chunk's own bytes: this check runs for every row of every awake chunk, so it must cost far less
        // than the 64 pixels it saves (a slice read, not a world lookup, per pixel).
        let cells = self.world.chunk_cells(cx, cy);
        let row = |l: usize| &cells[l * CHUNK..(l + 1) * CHUNK];
        let (above, here, below) = (row(ly - 1), row(ly), row(ly + 1));
        (here.iter().zip(above).zip(below)).all(|((&h, &a), &b)| self.stays_put(h, a, b))
    }

    /// The pixel-by-pixel form of the check, for a row at a chunk's top or bottom edge.
    fn column_stays_put(&self, x: i64, y: i64) -> bool {
        let (here, above, below) = (
            self.world.get_cell(x, y),
            self.world.get_cell(x, y - 1),
            self.world.get_cell(x, y + 1),
        );
        self.stays_put(here, above, below)
    }

    /// One pixel `here` (with `above` and `below` it) stays put: neither it nor the pixel below is air, and it is
    /// rock-like, or water with water above it.
    fn stays_put(&self, here: u8, above: u8, below: u8) -> bool {
        if here == 0 || below == 0 {
            return false;
        }
        match self.table.kind(here) {
            Behaviour::Static => true,
            Behaviour::Powder => false,
            Behaviour::Liquid => self.table.kind(above) == Behaviour::Liquid,
        }
    }

    /// Is any player's box beside the row (rows y − 1 ..= y + 1, the chunk's columns and `beside_player_px` either
    /// side)? Exactly the union of the rectangles `hold_if_beside_player` would look at for each pixel in the row.
    fn player_near(&self, x0: i64, y: i64) -> bool {
        let r = self.beside_player_px();
        (self.obstacles.iter())
            .any(|o| o.overlaps(x0 - r, y - 1, x0 + CHUNK_PX + r, y + 2, self.width))
    }
}

#[cfg(test)]
mod tests {
    use crate::test_world::{fill, floor_world};
    use crate::water::WaterRules;
    use crate::{Obstacle, Sim, SimTuning};
    use sa_world::{Material, MaterialTable, World};

    /// A deep pool with a falling lump of water, sand dropped in, a stone in the water and a swimmer: everything the
    /// row check must say no to, next to plenty of rows it may skip.
    fn busy_pool() -> World {
        let mut w = floor_world(); // 4 × 4 chunks, stone from row 240
        let (water, sand, stone) = (
            Material::Water as u8,
            Material::Sand as u8,
            Material::Stone as u8,
        );
        fill(&mut w, 0, 120, 256, 240, water); // wall to wall (the world wraps), 120 px deep
        fill(&mut w, 40, 60, 72, 90, water); // a lump falling into it
        fill(&mut w, 150, 80, 158, 100, sand); // sand that will sink
        fill(&mut w, 200, 170, 216, 186, stone); // a rock in the water
        fill(&mut w, 100, 140, 110, 162, 0); // a swimmer's pushed-dry box
        w
    }

    /// One step's result: the world's fingerprint, the pixels moved and the awake chunks.
    type StepResult = (u64, usize, Vec<(i64, i64)>);

    /// Step the busy pool `steps` times with the shortcuts on or off; every step's result, and the rows skipped in
    /// all.
    fn run(skip: bool, spike1: bool, steps: u64) -> (Vec<StepResult>, usize) {
        let mut w = busy_pool();
        let mut sim = Sim::new(w.size());
        sim.shortcuts = skip;
        let rules = WaterRules {
            spike1,
            falling_speeds_up: spike1,
            currents: spike1,
            ..WaterRules::default()
        };
        sim.set_water(rules);
        let (t, table) = (SimTuning::default(), MaterialTable::builtin());
        let swimmer = [Obstacle {
            id: 0,
            x: 100,
            y: 140,
            w: 10,
            h: 22,
        }];
        sim.wake_rect(0, 0, 256, 256);
        let mut skipped = 0;
        let steps = (1..=steps)
            .map(|tick| {
                sim.step(&mut w, &table, &t, &swimmer, tick);
                skipped += sim.stats.still_rows;
                (w.fingerprint(), sim.stats.moved_px, sim.active_chunks())
            })
            .collect();
        (steps, skipped)
    }

    /// Run 5b (E-0016): skipping still rows changes nothing at all, step by step, on Spike 0's and Spike 1's water
    /// (and it does skip rows: otherwise the test would prove nothing).
    #[test]
    fn still_rows_change_nothing() {
        for spike1 in [false, true] {
            let ((on, skipped), (off, none)) = (run(true, spike1, 300), run(false, spike1, 300));
            assert!(
                skipped > 1000,
                "spike1 {spike1}: only {skipped} rows skipped"
            );
            assert_eq!(none, 0);
            for (i, (a, b)) in on.iter().zip(&off).enumerate() {
                assert_eq!(a, b, "spike1 {spike1}: step {} differs", i + 1);
            }
        }
    }
}
