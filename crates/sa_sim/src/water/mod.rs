//! # Spike 1 water (milestone M2, plan G-0023): bodies that level, and falling water that speeds up
//!
//! Spike 0's water-lite (`motion/liquid.rs`) moves each water pixel on its own: fall, slide, flow sideways. That can't
//! level a U-bend (each arm only sees its own pixels) and pours like syrup. Spike 1 adds, behind the `water.model`
//! switch (Spike 0 = the old code path exactly):
//!
//! ```text
//!   bodies.rs   which water belongs together (the region engine, regions.rs, with the water rule)
//!   level.rs    each tick, a body whose highest surface is above its lowest open spot moves a few pixels across
//!   falling.rs  a drop that keeps falling falls faster (a side table of ticks fallen)
//! ```
//!
//! The server hands the simulation a plain [`WaterRules`] every tick (as M0 hands it a `Zone`), built from its
//! `WaterTuning` (settings `water.*` and the F5 Water tab).

pub mod bodies;
pub mod currents;
pub mod falling;
pub mod level;
pub mod springs;

pub use bodies::{Bodies, Body, LiquidLut, WaterBody, WaterRegion, WaterRule, liquid_lut};
pub use currents::{Currents, Flow};
pub use falling::Falling;
pub use level::{LevelReport, level};
pub use springs::{Kick, Spring, SpringParams, Springs};

/// This tick's water rules (see the file header). The default is Spike 0's water exactly (nothing here runs), so
/// the simulation's own tests and anything that never sets rules keep the old behaviour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaterRules {
    /// Spike 1's water (true) or Spike 0's water-lite exactly (false).
    pub spike1: bool,
    /// Falling water speeds up (Spike 1 only).
    pub falling_speeds_up: bool,
    /// How much a falling drop's budget grows per tick fallen, at 1 g, in 1/256 px a tick (64 = 0.25 px = 900 px/s²).
    pub fall_accel_q8: i64,
    /// The fastest a drop falls, in 1/256 px a tick (2,560 = 10 px a tick = 600 px/s).
    pub fall_top_q8: i64,
    /// Levelling speed as a share of √(height difference × g), in 1/256 (0 = off; 128 slow, 256 medium, 768 fast).
    pub level_speed_q8: i64,
    /// A body is level when its surfaces are at most this many px apart: its highest surface against the water
    /// level its lowest open spot would join (that spot + 1 px).
    pub level_tolerance_px: i64,
    /// The most pixels the leveller moves for one body in one tick.
    pub level_max_per_body: i64,
    /// The most pixels the leveller moves in one tick, every body together.
    pub level_max_per_tick: i64,
    /// The most water chunks whose regions are worked out again in one tick.
    pub rescans_per_tick: usize,
    /// The leveller leaves water within this many px of a player's box alone (both ends of a move). WHY: water a
    /// swimmer pushes aside piles up beside them and leaves holes behind them every tick; levelling that fought the
    /// push and made a treading swimmer bob by 6 px (the `treading_water_holds_still_with_the_head_out` test).
    pub level_keep_away_px: i64,
    /// Run 2, slice E: the current map runs (water flowing sideways writes it; water reads it).
    pub currents: bool,
    /// Water flows the current's way first when its block's sideways current is at least this many units (4 px/s).
    pub current_steer: i64,
    /// A surface water pixel rises 1 px when its block's upward current is at least this many units.
    pub surge_units: i64,
}

impl Default for WaterRules {
    fn default() -> Self {
        WaterRules {
            spike1: false,
            falling_speeds_up: false,
            fall_accel_q8: 64,
            fall_top_q8: 2560,
            level_speed_q8: 0,
            level_tolerance_px: 2,
            level_max_per_body: 64,
            level_max_per_tick: 256,
            rescans_per_tick: 24,
            level_keep_away_px: 8,
            currents: false,
            current_steer: 16,
            surge_units: 8,
        }
    }
}

impl WaterRules {
    /// Spike 1's defaults (what the server's `WaterTuning::default` sends): every rule on, medium levelling.
    pub fn spike1() -> WaterRules {
        WaterRules {
            spike1: true,
            falling_speeds_up: true,
            level_speed_q8: 256,
            currents: true,
            ..WaterRules::default()
        }
    }

    /// Does the falling side table run?
    pub fn speeds_up(&self) -> bool {
        self.spike1 && self.falling_speeds_up
    }

    /// Does the leveller run?
    pub fn levels(&self) -> bool {
        self.spike1 && self.level_speed_q8 > 0
    }

    /// Does the current map run?
    pub fn currents_on(&self) -> bool {
        self.spike1 && self.currents
    }
}

/// The planet's gravity as a whole number: g × 1,024, never below the simulation's minimum (so nothing waits for
/// ever). WHY whole numbers: everything that decides where a pixel goes must give the same answer on every PC.
pub fn gravity_q10(g: f64) -> i64 {
    (g.max(crate::MIN_GRAVITY_G) * 1024.0).round() as i64
}

/// The whole-number square root (the largest r with r × r ≤ n; 0 for n ≤ 0). Integers only, so it's exact on every
/// PC (no floating-point `sqrt`).
pub fn isqrt(n: i64) -> i64 {
    if n <= 0 {
        return 0;
    }
    let mut r = (n as f64).sqrt() as i64; // a first guess, then corrected exactly below
    while r * r > n {
        r -= 1;
    }
    while (r + 1) * (r + 1) <= n {
        r += 1;
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isqrt_is_exact() {
        for n in 0..10_000i64 {
            let r = isqrt(n);
            assert!(r * r <= n && (r + 1) * (r + 1) > n, "n = {n}");
        }
        assert_eq!(isqrt(-5), 0);
    }

    #[test]
    fn the_default_rules_are_spike_0() {
        let d = WaterRules::default();
        assert!(!d.speeds_up() && !d.levels());
        let s = WaterRules::spike1();
        assert!(s.speeds_up() && s.levels());
    }
}
