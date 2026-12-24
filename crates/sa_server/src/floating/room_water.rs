//! # Room water: water inside a ship's rooms, that weighs and slops (Spike 1 M3, D3; plan G-0024)
//!
//! **What it's for.** Water that gets into a hold (D4's flooding, or the `FillRoom` test tool) isn't world pixels: the
//! hold is solid to world water (D2, `crumble/rooms_mask.rs`). It's a whole number of water pixels per room, kept
//! here, laid out by the shared integer fill (`sa_sim::rooms::ShipRooms::fill`), and it pulls the ship down where it
//! lies:
//!
//! ```text
//!   each tick, each ship with room water (before physics, from floating_before_physics):
//!     down (in the ship's own picture) = the pull its contents feel, LAGGING by floating.slosh_lag_s (`room_down.rs`)
//!     ──► whole-number direction (×256) ──► each room's n deepest pixels (integers only: every copy agrees)
//!     ──► weight = n × the water one pixel holds, DOWN, at the middle of the filled pixels (in the world)
//!        ──► the force pass (physics/float.rs FloatPlan.load): water on one side tips the ship that way, and water
//!            running to the low side as it rolls is the free-surface effect
//!   conservation: every room's count is water in the world's totals (material_totals): WaterTotal stays exact
//! ```
//!
//! Which way it lies, and why it feels the ship's own acceleration, is `room_down.rs`'s business (room cargo asks
//! there too).
//!
//! Spike 0, or `floating.room_water_weight` off: the water stays counted (nothing lost) but weighs nothing. Water's
//! density comes from the materials table (run 4, finding 6).

use crate::Server;
use crate::physics::FloatPlan;
use sa_sim::rooms::Side;
use sa_world::{MATERIAL_IDS, Material, MaterialTable};
use std::collections::BTreeMap;

/// One ship's room water: a count per room (index = room id − 1). The roll it lies under is the body's
/// (`room_down.rs`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ShipWater {
    pub(crate) counts: Vec<u32>,
    /// A count changed since the last tick: wake the ship (a sleeping body ignores forces).
    pub(crate) changed: bool,
    /// Run 4 (D4, `flooding.rs`): each (room, side)'s flow not yet a whole pixel (+ = into the room).
    pub(crate) carry: BTreeMap<(u16, Side), f64>,
    /// Fix run 17 (`flooding/pour.rs`): each (room, into?) pour's budget not yet a whole pixel (only with
    /// `floating.pour_rate` under 1; not saved: under a pixel).
    pub(crate) pour_carry: BTreeMap<(u16, bool), f64>,
}

/// The water one pixel holds when it's a room's (kg): the same yardstick as `MASS_PER_DENSITY` (density 1, 256 pixels
/// a square metre), times water's density in the materials table (run 4, wrap-up finding 6: it was fixed at 1.0).
pub(super) fn kg_per_water_px(table: &MaterialTable) -> f64 {
    crate::crumble::MASS_PER_DENSITY as f64 / 256.0 * water_density(table)
}

/// Water's density from the materials table (`data/materials.ron`; 1.0 as shipped). Run 4 (finding 6): buoyancy and
/// room water both read it here, so a modded water weighs and holds up what it says.
pub(crate) fn water_density(table: &MaterialTable) -> f64 {
    table.density(Material::Water as u8) as f64
}

impl super::FloatingState {
    /// Run 4 (D5): ship `id`'s room water as pixels of its picture (the same fill and lagged "down" as the weight),
    /// for a player aboard to swim in. None: no room water in it.
    pub(crate) fn room_water_cells(
        &self,
        id: u32,
    ) -> Option<crate::player::aboard::RoomWaterCells> {
        let water = self.water.get(&id)?;
        if water.counts.iter().all(|&c| c == 0) {
            return None;
        }
        let rooms = self.rooms.get(&id)?;
        let (w, h) = rooms.size();
        let mut wet = vec![false; (w * h) as usize];
        let down = self.room_down(id);
        for (i, &count) in water.counts.iter().enumerate() {
            // Fix run 17 (E-0096): in the room's free pixels (`room_space.rs`), round any bodies in it.
            for (x, y) in self.room_fill(id, i as u16 + 1, count, down) {
                wet[(y * w + x) as usize] = true;
            }
        }
        Some(crate::player::aboard::RoomWaterCells { w, h, wet })
    }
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
        // Fix run 17 (E-0096): only the room's pixels no loose body covers (`room_space.rs`).
        let size = match self.room_space_of(id) {
            Some(space) => (room as usize)
                .checked_sub(1)
                .and_then(|i| space.free.get(i))
                .map_or(size, |f| f.len() as u32),
            None => size,
        };
        let rooms = self.ship_rooms(id).map_or(0, |r| r.count() as usize);
        if !self.floating.water.contains_key(&id) {
            self.floating.first_water_roll(id, 0.0); // a tool: laid along the picture's own floor, then it runs
        }
        let w = self.floating.water.entry(id).or_default();
        w.counts.resize(rooms.max(w.counts.len()), 0);
        let Some(c) = w.counts.get_mut((room as usize).wrapping_sub(1)) else {
            eprintln!("FillRoom: ship {ship} has no room {room}");
            return;
        };
        let added = px.min(size.saturating_sub(*c)); // run 4 (finding 6): never underflows, even if over-full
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

