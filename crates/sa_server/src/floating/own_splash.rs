//! # A floating body's own splash doesn't make waves (Spike 1 M3 run 6a, E-0026)
//!
//! **What it's for.** The harbour (and the float-boat basin) never fell asleep: after a minute a boat was still
//! rocking a fraction of a pixel a second and 50-130 surface springs were still moving. Measured with
//! `crates/sa_harness/tests/harbour_sleep.rs`, the loop is:
//!
//! ```text
//!   a resting boat dips a fraction of a pixel ──► its outline covers a new row of water pixels
//!        ▲                                         └─► pushed aside (crumble.rs find_room): for a pixel under the
//!        │                                             middle of the hull the nearest free spot is straight up,
//!        │                                             through the hull, onto the deck or the cabin roof
//!        │                                                   │ the water runs off the deck's ends and falls ~10 px
//!        │                                                   ▼
//!   the waterline beside it (which reads the springs)    lands fast (≥ 1 px a tick) beside the boat's ends:
//!   moves ≥ 1 px: the boat is woken and pushed  ◄────────  a "landing" kick on the surface springs (water_waves.rs)
//! ```
//!
//! Switching off any link stops it (the probe's `harbour_links`): waves off, `water.kick_share` 0 or `kick_speed`
//! 600 all let the whole harbour sleep within 30 s; currents off, or a kick speed of 180, change nothing. Which boat
//! is left awake depends on the ship list's order only because the loop is chaotic: whichever boat's own loop
//! happens to outlast the other's.
//!
//! **The fix (setting `floating.own_splash_px`; default 0 = off, 16 = on):** falling water that lands within that
//! many pixels of a floating body that is itself moving slowly (under `floating.own_splash_speed` px/s, default 30,
//! its fastest point counted) makes no wave kick. WHY this link: the splash is an artefact of the pixel grid (a
//! sub-pixel bob moves whole pixels of water), not a real splash; a plank or stone dropping in moves fast, so it still
//! makes ripples, and a player jumping in kicks the springs themselves (not a landing), so boats still bob in their
//! waves. The water itself still moves exactly as before; only the looks (springs) and the boats' waterline change.
//!
//! **WHY off by default (measured, run 6a):** at 16 the harbour sleeps by 10 s (`harbour-drops`), but seven older
//! scripts change: the float-boat now falls asleep 1.4° off level (`boat-lists-under-player`, `water-weight-off` want
//! within 1°), and the flooding scripts fill a few pixels differently. A "wake a tilted sleeper" rule was tried and
//! taken out: it kept the boats awake again. Turning it on for good wants those scripts re-measured first.
//!
//! Not changed (worth a later look, reported): the pushed-aside water going up THROUGH a hull onto its deck. A
//! better home for it is beside the hull (raising the surface there), but `find_room` is shared by every piece
//! sinking into sand or water, so changing it moves many older results.

use crate::Server;
use sa_world::shortest_dx;

/// A floating body's quiet zone: its footprint's bounds grown by `own_splash_px` (x not wrapped).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct QuietZone {
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
}

impl QuietZone {
    /// Is world pixel (x, y) inside this zone? `width` = the planet's width (x wraps).
    pub(crate) fn contains(&self, x: i64, y: i64, width: i64) -> bool {
        let mid = (self.x0 + self.x1) as f64 / 2.0;
        let half = (self.x1 - self.x0) as f64 / 2.0;
        let dx = shortest_dx(mid, x as f64 + 0.5, width as f64);
        dx.abs() <= half && (self.y0..self.y1).contains(&y)
    }
}

impl Server {
    /// The quiet zones for this tick's landing kicks (see the file header): one per floating body moving slower than
    /// `floating.own_splash_speed`. None at all with Spike 0, buoyancy off or `own_splash_px` 0 (as before run 6a).
    pub(crate) fn own_splash_zones(&self) -> Vec<QuietZone> {
        let f = &self.tuning.floating;
        if !f.buoyancy_on() || f.own_splash_px <= 0 {
            return Vec::new();
        }
        let grow = f.own_splash_px;
        let Some(physics) = self.crumble.physics() else {
            return Vec::new();
        };
        // Gravity everywhere S2: "slow" × √g (a body bobs √g as fast on a heavier planet; `gravity_here.rs`).
        let here = self.tuning.gravity_planet();
        let slow = f.own_splash_speed
            * here.scale_when(
                &crate::gravity_here::OWN_SPLASH,
                self.tuning.water.splashes_follow_gravity,
            );
        let mut zones = Vec::new();
        for id in self.floating.bodies.keys() {
            let (Some(p), Some(m)) = (self.crumble.pieces().get(id), physics.piece_motion(*id))
            else {
                continue;
            };
            let (x0, y0, x1, y1) = p.bounds();
            // Its fastest point: the centre's speed plus the spin times the farthest corner's distance.
            let reach = (((x1 - x0).pow(2) + (y1 - y0).pow(2)) as f64).sqrt() / 2.0;
            let fastest = m.vx.hypot(m.vy) + m.spin.abs() * reach;
            if fastest < slow {
                zones.push(QuietZone {
                    x0: x0 - grow,
                    y0: y0 - grow,
                    x1: x1 + grow,
                    y1: y1 + grow,
                });
            }
        }
        zones
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A zone holds what's inside its bounds and nothing past them, across the planet's seam too.
    #[test]
    fn a_quiet_zone_wraps_round_the_planet() {
        let z = QuietZone {
            x0: 90,
            y0: 10,
            x1: 110,
            y1: 20,
        };
        assert!(z.contains(95, 15, 200));
        assert!(!z.contains(111, 15, 200));
        assert!(!z.contains(95, 20, 200), "y1 is outside");
        let seam = QuietZone {
            x0: -10,
            y0: 0,
            x1: 10,
            y1: 5,
        };
        assert!(seam.contains(195, 2, 200), "x -5 is x 195");
        assert!(seam.contains(5, 2, 200));
        assert!(!seam.contains(150, 2, 200));
    }
}
