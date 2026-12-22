//! # Water a floating body pushes aside goes out beside it, never up through it (fix run 8, E-0041)
//!
//! **What it's for.** A boat resting on water bobs by a fraction of a pixel. Each time its outline covers a new row of
//! water pixels, those pixels are pushed aside (`push_aside` in `crumble.rs`). The shared quick rule, `find_room`,
//! takes the nearest free spot, and for a pixel under the middle of a 136 px wide hull that was straight UP, through
//! the hull, onto the deck (the sides were more than 64 px away). That water ran off the deck's ends, splashed beside
//! the boat, kicked the wave springs, and the waves rocked the boat again: decks never dry (E-0034) and a harbour
//! that never fell asleep (E-0026).
//!
//! ```text
//!   a floating body's outline newly covers a WATER pixel (setting floating.water_out_beside on)
//!        │  (the quick rule is skipped: its nearest spot is up through the hull)
//!        ▼
//!   the far search (displace.rs, beside = true), from every such pixel at once, from both ends of the row in turn:
//!     through water, and sideways or down through the hull ── never a step UP into a hull
//!     through air only along spots that rest on the world's water or ground ── never on a hull
//!        ▼
//!   the nearest such spots: the sea's surface beside the hull, one thin layer spreading outward
//! ```
//!
//! WHY a thin layer, not the nearest air: the nearest air beside a hull is a mound (every pixel climbs the same column
//! or the same diamond), which raised the waterline the boat reads on one side and rocked it; spread along the surface
//! the sea simply rises a little, as real water does. WHY from both ends: the search hands out homes in queue order,
//! and a left-to-right queue gave the left side more water, so the float-boat rested 2° tilted.
//!
//! **Which bodies.** Every piece the floating step found touching water this tick (`floating/buoyancy.rs` sets the
//! list before the physics step), only for WATER pixels: sand or crumbs a boat pushes on a beach still go the old way.
//!
//! **Why behind a setting.** It changes where pushed-aside water lands, so every script with a floating body in
//! water can change. `floating.water_out_beside` off gives exactly the game before fix run 8.
//!
//! **Never above its sea (fix run 9, E-0047/E-0051).** The search walks through water in every direction, so it also
//! climbed any column of water already standing above the sea and put the next pixels on top of it. A small plank
//! floating on such a column then sank into its own pushed-aside water, rode up on it, and built a hollow tower a
//! hundred pixels tall in seconds (a sinking boat raised the sea round the plank and started it; Hearty saw the
//! towers and thin spikes over sunk boats). Now each floating body gets a ceiling: the lowest open spot of the body of
//! water it floats in (the sea's own surface: `WaterBody::low_y`) less `floating.beside_max_rise_px`, and air above
//! it is never a home. Pixels that find no home under it go where fix run 8 put them (nothing is ever kept inside a
//! body). `floating.beside_max_rise_px` below 0 = no ceiling, exactly fix run 8.
//!
//! ```text
//!   plank ▄▄           ← before: homes on the column's top, the plank rides up, the column grows (a tower)
//!   ~~~~█  █~~~~~~~~~   ← now: homes no higher than the sea's surface + max rise: the layer spreads along the sea
//! ```

use super::Crumble;
use std::collections::{BTreeMap, BTreeSet};

impl Crumble {
    /// Fix run 8: the floating bodies whose pushed-aside water goes out beside them this tick (see the file header).
    /// Empty = the old rule for every piece.
    pub(crate) fn set_water_beside(&mut self, ids: BTreeSet<u32>) {
        self.water_beside = ids;
    }

    /// Fix run 9 (E-0047/E-0051): for each floating body, the highest world row its pushed-aside water may go to (see
    /// the file header's last part). Empty = no limit, exactly fix run 8.
    pub(crate) fn set_beside_ceilings(&mut self, ceilings: BTreeMap<u32, i64>) {
        self.beside_ceiling = ceilings;
    }
}

#[cfg(test)]
mod tests {
    use super::super::displace;
    use crate::tests::flat_world;
    use sa_sim::PixelMask;
    use sa_world::{Material, MaterialTable, World};

