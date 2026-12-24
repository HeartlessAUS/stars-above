//! # Spike 1 M1 "Up and away": space, orbits and fading gravity (plan G-0022)
//!
//! **What it's for.** M1 lets the M5 ship fly from the pad into a real orbit and back, in the same world, with no
//! loading screen. Our planet is a flat strip that wraps round, so we treat it as a **ring** seen flat (research
//! R-0010, experiment `spikes/001-orbit-feel`): R = the world's width ÷ 2π = 1,303.8 px on the Spike 0 planet, and a
//! piece h px above the average ground is R + h from the planet's middle. Three things follow, all in this folder:
//! - gravity holds steady up to the hold height, then fades (`ring.rs` has the maths, `Tuning::gravity_px_at` asks it);
//! - going sideways fast pushes you up (the ring push, L² ÷ r³), and climbing slows your sideways speed, because a
//!   coasting piece keeps its angular momentum L (`physics/ring.rs` does that inside Rapier, with a ratio each tick);
//! - the numbers are world settings (`tuning.rs`, the F5 Space tab through `DebugCmd::Space`).
//!
//! ```text
//!   world y (down +)        height h above the average ground (up +)
//!   y = 614  ── average ground ───────────────── h = 0      (Spike 0 planet: 614 px below the top edge)
//!   y = 0    ── the world's top edge ──────────── h = 614
//!   y = -386 ── hold height ───────────────────── h = 1,000  gravity starts to fade above here
//!   y = -986 ── edge of space ─────────────────── h = 1,600  no air, drag or heat above; can't get out above it
//!               low orbit: 14 s a lap at 1,600 px, 17 s at 2,000, 35 s at 4,000; the planet drawn bent below
//!   y = -19,386 ── lost-above line ────────────── h = 20,000 pieces past it freeze; ridden ships meet a ceiling
//! ```
//!
//! Files: this one (the map), `ring.rs` (engine-free f64 orbit maths: the planet's shape, gravity, apsides, Kepler,
//! the path ahead), `tuning.rs` (the F5 Space tab's numbers), `actions.rs` (the F5 actions that put a ship in orbit),
//! `flight.rs` (the flown ship's laps, for P5's checks, and the after-physics hook). Slice C (run 2): `air.rs` (how
//! thick the air is and its drag), `heat.rs` (re-entry heat per ship), `driftmail.rs` (what flies past the lost-above
//! line is written to `outbox/`), `state.rs` (what the server keeps between ticks: heat, counters, the outbox).
//! Every new system has an off switch: with gravity "never fades", orbit maths off, air drag 0, heat off and
//! "keep frozen", Spike 0's behaviour comes back.

mod actions;
pub mod air;
pub mod driftmail;
mod flight;
pub mod flight_model; // flight track (G-0027 A): m1a / m1b / m1c for ships above the edge of space
pub mod heat;
mod out_tray; // HS-0: what has left the planet and isn't in a file yet
pub mod ring;
#[cfg(test)]
mod ship_drag_tests;
mod state;
#[cfg(test)]
mod tests;
mod tuning;

pub use air::Air;
pub use driftmail::{Driftmail, DriftmailOut};
pub use flight::{Lap, LapLog};
pub use ring::{Body, Fade, PlanetShape, Ring};
pub use state::{SpaceState, SpaceStats};
pub use tuning::SpaceTuning;
