//! # physbench: Avian vs Rapier, on tests shaped like Stars Above
//!
//! Hearty's rule for the engine choice: physics decides. If Avian (Bevy-only) handled what the game needs better,
//! the game would use Bevy. Rapier did (decision D-0015), and was then tried under both Bevy and macroquad;
//! macroquad became the front end (D-0016). This bench stays as a regression test: rerun it with `bench.cmd`.
//!
//! How it stays fair:
//! - Every test is described ONCE, engine-free ([`scene`]): terrain made of 8×8-pixel blocks (one 0.5 m voxel
//!   per block, taken from the real planet generator), bodies made of blocks, and a per-step script (ship
//!   thrust, digging).
//! - Each engine gets the same description through a small adapter ([`backend`]): `rapier_backend.rs`,
//!   `avian_backend.rs`. Both use voxel colliders for terrain and compound box colliders for bodies (the same
//!   `parry2d` collision library underneath), and each engine's **default** solver settings (what we'd ship).
//! - One harness ([`run`]) steps every test at 60 Hz, times each step, and checks the results with the same
//!   rules (did anything tunnel into the ground, fall out, escape the ship's hold, keep jittering…).
//!
//! [`lab`] is the live, interactive version used by the game (Tab in the game): it runs the
//! same scenes on Rapier, one fixed 60 Hz step at a time, and lets you set off explosions.
//!
//! Units: metres, seconds, y up. One block = 0.5 m.

#[cfg(feature = "avian")]
pub mod avian_backend;
pub mod backend;
pub mod lab;
pub mod rapier_backend;
pub mod run;
pub mod scene;
