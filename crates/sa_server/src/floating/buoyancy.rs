//! # Floating, the server's side: which pieces water holds up, and how much (Spike 1 M3, C3–C4; plan G-0024)
//!
//! **What it's for.** Once a tick, before the physics step (`floating_before_physics`, one call in `lib.rs`
//! `tick()`), every piece that can float (`BodyKind::floats`: not one frozen by a safety net) is looked at:
//!
//! ```text
//!   the waterline beside it (floating/waterline.rs) ── none ──► dry: no plan, nothing changes
//!        │ some
//!        ▼
//!   its displacing pixels (every pixel of its picture), each placed in the world at the piece's exact pose:
//!        under-water share of each = how far its centre is below the waterline there, 0–1 (a pixel half under: ½)
//!   ──► FloatPlan: the water they push aside (kg), where (their middle), the share under, the drag rate, wake?
//!        ──► the physics' force pass adds buoyancy and water drag (physics/float.rs)
//!   afloat = touching water AND no bottom pixel resting on rock, sand or another piece ──► it may not settle into
//!   blocks (C4; `floating.settle_afloat` ⚠ lets it)
//! ```
//!
//! WHY the exact pose, not the footprint's whole pixels: buoyancy that only changes when the body crosses a pixel
//! row has no resting point (too little push one row up, too much one row down), so a floating plank would chatter
//! up and down a pixel for ever, pushing water about and keeping chunks awake. Worked from the exact pose it changes
//! smoothly, and the plank comes to rest at the depth where its weight and the water's push are equal.
//!
//! WHY "the water one of its pixels pushes aside" comes from its own mass (mass ÷ average density ÷ pixels): Rapier's
//! mass for a one-material piece is its collider's area (pulled in 1 cm at its outline) × its density, a few percent
//! under its pixels' count for a small piece. Measuring the water with the same yardstick makes Archimedes exact: a
//! piece of density d floats with d × 100% of itself under, whatever its size.
//!
//! Spike 0 (`floating.model`) or buoyancy off: no plans and nothing afloat, so the game runs as before M3.

use super::waterline::{WaterView, Waterline, waterline_beside};
use crate::Server;
use crate::physics::FloatPlan;
use crate::piece::{Bitmap, Pose};
use sa_sim::PixelMask;
use sa_sim::water::liquid_lut;
use sa_world::{Behaviour, MaterialTable, World};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

/// The water drag's calibrated rate (per second, at full submersion, × `floating.water_drag`): a 2 × 2 planks block
/// dropped 40 px into still water stops bobbing (under 1 px/s) within 3 s (C3, measured by `float-crate`).
pub const WATER_DRAG_PER_S: f64 = 10.0;

/// What the floating step found for one piece this tick (F3, the harness's `Submerged` check).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FloatInfo {
    /// Its displacing pixels under the waterline (fractions added up) and all of them.
    pub under: f64,
    pub total: u32,
    /// The waterline's highest reading beside it (px, y down).
    pub waterline: f64,
    /// Touching water with nothing solid under it (C4: it may not settle into blocks).
    pub afloat: bool,
}

impl FloatInfo {
    /// The share of it under water, percent.
    pub fn submerged_pct(&self) -> f64 {
        100.0 * self.under / self.total.max(1) as f64
    }
}

/// The floating step's work numbers (F3, harness): pieces touching water now, how many of them are afloat, wakes
/// because a waterline moved (since the start), and the last tick's time (µs).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FloatingStats {
    pub in_water: usize,
    pub afloat: usize,
    pub woken: u64,
    pub us: u64,
}

/// One piece's floating plan and what the harness and settling are told about it.
struct Found {
    plan: FloatPlan,
    info: FloatInfo,
}

