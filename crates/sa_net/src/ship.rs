//! # Ships: their messages (M5, plan G-0019)
//!
//! **What it's for.** M5 adds a tiny ship you get into with **E** and fly, and a loose crate that tumbles in its
//! hold. Both are falling pieces that never settle (body kinds `Ship` and `Crate` on the server), so their pixels
//! and poses already travel as pieces (`PieceAdded`, `PiecePoses`). This file holds only what is new on the wire:
//! - [`ShipControls`]: how this player steers (Hearty, Q-0018: "keys by default (W thrust, A/D tilt; or ship faces
//!   the mouse)"). Each player picks their own in the settings, so it travels with their input (`PlayerInput`).
//! - [`ShipCmd`]: the F5 **Ship** tab's numbers, sent as `DebugCmd::Ship(...)` so the server stays the authority.
//!
//! ```text
//!  keyboard / mouse ──PlayerInput { interact, thrust, tilt, ship_controls }──► server: board, fly, get out
//!  F5 Ship tab ──DebugCmd::Ship(ShipCmd)──► server Tuning.ship
//!  server ──PlayerState { riding, flame, can_board }──► clients draw the rider in the seat and the flame
//! ```

use serde::{Deserialize, Serialize};

/// How a riding player steers their ship (a setting, `ships.controls`; Hearty's choice in Q-0018).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShipControls {
    /// The thrust key pushes the ship along its own "up"; the tilt keys turn it left and right (default).
    #[default]
    Keys,
    /// The ship turns its "up" to face the mouse pointer; the thrust key still pushes.
    Mouse,
}

/// The F5 **Ship** tab's settings (M5). Sent as `DebugCmd::Ship(...)`; a script writes e.g.
/// `Debug(Ship(Thrust(1.5)))`. Every number is clamped to a sensible range by the server (`sa_server` `ship/tuning.rs`
/// has the full help text for each).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum ShipCmd {
    /// Thruster force, as a multiple of the ship's weight on this planet (Spike 1 M1; at 1 g with the Space tab's
    /// thrust reference set so). 1.3: lifts off with 30% to spare.
    Thrust(f64),
    /// How hard the tilt keys turn the ship (radians per second, per second).
    Tilt(f64),
    /// How quickly a spinning ship's spin dies down on its own (per second; ⚠ 0 = it spins for ever).
    SpinDamping(f64),
    /// Mouse steering: how strongly the ship turns towards the pointer (per second squared).
    AimStrength(f64),
    /// How close (px) your middle must be to a ship's seat for E to get you in.
    BoardReach(f64),
    /// On (default): the crate never passes through thin hull walls, however fast it goes (continuous collision).
    CrateCcd(bool),
    /// How much faster a ship's or crate's news climbs a guest's queue than an ordinary piece's (1 = the same).
    NetWeight(f64),
}
