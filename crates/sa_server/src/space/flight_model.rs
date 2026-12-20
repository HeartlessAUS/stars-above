//! # How a ship flies above the edge of space: m1a, m1b and m1c (flight track, plan G-0027 part A)
//!
//! **What it's for.** Hearty's idea I-0121: besides today's real orbits (m1a), try two simpler ways to fly in space.
//! Every awake piece feels two height forces each tick (`physics/ring.rs`): its **weight** (down) and the **ring push**
//! (up, grows with sideways speed: what holds an orbit up). The flight model changes those two for SHIPS above the
//! edge of space, and nothing else:
//!
//! ```text
//!   model            above the edge of space, for a ship (and the crates in its hold)     below the edge
//!   m1a real orbit   weight + ring push, as today (speed holds you up, more speed climbs)  unchanged
//!   m1b hover ⚠      no weight, no ring push, no orbit maths: thrust only, stop anywhere   unchanged
//!   m1c level hold   weight + ring push capped at the weight: min(push, weight)            unchanged
//! ```
//!
//! Debris, loose crates, sky sand, wreckage and asteroids always follow m1a (they never ask; only ships do), so the
//! world itself never changes with the setting: Hearty's "ship parts" later can each carry their own model.
//!
//! **The cargo rule (plan A: "choose the simplest rule that doesn't make cargo drift out of a parked ship").** A crate
//! in a ship's hold follows its SHIP's model, decided by the ship's height. Measured (a throwaway probe of
//! `flight-m1b-parks` with crates left on m1a): the crate still weighs, rests on the hold's floor and pushes the
//! weightless hull down, so the pair sinks together: the "parked" ship fell 3,013 px back to the pad in the 30 s wait
//! (the crate stayed inside the hold the whole way). Following the ship, hull and crate float together: 0.0 px.
//! WHY the ship's height and not each crate's own: at the edge of space a crate a few px lower than its hull would
//! otherwise weigh while the hull didn't, for a tick or two, and nudge the ship.
//!
//! **Switching models on a ship that's asleep.** Gravity never wakes a sleeping body (Spike 0's rule), and an m1b ship
//! that stops can fall asleep up there. So when the model changes, every ship and its crates are woken once
//! (`physics/ring.rs` `plan_flight`); with the setting untouched nothing is ever woken, so every older script's
//! result is bit for bit the same.
//!
//! The decision is ONE small function, [`flight_for`], and what it does to the two forces is [`apply`]; both are
//! engine-free and tested below for all three models.

use super::ring::Ring;
use sa_net::FlightModel;

/// What the flight model does to one body for one step (see the file header).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Flight {
    /// Weight and ring push as always (m1a; every piece that isn't a ship; any ship below the edge of space).
    #[default]
    Normal,
    /// m1b above the edge of space: no weight, no ring push, and none of the orbit maths (no sideways scaling, no
    /// "climbing slows you sideways"): the ship flies in straight lines, like Rapier without gravity.
    NoWeight,
    /// m1c above the edge of space: the ring push is never more than the weight, so speed can hold the ship's height
    /// but never lift it.
    CapPush,
}

/// The flight model for one physics step: the model, the planet's ring (for heights and gravity) and the edge of
/// space. Made from the tuning by `Tuning::flight_rule` every tick; `physics/ring.rs` uses it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlightRule {
    /// Which model ships fly with.
    pub model: FlightModel,
    /// This planet's ring (heights above the average ground, and gravity at a height).
    pub ring: Ring,
    /// The edge of space, px above the average ground (`space.atmosphere_top_px`).
    pub edge_px: f64,
}

impl FlightRule {
    /// What applies to a ship (and the crates in its hold) whose middle is at world y (px, down +).
    pub fn for_ship_at(&self, y: f64) -> Flight {
        flight_for(self.model, true, self.ring.height(y) > self.edge_px)
    }
}

/// THE switch (plan G-0027 A): what the flight `model` does to a body. `is_ship`: a ship or a crate in a ship's hold;
/// `above_edge`: (its ship is) above the edge of space. Anything that isn't a ship, and every ship below the edge of
/// space, is [`Flight::Normal`] whatever the model.
pub fn flight_for(model: FlightModel, is_ship: bool, above_edge: bool) -> Flight {
    if !is_ship || !above_edge {
        return Flight::Normal;
    }
    match model {
        FlightModel::RealOrbit => Flight::Normal,
        FlightModel::Hover => Flight::NoWeight,
        FlightModel::LevelHold => Flight::CapPush,
    }
}

/// The two height forces after `flight`: `weight_down` (≥ 0, pulling down) and `push_up` (≥ 0, the ring push) in any
/// one unit, returned as (weight, push). Normal returns them unchanged, bit for bit.
pub fn apply(flight: Flight, weight_down: f64, push_up: f64) -> (f64, f64) {
    match flight {
        Flight::Normal => (weight_down, push_up),
        Flight::NoWeight => (0.0, 0.0),
        Flight::CapPush => (weight_down, push_up.min(weight_down)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::{Fade, PlanetShape};
    use sa_world::WorldSize;

    /// m1a changes nothing anywhere; m1b and m1c change only a ship above the edge of space; loose pieces never.
    #[test]
    fn only_ships_above_the_edge_of_space_change() {
        use FlightModel::*;
        for model in [RealOrbit, Hover, LevelHold] {
            assert_eq!(
                flight_for(model, false, true),
                Flight::Normal,
                "{model:?} debris"
            );
            assert_eq!(
                flight_for(model, true, false),
                Flight::Normal,
                "{model:?} below"
            );
        }
        assert_eq!(flight_for(RealOrbit, true, true), Flight::Normal);
        assert_eq!(flight_for(Hover, true, true), Flight::NoWeight);
        assert_eq!(flight_for(LevelHold, true, true), Flight::CapPush);
    }

    /// The forces for all three: m1a keeps them, m1b drops both, m1c caps the push at the weight (and leaves a push
    /// smaller than the weight alone, so a slow ship still falls).
    #[test]
    fn each_model_changes_weight_and_push_as_documented() {
        let (w, fast, slow) = (257.9, 580.3, 120.0);
        assert_eq!(
            apply(Flight::Normal, w, fast),
            (w, fast),
            "m1a: speed climbs you"
        );
        assert_eq!(apply(Flight::NoWeight, w, fast), (0.0, 0.0), "m1b: nothing");
        assert_eq!(
            apply(Flight::CapPush, w, fast),
            (w, w),
            "m1c: held, never lifted"
        );
        assert_eq!(
            apply(Flight::CapPush, w, slow),
            (w, slow),
            "m1c: slower falls"
        );
        // m1a is bit for bit what came in (the physics path relies on it for every older script).
        let odd = (0.1 + 0.2, -0.0);
        let back = apply(Flight::Normal, odd.0, odd.1);
        assert_eq!(
            (back.0.to_bits(), back.1.to_bits()),
            (odd.0.to_bits(), odd.1.to_bits())
        );
    }

    /// The rule reads the ship's height against the edge of space (1,600 px here): just under it, normal; just over,
    /// the model.
    #[test]
    fn the_rule_reads_the_ships_height() {
        let ring = Ring::new(
            PlanetShape::of(WorldSize::SPIKE0),
            900.0,
            1000.0,
            Fade::DistanceSquared,
        );
        let rule = FlightRule {
            model: FlightModel::Hover,
            ring,
            edge_px: 1600.0,
        };
        assert_eq!(rule.for_ship_at(ring.y_at(1599.0)), Flight::Normal);
        assert_eq!(rule.for_ship_at(ring.y_at(1601.0)), Flight::NoWeight);
    }
}
