//! # The waterline beside a floating body (Spike 1 M3, C2; plan G-0024)
//!
//! **What it's for.** Buoyancy (`physics/float.rs`) needs to know which of a body's pixels are under water. The water
//! can't be read INSIDE the body: its footprint pushes water out (`crumble.rs` push-aside), so under a floating plank
//! there is only plank. So the surface is read just OUTSIDE it, on each side, and the waterline under the body is the
//! straight line between those two readings (P-0013's note for M3):
//!
//! ```text
//!            left column                 right column     (the first columns clear of every piece's footprint)
//!               │  ~~~~ surface ~~~~~~~~~~~~ │           each side: from the body's LOWEST row up, the first water
//!   ~~~~~~~~~~~~│~~┌──────────────────┐~~~~~│~~~~~~     pixel; then up through water to the top water pixel
//!               │  │      body        │     │           (M2's surface_above if the column is roofed over), minus
//!   water       │  └──────────────────┘     │           the server's wave spring there (a crest lifts it)
//!                     waterline under the body = the straight line between the two sides
//!   one side only (against a quay): that side's level, flat. No water beside either side: not touching water.
//! ```
//!
//! WHY the body's lowest row up, not the top down: a body wholly under water has water beside it from its bottom
//! to above its top, so its surface is found above it; a body above the water finds none beside it (no buoyancy),
//! however deep the water below.
//!
//! Whole pixels everywhere except the wave crest, which comes from the springs in whole pixels too (`Springs::
//! height_px`). Engine-free: it reads a [`World`], the pieces' [`PixelMask`] and (optionally) the springs and water
//! bodies, so its tests need no server.

use sa_sim::PixelMask;
use sa_sim::water::{Bodies, LiquidLut, Springs};
use sa_world::World;

/// How far (px) past a body's side the search for a column clear of every footprint goes before giving up on that
/// side (two pieces side by side, a crate against a hull). Not a setting: 2 blocks is far enough to step past
/// another piece's edge, and the water level a little further away is the same water.
const CLEAR_SEARCH_PX: i64 = 16;

/// How many columns on each side the surface is averaged over (the first clear one and the next ones outward, as
/// long as they are clear and wet). WHY more than one: a pixel-water surface is ragged by a pixel here and there as
/// pixels move, and a body's buoyancy jumping with every one-pixel change kept a floating plank jiggling for ever;
/// the average of 4 changes in quarter-pixel steps. Not a setting: it's smoothing, not feel.
const SURFACE_COLUMNS: i64 = 4;

/// One side's reading: the column (world x, as the footprint gives it: not wrapped) and the surface's y there
/// (px, y down: the top edge of the top water pixel, raised by a wave crest).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Side {
    pub x: i64,
    pub y: f64,
}

/// The surface beside a body, left and right (None = no water on that side).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Waterline {
    pub left: Option<Side>,
    pub right: Option<Side>,
}

impl Waterline {
    /// Does the body touch water on either side?
    pub fn touches_water(&self) -> bool {
        self.left.is_some() || self.right.is_some()
    }

    /// The waterline's y at world x (unwrapped like the footprint): on the straight line between the two sides'
    /// readings (taken at their columns' middles), or the one side's level if only one has water. None: no water.
    pub fn y_at(&self, x: f64) -> Option<f64> {
        match (self.left, self.right) {
            (Some(l), Some(r)) => {
                let (lx, rx) = (l.x as f64 + 0.5, r.x as f64 + 0.5);
                let t = ((x - lx) / (rx - lx)).clamp(0.0, 1.0);
                Some(l.y + (r.y - l.y) * t)
            }
            (Some(s), None) | (None, Some(s)) => Some(s.y),
            (None, None) => None,
        }
    }

    /// The highest of the two readings (smallest y), for "has the waterline moved?" and the harness.
    pub fn top(&self) -> Option<f64> {
        [self.left, self.right]
            .iter()
            .flatten()
            .map(|s| s.y)
            .reduce(f64::min)
    }

    /// Fix run 10a (E-0058): the waterline's slope under the body, dy/dx (y down: above 0 = the water is higher on
    /// the left). 0 with water on one side only (that side's level, flat).
    pub fn slope(&self) -> f64 {
        match (self.left, self.right) {
            (Some(l), Some(r)) if r.x != l.x => (r.y - l.y) / (r.x - l.x) as f64,
            _ => 0.0,
        }
    }
}

