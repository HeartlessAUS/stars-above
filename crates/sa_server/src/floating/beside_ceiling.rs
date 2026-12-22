//! # How high a floating body's pushed-aside water may go (fix run 9, E-0047 / E-0051)
//!
//! **What it's for.** Fix run 8 sends the water a floating body covers out beside it, to the nearest air that rests
//! on water (`crumble/beside.rs`). "Nearest" also found the top of any column of water already standing above the
//! sea, so a small plank floating there sank into its own pushed-aside water, rode up on it and built a hollow tower
//! (seen in the harbour as a boat sank: two towers 200+ px tall within 20 s). This file works out, once a tick for
//! every floating body, a CEILING: the surface of the sea round it, less `floating.beside_max_rise_px`. The search
//! never makes a home above it.
//!
//! ```text
//!   columns sampled  ·    ·   ·  ·  [ body ]  ·  ·   ·    ·     (4 to 96 px out on each side)
//!   each: its top water pixel  ──►  the MIDDLE value of them all = the sea's surface here
//!   ceiling = that row − beside_max_rise_px          (a tower or two among the samples can't move the middle)
//! ```
//!
//! WHY the middle of many columns, not the water body's own "lowest open spot" (`WaterBody::low_y`): the world under
//! a ship's rooms is air (room water is only a count), so the lowest air touching the sea can be deep inside a sunk
//! hull. And not the waterline beside the body: on a tower that reads the tower's own top.
//!
//! **Fix run 10a (E-0051, E-0065): seeing pillars.** The "water above the sea" number (flight log, the harness's
//! `WaterAboveSea` checks, detector #11) now also reads thin pillars of still water standing on the sea over or round
//! every floating body and round every player (`PillarLook`), not only the columns right at a body's sides:
//!
//! ```text
//!        │           a pillar: down from 160 px above the sea, the first thing met is still water (no fall counter),
//!        │           water for 6 px on down, at most 8 px wide with air both sides  ──►  its height above the sea
//!   ~~~~~█~~~~~~     (a waterfall falls, a pool is walled, a deck's puddle is short: none of them is a pillar)
//! ```

use crate::Server;
use crate::player::{PLAYER_H, PLAYER_W};
use sa_sim::PixelMask;
use sa_sim::water::LiquidLut;
use sa_world::World;
use std::collections::BTreeMap;

/// How far out (px) from a body's sides the sea's surface is sampled. Not a setting: it's where to look, not feel; far
/// enough that a tower beside the body is one sample in sixteen, near enough to be the same water. Fix run 10a: the
/// last three (128-192 px) are read only by [`sea_surface_open`], and only when the first eight find fewer than 3
/// open columns, so a body (or a swimmer) under the middle of a wide hull still finds the sea past its ends.
const SAMPLE_PX: [i64; 11] = [4, 8, 16, 24, 32, 48, 64, 96, 128, 160, 192];

/// Fix run 10a: how many of [`SAMPLE_PX`] are read first.
const SAMPLE_NEAR: usize = 8;

/// How far (px) up or down from the body's bottom row a sample looks for the water's top.
const SAMPLE_REACH_PX: i64 = 256;

impl Server {
    /// Fix run 9: each floating body's ceiling for its pushed-aside water (see the file header). Empty when the
    /// setting is below 0 or the water goes the old way.
    pub(crate) fn beside_ceilings(&self) -> BTreeMap<u32, i64> {
        let f = &self.tuning.floating;
        if f.beside_max_rise_px < 0 || !f.water_out_beside {
            return BTreeMap::new();
        }
        let lut = sa_sim::water::liquid_lut(&self.materials);
        let mask = self.crumble.mask();
        let pieces = self.crumble.pieces();
        (self.floating.bodies.keys())
            .filter_map(|id| {
                let bounds = pieces.get(id)?.bounds();
                let sea = sea_surface_near(&self.world, &lut, &mask, bounds)?;
                Some((*id, sea - f.beside_max_rise_px))
            })
            .collect()
    }

