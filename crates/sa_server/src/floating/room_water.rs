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
//!
//! **Run 4 changes.** The lag now takes the short way round ([`step_lag`], wrap-up finding 1: past upside down it
//! swung the long way for ~0.3 s), runs first (`room_water_lag`) so flooding reads the same lagged "down" the weight
//! uses (design gap 8(1)), and water's density comes from the materials table (finding 6).
//!
//! **Decided in run 4, built later (design gap 8(3)): below 0.1 g the water keeps its last "down".** Today "down" is
//! the world's down turned by the ship's angle, at any pull, so in weightless space room water still "falls" toward
//! the planet's direction as the hull spins. The decision (the plan's default, yes): when the pull at the ship is
//! under 0.1 g, the lag stops following the roll and the water keeps the "down" it had, so a tumbling wreck's water
//! spins with the hull instead of sloshing. It waits for slice E / M4 (ships in space with water aboard), when it
//! becomes a setting (`floating.weightless_below_g`, 0.1) with a fail-first script; nothing reaches space with room
//! water before then except `driftmail-room-water`, which only needs the water to leave with the ship.

use crate::Server;
use crate::physics::FloatPlan;
use sa_sim::rooms::Side;
use sa_world::{MATERIAL_IDS, Material, MaterialTable};
use std::collections::BTreeMap;

/// One ship's room water: a count per room (index = room id − 1) and the lagged roll it lies under.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ShipWater {
    pub(crate) counts: Vec<u32>,
    /// The roll the water lies under (radians, clockwise +), lagging the ship's.
    pub(crate) lag_angle: f64,
    /// A count changed since the last tick: wake the ship (a sleeping body ignores forces).
    pub(crate) changed: bool,
    /// Run 4 (D4, `flooding.rs`): each (room, side)'s flow not yet a whole pixel (+ = into the room).
    pub(crate) carry: BTreeMap<(u16, Side), f64>,
}

impl ShipWater {
    /// "Down" in the ship's picture for the lagged roll, as whole numbers (×256).
    pub(crate) fn down(&self) -> (i32, i32) {
        let (s, c) = self.lag_angle.sin_cos();
        ((s * 256.0).round() as i32, (c * 256.0).round() as i32)
    }
}

/// One tick of the slosh lag: the water's roll `lag` moves `share` (0–1) of the way toward the ship's roll `angle`.
/// Run 4 (wrap-up finding 1): the way is the SHORT way round. Rapier reports angles in −π..π, so a boat rolling past
/// upside down jumps from +3.1 to −3.1 rad; blending the raw difference (−6.2 rad) swung the water the long way round
/// the hold for about the lag's length, putting its weight on the wrong side exactly when a capsizing boat needs it
/// right. The result is kept in −π..π too.
pub(crate) fn step_lag(lag: f64, angle: f64, share: f64) -> f64 {
    let diff = wrap_angle(angle - lag);
    wrap_angle(lag + diff * share)
}

/// An angle brought into −π..π (radians). WHY untouched when already inside: `+ π − π` rounds, and every room
/// water script's numbers should stay what they were where nothing wraps.
pub(crate) fn wrap_angle(a: f64) -> f64 {
    use std::f64::consts::{PI, TAU};
    if a > -PI && a <= PI {
        return a;
    }
    let r = (a + PI).rem_euclid(TAU) - PI;
    if r <= -PI { r + TAU } else { r }
}

