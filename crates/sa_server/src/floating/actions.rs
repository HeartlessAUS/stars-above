//! # The floating test bench's one-off actions: tip a ship (C5), fill a room (D3) (Spike 1 M3, plan G-0024)
//!
//! **What it's for.** Scripts need to put a boat into a known state and watch what the physics does next: `Tip`
//! turns a ship to an angle (so `boat-rights-itself` can watch it come upright), `FillRoom` pours water into one of
//! its rooms (so `room-water-rolls` can watch the water slop). Both arrive as `DebugCmd::Floating(...)` and wait for
//! the next tick's test-bench step (`floating.rs`), which runs just before the physics step.
//!
//! ```text
//!   Debug(Floating(Tip(ship: 0, deg: 30.0)))  ──► remembered ──► next tick, before physics: the ship turned to 30°
//!                                                               about its middle, standing still (speed and spin 0)
//! ```

use crate::Server;
use crate::piece::Pose;

impl Server {
    /// The scenario's ship number `n` (0 = the first made): its piece id, if it exists.
    pub(crate) fn nth_ship(&self, n: u32) -> Option<u32> {
        self.ships().get(n as usize).map(|s| s.id)
    }

    /// A waiting `Tip` (see the file header): turn the ship to `deg` degrees about its middle, still. Called by the
    /// test bench step, before the physics step. Nothing happens if there's no such ship.
    pub(crate) fn apply_tip(&mut self) {
        let Some((n, deg)) = self.floating.tip.take() else {
            return;
        };
        let Some(id) = self.nth_ship(n) else {
            eprintln!("Tip: no ship number {n}");
            return;
        };
        let Some(p) = self.crumble.pieces().get(&id) else {
            return;
        };
        let pose = Pose {
            angle: deg.to_radians(),
            ..p.pose
        };
        self.crumble.place(id, pose, (0.0, 0.0, 0.0));
    }
}
