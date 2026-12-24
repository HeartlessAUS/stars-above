//! # Re-entry heat: a ship coming back fast through the air heats up (Spike 1 M1, plan G-0022 part C5)
//!
//! **What it's for.** A ship that dives back from orbit into the air at high speed glows and its heat gauge climbs
//! (Hearty marked I-0078 Interested: glow and gauge now, damage only after the try-it). Heat lives on the server, one
//! number per ship from 0 (cold) to 1 (as hot as it gets), so damage can be added later without changing who decides;
//! guests are sent it in a tiny message ([`ServerMsg::ShipHeat`]).
//!
//! ```text
//!   every tick, every ship (after the physics step):
//!     gain per second = heat_rate × K × √ρ × max(0, v − heat_from_speed) × v²     (ρ = the air's density there)
//!     heat += (gain − cool_rate × heat) × one tick,   kept between 0 and 1
//!   guests: every 6th tick, each ship whose heat moved by 1/255 or more since they were last told  ──► ShipHeat
//!           a new guest: every hot ship's heat straight after its Welcome
//! ```
//!
//! **K ([`HEAT_K`], measured):** sized so the reference dip (the empty tiny ship put on the orbit whose lowest point is
//! 900 px and highest 2,600 px: `SetOrbit(900, 2600)`) peaks at 70% with the default settings; the test
//! `the_reference_dip_peaks_at_70_percent` flies it and checks. WHY √ρ and v²·(v − v0): thin air heats less than its
//! drag alone says (√ρ keeps the edge of the air from being a cliff), and below `heat_from_speed` nothing heats at
//! all, so flying about near the pad never warms a ship.
//!
//! Never damages anything (`space.reentry_heat` = off | glow + gauge). Server-only maths (std `sqrt`), sent as bytes.

use super::Air;
use crate::{Server, TICK_DT};
use sa_net::{PlayerId, ReentryHeat, ServerMsg};
use std::collections::BTreeMap;

/// The heating constant K (see the file header). Measured in run 2 (C1/C5): the reference dip, flown with K = 1 and
/// no cap, peaked at 7.7236e7 (the test `the_reference_dip_peaks_at_70_percent` prints it), so K = 0.7 / 7.7236e7.
/// WHY so small: v² × (v − v0) at re-entry speeds is about 10⁸ (px/s)³; K turns that into "70% in a couple of
/// seconds".
pub const HEAT_K: f64 = 9.063e-9;

/// How often (ticks) guests are told about heat changes: at most 10 times a second.
const HEAT_SEND_EVERY: u64 = 6;

/// Every ship's heat, and what the guests were last told.
#[derive(Clone, Debug, Default)]
pub(crate) struct HeatLog {
    /// Heat per ship piece id, 0–1 (missing = 0).
    heat: BTreeMap<u32, f64>,
    /// The heat (as a byte, 0–255) each ship's guests were last sent.
    sent: BTreeMap<u32, u8>,
}

/// One tick of one ship's heat (see the file header): `speed` px/s, `air` the air's density there (0–1).
pub fn heat_step(heat: f64, speed: f64, air: f64, s: &super::SpaceTuning, dt: f64) -> f64 {
    if s.reentry_heat == ReentryHeat::Off {
        return 0.0;
    }
    let gain =
        s.heat_rate * HEAT_K * air.sqrt() * (speed - s.heat_from_speed).max(0.0) * speed * speed;
    (heat + (gain - s.cool_rate * heat) * dt).clamp(0.0, 1.0)
}

/// Heat as the byte sent to guests (0–255).
pub fn heat_byte(heat: f64) -> u8 {
    (heat.clamp(0.0, 1.0) * 255.0).round() as u8
}

