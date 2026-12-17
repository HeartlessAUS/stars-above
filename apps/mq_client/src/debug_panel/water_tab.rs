//! # The F5 Water tab (Spike 1 M2, plan G-0023)
//!
//! **What it's for.** Every water choice the SERVER makes for everyone, changed live, plus what the water is doing
//! right now. Each control is drawn from its settings-table row (`tuning_table/water.rs`: label, range, help) and
//! sends `DebugCmd::Set`, so the server stays the authority. The main ones are settings too (`sa_settings`
//! `water.rs`), sent when a world starts (`apps/mq_client/src/seed_world.rs`); a change here lasts for this world.
//! Labels marked (!) can surprise.
//!
//! ```text
//!   Water tab ──Set "water.…"──► server Tuning.water (water_tuning.rs) ──► sa_sim WaterRules each tick
//!   run 2: waves (preset + springs' numbers), currents (on, carry swimmers, numbers), splash depth (GP-04)
//!   last lines: bodies, rescans, levelling, falling, waves and currents in the last tick (server WaterStats)
//! ```
//!
//! M3's `floating.model` row also belongs to this tab; it has no hand-made place yet, so it shows under "More".
//! WHY its own file: `debug_panel.rs` is shared with other tracks (M1 adds its Space tab); this tab only borrows the
//! panel's row widgets.

use super::rows::row;
use macroquad::ui::Ui;
use sa_net::DebugCmd;
use sa_server::{Tuning, WaterStats};

/// Draw the tab: the model and levelling, falling, waves and currents (run 2), then the live counts.
pub(super) fn section(ui: &mut Ui, t: &Tuning, st: WaterStats, cmds: &mut Vec<DebugCmd>) {
    // Which water rules run, and how fast bodies level.
    row(ui, t, "water.model", cmds);
    row(ui, t, "water.levelling", cmds);
    ui.separator();
    level_rows(ui, t, cmds);
    ui.separator();
    // Falling water: on or off, its top speed and how fast it speeds up.
    row(ui, t, "water.falling_speeds_up", cmds);
    row(ui, t, "water.fall_top_speed", cmds);
    row(ui, t, "water.fall_accel", cmds);
    ui.separator();
    wave_rows(ui, t, cmds);
    ui.separator();
    current_rows(ui, t, cmds);
    ui.separator();
    counts(ui, st);
}

/// The leveller's numbers: rescans a tick, tolerance, caps, and how far it keeps from players.
fn level_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    row(ui, t, "water.rescans_per_tick", cmds);
    row(ui, t, "water.level_tolerance_px", cmds);
    row(ui, t, "water.level_max_per_body", cmds);
    row(ui, t, "water.level_max_per_tick", cmds);
    row(ui, t, "water.level_keep_away_px", cmds);
}

/// Run 2 (slice D): surface waves (off, calm, lively) and the springs' numbers behind them.
fn wave_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    row(ui, t, "water.waves", cmds);
    row(ui, t, "water.wave_stiffness", cmds);
    row(ui, t, "water.wave_damping", cmds);
    row(ui, t, "water.wave_spread", cmds);
    row(ui, t, "water.kick_speed", cmds);
    row(ui, t, "water.kick_share", cmds);
}

/// Run 2 (slice E): the current map, how hard it carries swimmers, and its numbers; and the splash depth (GP-04).
fn current_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    row(ui, t, "water.currents", cmds);
    row(ui, t, "water.currents_push", cmds);
    row(ui, t, "water.current_damping", cmds);
    row(ui, t, "water.wake_share", cmds);
    row(ui, t, "water.current_steer", cmds);
    row(ui, t, "water.surge_units", cmds);
    row(ui, t, "water.splash_depth_px", cmds);
}

/// What the water did in the last tick.
fn counts(ui: &mut Ui, st: WaterStats) {
    ui.label(
        None,
        &format!(
            "{} bodies ({} regions) | re-checked {} areas, {} waiting (longest wait {} ticks)",
            st.bodies, st.regions, st.rescans, st.waiting_chunks, st.rescan_wait_max
        ),
    );
    ui.label(
        None,
        &format!(
            "levelled {} px in {} bodies ({} held back by players) | {} falling, fastest {} px/s",
            st.levelled_px, st.bodies_levelling, st.bodies_blocked, st.falling, st.fall_speed_px_s
        ),
    );
    ui.label(
        None,
        &format!(
            "time: re-check {} µs, level {} µs, last full build {} µs",
            st.rescan_us, st.level_us, st.build_us
        ),
    );
    ui.label(
        None,
        &format!(
            "waves: {} springs (highest {:.1} px), {} kicks | currents: {} blocks, strongest {} px/s | {} µs",
            st.springs,
            st.wave_height_q16 as f64 / 65536.0,
            st.wave_kicks,
            st.current_blocks,
            st.current_peak_px_s,
            st.waves_us
        ),
    );
}