impl Server {
    /// Before the physics step (see the file header): every floating piece's plan for the force pass, and which
    /// pieces are afloat for settling.
    pub(crate) fn floating_before_physics(&mut self) {
        let started = Instant::now();
        let mut plans = BTreeMap::new();
        let mut infos = BTreeMap::new();
        if self.tuning.floating.buoyancy_on() {
            for id in self.floating_candidates() {
                if let Some(f) = self.float_piece(id) {
                    plans.insert(id, f.plan);
                    infos.insert(id, f.info);
                }
            }
        }
        let woken = plans.values().filter(|p| p.wake).count() as u64;
        let gone = self.forget_gone_ships_rooms(); // run 4 (finding 5): a gone ship takes its rooms and water
        self.floating.flood.stats.left_with_ship += gone;
        self.room_water_lag(); // D3: the room water's lagged roll, the short way round (`floating/room_water.rs`)
        self.flood_rooms(); // run 4 (D4): water in and out through openings (`floating/flooding.rs`)
        self.room_water_loads(&mut plans); // D3: room water's weight (`floating/room_water.rs`)
        let afloat: BTreeSet<u32> = (infos.iter())
            .filter(|(_, i)| i.afloat)
            .map(|(id, _)| *id)
            .collect();
        let st = &mut self.floating.float_stats;
        (st.in_water, st.afloat) = (infos.len(), afloat.len());
        st.woken += woken;
        self.floating.last_waterline = (infos.iter()).map(|(id, i)| (*id, i.waterline)).collect();
        self.floating.bodies = infos;
        self.crumble.set_float_plans(plans);
        let no_settle = if self.tuning.floating.settle_afloat {
            BTreeSet::new()
        } else {
            afloat
        };
        self.crumble.set_afloat(no_settle);
        self.floating.float_stats.us = started.elapsed().as_micros() as u64;
    }

    /// The pieces water can hold up: every piece but those frozen by a safety net (`BodyKind::floats`).
    fn floating_candidates(&self) -> Vec<u32> {
        (self.crumble.pieces().values())
            .filter(|p| p.kind().floats() && !p.is_frozen())
            .map(|p| p.id)
            .collect()
    }

    /// One piece's plan (None: it doesn't touch water, or has no body).
    fn float_piece(&self, id: u32) -> Option<Found> {
        let piece = self.crumble.pieces().get(&id)?;
        let mass = self.crumble.physics()?.piece_motion(id)?.mass;
        let lut = liquid_lut(&self.materials);
        let mask = self.crumble.mask();
        let view = WaterView {
            world: &self.world,
            liquid: &lut,
            mask: &mask,
            bodies: self.water.bodies.as_ref(),
            springs: Some(&self.water.waves.springs),
        };
        let wl = waterline_beside(&view, piece.bounds());
        if !wl.touches_water() {
            return None; // dry: no plan
        }
        let top = wl.top()?;
        // D1/C3: a ship pushes aside the water of its hull AND its rooms (the air in its holds floats it).
        let rooms = (self.crumble.room_cells(id)).filter(|_| self.tuning.floating.rooms_on());
        let (under, centre, total) = under_water(&piece.bitmap, rooms, piece.pose, &wl);
        let kg_per_px = water_kg_per_px(&self.materials, &piece.bitmap, mass);
        let moved =
            (self.floating.last_waterline.get(&id)).is_none_or(|&was| (top - was).abs() >= 1.0);
        let afloat = !on_solid_ground(&piece.footprint, &self.world, &self.materials, &mask);
        let plan = FloatPlan {
            displaced_kg: under * kg_per_px,
            centre,
            share: under / total.max(1) as f64,
            drag_per_s: WATER_DRAG_PER_S * self.tuning.floating.water_drag,
            wake: moved,
            ..FloatPlan::default()
        };
        let info = FloatInfo {
            under,
            total,
            waterline: top,
            afloat,
        };
        Some(Found { plan, info })
    }

    /// What the floating step found for piece `id` this tick (None: it isn't touching water).
    pub fn float_info(&self, id: u32) -> Option<FloatInfo> {
        self.floating.bodies.get(&id).copied()
    }

    /// The floating step's work numbers.
    pub fn floating_stats(&self) -> FloatingStats {
        self.floating.float_stats
    }
}

/// A bitmap's non-empty pixels placed in the world at `pose` (their centres; x as the footprint has it). See
/// `piece.rs` `footprint` for the turn: a bitmap offset (u, v) from its centre lands at
/// (x + u cos − v sin, y + u sin + v cos).
fn placed_pixels(bitmap: &Bitmap, pose: Pose) -> impl Iterator<Item = (f64, f64)> + '_ {
    let (s, c) = pose.angle.sin_cos();
    let (hw, hh) = (bitmap.w as f64 / 2.0, bitmap.h as f64 / 2.0);
    (bitmap.cells.iter().enumerate())
        .filter(|(_, cell)| **cell != 0)
        .map(move |(i, _)| {
            let u = (i as i64 % bitmap.w) as f64 + 0.5 - hw;
            let v = (i as i64 / bitmap.w) as f64 + 0.5 - hh;
            (pose.x + u * c - v * s, pose.y + u * s + v * c)
        })
}

