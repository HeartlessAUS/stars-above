//! # Players standing aboard ships, in a save (Spike 1 M3 slice B, plan G-0024 B3)
//!
//! **What it's for.** A player standing on a ship is simulated in the ship's own frame (`sa_server` `place.rs`). Their
//! ordinary `players` record holds where they are in the WORLD (an upright box standing on the world spot of their
//! feet) and their world speed, so anything that doesn't know this section still loads them at the right spot. This
//! section adds what puts them back aboard exactly: which ship, their numbers in its frame, the push they feel, and
//! each ship's smoothed felt acceleration.
//!
//! ```text
//!  players section:  every player (world spot and speed, as always)
//!  aboard section:   players [(id, ship, x, y, vx, vy, extra_accel)]   felt [(ship, accel x, accel y, spin accel)]
//! ```
//!
//! **Optional, version 1** (P-08 rule 3: safe to ignore). It's written only when someone is aboard, so every other
//! save is byte for byte as before. An older game skips it with a warning: the player is then on the planet at the
//! same spot, and walks onto the deck as before M3.

use serde::{Deserialize, Serialize};

/// Section `aboard` (version 1, Spike 1 M3): who stands aboard which ship.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AboardSection {
    /// Every player aboard a ship.
    pub players: Vec<AboardPlayerSave>,
    /// Each ship's acceleration as a player aboard feels it (smoothed): (ship piece id, x, y px/s², spin rad/s²).
    pub felt: Vec<(u32, f64, f64, f64)>,
}

/// One player aboard a ship, in the ship's own frame (px from the middle of its picture, along its axes, y down).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AboardPlayerSave {
    pub id: u32,
    /// The ship's piece id.
    pub ship: u32,
    /// The box's top-left and speed in the ship's frame.
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    /// The push felt along the deck (px/s²) last tick.
    pub extra_accel: (f64, f64),
}

impl AboardSection {
    /// Nobody aboard: the section isn't written at all.
    pub fn is_empty(&self) -> bool {
        self.players.is_empty() && self.felt.is_empty()
    }
}