    /// Fix run 9: the tallest water standing above the sea right beside any floating body now (px; 0 = none): for
    /// each body, the sea's surface round it less the top of the water in the columns 1 to 8 px beside it. A tower or
    /// a plateau of pushed-aside water shows here (and water pouring out of a raised hull). The flight log notes it.
    ///
    /// Fix run 10a (E-0051, E-0065): also the tallest thin PILLAR of still water standing on the sea over or round
    /// any floating body and round any player (`PillarLook`). Fix run 9's look only read the columns at a body's
    /// sides, so Hearty's pillars (over a sunk ship, right above a swimmer) never showed: the flight log said 13 px
    /// while a 64 px pillar stood in the picture.
    pub(crate) fn water_above_sea_px(&self) -> u64 {
        let lut = sa_sim::water::liquid_lut(&self.materials);
        let mask = self.crumble.mask();
        let pieces = self.crumble.pieces();
        let look = PillarLook {
            world: &self.world,
            lut: &lut,
            mask: &mask,
            falling: self.sim.falling(),
        };
        let mut most = 0;
        for id in self.floating.bodies.keys() {
            let Some((x0, y0, x1, y1)) = pieces.get(id).map(|p| p.bounds()) else {
                continue;
            };
            let Some(sea) = sea_surface_open(&self.world, &lut, &mask, (x0, y0, x1, y1)) else {
                continue;
            };
            let beside = (1..=BESIDE_PX).flat_map(|d| [x0 - d, x1 - 1 + d]);
            for x in beside {
                if let Some(top) = column_top_open(&self.world, &lut, &mask, x, y1 - 1) {
                    most = most.max((sea - top).max(0) as u64);
                }
            }
            most = most.max(look.tallest(x0 - PILLAR_SCAN_PX, x1 + PILLAR_SCAN_PX, sea));
        }
        most.max(self.pillars_round_players(&look))
    }

    /// Fix run 10a: the tallest pillar of still water standing on the sea within [`PILLAR_SCAN_PX`] of any player's
    /// box (px; 0 = none, or no sea round them).
    fn pillars_round_players(&self, look: &PillarLook) -> u64 {
        let places = self.crumble.places();
        let mut most = 0;
        for p in &self.players {
            let (bx, by) = p.world_box(places);
            let bounds = (bx, by, bx + PLAYER_W, by + PLAYER_H);
            if let Some(sea) = sea_surface_open(look.world, look.lut, look.mask, bounds) {
                most = most.max(look.tallest(bx - PILLAR_SCAN_PX, bounds.2 + PILLAR_SCAN_PX, sea));
            }
        }
        most
    }
}

/// Fix run 10a: how far (px) round a player's box or a floating body's sides the pillar look reads columns. WHY 64:
/// the player's push reaches 64 px (`displace_lift_px`), and a pillar topples sideways a little as it stands.
const PILLAR_SCAN_PX: i64 = 64;

/// Fix run 10a: how far (px) above the sea the pillar look starts down each column. WHY 160: well over the tallest
/// pillar seen (64 px, the push's reach) and fix run 9's towers (200 px were 20 s of growth; they show long before).
const PILLAR_SCAN_UP_PX: i64 = 160;

/// Fix run 10a: a pillar is at most this wide (px) on the row under its top, with air on both sides there. WHY: a
/// pool on land, water against a hull or a deck's puddle is wide or walled; the pillars Hearty saw were 1-8 px wide.
const PILLAR_MAX_W: i64 = 8;

/// Fix run 10a: a pillar is water all the way down at least this far (px) from its top. WHY: a drop or two resting
/// on a deck or a ledge above the sea is not a pillar.
const PILLAR_MIN_RUN: i64 = 6;

/// Fix run 10a (E-0051, E-0065): reads thin pillars of STILL water standing on the sea (see
/// [`PillarLook::tallest`]). Falling water (a waterfall, a pour) has the simulation's fall counter and is never a
/// pillar.
struct PillarLook<'a> {
    world: &'a World,
    lut: &'a LiquidLut,
    mask: &'a PixelMask,
    falling: &'a sa_sim::water::Falling,
}