/// What the waterline reads: the world, which bytes are liquid, every piece's footprint, and (when Spike 1's water is
/// on) the bodies of water (for roofed columns) and the server's wave springs.
pub struct WaterView<'a> {
    pub world: &'a World,
    pub liquid: &'a LiquidLut,
    pub mask: &'a PixelMask,
    pub bodies: Option<&'a Bodies>,
    pub springs: Option<&'a Springs>,
}

/// The waterline beside a body whose footprint has bounds (x0, y0, x1, y1) (ends excluded, x unwrapped; see the file
/// header).
pub fn waterline_beside(view: &WaterView, bounds: (i64, i64, i64, i64)) -> Waterline {
    let (x0, y0, x1, y1) = bounds;
    Waterline {
        left: side(view, x0 - 1, -1, y0, y1),
        right: side(view, x1, 1, y0, y1),
    }
}

/// One side: from column `x` outward (`step` −1 left, +1 right) to the first column with no footprint pixel in rows
/// y0..y1 (at most [`CLEAR_SEARCH_PX`] away), then the average surface of that column and the next ones outward (up
/// to [`SURFACE_COLUMNS`], while they stay clear and wet). The side's column is the first clear one.
fn side(view: &WaterView, x: i64, step: i64, y0: i64, y1: i64) -> Option<Side> {
    let clear = |cx: i64| !(y0..y1).any(|y| view.mask.contains(cx, y));
    let column = (0..=CLEAR_SEARCH_PX)
        .map(|k| x + k * step)
        .find(|&cx| clear(cx))?;
    let mut sum = surface_in_column(view, column, y0, y1)?;
    let mut n = 1.0;
    for k in 1..SURFACE_COLUMNS {
        let cx = column + k * step;
        let Some(y) = clear(cx)
            .then(|| surface_in_column(view, cx, y0, y1))
            .flatten()
        else {
            break;
        };
        (sum, n) = (sum + y, n + 1.0);
    }
    Some(Side {
        x: column,
        y: sum / n,
    })
}