    /// Run 4 (D6): ship `id`'s room water as pixels of its picture, (w, h, wet per pixel, row by row), for the host's
    /// window to draw. None: no room water in it.
    pub fn room_water_picture(&self, id: u32) -> Option<(i64, i64, Vec<bool>)> {
        let c = self.floating.room_water_cells(id)?;
        Some((c.w, c.h, c.wet))
    }

    /// Every room's water, over every ship (pixels): part of the world's water (`material_totals`).
    pub(crate) fn room_water_total(&self) -> u64 {
        (self.floating.water.values())
            .flat_map(|w| w.counts.iter())
            .map(|&c| c as u64)
            .sum()
    }

    /// Before physics, after flooding: add each ship's room water's weight to its floating plan (making one for a
    /// ship that isn't touching water). Ships with no room water: nothing.
    pub(crate) fn room_water_loads(&mut self, plans: &mut BTreeMap<u32, FloatPlan>) {
        let f = self.tuning.floating;
        let kg_per_px = kg_per_water_px(&self.materials);
        let ids: Vec<u32> = self.floating.water.keys().copied().collect();
        for id in ids {
            let Some(p) = self.crumble.pieces().get(&id) else {
                continue;
            };
            let (pose, w, h) = (p.pose, p.bitmap.w as f64, p.bitmap.h as f64);
            let water = self.floating.water.get_mut(&id).expect("listed above");
            let changed = std::mem::take(&mut water.changed);
            if !(f.rooms_on() && f.room_water_weight) {
                continue;
            }
            // M3 close-out (P1 speed): only the counts are needed (the whole record held the carry map too), and the
            // ship's sin/cos is the same for every pixel, so it's worked out once (the same numbers: same sums).
            let counts = water.counts.clone();
            let down = self.floating.room_down(id);
            if !self.floating.rooms.contains_key(&id) {
                continue;
            }
            let (s, c) = pose.angle.sin_cos();
            let (mut n, mut sx, mut sy) = (0.0, 0.0, 0.0);
            for (i, &count) in counts.iter().enumerate() {
                // Fix run 17 (E-0096): laid out in the room's free pixels (`room_space.rs`).
                for (x, y) in self.floating.room_fill(id, i as u16 + 1, count, down) {
                    let (u, v) = (x as f64 + 0.5 - w / 2.0, y as f64 + 0.5 - h / 2.0);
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
            plan.load_kg = n * kg_per_px;
            plan.load_at = (sx / n, sy / n);
            plan.wake |= changed;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run 5a (design gap 8(3)), fail-first: a ship tumbling where nothing pulls (gravity 0) keeps its room water's
    /// "down": the lagged roll stays where it was while the hull turns, so the water turns with the hull. With the
    /// setting at 0 (before run 5a) the water's down follows the hull's roll as if the planet still pulled.
    #[test]
    fn weightless_room_water_keeps_its_down_and_turns_with_the_hull() {
        use crate::ship::ShipPlan;
        use sa_world::{World, WorldSize};
        let run = |min_g: f64| -> (f64, f64) {
            let w = World::new_filled(
                WorldSize {
                    chunks_x: 4,
                    chunks_y: 4,
                },
                0,
                Material::Air,
            );
            let mut s = Server::new(w);
            s.tuning.planet_g = 0.0;
            s.tuning.floating.room_water_min_g = min_g;
            // Gravity everywhere S1: with no pull the slosh lag × 1/√g sits at its 10× floor (3 s), so "setting 0:
            // the down follows the hull" would follow only a tenth as far in these 30 ticks. This test is about the
            // weightless setting, so it keeps the 1-g lag it was written with.
            s.tuning.floating.slosh_follows_gravity = false;
            let plan = ShipPlan {
                top_left: (100, 100),
                with_crate: false,
                layout: Vec::new(),
            };
            let (id, _) = s.add_ship(&plan).unwrap();
            s.tick();
            s.fill_room(0, 2, 100);
            let pose = s.crumble.pieces()[&id].pose;
            s.crumble.place(id, pose, (0.0, 0.0, 2.0)); // spinning at 2 rad/s
            for _ in 0..30 {
                s.tick();
            }
            let angle = s.crumble.pieces()[&id].pose.angle;
            (angle, s.room_water_down(id).unwrap().0)
        };
        let (angle, lag) = run(0.1);
        assert!(angle.abs() > 0.3, "the hull turned: {angle}");
        assert!(lag.abs() < 1e-9, "the water kept its down: {lag}");
        let (angle0, lag0) = run(0.0);
        assert!(
            lag0.abs() > 0.15,
            "setting 0: the down followed the hull ({lag0} toward {angle0})"
        );
    }
}
