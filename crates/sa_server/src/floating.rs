//! # Floating, flooding and walking aboard (Spike 1 M3, plan G-0024)
//!
//! **What it's for.** M3 makes boats behave like boats and lets a player stand on one: you walk on a ship that slides
//! and rolls without slipping (simulated in the ship's own frame), planks float and stone sinks, and a ship's rooms
//! hold water that comes in through holes, so a holed boat lists and sinks. Every new rule sits behind the
//! `floating.model` setting (Spike 1 · Spike 0): with Spike 0 the game runs exactly as it did before M3.
//!
//! **Slice A (groundwork: nothing Hearty sees changes).** So far this folder holds only:
//! - `tuning.rs`: `tuning.floating`, M3's world settings. One so far, `model` (Spike 1 · ⚠ Spike 0), which slices
//!   B–E will read; the harness flag `--floating-model spike0` sets it.
//! - `test_path.rs`: the test bench. A script drives the scenario's first ship along a scripted path (spike 004's:
//!   hover, slide at 300 px/s, roll ±20°) and puts player 0 on its roof, so walking on a moving deck can be checked
//!   without a pilot. The script that does it, `walk-on-moving-ship`, is expected to FAIL until slice B.
//!
//! ```text
//!  Server::handle  Debug(Floating(TestPath / PutOnDeck))  ──► floating_action: remembered in `FloatingState`
//!  Server::tick    … players move ─► ships_drive ─► floating_test_bench (here) ─► the physics step …
//!                  floating_test_bench: a path running? set the first ship's pose and speed for this tick;
//!                                       a PutOnDeck waiting? player 0 onto its roof, standing still
//! ```
//!
//! Coming in later slices (the plan's build order): the player in a ship's own frame (`player/aboard.rs`), buoyancy
//! and water drag (`physics/float.rs`), a ship's rooms and the water in them (`sa_sim` `rooms.rs`).

mod test_path;
// The floating settings in `Tuning` (A5): `floating/tuning.rs`.
mod tuning;
pub use tuning::FloatingTuning;

use crate::Server;
use sa_net::FloatingCmd;

/// What M3's floating code keeps between ticks. Slice A: only the test bench's state. Not saved: like the F5 panel's
/// actions, a test path is part of a test, not of the world.
#[derive(Clone, Debug, Default)]
pub(crate) struct FloatingState {
    /// The scripted path the scenario's first ship follows (None = no path: the physics moves it).
    path: Option<test_path::PathRun>,
    /// A `PutOnDeck` (ship number, u) waiting for the next tick's test bench step.
    put_on_deck: Option<(u32, f64)>,
}

impl Server {
    /// Do one floating action (`TestPath`, `PutOnDeck`; see `sa_net`'s `floating.rs`). Both wait for the next tick's
    /// [`Server::floating_test_bench`], so they happen at the same point of the tick as the path itself.
    pub(crate) fn floating_action(&mut self, c: FloatingCmd) {
        match c {
            FloatingCmd::TestPath(shape) => self.floating.path = test_path::PathRun::start(shape),
            FloatingCmd::PutOnDeck { ship, u } => self.floating.put_on_deck = Some((ship, u)),
            FloatingCmd::Model(_) => {} // a setting, not an action (`Tuning::apply`, `floating/tuning.rs`)
        }
    }

    /// The test bench's step of the tick (after `ships_drive`, before the physics step): the scripted path sets the
    /// first ship's pose and speed, then a waiting `PutOnDeck` puts player 0 on that ship's roof. Nothing happens
    /// unless a script asked for it, so every other script runs exactly as before.
    pub(crate) fn floating_test_bench(&mut self) {
        let placed = self.drive_test_path();
        if let Some((ship, u)) = self.floating.put_on_deck.take() {
            self.put_on_deck(ship, u, placed);
        }
    }
}
