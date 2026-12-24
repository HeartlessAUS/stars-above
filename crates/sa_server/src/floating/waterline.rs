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

use super::column_read::ColumnRead;
use sa_sim::PixelMask;
use sa_sim::water::{Bodies, Falling, LiquidLut, Springs};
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

    /// M3 close-out (P1 speed): [`Waterline::y_at`] for many points along one body: the sides' spacing and rise are
    /// worked out once instead of for every pixel. The same subtraction gives the same number each time, so every
    /// answer is exactly `y_at`'s (`the_sampler_gives_y_at_exactly` checks it).
    pub fn sampler(&self) -> LineSampler {
        match (self.left, self.right) {
            (Some(l), Some(r)) => {
                let (lx, rx) = (l.x as f64 + 0.5, r.x as f64 + 0.5);
                LineSampler::Slope {
                    left_x: lx,
                    span: rx - lx,
                    left_y: l.y,
                    rise: r.y - l.y,
                }
            }
            (Some(s), None) | (None, Some(s)) => LineSampler::Flat(s.y),
            (None, None) => LineSampler::Dry,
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

/// What the surface is like under a body, ready to read at many x (see [`Waterline::sampler`]).
#[derive(Clone, Copy, Debug)]
pub enum LineSampler {
    /// Water on both sides: the straight line between them.
    Slope {
        left_x: f64,
        span: f64,
        left_y: f64,
        rise: f64,
    },
    /// Water on one side only: that side's level.
    Flat(f64),
    /// No water beside the body.
    Dry,
}

impl LineSampler {
    /// The waterline's y at world x: exactly [`Waterline::y_at`]'s answer.
    #[inline]
    pub fn at(&self, x: f64) -> Option<f64> {
        match *self {
            LineSampler::Slope {
                left_x,
                span,
                left_y,
                rise,
            } => {
                let t = ((x - left_x) / span).clamp(0.0, 1.0);
                Some(left_y + rise * t)
            }
            LineSampler::Flat(y) => Some(y),
            LineSampler::Dry => None,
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
    /// Fix run 17 (E-0097): the water pixels falling right now (`sa_sim::water::Falling`). Given, a column whose
    /// lowest water pixel beside the body is FALLING reads dry: a stream or a falling column isn't a body of water
    /// the body floats in. None: every water pixel counts, as before fix run 17.
    pub falling: Option<&'a Falling>,
    /// Fix run 17 (E-0097): counts the columns read dry because their water was falling (the flight log's counter).
    pub falling_dry: Option<&'a std::cell::Cell<u64>>,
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
    // M3 close-out (P1 speed): each column is read through a `ColumnRead` (its chunk and mask picture found once per
    // 64 rows) instead of `PixelMask::contains` / `World::get_cell` per pixel: the same pixels, the same answers
    // (`the_column_reader_waterline_matches_the_pixel_read` compares it with the old version, kept below).
    let clear = |cx: i64| {
        let mut col = ColumnRead::new(view.world, view.mask, cx);
        !(y0..y1).any(|y| col.at(y).1)
    };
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
    let mut col = ColumnRead::new(view.world, view.mask, x); // M3 close-out: `.at(y).0` is `World::get_cell(x, y)`
    let liquid = view.liquid;
    let mut wet = |y: i64| liquid[col.at(y).0 as usize];
    let first = (y0..y1).rev().find(|&y| wet(y))?;
    let width = view.world.size().width_px();
    // Fix run 17 (E-0097): falling water (a stream, a column dropping past) isn't water to float in.
    if view
        .falling
        .is_some_and(|f| f.ticks_at(x, first, width) > 0)
    {
        if let Some(n) = view.falling_dry {
            n.set(n.get() + 1); // fix run 17: the flight log's "falling columns read dry" counter
        }
        return None;
    }
    let mut top = first;
    while view.world.holds_row(top - 1) && wet(top - 1) {
        top -= 1;
    }
    if col.at(top - 1).0 != 0
        && let Some(s) = view
            .bodies
            .and_then(|b| b.surface_above(view.world, x, first))
    {
        top = s; // roofed over: the water presses up to the body of water's highest surface
    }
    let crest = view
        .springs
        .map_or(0, |s| s.height_px(x.rem_euclid(width), top));
    Some((top - crest) as f64)
}

/// The pixel-by-pixel [`waterline_beside`] (M3 run 3 to fix run 13), kept for the test that the column-reader one
/// gives the same answers.
#[cfg(test)]
fn waterline_beside_old(view: &WaterView, bounds: (i64, i64, i64, i64)) -> Waterline {
    let (x0, y0, x1, y1) = bounds;
    Waterline {
        left: side_old(view, x0 - 1, -1, y0, y1),
        right: side_old(view, x1, 1, y0, y1),
    }
}

/// See [`waterline_beside_old`].
#[cfg(test)]
fn side_old(view: &WaterView, x: i64, step: i64, y0: i64, y1: i64) -> Option<Side> {
    let clear = |cx: i64| !(y0..y1).any(|y| view.mask.contains(cx, y));
    let column = (0..=CLEAR_SEARCH_PX)
        .map(|k| x + k * step)
        .find(|&cx| clear(cx))?;
    let mut sum = surface_in_column_old(view, column, y0, y1)?;
    let mut n = 1.0;
    for k in 1..SURFACE_COLUMNS {
        let cx = column + k * step;
        let Some(y) = clear(cx)
            .then(|| surface_in_column_old(view, cx, y0, y1))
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

/// See [`waterline_beside_old`].
#[cfg(test)]
fn surface_in_column_old(view: &WaterView, x: i64, y0: i64, y1: i64) -> Option<f64> {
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
            falling: None,
            falling_dry: None,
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

    /// M3 close-out (P1 speed): the column-reader waterline equals the pixel-by-pixel one (kept as
    /// `waterline_beside_old`) for bodies all over a messy tank: ragged water, other pieces' pixels beside them, rock
    /// roofs, wave springs, across the wrap seam, partly above and wholly under the water.
    #[test]
    fn the_column_reader_waterline_matches_the_pixel_read() {
        let table = MaterialTable::builtin();
        let lut = liquid_lut(&table);
        let mut w = tank(0, 256);
        let mut m = PixelMask::new(w.size());
        let mut s: u64 = 7;
        let mut next = |n: u64| {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (s >> 33) % n
        };
        for x in 0..256 {
            for _ in 0..3 {
                let y = 40 + next(60) as i64;
                match next(4) {
                    0 => w.set(x, y, Material::Water),
                    1 => w.set(x, y, Material::Air),
                    2 => w.set(x, y, Material::Stone),
                    _ => {
                        m.insert(x, y);
                        true
                    }
                };
            }
        }
        let mut springs = Springs::new();
        let kick = Kick {
            x: 30,
            y: 60,
            width: 40,
            strength: 3 * 256,
        };
        springs.kick(&w, &lut, &[kick]);
        let mut touching = 0;
        for _ in 0..600 {
            let (x0, y0) = (next(300) as i64 - 20, 30 + next(70) as i64);
            let r = (x0, y0, x0 + 1 + next(40) as i64, y0 + 1 + next(30) as i64);
            for sp in [None, Some(&springs)] {
                let v = WaterView {
                    springs: sp,
                    ..view(&w, &lut, &m)
                };
                let new = waterline_beside(&v, r);
                assert_eq!(new, waterline_beside_old(&v, r), "bounds {r:?}");
                touching += new.touches_water() as u32;
            }
        }
        assert!(touching > 300, "most bodies touch water ({touching})");
    }

    /// M3 close-out: the sampler answers exactly as `y_at` (bit for bit) for sloping, flat, one-sided and dry
    /// waterlines, at points before, between and past the two sides.
    #[test]
    fn the_sampler_gives_y_at_exactly() {
        let s = |x: i64, y: f64| Some(Side { x, y });
        for wl in [
            Waterline {
                left: s(99, 60.0),
                right: s(140, 60.0),
            },
            Waterline {
                left: s(-21, 40.25),
                right: s(20, 77.3),
            },
            Waterline {
                left: s(5, 90.1),
                right: s(6, 31.7),
            },
            Waterline {
                left: s(99, 55.5),
                right: None,
            },
            Waterline {
                left: None,
                right: s(140, 66.6),
            },
            Waterline::default(),
        ] {
            let line = wl.sampler();
            for k in -300..300 {
                let x = k as f64 * 0.37 + 0.11;
                assert_eq!(
                    line.at(x).map(f64::to_bits),
                    wl.y_at(x).map(f64::to_bits),
                    "{wl:?} at {x}"
                );
            }
        }
    }
}
