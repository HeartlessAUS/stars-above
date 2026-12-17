//! # Air: how thick it is and how it slows what flies through it (Spike 1 M1, plan G-0022 parts C1–C2)
//!
//! **What it's for.** Below the edge of space there's air. It thins with height and slows anything moving through
//! it: a falling ship reaches a top speed (its terminal speed) instead of speeding up for ever, and a ship coming
//! back from orbit fast is braked hard (and heats up: `heat.rs`). Everything here is engine-free f64 maths; the
//! physics step (`physics/ring.rs`) turns it into a force on each piece.
//!
//! ```text
//!   density  ρ(h) = e^(−h ÷ scale height)   (h below the average ground counts as 0, so ρ ≤ 1)
//!            ρ = 0 at and above the edge of space (space.atmosphere_top_px, default 1,600 px)
//!   drag     a = −k × air_drag × ρ × |v| × v × (width across the motion ÷ mass)     (px/s², against the motion)
//!   terminal speed (falling, ρ = 1):  g = k × v² × width ÷ mass   →   v = √(g × mass ÷ (k × width))
//! ```
//!
//! **The constant k (C1, measured):** air drag 1.0 = the tiny M5 ship (7 × 5 blocks, 56 px wide, its Rapier mass
//! [`TINY_SHIP_MASS_KG`]) falling flat at the ground reaches **600 px/s** (spike 001's "air"):
//! k = 900 px/s² × mass ÷ (56 px × 600² px²/s²). A denser piece (a stone slab: more mass for its width) falls
//! faster; `the_drag_constant_is_sized_on_the_tiny_ship` re-measures the mass so a hull change can't silently move it.
//!
//! WHY the width ACROSS the motion: a ship falling flat pushes its whole 56 px underside through the air; flying
//! nose-first, only its 40 px side. WHY drag ∝ v² (not v): that's how air behaves at these speeds, and it's what makes
//! re-entry braking strong while slow flight near the pad barely notices it.
//!
//! Server-only (the answers are sent as piece poses), so it may use `exp` (outside review P-05 rule 1 is about
//! maths the client works out itself; the client draws the sky from its own copy later, slice D).

use crate::tuning::Tuning;

/// The tiny ship's mass in Rapier's units (kg), measured (C1; `the_drag_constant_is_sized_on_the_tiny_ship` checks it
/// against a real ship): its 23 hull blocks (1,472 metal pixels). k then works out at 0.002004.
pub const TINY_SHIP_MASS_KG: f64 = 44.883_201_599_121_094;
/// The tiny ship's width (px): 7 blocks.
pub const TINY_SHIP_WIDTH_PX: f64 = 56.0;
/// The speed (px/s) the tiny ship falls at, flat, at the ground, with air drag 1.0 (spike 001's "air").
pub const REFERENCE_TERMINAL_PX_S: f64 = 600.0;
/// 1 g (px/s²), the pull the reference terminal speed is measured in.
const ONE_G_PX: f64 = 900.0;

/// The drag constant k (see the file header): 1 g × the ship's mass ÷ (its width × the reference speed²).
pub const DRAG_K: f64 = ONE_G_PX * TINY_SHIP_MASS_KG
    / (TINY_SHIP_WIDTH_PX * REFERENCE_TERMINAL_PX_S * REFERENCE_TERMINAL_PX_S);

/// The air of this planet, as the physics step uses it (built from the tuning each tick by [`Tuning::air`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Air {
    /// The average ground's y (world px, y down), where h = 0.
    pub ground_y: f64,
    /// The edge of space: no air at and above this height (px above the average ground).
    pub top_h: f64,
    /// How fast the air thins: its scale height (px).
    pub scale_h: f64,
    /// k × `air_drag` (the setting): the drag constant in use.
    pub k: f64,
}

impl Air {
    /// The air's density (0–1) at height h px above the average ground (see the file header).
    pub fn density(&self, h: f64) -> f64 {
        if h >= self.top_h {
            return 0.0;
        }
        (-h.max(0.0) / self.scale_h.max(1.0)).exp()
    }

    /// The density at world y (px, y down).
    pub fn density_at_y(&self, y: f64) -> f64 {
        self.density(self.ground_y - y)
    }

    /// The drag on a piece at world y moving at `v` (px/s, y down), `across` px wide across its motion, `mass` kg: an
    /// acceleration (px/s², y down) against the motion. WHY the cap: in one tick drag may stop a piece, never send it
    /// backwards (a very light piece in thick air would otherwise flip its speed each tick).
    pub fn drag(&self, y: f64, v: (f64, f64), across: f64, mass: f64, dt: f64) -> (f64, f64) {
        let speed = v.0.hypot(v.1);
        let rho = self.density_at_y(y);
        if speed <= 0.0 || rho <= 0.0 || mass <= 0.0 {
            return (0.0, 0.0);
        }
        let a = (self.k * rho * speed * speed * across / mass).min(speed / dt);
        (-a * v.0 / speed, -a * v.1 / speed)
    }

