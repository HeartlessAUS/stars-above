//! # Flight log: a flooding boat far from every player keeps full speed (fix run 18, E-0100)
//!
//! **What it's for.** Bug reporting is a living feature (Hearty, N-0036). Since fix run 18 the simulation zone takes
//! in a body that is taking in (or letting out) water while it lies outside every player's zone
//! (`zone.flooding_near_ticks`, `sa_server` `zone.rs`), so it floods as fast as one near you. A report about a far
//! boat that floods slowly (or a slow tick far from anyone) should say whether that was happening. This file turns
//! the server's count (`FloodStats::kept_near`) into two events:
//!
//! ```text
//!   0 ──► 1 or more  "far flooding: the sea round 1 flooding body far from every player steps every tick"
//!   1 or more ──► 0  "far flooding: no flooding body far away any more (kept at full speed for 2.5 s)"
//! ```

use super::FlightLog;

impl FlightLog {
    /// Fix run 18 (E-0100): the zone's far flooding bodies' events for this tick (see the file header). `now`: how
    /// many the zone took in this tick; the log keeps last tick's number and when the spell began.
    pub(super) fn far_flooding_events(&mut self, now: u32, tick: u64) {
        let (was, began) = self.far_flooding;
        match (was, now) {
            (0, n) if n > 0 => {
                self.far_flooding = (n, tick);
                let what = format!(
                    "far flooding: the sea round {n} flooding body(ies) far from every player steps every tick (zone.flooding_near_ticks)"
                );
                self.note(tick, what);
            }
            (w, 0) if w > 0 => {
                self.far_flooding = (0, tick);
                // Saturating: a `Load` can wind the tick back below when the spell began.
                let s = tick.saturating_sub(began) as f64 / 60.0;
                let what = format!(
                    "far flooding: no flooding body far away any more (kept at full speed for {s:.1} s)"
                );
                self.note(tick, what);
            }
            _ => self.far_flooding.0 = now,
        }
    }
}
