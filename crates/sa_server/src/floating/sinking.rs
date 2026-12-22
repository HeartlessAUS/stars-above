//! # Sinking, and the switch that stops it (Spike 1 M3 run 5a, E2; plan G-0024, A-0018 #10)
//!
//! **What it's for.** A holed boat fills with water until it weighs more than the water it pushes aside, and goes
//! to the bottom bow first: nothing here makes that happen, it falls out of buoyancy (`floating/buoyancy.rs`: a ship
//! pushes aside the water of its hull AND its rooms) and room water's weight (`floating/room_water.rs`). This file
//! adds the two things around it:
//!
//! - **The switch** `floating.ships_can_sink` ⚠ (on by default). Off (Hearty's call, Q-0027): a holed ship still
//!   floods and lists, but never goes more than `floating.unsinkable_max_pct` (90%) under. Its buoyancy is raised
//!   when it has to be, which also keeps a too-heavy hull (the M5 tiny ship) afloat.
//! - **"Sunk"** for scripts and the flight log: the ship's highest pixel is under the waterline beside it.
//!
//! ```text
//!   floating_before_physics: plans (buoyancy) ─► room water's weight added ─► hold_up_unsinkable (here, only with
//!   sinking off): a ship more than (max − 5 points) under gets extra lift, growing from 0 to exactly its weight
//!   (hull + room water) at the max, and past it more than its weight, so it comes to rest at or below the max
//! ```
//!
//! WHY a ramp and not a hard stop at 90%: a force that jumps from nothing to the ship's whole weight in one pixel row
//! would bounce the ship up and down that row for ever; spread over 5 points of share it settles, and water drag
//! calms the bob.

use crate::Server;
use crate::physics::FloatPlan;
use std::collections::BTreeMap;

/// How wide (share of the ship, 0–1) the extra lift's ramp is (see the file header's WHY).
const RAMP: f64 = 0.05;
/// How far (share) under the max a held-up ship comes to rest, so its bob stays under the max.
const MARGIN: f64 = 0.02;
/// How much more water drag a fully held-up ship gets (× 1 + this).
const STEADY: f64 = 3.0;

impl Server {
    /// With `floating.ships_can_sink` off: give every ship that is nearly at the most it may go under the extra
    /// lift that holds it there (see the file header). Called after room water's weight is in the plans. With
    /// sinking on (the default), nothing changes.
    pub(crate) fn hold_up_unsinkable(&self, plans: &mut BTreeMap<u32, FloatPlan>) {
        let f = &self.tuning.floating;
        if f.ships_can_sink {
            return;
        }
        let max = (f.unsinkable_max_pct / 100.0).clamp(0.0, 1.0);
        for id in self.bodies_with_rooms() {
            // Plan G-0045: every body with rooms (`crumble/caps.rs`; slice 1: the ships, as before).
            let Some(plan) = plans.get_mut(&id) else {
                continue;
            };
            let Some(mass) = (self.crumble.physics())
                .and_then(|p| p.piece_motion(id))
                .map(|m| m.mass)
            else {
                continue;
            };
            let need = mass + plan.load_kg;
            plan.displaced_kg += extra_lift_kg(plan.share, max, need, plan.displaced_kg);
            // Held up, it is steadied too (water drag × up to 4): WHY: the extra lift is a stiff spring, and without
            // more damping a held-up ship bobs on its own waves by several percent.
            plan.drag_per_s *= 1.0 + STEADY * engaged(plan.share, max);
        }
    }

    /// Run 5a (E2): is ship `id` sunk now: its highest pixel under the waterline beside it? None: no such piece.
    /// A ship not touching water isn't sunk.
    pub fn ship_sunk(&self, id: u32) -> Option<bool> {
        let piece = self.crumble.pieces().get(&id)?;
        let top = piece.footprint.iter().map(|&(_, y)| y).min()?;
        Some(
            self.float_info(id)
                .is_some_and(|i| top as f64 >= i.waterline),
        )
    }
}

/// The extra water (kg) that holds a ship `share` (0–1) under at the most `max` under: 0 below `max − MARGIN − RAMP`;
/// from there it grows so that at `max − MARGIN` (where it comes to rest) the lift equals `need_kg` (the ship's mass +
/// its room water); past that a stiff spring adds the ship's whole weight again for every `RAMP` of share, so a wave
/// or a bob can't push it past `max`. Never less than the spring: a ship the water already holds gets only that.
fn extra_lift_kg(share: f64, max: f64, need_kg: f64, displaced_kg: f64) -> f64 {
    let missing = (need_kg - displaced_kg).max(0.0);
    let rest = max - MARGIN;
    let spring = ((share - rest) / RAMP).max(0.0) * need_kg;
    missing * engaged(share, max) + spring
}