    /// The speed (px/s) a piece `across` px wide and `mass` kg falls at in air of density 1 under pull `g` (px/s²).
    /// Infinite with no air.
    pub fn terminal_speed(&self, g: f64, across: f64, mass: f64) -> f64 {
        if self.k <= 0.0 {
            return f64::INFINITY;
        }
        (g * mass / (self.k * across)).sqrt()
    }
}

impl Tuning {
    /// This planet's air for the physics step: None with air drag 0 (no air: pieces fly as in Spike 0).
    pub fn air(&self) -> Option<Air> {
        let s = &self.space;
        (s.air_drag > 0.0).then_some(Air {
            ground_y: self.planet.ground_y_px,
            top_h: s.atmosphere_top_px,
            scale_h: s.scale_height_px,
            k: DRAG_K * s.air_drag,
        })
    }

    /// The air's density (0–1) at world y (for heat, the F3 lines and the harness): 0 with no air.
    pub fn air_density_at_y(&self, y: f64) -> f64 {
        self.air().map_or(0.0, |a| a.density_at_y(y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::flat_world;
    use crate::{Server, ShipPlan};

    fn air(drag: f64) -> Air {
        Air {
            ground_y: 600.0,
            top_h: 1600.0,
            scale_h: 400.0,
            k: DRAG_K * drag,
        }
    }

    /// C1: the constant is sized on the real tiny ship. Its Rapier mass (from its pixels) must be the one the constant
    /// was worked out with, and with that mass and 56 px across it falls at 600 px/s at the ground.
    #[test]
    fn the_drag_constant_is_sized_on_the_tiny_ship() {
        let mut s = Server::new(flat_world());
        let plan = ShipPlan {
            top_left: (200, 160),
            with_crate: false,
            layout: Vec::new(),
        };
        let (ship, _) = s.add_ship(&plan).unwrap();
        s.tick();
        let mass = s
            .crumble
            .physics()
            .unwrap()
            .piece_motion(ship)
            .unwrap()
            .mass;
        let w = s.pieces()[&ship].bitmap.w as f64;
        println!("PROBE tiny ship: mass {mass} kg, width {w} px");
        assert_eq!(w, TINY_SHIP_WIDTH_PX);
        assert!(
            (mass - TINY_SHIP_MASS_KG).abs() < 1e-3,
            "the tiny ship's mass is {mass}, the constant says {TINY_SHIP_MASS_KG}"
        );
        let v = air(1.0).terminal_speed(ONE_G_PX, w, mass);
        assert!((v - 600.0).abs() < 1e-6, "terminal {v}");
    }

    /// C2: density 1 at and below the average ground, e^(−1) one scale height up, 0 at and above the edge of space.
    #[test]
    fn the_air_thins_with_height_and_stops_at_the_edge_of_space() {
        let a = air(1.0);
        assert_eq!(a.density(-500.0), 1.0);
        assert_eq!(a.density(0.0), 1.0);
        assert!((a.density(400.0) - (-1.0f64).exp()).abs() < 1e-12);
        assert!(a.density(1599.0) > 0.0);
        assert_eq!(a.density(1600.0), 0.0);
        assert_eq!(a.density(5000.0), 0.0);
        assert_eq!(a.density_at_y(600.0 - 400.0), a.density(400.0));
    }

    /// C2: drag points against the motion, grows with speed², and at the terminal speed exactly cancels gravity; it
    /// never reverses a piece in one tick; no air (k = 0) means no drag.
    #[test]
    fn drag_opposes_motion_and_balances_gravity_at_terminal_speed() {
        let a = air(1.0);
        let (m, w) = (TINY_SHIP_MASS_KG.max(1.0), 56.0);
        let vt = a.terminal_speed(900.0, w, m);
        let d = a.drag(600.0, (0.0, vt), w, m, 1.0 / 60.0);
        assert!(d.0 == 0.0 && (d.1 + 900.0).abs() < 1e-6, "{d:?}");
        let half = a.drag(600.0, (vt / 2.0, 0.0), w, m, 1.0 / 60.0);
        assert!(
            (half.0 + 225.0).abs() < 1e-6 && half.1 == 0.0,
            "a quarter at half the speed: {half:?}"
        );
        let huge = a.drag(600.0, (0.0, 1e6), w, 1e-6, 1.0 / 60.0);
        assert!(
            (huge.1 + 1e6 * 60.0).abs() < 1e-3,
            "capped at stopping it: {huge:?}"
        );
        assert_eq!(
            air(0.0).drag(600.0, (0.0, 500.0), w, m, 1.0 / 60.0),
            (0.0, 0.0)
        );
        assert_eq!(
            a.drag(600.0 - 2000.0, (0.0, 500.0), w, m, 1.0 / 60.0),
            (0.0, 0.0),
            "space"
        );
    }
}
