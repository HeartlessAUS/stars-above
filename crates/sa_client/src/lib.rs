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
// Fix run 4 (G-0034, E-0014): an even game clock, a frame cap and honest frame numbers (F3, speed log, reports).
pub mod frame_pacing;
pub mod git_head;
// Visual bench (G-0028, I-0140): where moving things sit on screen and how they turn (F5 Look tab). Drawing only.
pub mod look;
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
// Scenario menu (G-0029, I-0112): the menu's rules with no drawing (search, categories, favourites, recent).
pub mod scenario_menu;
// Report key (G-0026 step 3): the rolling gameplay log and the detectors that notice when something looks wrong.
pub mod detectors;
pub mod flight_log;
// Report key run 2 (G-0026 step 4): a bug report's folder (the issues contract), filled from a session; where reports
// go and when an auto-report may be saved (`report/policy.rs`).
pub mod report;
pub mod session;
pub mod support_view;
pub mod view;
// Spike 1 M2 run 2 (D3): this window's copy of the surface springs.
pub mod waves;
// Fix run 10c: the camera's zoom and free camera written into recordings and the gameplay log, applied by replays.
pub mod view_events;
// Spike 1 M4 slice 4: grass shoots that show the wind, and the storm's looks (rain, streaks, sky). Drawing only.
pub mod grass;
pub mod weather_looks;