/// How far the hold is engaged, 0–1: 0 below `max − MARGIN − RAMP`, 1 from `max − MARGIN` up.
fn engaged(share: f64, max: f64) -> f64 {
    ((share - (max - MARGIN - RAMP)) / RAMP).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ramp: nothing well below the max; exactly the missing lift where it rests (2 points under the max); much
    /// more past it; only the spring when the water already holds it.
    #[test]
    fn the_extra_lift_ramps_up_to_the_ships_weight_at_the_max() {
        assert_eq!(extra_lift_kg(0.5, 0.9, 100.0, 60.0), 0.0);
        assert!((extra_lift_kg(0.88, 0.9, 100.0, 60.0) - 40.0).abs() < 1e-9);
        assert!(
            (extra_lift_kg(0.855, 0.9, 100.0, 60.0) - 20.0).abs() < 1e-9,
            "half way up the ramp"
        );
        assert!(
            (extra_lift_kg(0.93, 0.9, 100.0, 60.0) - 140.0).abs() < 1e-9,
            "a whole weight more"
        );
        assert_eq!(extra_lift_kg(0.88, 0.9, 100.0, 120.0), 0.0);
    }

    /// A stone tank (8 × 4 chunks: 480 px wide, so the ship's own waves stay small) full of still water from y 120
    /// to the floor at 216, and the M5 tiny ship (too heavy to float: 46 kg against 35 kg of water its outline can
    /// push aside, Q-0028) set down with its bottom just in the water. Returns, after its first 2 s (the drop's
    /// plunge), the worst 1 s average share under water and the worst single tick (percent), and whether it ended
    /// sunk.
    fn tiny_ship_in_a_tank(can_sink: bool, ticks: u32) -> (f64, f64, bool) {
        use crate::ship::ShipPlan;
        use sa_world::{Material, World, WorldSize};
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 8,
                chunks_y: 4,
            },
            0,
            Material::Air,
        );
        for y in 0..256 {
            for x in 0..512 {
                let wall = !(16..496).contains(&x) || y >= 216;
                if wall {
                    w.set(x, y, Material::Stone);
                } else if y >= 120 {
                    w.set(x, y, Material::Water);
                }
            }
        }
        let mut s = Server::new(w);
        s.tuning.floating.ships_can_sink = can_sink;
        let plan = ShipPlan {
            top_left: (228, 84),
            with_crate: false,
            layout: Vec::new(),
        };
        let (id, _) = s.add_ship(&plan).unwrap();
        let mut shares: Vec<f64> = Vec::new();
        for _ in 0..ticks {
            s.tick();
            shares.push(s.float_info(id).map_or(0.0, |i| i.submerged_pct()));
        }
        // After the drop's first 2 s: the worst 1 s average, and the worst single tick.
        let settled = &shares[120.min(shares.len())..];
        let avg = (settled.windows(60))
            .map(|w| w.iter().sum::<f64>() / 60.0)
            .fold(0.0, f64::max);
        let peak = settled.iter().copied().fold(0.0, f64::max);
        (avg, peak, s.ship_sunk(id).unwrap())
    }

    /// E2, fail-first: the tiny ship in a tank sinks with sinking on (it ends sunk, wholly under); with it off it is
    /// held at or under 90% (its worst 1 s average after the drop's first 2 s; measured 87.5% on average) and isn't
    /// sunk. Its own waves in the tank still bob it a few points past for a tick or two (measured 93.4% at worst),
    /// which the 1 s average smooths out; the peak is held under 95%.
    #[test]
    fn with_sinking_off_a_heavy_ship_never_goes_more_than_90_percent_under() {
        let (avg_on, _, sunk_on) = tiny_ship_in_a_tank(true, 600);
        assert!(
            sunk_on && avg_on > 99.0,
            "sinking on: {avg_on:.1}% under, sunk {sunk_on}"
        );
        let (avg, peak, sunk) = tiny_ship_in_a_tank(false, 600);
        assert!(
            !sunk && avg <= 90.0 && peak <= 95.0,
            "sinking off: {avg:.1}% (1 s), {peak:.1}% (a tick), sunk {sunk}"
        );
    }
}