    /// A pool of water over the flat world's ground (rows 150..200, x 0..500) with a hull outline `x0..x1` over rows
    /// 140..160 (its bottom 10 rows under the water), the way a resting boat sits.
    fn pool_with_hull(x0: i64, x1: i64) -> (World, PixelMask) {
        let mut w = flat_world();
        for y in 150..200 {
            for x in 0..500 {
                w.set(x, y, Material::Water);
            }
        }
        let mut mask = PixelMask::new(w.size());
        for y in 140..160 {
            for x in x0..x1 {
                mask.insert(x, y);
            }
        }
        (w, mask)
    }

    /// The water under a hull's bottom row (as a resting boat's dip covers it).
    fn bottom_row(x0: i64, x1: i64) -> Vec<(i64, i64, u8)> {
        (x0..x1).map(|x| (x, 159, 1)).collect()
    }

    /// Fail-first (E-0041): the old search sends some of the water under a wide hull up through it onto its top.
    #[test]
    fn the_old_search_puts_water_on_the_hull() {
        let table = MaterialTable::builtin();
        let (w, mask) = pool_with_hull(100, 236); // 136 px, as wide as the harbour's boat
        let stuck = bottom_row(100, 236);
        let old = displace::nearest_free(&w, &table, &mask, &[], &stuck, 65_536, false, None);
        assert!(
            old.iter().any(|&(x, y)| (100..236).contains(&x) && y < 140),
            "before fix run 8, water went up through the hull"
        );
    }

    /// With `beside`, every home is on the sea's surface beside the hull (row 149, outside its columns), none on it,
    /// all of them are found, and the two sides get the same share.
    #[test]
    fn beside_puts_water_on_the_surface_beside_a_hull_evenly() {
        let table = MaterialTable::builtin();
        let (w, mask) = pool_with_hull(100, 236);
        let stuck = bottom_row(100, 236);
        let homes = displace::nearest_free(&w, &table, &mask, &[], &stuck, 65_536, true, None);
        assert_eq!(homes.len(), stuck.len(), "a home for every pixel");
        for &(x, y) in &homes {
            assert!(!(100..236).contains(&x), "home ({x}, {y}) is over the hull");
            assert_eq!(y, 149, "home ({x}, {y}) isn't on the surface: a mound");
        }
        let left = homes.iter().filter(|&&(x, _)| x < 100).count() as i64;
        let right = homes.len() as i64 - left;
        assert!(
            (left - right).abs() <= 2,
            "left {left}, right {right}: one side got more"
        );
    }

    /// Fix run 9 (E-0047/E-0051): a small plank floats in the top of a column of water standing 40 px above the sea
    /// (16 px wide). Without a ceiling its pushed-aside water goes on the column's top beside it (how a plank built
    /// itself a tower); with the ceiling at the sea's surface every home is on the sea, none on the column.
    #[test]
    fn the_ceiling_keeps_pushed_water_off_a_column_above_the_sea() {
        let table = MaterialTable::builtin();
        let (mut w, _) = pool_with_hull(0, 0);
        for y in 110..150 {
            for x in 96..112 {
                w.set(x, y, Material::Water); // the column on the sea (the sea's top row is 150)
            }
        }
        let mut mask = PixelMask::new(w.size());
        for y in 105..115 {
            for x in 100..108 {
                mask.insert(x, y); // the plank, its bottom 5 rows in the column's top
                w.set(x, y, Material::Air);
            }
        }
        let stuck: Vec<(i64, i64, u8)> = (100..108).map(|x| (x, 114, 1)).collect();
        let free = displace::nearest_free(&w, &table, &mask, &[], &stuck, 65_536, true, None);
        assert!(
            free.iter().any(|&(_, y)| y < 149),
            "fail-first: without a ceiling the water goes onto the column: {free:?}"
        );
        let capped =
            displace::nearest_free(&w, &table, &mask, &[], &stuck, 65_536, true, Some(149));
        assert_eq!(capped.len(), stuck.len(), "a home for every pixel");
        for &(x, y) in &capped {
            assert_eq!(y, 149, "home ({x}, {y}) is above the sea");
        }
    }
}
