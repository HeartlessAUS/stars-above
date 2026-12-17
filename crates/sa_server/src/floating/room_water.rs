//! # Room water: water inside a ship's rooms, that weighs and slops (Spike 1 M3, D3; plan G-0024)
//!
//! **What it's for.** Water that gets into a hold (D4's flooding, or the `FillRoom` test tool) isn't world pixels: the
//! hold is solid to world water (D2, `crumble/rooms_mask.rs`). It's a whole number of water pixels per room, kept
//! here, laid out by the shared integer fill (`sa_sim::rooms::ShipRooms::fill`), and it pulls the ship down where it
//! lies:
//!
//! ```text
//!   each tick, each ship with room water (before physics, from floating_before_physics):
//!     down (in the ship's own picture) = the world's down turned by the ship's angle, LAGGING the roll by
//!        floating.slosh_lag_s (0.3 s): water takes a moment to run across a tilting hold
//!     ──► whole-number direction (×256) ──► each room's n deepest pixels (integers only: every copy agrees)
//!     ──► weight = n × the water one pixel holds, DOWN, at the middle of the filled pixels (in the world)
//!        ──► the force pass (physics/float.rs FloatPlan.load): water on one side tips the ship that way, and water
//!            running to the low side as it rolls is the free-surface effect
//!   conservation: every room's count is water in the world's totals (material_totals): WaterTotal stays exact
//! ```
//!
//! WHY the world's down turned by the angle, not the full felt gravity (the plan's "felt gravity at k = 1"): the
//! felt pull also has the ship's own acceleration in it; for a floating boat that is small, and the roll is what
//! sloshes. A ship accelerating hard (thrusters) is slice E's business.
//!
//! Spike 0, or `floating.room_water_weight` off: the water stays counted (nothing lost) but weighs nothing.

use crate::Server;
use crate::physics::FloatPlan;
use sa_world::{MATERIAL_IDS, Material};
use std::collections::BTreeMap;

/// One ship's room water: a count per room (index = room id − 1) and the lagged roll it lies under.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ShipWater {
    pub(crate) counts: Vec<u32>,
    /// The roll the water lies under (radians, clockwise +), lagging the ship's.
    lag_angle: f64,
    /// A count changed since the last tick: wake the ship (a sleeping body ignores forces).
    changed: bool,
}

impl ShipWater {
    /// "Down" in the ship's picture for the lagged roll, as whole numbers (×256).
    pub(crate) fn down(&self) -> (i32, i32) {
        let (s, c) = self.lag_angle.sin_cos();
        ((s * 256.0).round() as i32, (c * 256.0).round() as i32)
    }
}

/// The water one pixel holds when it's a room's (kg): the same yardstick as `MASS_PER_DENSITY` (density 1, 256 pixels
/// a square metre).
fn kg_per_water_px() -> f64 {
    crate::crumble::MASS_PER_DENSITY as f64 / 256.0
}

impl Server {
    /// The `FillRoom` tool (see `sa_net::FloatingCmd::FillRoom`): put `px` water pixels into room `room` of the
    /// scenario's ship number `ship` (no more than the room has space for), written in the ledger like a pour.
    pub(crate) fn fill_room(&mut self, ship: u32, room: u32, px: u32) {
        let Some(id) = self.nth_ship(ship) else {
            eprintln!("FillRoom: no ship number {ship}");
            return;
        };
        let Some(size) = self
            .ship_rooms(id)
            .map(|r| r.cells(room as u16).len() as u32)
        else {
            return;
        };
        let rooms = self.ship_rooms(id).map_or(0, |r| r.count() as usize);
        let w = self.floating.water.entry(id).or_default();
        w.counts.resize(rooms.max(w.counts.len()), 0);
        let Some(c) = w.counts.get_mut((room as usize).wrapping_sub(1)) else {
            eprintln!("FillRoom: ship {ship} has no room {room}");
            return;
        };
        let added = px.min(size - *c);
        *c += added;
        w.changed = true;
        let mut e = [0i64; MATERIAL_IDS];
        e[Material::Water as usize] = added as i64;
        self.note_ledger(&e);
    }

    /// Ship `id`'s water per room (index = room id − 1; empty: none).
    pub fn room_water(&self, id: u32) -> Vec<u32> {
        self.floating
            .water
            .get(&id)
            .map_or(Vec::new(), |w| w.counts.clone())
    }

    /// Every room's water, over every ship (pixels): part of the world's water (`material_totals`).
    pub(crate) fn room_water_total(&self) -> u64 {
        (self.floating.water.values())
            .flat_map(|w| w.counts.iter())
            .map(|&c| c as u64)
            .sum()
    }

    /// Before physics: move every ship's water toward its roll (the lag), and add each one's weight to its floating
    /// plan (making one for a ship that isn't touching water). Ships with no room water: nothing.
    pub(crate) fn room_water_loads(&mut self, plans: &mut BTreeMap<u32, FloatPlan>) {
        let f = self.tuning.floating;
        let lag = (crate::TICK_DT / f.slosh_lag_s.max(crate::TICK_DT)).min(1.0);
        let ids: Vec<u32> = self.floating.water.keys().copied().collect();
        for id in ids {
            let Some(p) = self.crumble.pieces().get(&id) else {
                continue;
            };
            let (pose, w, h) = (p.pose, p.bitmap.w as f64, p.bitmap.h as f64);
            let water = self.floating.water.get_mut(&id).expect("listed above");
            water.lag_angle += (pose.angle - water.lag_angle) * lag;
            let changed = std::mem::take(&mut water.changed);
            if !(f.rooms_on() && f.room_water_weight) {
                continue;
            }
            let (down, water) = (water.down(), water.clone());
            let Some(rooms) = self.floating.rooms.get(&id) else {
                continue;
            };
            let (mut n, mut sx, mut sy) = (0.0, 0.0, 0.0);
            for (i, &count) in water.counts.iter().enumerate() {
                for (x, y) in rooms.fill(i as u16 + 1, count, down) {
                    let (u, v) = (x as f64 + 0.5 - w / 2.0, y as f64 + 0.5 - h / 2.0);
                    let (s, c) = pose.angle.sin_cos();
                    (n, sx, sy) = (
                        n + 1.0,
                        sx + pose.x + u * c - v * s,
                        sy + pose.y + u * s + v * c,
                    );
                }
            }
            if n == 0.0 {
                continue;
            }
            let plan = plans.entry(id).or_insert(FloatPlan {
                centre: (pose.x, pose.y),
                ..FloatPlan::default()
            });
            plan.load_kg = n * kg_per_water_px();
            plan.load_at = (sx / n, sy / n);
            plan.wake |= changed;
        }
    }
}