/// The water one pixel holds when it's a room's (kg): the same yardstick as `MASS_PER_DENSITY` (density 1, 256 pixels
/// a square metre), times water's density in the materials table (run 4, wrap-up finding 6: it was fixed at 1.0).
fn kg_per_water_px(table: &MaterialTable) -> f64 {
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
        let down = water.down();
        for (i, &count) in water.counts.iter().enumerate() {
            for (x, y) in rooms.fill(i as u16 + 1, count, down) {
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
        let rooms = self.ship_rooms(id).map_or(0, |r| r.count() as usize);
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

    /// Ship `id`'s room water's lagged roll (radians, clockwise +) and the whole-number "down" it lies along (×256),
    /// or None while it has no room water record. The harness's `RoomWaterLagPeak` and guests' news (D6) read it.
    pub fn room_water_down(&self, id: u32) -> Option<(f64, (i32, i32))> {
        (self.floating.water.get(&id)).map(|w| (w.lag_angle, w.down()))
    }

    /// Every room's water, over every ship (pixels): part of the world's water (`material_totals`).
    pub(crate) fn room_water_total(&self) -> u64 {
        (self.floating.water.values())
            .flat_map(|w| w.counts.iter())
            .map(|&c| c as u64)
            .sum()
    }

    /// Before physics, first: move every ship's water toward its roll (the lag, the short way round: [`step_lag`]).
    /// Run 4 split this out of [`Server::room_water_loads`] so flooding (`flooding.rs`) reads the same lagged
    /// "down" the weight does (design gap 8(1)).
    pub(crate) fn room_water_lag(&mut self) {
        let f = self.tuning.floating;
        let ids: Vec<u32> = self.floating.water.keys().copied().collect();
        for id in ids {
            let Some(p) = self.crumble.pieces().get(&id) else {
                continue;
            };
            let angle = p.pose.angle;
            // Gravity everywhere S1 (G-0049): the lag × 1/√g where the ship is (exactly 0.3 s at 1 g, or with
            // `floating.slosh_follows_gravity` off): water runs across a hold slower on a light planet.
            let here = self.tuning.gravity_here(p.pose.x, p.pose.y);
            let lag = (crate::TICK_DT / f.slosh_lag_here(&here).max(crate::TICK_DT)).min(1.0);
            // Run 5a (design gap 8(3)): with (almost) no pull there's no down to find: the water keeps lying the way
            // it lay, so it turns with the hull instead of sloshing toward the planet's direction.
            if self.felt_pull_g(id, p.pose.y) < f.room_water_min_g {
                continue;
            }
            let water = self.floating.water.get_mut(&id).expect("listed above");
            water.lag_angle = step_lag(water.lag_angle, angle, lag);
        }
    }

    /// Run 5a (design gap 8(3)): the pull ship `id` (its middle at height `y`) feels now, in g: the planet's
    /// gravity there less the ship's own acceleration (smoothed, `floating/aboard_tick.rs`): about 1 floating on
    /// water, about 0 falling freely or coasting in orbit.
    fn felt_pull_g(&self, id: u32, y: f64) -> f64 {
        let g = self.tuning.gravity_px_at(y);
        let a = self.floating.felt_accel(id);
        (0.0 - a.0).hypot(g - a.1) / super::ONE_G_PX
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
            plan.load_kg = n * kg_per_px;
            plan.load_at = (sx / n, sy / n);
            plan.wake |= changed;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wrap-up finding 1 (fail-first: the old blend `lag += (angle − lag) × share` fails it): a boat rolling past
    /// upside down, 3.1 → −3.1 rad (0.08 rad apart the short way), barely moves its water's "down", and the lag
    /// still closes on the ship the short way round. A plain roll (no wrap) blends exactly as before.
    #[test]
    fn the_slosh_lag_takes_the_short_way_round_past_upside_down() {
        let share = crate::TICK_DT / 0.3;
        let old = 3.1f64;
        let new = step_lag(old, -3.1, share);
        let water = |a: f64| ShipWater {
            lag_angle: a,
            ..ShipWater::default()
        };
        let (d0, d1) = (water(old).down(), water(new).down());
        let moved = (((d1.0 - d0.0).pow(2) + (d1.1 - d0.1).pow(2)) as f64).sqrt();
        assert!(moved <= 2.0, "down moved {moved} /256: {d0:?} -> {d1:?}");
        // Sixty ticks on, the lag has caught up with the ship (within 0.01 rad), never swinging through 0.
        let mut lag = old;
        for _ in 0..120 {
            lag = step_lag(lag, -3.1, share);
            assert!(lag.abs() > 3.0, "swung the long way: {lag}");
        }
        assert!((lag - -3.1).abs() < 0.01, "{lag}");
        // No wrap: the same blend as before, to the last bit for small angles.
        let plain = 0.2 + (0.35 - 0.2) * share;
        assert!((step_lag(0.2, 0.35, share) - plain).abs() < 1e-15);
        assert!((wrap_angle(3.0 * std::f64::consts::PI) - std::f64::consts::PI).abs() < 1e-12);
    }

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
