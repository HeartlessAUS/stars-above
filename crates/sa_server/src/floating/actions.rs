//! # The floating test bench's one-off actions: tip a ship (C5), fill a room (D3), open a hole (run 4, D4)
//! (Spike 1 M3, plan G-0024)
//!
//! **What it's for.** Scripts need to put a boat into a known state and watch what the physics does next: `Tip`
//! turns a ship to an angle (so `boat-rights-itself` can watch it come upright), `FillRoom` pours water into one of
//! its rooms (so `room-water-rolls` can watch the water slop), `OpenHole` cuts one block out of its hull (so
//! `hole-floods` can watch the sea come in, until slice E lets players dig ships). `Tip` waits for the next tick's
//! test-bench step (`floating.rs`), which runs just before the physics step; the other two happen at once.
//!
//! ```text
//!   Debug(Floating(Tip(ship: 0, deg: 30.0)))  ──► remembered ──► next tick, before physics: the ship turned to 30°
//!                                                               about its middle, standing still (speed and spin 0)
//!   Debug(Floating(OpenHole(ship: 0, bx: 0, by: 7)))  ──► the block's hull pixels leave (ledger, like digging)
//!        ──► the body reshaped (crumble) ──► the dug pixels join the room they touch (sa_sim::rooms::dig)
//!        ──► the room pixels in the mask again ──► guests told the new room map (room_news.rs)
//! ```

use crate::Server;
use crate::piece::Pose;

/// Plan G-0045 slice 2: test-tool "ship numbers" from here on name the scenario's loose pieces (see `nth_ship`).
/// WHY 100: no scenario has anywhere near 100 ships, and it reads plainly in a script (`OpenHole(ship: 100, ...)`).
pub const LOOSE_FROM: u32 = 100;

impl Server {
    /// The `OpenHole` tool (see `sa_net::FloatingCmd::OpenHole`): cut block (`bx`, `by`) of ship number `n`'s picture
    /// out of its hull. Its pixels leave through the ledger like dug pixels (a tool), the body is reshaped, and the
    /// rooms adopt the hole (so it's an opening wherever it reaches the outside). Nothing happens for a block with
    /// no hull pixels, or with Spike 0's floating (no rooms to open).
    pub(crate) fn open_hole(&mut self, n: u32, bx: i64, by: i64) {
        let Some(id) = self.nth_ship(n) else {
            eprintln!("OpenHole: no ship number {n}");
            return;
        };
        let Some(piece) = self.crumble.pieces().get(&id) else {
            return;
        };
        let b = sa_world::BLOCK_PX;
        let cut: Vec<(i64, i64)> = (by * b..(by + 1) * b)
            .flat_map(|y| (bx * b..(bx + 1) * b).map(move |x| (x, y)))
            .filter(|&(x, y)| piece.bitmap.get(x, y) != 0)
            .collect();
        if cut.is_empty() {
            eprintln!("OpenHole: ship {n} has no hull in block ({bx}, {by})");
            return;
        }
        // Run 5a: the same cut as a player digging a ship (`floating/dig.rs`).
        self.cut_ship_pixels(id, &cut);
    }

    /// The scenario's ship number `n` (0 = the first made): its piece id, if it exists. Plan G-0045 slice 2: numbers
    /// from [`LOOSE_FROM`] on name the scenario's LOOSE pieces instead (100 = its first `pieces` entry), so the test
    /// tools (`OpenHole`, `Tip`, `FillRoom`) reach a raft with rooms too, without a new message (no protocol change).
    pub(crate) fn nth_ship(&self, n: u32) -> Option<u32> {
        if n >= LOOSE_FROM {
            let id = *self.floating.loose.get((n - LOOSE_FROM) as usize)?;
            return self.crumble.pieces().contains_key(&id).then_some(id);
        }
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
