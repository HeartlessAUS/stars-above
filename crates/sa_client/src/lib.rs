//! # sa_client: what the front end needs, minus the engine
//!
//! Everything the front end (macroquad, decision D-0016) needs that ISN'T engine-specific lives here, written
//! once and tested without a window:
//! - [`view`]: turning world pixels into RGBA pictures ("render tiles"), and where each tile goes so the
//!   strip wraps.
//! - [`camera`]: the free camera's maths (pan, zoom steps that keep the spot under the mouse still, pixel
//!   snapping so nothing shimmers).
//! - [`session`]: the loaded world + scenario, and where the camera starts. It also reloads
//!   `data/materials.ron` while the game runs (I-0054). From M7 it can host guests or be one (`session/net_view.rs`).
//! - [`build_info`] and [`git_head`]: the build stamp (I-0055): which commit this build is, and whether newer code
//!   has been committed since.
//! - [`support_view`]: the F6 support view's colours (M4 slice 1): every block tinted by what holds it up, worked out
//!   with the same full sweep as the server's reference, on our own copy of the world.
//!
//! The front end only has to read input, call these, and hand the pictures to macroquad. This split is what
//! made the Bevy-vs-macroquad comparison fair, and it keeps a future engine switch cheap.

pub mod build_info;
pub mod camera;
pub mod git_head;
// Spike 1 M1 run 3 (slice D): the view from orbit's maths: sky ramp, placeholder planet, path line, glow side.
pub mod orbit_view;
// Spike 1 M0 (D1, I-0074): at most N chunk pictures rebuilt a frame, nearest first, none starved.
pub mod picture_queue;
// Spike 1 M1 run 2 (C9, I-0049): F5 presets, a whole set of feel numbers in one file.
pub mod presets;
// Report key (G-0026 step 1): records what reached the server since the world loaded, so it can be played again;
// `replay.rs` plays a recording back tick for tick.
pub mod recorder;
pub mod replay;
// Report key (G-0026 step 3): the rolling gameplay log and the detectors that notice when something looks wrong.
pub mod detectors;
pub mod flight_log;
pub mod session;
pub mod support_view;
pub mod view;
// Spike 1 M2 run 2 (D3): this window's copy of the surface springs.
pub mod waves;
