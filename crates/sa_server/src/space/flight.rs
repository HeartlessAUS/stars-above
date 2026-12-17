//! # Laps of the flown ship (Spike 1 M1, plan G-0022 part B2)
//!
//! **What it's for.** P5 says an orbit must hold: no thrust above the air, and every lap's lowest and highest points
//! stay within 1% of the first lap's, each lap within 5% of the maths' time. The harness checks that (`Laps`,
//! `LapTime`, `OrbitDrift` in `sa_harness` `space_checks.rs`) from the laps counted here, and the F5 Space tab can
//! show them.
//!
//! ```text
//!   every tick, after the physics step (Server::tick → space_after_physics):
//!     the flown ship (the one someone rides, else the scenario's first ship)
//!       ──► how far it went over the ground (the short way round the seam), its height now
//!       ──► a lap is done each time it has gone one more world width (either way round)
//!            ──► Lap { seconds, lowest, highest }
//!   SetOrbit / PlaceShip, or a different ship becomes the flown one ──► the count starts again
//! ```
//!
//! Heights are the ship's middle, px above the average ground (`Ring::height`). A lap's time is whole ticks (1/60 s:
//! under 0.1% of a 24.6 s lap), so it's exact and the same on every PC.

use crate::{Server, TICK_DT};
use sa_world::shortest_dx;

/// One finished lap of the flown ship.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lap {
    /// How long it took (s, whole ticks).
    pub seconds: f64,
    /// Its lowest and highest heights (the ship's middle, px above the average ground).
    pub low: f64,
    pub high: f64,
}

/// The flown ship's laps since the count last started (see the file header).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LapLog {
    /// The ship being counted (None: start again at the next tick).
    ship: Option<u32>,
    /// How far it has gone over the ground since the count started (px, right +).
    travelled: f64,
    /// Its x last tick, ticks so far in this lap, and this lap's lowest and highest heights.
    last_x: f64,
    ticks: u64,
    low: f64,
    high: f64,
    /// Every finished lap, oldest first.
    laps: Vec<Lap>,
}

impl LapLog {
    /// Start counting again at the next tick (the ship was put somewhere new).
    pub(crate) fn restart(&mut self) {
        *self = LapLog::default();
    }

    /// Every finished lap since the count started, oldest first.
    pub fn laps(&self) -> &[Lap] {
        &self.laps
    }

    /// One tick: ship `id`'s middle is at world x `x`, height `h` (px above the average ground), on a world `width`
    /// px round. A different ship than last tick starts the count again.
    pub(crate) fn note(&mut self, id: u32, x: f64, h: f64, width: f64) {
        if self.ship != Some(id) {
            *self = LapLog {
                ship: Some(id),
                last_x: x,
                low: h,
                high: h,
                ..LapLog::default()
            };
            return;
        }
        self.travelled += shortest_dx(self.last_x, x, width);
        self.last_x = x;
        self.ticks += 1;
        (self.low, self.high) = (self.low.min(h), self.high.max(h));
        if self.travelled.abs() >= (self.laps.len() + 1) as f64 * width {
            self.laps.push(Lap {
                seconds: self.ticks as f64 * TICK_DT,
                low: self.low,
                high: self.high,
            });
            (self.ticks, self.low, self.high) = (0, h, h);
        }
    }
}

impl Server {
    /// After the physics step (one hook in `Server::tick`): count the flown ship's laps; run 2 (slice C): every
    /// ship's heat (`heat.rs`), the flown ship's ticks at top speed, and driftmail for pieces past the lost-above line
    /// (`driftmail.rs`).
    pub(crate) fn space_after_physics(&mut self) {
        self.space_heat();
        self.send_driftmail();
        let Some(id) = self.flown_ship() else {
            return;
        };
        let Some(p) = self.crumble.pieces().get(&id) else {
            return;
        };
        let h = self.tuning.ring().height(p.pose.y);
        let width = self.world.size().width_px() as f64;
        let (x, speed) = (p.pose.x, p.motion.vx.hypot(p.motion.vy));
        self.laps.note(id, x, h, width);
        // V-0012 #22: is the pieces' top speed (piece_substeps half-blocks a tick, 960 px/s) holding the ship back?
        let top = self.tuning.piece_substeps as f64 * (sa_world::BLOCK_PX as f64 / 2.0) / TICK_DT;
        if speed >= top - 1.0 {
            self.space.stats.top_speed_ticks += 1;
        }
        let heat = self.ship_heat(id);
        self.space.stats.flown_heat = heat;
        self.space.stats.heat_peak = self.space.stats.heat_peak.max(heat);
    }

    /// The space counters (F5 Space tab, F3, harness): exits refused, driftmail sent, ticks at top speed, heat.
    pub fn space_stats(&self) -> super::SpaceStats {
        self.space.stats
    }

    /// The ship the F5 Space actions and the lap count are about: the one someone rides, else the first ship.
    pub fn flown_ship(&self) -> Option<u32> {
        self.ships.flown()
    }

    /// The flown ship's finished laps since it was last put somewhere (F5 Space tab, harness).
    pub fn laps(&self) -> &[Lap] {
        self.laps.laps()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lap is one world width either way round, timed in whole ticks, with that lap's lowest and highest points;
    /// a different ship starts the count again.
    #[test]
    fn a_lap_is_one_world_width_with_its_lowest_and_highest() {
        let (width, mut log) = (100.0, LapLog::default());
        log.note(7, 90.0, 50.0, width); // the first tick only starts the count
        for i in 1..=12 {
            let h = 50.0 + i as f64; // climbing 1 px a tick
            log.note(7, (90.0 + 10.0 * i as f64).rem_euclid(width), h, width);
        }
        assert_eq!(log.laps().len(), 1, "10 px a tick: a lap after 10 ticks");
        let lap = log.laps()[0];
        assert_eq!(
            (lap.seconds, lap.low, lap.high),
            (10.0 * TICK_DT, 50.0, 60.0)
        );
        log.note(8, 0.0, 0.0, width);
        assert!(log.laps().is_empty(), "another ship: counting starts again");
    }
}
