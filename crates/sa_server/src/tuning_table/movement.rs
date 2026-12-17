//! The F5 **Movement** tab's settings (see `tuning_table.rs` for what a row is). Ranges = the old clamps exactly.

use super::TuningRow;
use crate::tuning::{PLANET_G_MAX, PLANET_G_MIN};

/// The rows, in the tab's order.
pub(super) fn rows() -> Vec<TuningRow> {
    vec![
        TuningRow::float("planet_g", PLANET_G_MIN, PLANET_G_MAX, |t| &mut t.planet_g)
            .label("gravity (g)")
            .help(
                "This planet's gravity in g (1 = Earth). Lower = floatier, higher jumps; higher = heavy, short hops. \
                 The scenario sets it; never below 0.05 g, or sand and water would never settle.",
            )
            .legacy("Gravity"),
        TuningRow::int("step_up_px", 0, 16, |t| &mut t.step_up_px)
            .label("step-up (px)")
            .help("Bumps up to this many pixels are walked over without jumping. A full block is 8, so blocks still need a jump.")
            .legacy("StepUp"),
        TuningRow::float("run_speed", 10.0, 600.0, |t| &mut t.run_speed)
            .label("run (px/s)")
            .help("Top running speed in px/s. 100 px/s is about 12 blocks a second.")
            .legacy("RunSpeed"),
        TuningRow::float("jump_speed", 10.0, 800.0, |t| &mut t.jump_speed)
            .label("jump (px/s)")
            .help("Upward speed when a jump starts (px/s). At 1 g, 225 rises about 28 px (3.5 blocks).")
            .legacy("JumpSpeed"),
    ]
}
