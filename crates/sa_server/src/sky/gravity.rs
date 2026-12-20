//! # The sky's sand gravity (Spike 1 bridge run 3, L1; plan G-0025)
//!
//! **What it's for.** Loose sand, water and crumbs in the sky fall at the gravity where they are (`sky.sand_gravity`
//! = "where it is", the default): full gravity up to the hold height, less and less above it, so sand poured on a
//! platform in orbit drifts down slowly at first. The simulation (`sa_sim`'s `sky.rs`) takes ONE number per sky chunk
//! row; this file works those numbers out from the same gravity everything else uses ([`Tuning::gravity_px_at`]), at
//! each row's middle, as a share of the planet's full pull.
//!
//! ```text
//!   row g = planet_g × gravity_px_at(row middle) ÷ (gravity × planet_g)     (the simulation floors it at 0.05 g)
//!   below the hold height: gravity_px_at = the full pull exactly, so row g = planet_g exactly (Spike 0 unchanged)
//! ```
//!
//! **When.** Only when something it depends on changes (the planet's gravity, the hold height, how gravity fades, the
//! choice itself) or the sky gets its first chunk: the server keeps a fingerprint of those numbers in the simulation
//! ([`sa_sim::Sim::sky_gravity_key`]). An untouched sky gets an empty list (no memory at all).

use crate::{Server, Tuning};
use sa_net::SkySandGravity;
use sa_world::SKY_ROWS;

impl Server {
    /// Before the simulation steps: give it this tuning's gravity for every sky chunk row, if anything it depends on
    /// changed since last time (see the file header).
    pub(crate) fn sky_gravity_rows(&mut self) {
        let sky_used = !self.world.sky().is_empty();
        let key = gravity_key(&self.tuning, sky_used);
        if self.sim.sky_gravity_key() == key {
            return;
        }
        let rows = if sky_used && self.tuning.sky.sand_gravity == SkySandGravity::WhereItIs {
            (1..=SKY_ROWS)
                .map(|k| row_gravity(&self.tuning, -k))
                .collect()
        } else {
            Vec::new() // the planet's gravity everywhere (an empty list)
        };
        self.sim.set_sky_gravity(key, rows);
    }
}

/// The gravity (g) sand in sky chunk row `cy` falls at: the share of the planet's full pull at the row's middle,
/// times the planet's g. Exactly `planet_g` wherever the pull is the full one (below the hold height).
pub(crate) fn row_gravity(t: &Tuning, cy: i64) -> f64 {
    let full = t.gravity * t.planet_g;
    if full <= 0.0 || !full.is_finite() {
        return t.planet_g; // no pull to compare with: the planet's number
    }
    let here = t.gravity_px_at(sa_sim::sky_row_middle_y(cy));
    t.planet_g * (here / full)
}

/// A fingerprint of every number the rows depend on (never 0, so "never set" can't match).
fn gravity_key(t: &Tuning, sky_used: bool) -> u64 {
    let s = &t.space;
    let parts = [
        sky_used as u64,
        t.sky.sand_gravity as u64,
        t.planet_g.to_bits(),
        t.gravity.to_bits(),
        s.hold_height_px.to_bits(),
        s.gravity_fade as u64,
        s.straight_fade_px.to_bits(),
        t.planet.ground_y_px.to_bits(),
        t.planet.ring_r_px.to_bits(),
    ];
    // FNV-1a over the parts' bytes: a different number for any change (collisions would only delay a refresh).
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in parts.iter().flat_map(|p| p.to_le_bytes()) {
        h ^= byte as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Below the hold height a row's gravity is the planet's g bit for bit (Spike 0 unchanged); above it, less; the
    /// sky-lab platform's row (about 1,800 px up) falls at a bit over half the planet's g.
    #[test]
    fn rows_below_the_hold_height_get_the_planets_g_exactly() {
        // Flight track (G-0027 C): Spike 1's atmosphere, which the sky lab's heights were built round.
        let spike1 = crate::space::SpaceTuning::default().with_spike1_atmosphere();
        let t = Tuning {
            planet_g: 0.38,
            space: spike1,
            ..Tuning::default()
        };
        let ground_row = (t.planet.ground_y_px as i64).div_euclid(64);
        for cy in [-1, -2, -5] {
            assert_eq!(row_gravity(&t, cy).to_bits(), 0.38f64.to_bits(), "row {cy}");
        }
        let hold_y = t.planet.ground_y_px - t.space.hold_height_px;
        let high = (hold_y as i64 - 2000).div_euclid(64);
        assert!(row_gravity(&t, high) < 0.38 * 0.8, "row {high} fades");
        assert!(ground_row >= 0);
        let t1 = Tuning {
            space: spike1,
            ..Tuning::default()
        };
        let platform = ((t1.planet.ground_y_px - 1800.0) as i64).div_euclid(64);
        let g = row_gravity(&t1, platform);
        assert!((0.4..0.7).contains(&g), "the sky-lab platform's row: {g}");
    }

    /// The key changes with every number the rows depend on, and not with others.
    #[test]
    fn the_key_follows_what_the_rows_depend_on() {
        let t = Tuning::default();
        let k = gravity_key(&t, true);
        assert_ne!(k, gravity_key(&t, false));
        let mut t2 = t;
        t2.space.hold_height_px += 1.0;
        assert_ne!(k, gravity_key(&t2, true));
        let mut t3 = t;
        t3.sky.sand_gravity = SkySandGravity::Planets;
        assert_ne!(k, gravity_key(&t3, true));
        let mut t4 = t;
        t4.run_speed += 1.0;
        assert_eq!(k, gravity_key(&t4, true), "movement numbers don't matter");
    }
}
