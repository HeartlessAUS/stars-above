//! # Water standing on a floating ship's deck (fix run 8, E-0041 / E-0034): a measurement for logs and checks
//!
//! **What it's for.** Hearty: "ships deck cannot be clear of water". Fix run 8 found why (a resting boat's dip pushed
//! the water under its keel up through the hull, `crumble/beside.rs`) and this counts the result, so the harness can
//! check a resting deck stays dry and the flight log shows it if it ever comes back (bug reporting is a living
//! feature).
//!
//! ```text
//!   every floating ship ──► each pixel on its top surface (a hull pixel with no hull pixel above it)
//!        └─► count the world water pixels standing straight above it that are higher than the water beside the ship
//!            (its waterline, less a 1 px margin for the waves' ripple)
//! ```
//!
//! WHY "above the waterline": water lying on a sloped bow under the sea's surface is just the sea; water above the
//! surface can only be standing on the ship. A sinking ship's deck goes under, and then its water counts as sea.

use super::column_read::{CellCursor, MaskCursor};
use crate::Server;
use sa_sim::PixelMask;
use sa_world::{Behaviour, MaterialTable, World};

/// How far (px) up from a deck pixel the count looks. Not a setting: it's a measuring limit, not a feel number; a
/// puddle deeper than a chunk would be a flood the room water checks see anyway.
const DECK_SCAN_PX: i64 = 64;

/// How far (px) above the waterline beside the ship water must stand to count. Not a setting, for the same reason:
/// the waves' ripple reaches about a pixel.
const WATERLINE_MARGIN_PX: f64 = 1.0;

impl Server {
    /// Water pixels standing on every floating ship's top surfaces now (see the file header). 0 with buoyancy off.
    pub fn deck_water_px(&self) -> u64 {
        let mask = self.crumble.mask();
        let mut n = 0;
        for (id, info) in &self.floating.bodies {
            let Some(p) = (self.crumble.pieces().get(id)).filter(|p| self.body_caps(p.id).aboard)
            else {
                continue;
            };
            n += standing_water(
                &self.world,
                &self.materials,
                &mask,
                &p.footprint,
                info.waterline,
            );
        }
        n
    }
}

/// The water pixels standing above `footprint`'s top surface (pixels with nothing of `mask` above them) and higher
/// than `waterline` (px, y down) less [`WATERLINE_MARGIN_PX`].
pub(crate) fn standing_water(
    world: &World,
    table: &MaterialTable,
    mask: &PixelMask,
    footprint: &[(i64, i64)],
    waterline: f64,
) -> u64 {
    // M3 close-out (P1 speed): the world and the mask are read through cursors that remember the last chunk (the
    // same bytes and bits as `World::get_cell` / `PixelMask::contains`); a count doesn't depend on the order.
    // `standing_water_old` (kept for the test) is the pixel-by-pixel version.
    let width = world.size().width_px();
    let (mut cells, mut bits) = (CellCursor::new(world), MaskCursor::new(mask, width));
    let mut n = 0;
    for &(x, y) in footprint {
        if bits.contains(x, y - 1) {
            continue; // not on the top surface
        }
        let mut above = y - 1;
        while y - above <= DECK_SCAN_PX
            && (above + 1) as f64 <= waterline - WATERLINE_MARGIN_PX
            && table.kind(cells.get(x, above)) == Behaviour::Liquid
        {
            n += 1;
            above -= 1;
        }
    }
    n
}

/// The pixel-by-pixel [`standing_water`] (fix run 8), kept for the test that the cursor version agrees.
#[cfg(test)]
fn standing_water_old(
    world: &World,
    table: &MaterialTable,
    mask: &PixelMask,
    footprint: &[(i64, i64)],
    waterline: f64,
) -> u64 {
    let mut n = 0;
    for &(x, y) in footprint {
        if mask.contains(x, y - 1) {
            continue; // not on the top surface
        }
        let mut above = y - 1;
        while y - above <= DECK_SCAN_PX
            && (above + 1) as f64 <= waterline - WATERLINE_MARGIN_PX
            && table.kind(world.get_cell(x, above)) == Behaviour::Liquid
        {
            n += 1;
            above -= 1;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::flat_world;
    use sa_world::Material;

    /// A 20 px wide deck at row 140 with sea beside it at row 150: a puddle 3 deep on the deck counts, water against
    /// the hull under the waterline doesn't.
    #[test]
    fn only_water_above_the_sea_on_a_deck_counts() {
        let mut w = flat_world();
        let table = MaterialTable::builtin();
        let mut mask = PixelMask::new(w.size());
        let mut footprint = Vec::new();
        for y in 140..160 {
            for x in 100..120 {
                mask.insert(x, y);
                footprint.push((x, y));
            }
        }
        assert_eq!(
            standing_water(&w, &table, &mask, &footprint, 150.0),
            0,
            "a dry deck"
        );
        for y in 137..140 {
            for x in 105..110 {
                w.set(x, y, Material::Water);
            }
        }
        assert_eq!(standing_water(&w, &table, &mask, &footprint, 150.0), 15);
        assert_eq!(
            standing_water(&w, &table, &mask, &footprint, 138.5),
            0,
            "a deck under the sea's surface: its water is the sea"
        );
    }

    /// M3 close-out (P1 speed): the cursor version counts what the pixel-by-pixel one counts for ragged decks and
    /// puddles all over a world, at several waterlines, across the wrap seam too.
    #[test]
    fn the_cursor_count_matches_the_pixel_read() {
        let mut w = flat_world();
        let table = MaterialTable::builtin();
        let width = w.size().width_px();
        let mut mask = PixelMask::new(w.size());
        let mut s: u64 = 11;
        let mut next = |n: u64| {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (s >> 33) % n
        };
        for x in 0..width {
            for _ in 0..4 {
                w.set(x, 60 + next(120) as i64, Material::Water);
            }
        }
        let mut counted = 0;
        for _ in 0..200 {
            let (x0, y0) = (next(width as u64 + 60) as i64 - 30, 80 + next(100) as i64);
            let (bw, bh) = (1 + next(60) as i64, 1 + next(20) as i64);
            let footprint: Vec<(i64, i64)> = (0..bh)
                .flat_map(|dy| (0..bw).map(move |dx| (x0 + dx, y0 + dy)))
                .filter(|&(x, y)| (x + 2 * y) % 7 != 0)
                .collect();
            for &(x, y) in &footprint {
                mask.insert(x, y);
            }
            for waterline in [0.0, 120.5, 175.0, 400.0] {
                let new = standing_water(&w, &table, &mask, &footprint, waterline);
                assert_eq!(
                    new,
                    standing_water_old(&w, &table, &mask, &footprint, waterline)
                );
                counted += new;
            }
        }
        assert!(counted > 100, "puddles were counted ({counted})");
    }
}