impl Server {
    /// After the physics step (from `space_after_physics`): every ship's heat moves on one tick.
    pub(crate) fn space_heat(&mut self) {
        let air: Option<Air> = self.tuning.air();
        let space = self.tuning.space;
        let mut next = BTreeMap::new();
        for ship in self.ships() {
            let Some(p) = self.crumble.pieces().get(&ship.id) else {
                continue;
            };
            // A piece frozen by a safety net isn't moving (its last speed is only remembered).
            let speed = if p.is_frozen() {
                0.0
            } else {
                p.motion.vx.hypot(p.motion.vy)
            };
            let rho = air.map_or(0.0, |a| a.density_at_y(p.pose.y));
            let was = self.space.heat.heat.get(&ship.id).copied().unwrap_or(0.0);
            let now = heat_step(was, speed, rho, &space, TICK_DT);
            if now > 0.0 {
                next.insert(ship.id, now);
            }
        }
        self.space.heat.heat = next;
    }

    /// Ship `id`'s heat now (0 cold – 1 as hot as it gets).
    pub fn ship_heat(&self, id: u32) -> f64 {
        self.space.heat.heat.get(&id).copied().unwrap_or(0.0)
    }

    /// End of a tick: every [`HEAT_SEND_EVERY`] ticks, tell the guests about each ship whose heat byte changed.
    pub(crate) fn send_heat_if_changed(&mut self) {
        if !self.tick.is_multiple_of(HEAT_SEND_EVERY) {
            return;
        }
        let changed = self.heat_changes();
        if changed.is_empty() {
            return;
        }
        for &(id, b) in &changed {
            self.space.heat.sent.insert(id, b);
        }
        self.space.heat.sent.retain(|_, b| *b > 0);
        self.tell_guests(ServerMsg::ShipHeat(changed));
    }

    /// Every ship whose heat byte differs from what the guests were last sent (a ship that cooled to 0 included).
    fn heat_changes(&self) -> Vec<(u32, u8)> {
        let mut out: Vec<(u32, u8)> = (self.ships().iter())
            .map(|s| (s.id, heat_byte(self.ship_heat(s.id))))
            .filter(|(id, b)| self.space.heat.sent.get(id).copied().unwrap_or(0) != *b)
            .collect();
        // A ship that's gone but was last sent hot: tell them it's cold (so no glow is left behind).
        for &id in self.space.heat.sent.keys() {
            if !out.iter().any(|(i, _)| *i == id) && self.crumble.pieces().get(&id).is_none() {
                out.push((id, 0));
            }
        }
        out
    }

