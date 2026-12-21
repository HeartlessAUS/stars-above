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
use sa_world::{ID_MASK, MATERIAL_IDS};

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
        let mut bitmap = piece.bitmap.clone();
        let mut cut: Vec<(i64, i64)> = Vec::new();
        let mut ledger = [0i64; MATERIAL_IDS];
        let b = sa_world::BLOCK_PX;
        for y in by * b..(by + 1) * b {
            for x in bx * b..(bx + 1) * b {
                let cell = bitmap.get(x, y);
                if cell != 0 {
                    ledger[(cell & ID_MASK) as usize] -= 1;
                    bitmap.set(x, y, 0);
                    cut.push((x, y));
                }
            }
        }
        if cut.is_empty() {
            eprintln!("OpenHole: ship {n} has no hull in block ({bx}, {by})");
            return;
        }
        self.note_ledger(&ledger);
        let hold = self.tuning.support.hold_px;
        self.crumble.cut_piece(id, bitmap, &self.materials, hold);
        if let Some(rooms) = self.floating.rooms.get_mut(&id) {
            rooms.dig(&cut);
        }
        self.refresh_room_mask(id);
        self.room_map_changed(id); // D6: guests get the new room map (`room_news.rs`)
    }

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