/// How much of the bitmap at `pose` (and of a ship's `rooms`, the same size) is under the waterline: the pixels'
/// under-water shares added up (each 0–1: its centre's depth below the waterline + ½, clamped), the middle of what's
/// under (world px), and the pixel count.
fn under_water(
    bitmap: &Bitmap,
    rooms: Option<&Bitmap>,
    pose: Pose,
    wl: &Waterline,
) -> (f64, (f64, f64), u32) {
    let (mut under, mut sx, mut sy, mut total) = (0.0, 0.0, 0.0, 0u32);
    let room_px = rooms.into_iter().flat_map(|r| placed_pixels(r, pose));
    for (x, y) in placed_pixels(bitmap, pose).chain(room_px) {
        total += 1;
        let Some(surface) = wl.y_at(x) else {
            continue;
        };
        let f = (y + 0.5 - surface).clamp(0.0, 1.0);
        (under, sx, sy) = (under + f, sx + f * x, sy + f * y);
    }
    let centre = if under > 0.0 {
        (sx / under, sy / under)
    } else {
        (pose.x, pose.y)
    };
    (under, centre, total)
}

/// The mass of water one of the bitmap's pixels pushes aside, kg: the body's own mass ÷ its average density ÷ its
/// pixel count (see the file header's WHY), × water's own density (run 4, finding 6: from the materials table, 1.0 as
/// shipped, so nothing changes until a mod changes water).
fn water_kg_per_px(table: &MaterialTable, bitmap: &Bitmap, mass: f64) -> f64 {
    let (sum, n) = (bitmap.cells.iter())
        .filter(|&&c| c != 0)
        .fold((0.0f64, 0u32), |(s, n), &c| {
            (s + table.density(c) as f64, n + 1)
        });
    if n == 0 || sum <= 0.0 {
        return 0.0;
    }
    mass / (sum / n as f64) / n as f64 * super::room_water::water_density(table)
}

/// C4: does some bottom pixel of the footprint rest on something solid (rock, sand or another piece; not water or
/// air)? A column's bottom pixel is its lowest footprint pixel.
fn on_solid_ground(
    footprint: &[(i64, i64)],
    world: &World,
    table: &MaterialTable,
    mask: &PixelMask,
) -> bool {
    let mut lowest: BTreeMap<i64, i64> = BTreeMap::new();
    for &(x, y) in footprint {
        let e = lowest.entry(x).or_insert(y);
        *e = (*e).max(y);
    }
    lowest.iter().any(|(&x, &y)| {
        let below = world.get_cell(x, y + 1);
        let solid = below != 0 && table.kind(below) != Behaviour::Liquid;
        solid || mask.contains(x, y + 1)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::floating::waterline::Side;

    fn block(w: i64, h: i64, cell: u8) -> Bitmap {
        let mut b = Bitmap::new(w, h);
        for y in 0..h {
            for x in 0..w {
                b.set(x, y, cell);
            }
        }
        b
    }

    /// A level 16 × 16 body whose bottom is 5.5 px under a flat waterline: 5.5 rows × 16 under, centred 2.75 px
    /// above its bottom; tilted 90° it's the same (a square).
    #[test]
    fn the_under_water_share_follows_the_exact_pose() {
        let b = block(16, 16, sa_world::Material::Crate as u8);
        let wl = Waterline {
            left: Some(Side { x: 80, y: 100.0 }),
            right: Some(Side { x: 120, y: 100.0 }),
        };
        let pose = Pose {
            x: 100.0,
            y: 97.5, // bottom at 105.5
            angle: 0.0,
        };
        let (under, centre, total) = under_water(&b, None, pose, &wl);
        assert_eq!(total, 256);
        assert!((under - 5.5 * 16.0).abs() < 1e-9, "{under}");
        assert!((centre.1 - (105.5 - 2.75)).abs() < 0.1, "{centre:?}");
        let turned = Pose {
            angle: std::f64::consts::FRAC_PI_2,
            ..pose
        };
        let (u2, _, _) = under_water(&b, None, turned, &wl);
        assert!((u2 - under).abs() < 1e-6, "{u2}");
    }

    /// One material: the water a pixel pushes aside is exactly mass ÷ density ÷ pixels.
    #[test]
    fn the_water_per_pixel_uses_the_bodys_own_mass() {
        let t = MaterialTable::builtin();
        let b = block(16, 16, sa_world::Material::Crate as u8);
        let got = water_kg_per_px(&t, &b, 0.7 * 4.0);
        assert!((got - 4.0 / 256.0).abs() < 1e-6, "{got}");
    }
}