impl PillarLook<'_> {
    /// Water (not inside a piece or a ship's rooms) at (x, y)?
    fn wet(&self, x: i64, y: i64) -> bool {
        self.lut[self.world.get_cell(x, y) as usize] && !self.mask.contains(x, y)
    }

    /// Open air (no world pixel, no piece) at (x, y)?
    fn air(&self, x: i64, y: i64) -> bool {
        self.world.get_cell(x, y) == 0 && !self.mask.contains(x, y)
    }

    /// The tallest pillar (px above the sea row `sea`) in columns `x0..x1`; 0 = none.
    fn tallest(&self, x0: i64, x1: i64, sea: i64) -> u64 {
        (x0..x1).map(|x| self.pillar(x, sea)).max().unwrap_or(0)
    }

    /// How far above the sea the water in column `x` stands as a pillar (px; 0 = it doesn't). Down the column from
    /// [`PILLAR_SCAN_UP_PX`] above the sea, the first thing met must be still water (no fall counter) that goes on
    /// down unbroken to the sea's row (so it stands ON the sea: not a pour resting on a player's head or a deck), at
    /// least [`PILLAR_MIN_RUN`] px, and is at most [`PILLAR_MAX_W`] wide with air both sides on the row under its top.
    fn pillar(&self, x: i64, sea: i64) -> u64 {
        let width = self.world.size().width_px();
        let mut top = sea - PILLAR_SCAN_UP_PX;
        while top < sea && self.air(x, top) {
            top += 1;
        }
        let still = |y: i64| self.wet(x, y) && self.falling.ticks_at(x, y, width) == 0;
        if sea - top < PILLAR_MIN_RUN || !still(top) || (top..=sea).any(|y| !self.wet(x, y)) {
            return 0;
        }
        if !self.narrow(x, top + 1) {
            return 0;
        }
        (sea - top) as u64
    }

    /// Is the water through (x, y) at most [`PILLAR_MAX_W`] wide along its row, with open air at both ends?
    fn narrow(&self, x: i64, y: i64) -> bool {
        let reach = |dir: i64| {
            let mut k = 1;
            while k <= PILLAR_MAX_W && self.wet(x + dir * k, y) {
                k += 1;
            }
            (k - 1, self.air(x + dir * k, y))
        };
        let ((left, open_l), (right, open_r)) = (reach(-1), reach(1));
        open_l && open_r && left + right < PILLAR_MAX_W
    }
}

/// How far out (px) from a body's sides [`Server::water_above_sea_px`] looks for standing water.
const BESIDE_PX: i64 = 8;

/// Fix run 9: the sea's surface row (the top water pixel's y) round a body with these bounds (x0, y0, x1, y1; ends
/// excluded) for its pushed-aside water's ceiling: the middle value of the top water pixel in the first eight sampled
/// columns on both sides, each read up or down from the body's bottom row (`column_top_near`). None if fewer than 3
/// columns have water within reach (no sea to speak of: no ceiling). Fix run 10a left this one as it was (the boats'
/// rest depends on it; measured: the "from the sky" reading tilts the moored harbour boat 3.5°).
pub(crate) fn sea_surface_near(
    world: &World,
    lut: &LiquidLut,
    mask: &PixelMask,
    (x0, _, x1, y1): (i64, i64, i64, i64),
) -> Option<i64> {
    let columns = SAMPLE_PX[..SAMPLE_NEAR]
        .iter()
        .flat_map(|d| [x0 - d, x1 - 1 + d]);
    let mut tops: Vec<i64> = columns
        .filter_map(|x| column_top_near(world, lut, mask, x, y1 - 1))
        .collect();
    if tops.len() < 3 {
        return None;
    }
    tops.sort_unstable();
    Some(tops[tops.len() / 2])
}

