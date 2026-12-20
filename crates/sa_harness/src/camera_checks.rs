//! # The harness's camera check (flight track run 1, plan G-0027 part B)
//!
//! **What it's for.** Hearty's I-0139 said the zoom was broken (the wheel did nothing while riding high). The zoom
//! lives in the game window, not the server, so its check can only run in the agent window: the window writes the
//! zoom it drew into the runner's `ViewState` every frame (`apps/mq_client/src/main.rs`), and `DrawnZoom` reads it.
//! The script turns the wheel with `Zoom(n)` (lib.rs `Step::Zoom`).
//!
//! ```text
//!   script Zoom(+3) ──ViewState.zoom_notches──► the window's camera (wheel) ──drawn zoom──► ViewState.drawn_zoom
//!   script Check(DrawnZoom(min, max)) ──► check() here ──► (passed?, one line for the log)
//! ```
//!
//! Headless runs (`sa_harness -- --all`, `cargo test`) have no camera: the check is written down as skipped and
//! passes, like a `Screenshot` step. WHY its own file: `lib.rs` is shared with every track (one variant, one arm).

use crate::{Check, ViewState};

/// Evaluate the camera check against what the window last drew.
pub(crate) fn check(c: &Check, view: &ViewState) -> (bool, String) {
    let Check::DrawnZoom { min, max } = c else {
        return (false, format!("not a camera check: {c:?}"));
    };
    match view.drawn_zoom {
        Some(z) => (
            (*min..=*max).contains(&z),
            format!("DrawnZoom {min}..{max}: drawn at {z:.3}x"),
        ),
        None => (
            true,
            format!("DrawnZoom {min}..{max}: skipped (no camera headless; agent window only)"),
        ),
    }
}