    /// A guest has just joined: it's told every hot ship's heat at once.
    pub(crate) fn welcome_heat(&mut self, id: PlayerId) {
        let hot: Vec<(u32, u8)> = (self.space.heat.sent.iter())
            .map(|(&ship, &b)| (ship, b))
            .collect();
        if hot.is_empty() {
            return;
        }
        if let Some(v) = self.clients.get_mut(id) {
            v.push_must(ServerMsg::ShipHeat(hot));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::SpaceTuning;
    use crate::{Server, ShipPlan};
    use sa_net::{ClientMsg, DebugCmd, SpaceCmd};
    use sa_world::{Material, World, WorldSize};

    /// Heat rises only above `heat_from_speed` and only in air, cools by `cool_rate` per second, stays in 0–1, and
    /// is always 0 with heat off.
    #[test]
    fn heat_rises_fast_in_air_cools_and_is_off_when_off() {
        let s = SpaceTuning::default();
        assert_eq!(heat_step(0.0, 449.0, 1.0, &s, 1.0 / 60.0), 0.0, "too slow");
        assert_eq!(heat_step(0.0, 900.0, 0.0, &s, 1.0 / 60.0), 0.0, "no air");
        assert!(heat_step(0.0, 900.0, 0.5, &s, 1.0 / 60.0) > 0.0);
        let cooled = heat_step(0.5, 0.0, 0.0, &s, 1.0);
        assert!((cooled - 0.5 * (1.0 - 0.3)).abs() < 1e-12, "{cooled}");
        assert_eq!(heat_step(0.99, 5000.0, 1.0, &s, 1.0), 1.0, "capped");
        let off = SpaceTuning {
            reentry_heat: ReentryHeat::Off,
            ..s
        };
        assert_eq!(heat_step(0.5, 900.0, 1.0, &off, 1.0 / 60.0), 0.0);
        assert_eq!(
            (heat_byte(0.0), heat_byte(1.0), heat_byte(0.5)),
            (0, 255, 128)
        );
    }

    /// The tiny ship (no rider, no crate) put on the reference dip, `SetOrbit(900, 2600)`, in an empty Spike 0-sized
    /// world, flown for `ticks`: every tick's (speed px/s, air density, heat).
    fn reference_dip(ticks: u32) -> Vec<(f64, f64, f64)> {
        let empty = World::new_filled(WorldSize::SPIKE0, 0, Material::Air);
        let mut s = Server::new(empty).in_calm();
        // Measured in still air.
        // Flight track (G-0027 C): the reference dip and K (`heat_rate` 1 = 70%) were measured in Spike 1's atmosphere.
        // In today's taller one the same dip peaks at about 31% (`reentry-glow` probe): see the run report.
        s.tuning.space = s.tuning.space.with_spike1_atmosphere();
        let plan = ShipPlan {
            top_left: (4000, 100),
            with_crate: false,
            layout: Vec::new(),
        };
        let (ship, _) = s.add_ship(&plan).unwrap();
        s.tick();
        s.handle(ClientMsg::Debug(DebugCmd::Space(SpaceCmd::SetOrbit(
            900.0, 2600.0,
        ))));
        let mut out = Vec::new();
        for _ in 0..ticks {
            s.tick();
            let p = &s.pieces()[&ship];
            let v = p.motion.vx.hypot(p.motion.vy);
            out.push((v, s.tuning.air_density_at_y(p.pose.y), s.ship_heat(ship)));
        }
        out
    }

    /// C5: the reference dip peaks at 70% heat (60–80% is the plan's range; this checks K's measurement to ±1%), and
    /// once the ship is slower than `heat_from_speed` it's under 5% within 15 s. The probe line prints what K would be
    /// from the same flight with K = 1 and no cap. WHY "once slower", not the plan's "after leaving the air": in this
    /// small world the dip never leaves the air again; the drag brings it down (measured: 957 px/s at 900 px up, in
    /// the ground 5 s later at its 600 px/s falling speed). A real re-entry.
    /// Mutation check (run 2): with `heat_step` gaining nothing (`gain = 0.0`) this failed with "peak 0.0000".
    #[test]
    fn the_reference_dip_peaks_at_70_percent() {
        let flight = reference_dip(40 * 60);
        let s = SpaceTuning::default();
        let mut free = 0.0f64;
        let mut free_peak = 0.0f64;
        for &(v, rho, _) in &flight {
            let gain = s.heat_rate * rho.sqrt() * (v - s.heat_from_speed).max(0.0) * v * v;
            free += (gain - s.cool_rate * free) * TICK_DT;
            free_peak = free_peak.max(free);
        }
        let peak = flight.iter().map(|f| f.2).fold(0.0, f64::max);
        let fastest = flight.iter().map(|f| f.0).fold(0.0, f64::max);
        println!(
            "PROBE reference dip: fastest {fastest:.0} px/s; peak with K = 1, no cap: {free_peak:.6e}; K for 70%: {:.6e}; peak now {peak:.4}",
            0.7 / free_peak
        );
        assert!((0.69..=0.71).contains(&peak), "peak {peak:.4}");
        let slow = flight
            .iter()
            .rposition(|f| f.0 > s.heat_from_speed)
            .unwrap()
            + 1;
        let later = flight[(slow + 15 * 60).min(flight.len() - 1)].2;
        assert!(later < 0.05, "15 s after slowing: {later:.4}");
    }
}