/// Fix run 10a (E-0051, E-0065): the OPEN sea's surface row round a box with these bounds, for the "water above the
/// sea" reading and the player's push (`water.rs` `sea_ceiling`): like [`sea_surface_near`], but each column is read
/// from the sky (`column_top_open`), and the far columns (128-192 px) only when the near ones find fewer than 3 (see
/// [`SAMPLE_PX`]).
pub(crate) fn sea_surface_open(
    world: &World,
    lut: &LiquidLut,
    mask: &PixelMask,
    (x0, _, x1, y1): (i64, i64, i64, i64),
) -> Option<i64> {
    let tops_at = |ds: &[i64]| -> Vec<i64> {
        (ds.iter().flat_map(|d| [x0 - d, x1 - 1 + d]))
            .filter_map(|x| column_top_open(world, lut, mask, x, y1 - 1))
            .collect()
    };
    let mut tops = tops_at(&SAMPLE_PX[..SAMPLE_NEAR]);
    if tops.len() < 3 {
        tops.extend(tops_at(&SAMPLE_PX[SAMPLE_NEAR..]));
    }
    if tops.len() < 3 {
        return None;
    }
    tops.sort_unstable();
    Some(tops[tops.len() / 2])
}

/// Fix run 10a: the sea's top water pixel in column `x` as seen from the sky (see `column_top_open`; None: ground or
/// a piece first, or no water within reach), for the player's push (`water.rs` `sea_ceiling`).
pub(crate) fn sea_top_at(
    world: &World,
    lut: &LiquidLut,
    mask: &PixelMask,
    x: i64,
    from: i64,
) -> Option<i64> {
    column_top_open(world, lut, mask, x, from)
}

/// Fix run 9: the top water pixel's y in column `x`, looking from row `from`: up through water if it starts in water,
/// else down through air to the first water (at most [`SAMPLE_REACH_PX`] either way). None: no water there, or
/// something else (ground, a piece) in the way.
fn column_top_near(
    world: &World,
    lut: &LiquidLut,
    mask: &PixelMask,
    x: i64,
    from: i64,
) -> Option<i64> {
    let wet = |y: i64| lut[world.get_cell(x, y) as usize] && !mask.contains(x, y);
    let mut y = from;
    if wet(y) {
        while wet(y - 1) && from - y < SAMPLE_REACH_PX {
            y -= 1;
        }
        return Some(y);
    }
    for _ in 0..SAMPLE_REACH_PX {
        y += 1;
        if wet(y) {
            return Some(y);
        }
        if world.get_cell(x, y) != 0 || mask.contains(x, y) {
            return None; // ground or a piece before any water
        }
    }
    None
}

