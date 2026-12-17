//! # The F5 Ship tab's numbers (M5, plan G-0019)
//!
//! **What it's for.** Every number about flying a ship lives here, in one struct inside the server's [`Tuning`]
//! (`tuning.ship`), so it can change live from the F5 **Ship** tab (`DebugCmd::Ship(ShipCmd)`) and is saved with the
//! world. Which keys you fly with, and keys versus mouse, are YOUR settings (`sa_settings` `ships.rs`), not these.
//!
//! ```text
//!  F5 Ship tab ──DebugCmd::Ship(cmd)──► Tuning::apply ──► Tuning::apply_ship (this file) ──► tuning.ship.*
//! ```
//!
//! The defaults are the agent's first guesses (Hearty's feel decides): a thruster that lifts the ship at 1 g with 30%
//! to spare, a tilt that turns it about 90° in a second, spin that dies down in about a third of a second.

use crate::tuning::Tuning;
use sa_net::ShipCmd;

/// The F5 Ship tab. Saved with the world as part of [`Tuning`], so `#[serde(default)]` like it: a save from before
/// M5 loads with these defaults.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ShipTuning {
    /// The thruster's push, as a multiple of the ship's own weight on this planet's ground (Spike 1 M1; with the F5
    /// Space tab's "thrust reference" at 1 g, its weight at 1 g, as in Spike 0). 1.3 = lifts off with 30% to spare.
    /// ⚠ Under 1 a ship can't lift off. 0 to 5.
    pub thrust: f64,
    /// How hard the tilt keys turn the ship: radians per second, per second (6 ≈ 90° in about a second, with the
    /// spin damping below). 0 to 40.
    pub tilt: f64,
    /// How quickly a spinning ship's spin dies down on its own, per second (3 = to a twentieth in a second). ⚠ 0 = a
    /// ship you set spinning spins for ever. 0 to 20.
    pub spin_damping: f64,
    /// Mouse steering: how strongly the ship turns its "up" towards the pointer, per second squared (20 = it swings
    /// round in under a second and settles without wobbling). Never turns harder than `tilt`. 0 to 200.
    pub aim_strength: f64,
    /// How close (px) your middle must be to a ship's seat for E to get you in (32 = 4 blocks). 0 to 256.
    pub board_reach: f64,
    /// On (default): the crate has continuous collision, so however fast it goes it never passes through the hull's
    /// 1-block walls. ⚠ Off = a hard landing can throw the crate out through a wall.
    pub crate_ccd: bool,
    /// How much faster a ship's or crate's news (it appearing, its moves) climbs a guest's send queue than an ordinary
    /// piece's (G-0017: "M5 (ship and crate): higher weight"). 4 = a ship's move weighs as much as a new piece. 1 to 20.
    pub net_weight: f64,
}

impl Default for ShipTuning {
    fn default() -> Self {
        ShipTuning {
            thrust: 1.3,
            tilt: 6.0,
            spin_damping: 3.0,
            aim_strength: 20.0,
            board_reach: 32.0,
            crate_ccd: true,
            net_weight: 4.0,
        }
    }
}

impl Tuning {
    /// Apply one F5 Ship tab change (`DebugCmd::Ship`), clamped to the ranges above.
    pub(crate) fn apply_ship(&mut self, c: ShipCmd) {
        let s = &mut self.ship;
        match c {
            ShipCmd::Thrust(v) => s.thrust = v.clamp(0.0, 5.0),
            ShipCmd::Tilt(v) => s.tilt = v.clamp(0.0, 40.0),
            ShipCmd::SpinDamping(v) => s.spin_damping = v.clamp(0.0, 20.0),
            ShipCmd::AimStrength(v) => s.aim_strength = v.clamp(0.0, 200.0),
            ShipCmd::BoardReach(v) => s.board_reach = v.clamp(0.0, 256.0),
            ShipCmd::CrateCcd(on) => s.crate_ccd = on,
            ShipCmd::NetWeight(v) => s.net_weight = v.clamp(1.0, 20.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_net::DebugCmd;

    #[test]
    fn the_ship_tab_changes_its_numbers_within_limits() {
        let mut t = Tuning::default();
        assert_eq!(t.ship, ShipTuning::default());
        assert!(t.ship.thrust > 1.0, "lifts off at 1 g");
        for c in [
            ShipCmd::Thrust(99.0),
            ShipCmd::Tilt(-1.0),
            ShipCmd::SpinDamping(0.5),
            ShipCmd::AimStrength(1e9),
            ShipCmd::BoardReach(-3.0),
            ShipCmd::CrateCcd(false),
            ShipCmd::NetWeight(0.0),
        ] {
            t.apply(DebugCmd::Ship(c));
        }
        let s = t.ship;
        assert_eq!((s.thrust, s.tilt, s.spin_damping), (5.0, 0.0, 0.5));
        assert_eq!(
            (s.aim_strength, s.board_reach, s.net_weight),
            (200.0, 0.0, 1.0)
        );
        assert!(!s.crate_ccd);
        // A save from before M5 has no `ship`: it loads with the defaults.
        let old: Tuning = ron::from_str("(planet_g: 0.5)").unwrap();
        assert_eq!(old.ship, ShipTuning::default());
    }
}