/// The surface in column `x` beside a body spanning rows y0..y1: the first water pixel from the body's lowest row
/// (y1 − 1) up to its top row, then up through water to the top water pixel. A roofed column (rock over the water)
/// uses the body of water's highest surface (M2's `surface_above`) when the bodies are known. A wave spring at the
/// surface raises (crest) or lowers (trough) it by whole pixels.
fn surface_in_column(view: &WaterView, x: i64, y0: i64, y1: i64) -> Option<f64> {
    let wet = |y: i64| view.liquid[view.world.get_cell(x, y) as usize];
    let first = (y0..y1).rev().find(|&y| wet(y))?;
    let mut top = first;
    while view.world.holds_row(top - 1) && wet(top - 1) {
        top -= 1;
    }
    if view.world.get_cell(x, top - 1) != 0
        && let Some(s) = view
            .bodies
            .and_then(|b| b.surface_above(view.world, x, first))
    {
        top = s; // roofed over: the water presses up to the body of water's highest surface
    }
    let width = view.world.size().width_px();
    let crest = view
        .springs
        .map_or(0, |s| s.height_px(x.rem_euclid(width), top));
    Some((top - crest) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_sim::water::{Kick, liquid_lut};
    use sa_world::{Material, MaterialTable, WorldSize};

    /// A 4 × 2-chunk world (256 × 128 px) of air with a stone floor from row 100 and water in rows 60..100 between
    /// x0 and x1.
    fn tank(x0: i64, x1: i64) -> World {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 4,
                chunks_y: 2,
            },
            0,
            Material::Air,
        );
        for y in 100..128 {
            for x in 0..256 {
                w.set(x, y, Material::Stone);
            }
        }
        for y in 60..100 {
            for x in x0..x1 {
                w.set(x, y, Material::Water);
            }
        }
        w
    }

    /// The mask of one body: a rectangle (x0, y0, x1, y1), its pixels cleared of water in the world (pushed aside).
    fn body(w: &mut World, r: (i64, i64, i64, i64)) -> PixelMask {
        let mut m = PixelMask::new(w.size());
        for y in r.1..r.3 {
            for x in r.0..r.2 {
                m.insert(x, y);
                w.set(x.rem_euclid(256), y, Material::Air);
            }
        }
        m
    }

    fn view<'a>(w: &'a World, lut: &'a LiquidLut, m: &'a PixelMask) -> WaterView<'a> {
        WaterView {
            world: w,
            liquid: lut,
            mask: m,
            bodies: None,
            springs: None,
        }
    }

    /// Still tank: both sides read the same surface (row 60), and the line under the body is flat.
    #[test]
    fn a_still_tank_reads_the_same_on_both_sides() {
        let lut = liquid_lut(&MaterialTable::builtin());
        let mut w = tank(0, 256);
        let r = (100, 50, 140, 70);
        let m = body(&mut w, r);
        let wl = waterline_beside(&view(&w, &lut, &m), r);
        assert_eq!(wl.left, Some(Side { x: 99, y: 60.0 }));
        assert_eq!(wl.right, Some(Side { x: 140, y: 60.0 }));
        assert_eq!(wl.y_at(120.0), Some(60.0));
    }

    /// Against a wall (no water on the right): the left side's level, flat. Above the water: nothing.
    #[test]
    fn against_a_wall_one_side_and_above_the_water_none() {
        let lut = liquid_lut(&MaterialTable::builtin());
        let mut w = tank(0, 140);
        for y in 0..100 {
            for x in 140..150 {
                w.set(x, y, Material::Stone); // the quay wall right of the body
            }
        }
        let r = (100, 50, 140, 70);
        let m = body(&mut w, r);
        let wl = waterline_beside(&view(&w, &lut, &m), r);
        assert_eq!((wl.left.map(|s| s.y), wl.right), (Some(60.0), None));
        assert_eq!(wl.y_at(139.0), Some(60.0));
        let high = (100, 20, 140, 50);
        let m = body(&mut w, high);
        assert!(!waterline_beside(&view(&w, &lut, &m), high).touches_water());
    }

    /// Wholly under water: the surface above it (row 60), not its own top (row 70).
    #[test]
    fn wholly_under_water_reads_the_surface_above() {
        let lut = liquid_lut(&MaterialTable::builtin());
        let mut w = tank(0, 256);
        let r = (100, 70, 140, 90);
        let m = body(&mut w, r);
        assert_eq!(
            waterline_beside(&view(&w, &lut, &m), r).y_at(120.0),
            Some(60.0)
        );
    }

    /// A kicked spring at the left column raises the waterline there; the line under the body slopes to the right.
    #[test]
    fn a_wave_crest_raises_it() {
        let table = MaterialTable::builtin();
        let lut = liquid_lut(&table);
        let mut w = tank(0, 256);
        let r = (100, 50, 140, 70);
        let m = body(&mut w, r);
        let mut springs = Springs::new();
        let kick = Kick {
            x: 96,
            y: 60,
            width: 4,          // the four columns the left side averages
            strength: 4 * 256, // 1/256 px, + = up: a 4 px crest
        };
        springs.kick(&w, &lut, &[kick]);
        let crest = springs.height_px(99, 60);
        assert_eq!(crest, 4, "the kick made a 4 px crest");
        let v = WaterView {
            springs: Some(&springs),
            ..view(&w, &lut, &m)
        };
        let wl = waterline_beside(&v, r);
        assert_eq!(wl.left.unwrap().y, 60.0 - crest as f64);
        assert_eq!(wl.right.unwrap().y, 60.0);
    }

    /// Across the wrap seam: a body from x −20 to 20 (unwrapped) reads the water at x −21 and 20.
    #[test]
    fn across_the_seam() {
        let lut = liquid_lut(&MaterialTable::builtin());
        let mut w = tank(0, 256);
        let r = (-20, 50, 20, 70);
        let m = body(&mut w, r);
        let wl = waterline_beside(&view(&w, &lut, &m), r);
        assert_eq!(wl.left, Some(Side { x: -21, y: 60.0 }));
        assert_eq!(wl.right, Some(Side { x: 20, y: 60.0 }));
    }

    /// A second body right beside the first: the search steps past it to the first clear column.
    #[test]
    fn steps_past_a_neighbour() {
        let lut = liquid_lut(&MaterialTable::builtin());
        let mut w = tank(0, 256);
        let r = (100, 50, 140, 70);
        let mut m = body(&mut w, r);
        for y in 50..70 {
            for x in 140..148 {
                m.insert(x, y); // a crate against its right side
                w.set(x, y, Material::Air);
            }
        }
        let wl = waterline_beside(&view(&w, &lut, &m), r);
        assert_eq!(wl.right, Some(Side { x: 148, y: 60.0 }));
    }
}