/// Fix run 10a: the top water pixel's y in column `x`, as seen from the sky: down from [`SAMPLE_REACH_PX`] above row
/// `from` (a body's bottom row) through open air to the first thing in the column, which must be water (at most
/// [`SAMPLE_REACH_PX`] below `from`). None: ground or a piece (a hull, a quay) comes first, or no water within reach.
///
/// WHY (E-0051): fix run 9's reading (`column_top_near`) climbs UP through the water from the body's bottom row,
/// which stops at whatever is over the water there: a boat's hull above a chip sinking under it, or an air pocket
/// deep under the sea. That chip read "the sea" 80 px down, and the water in the gap beside the hull looked like a
/// tower 100 px tall. From the sky, the first water in a column is the surface itself.
fn column_top_open(
    world: &World,
    lut: &LiquidLut,
    mask: &PixelMask,
    x: i64,
    from: i64,
) -> Option<i64> {
    let wet = |y: i64| lut[world.get_cell(x, y) as usize] && !mask.contains(x, y);
    let air = |y: i64| world.get_cell(x, y) == 0 && !mask.contains(x, y);
    let mut y = from - SAMPLE_REACH_PX;
    if wet(y) {
        // Deeper than the reach: climb to the surface, which must have open air over it.
        while wet(y - 1) && from - y < 2 * SAMPLE_REACH_PX {
            y -= 1;
        }
        return air(y - 1).then_some(y);
    }
    while y < from + SAMPLE_REACH_PX {
        if wet(y) {
            return Some(y);
        }
        if !air(y) {
            return None; // ground or a piece before any water
        }
        y += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::flat_world;
    use sa_world::{Material, MaterialTable};

    #[test]
    fn the_sea_surface_ignores_a_tower_and_a_body_above_it() {
        // Sea rows 150..200 over x 0..500; a 16 px tower 40 px tall at x 96..112; a plank on top at rows 105..115.
        let mut w = flat_world();
        for y in 150..200 {
            for x in 0..500 {
                w.set(x, y, Material::Water);
            }
        }
        for y in 110..150 {
            for x in 96..112 {
                w.set(x, y, Material::Water);
            }
        }
        let lut = sa_sim::water::liquid_lut(&MaterialTable::builtin());
        let mask = PixelMask::new(w.size());
        assert_eq!(
            sea_surface_near(&w, &lut, &mask, (100, 105, 108, 115)),
            Some(150),
            "the plank on the tower: the sea is at row 150, not the tower's 110"
        );
        assert_eq!(
            sea_surface_near(&w, &lut, &mask, (200, 140, 240, 160)),
            Some(150),
            "a boat in the sea"
        );
        assert_eq!(
            sea_surface_near(&w, &lut, &mask, (200, 160, 240, 190)),
            Some(150),
            "a body wholly under water: up through the water to the top"
        );
    }

    /// Fix run 10a (E-0051): a chip sinking under a wide hull: the columns under the hull end at its underside, which
    /// isn't the sea's surface; only the open columns count.
    #[test]
    fn the_sea_surface_under_a_hull_is_the_open_surface() {
        let mut w = flat_world();
        for y in 150..200 {
            for x in 0..500 {
                w.set(x, y, Material::Water);
            }
        }
        let lut = sa_sim::water::liquid_lut(&MaterialTable::builtin());
        let mut mask = PixelMask::new(w.size());
        for y in 140..170 {
            for x in 100..230 {
                mask.insert(x, y); // a hull 130 px wide, its bottom 20 px under the surface
                w.set(x, y, Material::Air);
            }
        }
        // The chip at x 176..184 under the hull: most samples are under it; 96 px left and 48-96 px right are open.
        assert_eq!(
            sea_surface_open(&w, &lut, &mask, (176, 180, 184, 186)),
            Some(150),
            "the open sea's surface, not the hull's underside at row 170"
        );
    }

    /// Fix run 10a (E-0051/E-0065): the pillar look reads a thin column of still water standing on the sea; a wide
    /// mound, a short drop and water in a hull's lee aren't pillars.
    #[test]
    fn the_pillar_look_sees_a_thin_column_on_the_sea() {
        let mut w = flat_world();
        for y in 150..200 {
            for x in 0..500 {
                w.set(x, y, Material::Water);
            }
        }
        for y in 90..150 {
            w.set(300, y, Material::Water); // a 1 px pillar, 60 px tall
            w.set(301, y, Material::Water);
        }
        for y in 140..150 {
            for x in 50..80 {
                w.set(x, y, Material::Water); // a mound 30 px wide, 10 high: not a pillar
            }
        }
        w.set(400, 130, Material::Stone); // a ledge over the sea, and 4 px of water resting on it: not a pillar
        for y in 126..130 {
            w.set(400, y, Material::Water);
        }
        let lut = sa_sim::water::liquid_lut(&MaterialTable::builtin());
        let mask = PixelMask::new(w.size());
        let falling = sa_sim::water::Falling::new(w.size());
        let look = PillarLook {
            world: &w,
            lut: &lut,
            mask: &mask,
            falling: &falling,
        };
        assert_eq!(look.pillar(300, 150), 60, "the pillar");
        assert_eq!(look.tallest(0, 500, 150), 60);
        assert_eq!(look.tallest(0, 290, 150), 0, "the mound isn't a pillar");
        assert_eq!(
            look.pillar(400, 150),
            0,
            "drops resting on a ledge aren't a pillar"
        );
    }
}
