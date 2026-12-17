//! # The F5 Particles tab (M4 slices 3–4, G-0015)
//!
//! **What it's for.** Every setting of settling (pieces turning back into pixels), pixel particles, chips and
//! splashes, live. The server owns the numbers (`sa_server`'s `particle_tuning.rs`); each control is drawn from its
//! settings-table row (`tuning_table/particles.rs`: label, range, help) and sends `DebugCmd::Set`. Labels marked (!)
//! can surprise.
//!
//! ```text
//!   Particles tab ──Set "particles.…"──► server Tuning.particles ──► settle.rs, chips.rs, splash.rs, particles.rs
//!   last lines: what settling and the particles did (counts since the start, the last tick's cost and bytes)
//! ```
//!
//! WHY its own file: `debug_panel.rs` is shared with other tracks and was already long; this tab only borrows the
//! panel's row widgets (`rows.rs`), which keep every label in the wide column.

use super::rows::{row, row_box};
use macroquad::ui::Ui;
use sa_net::DebugCmd;
use sa_server::{CrumbleStats, ParticleStats, Tuning};

/// Draw the tab: settling, particles and chips, splashes, then what they did.
pub(super) fn section(
    ui: &mut Ui,
    t: &Tuning,
    pieces: CrumbleStats,
    particles: ParticleStats,
    cmds: &mut Vec<DebugCmd>,
) {
    settle_rows(ui, t, cmds);
    ui.separator();
    particle_rows(ui, t, cmds);
    ui.separator();
    splash_rows(ui, t, cmds);
    ui.separator();
    stats_rows(ui, pieces, particles);
}

/// Settling: on/off (off = the slice 2 world), the rest check, the settle pose's snaps.
fn settle_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    row(ui, t, "particles.settle", cmds);
    row(ui, t, "particles.rest_ticks", cmds);
    row(ui, t, "particles.rest_speed", cmds);
    row(ui, t, "particles.rest_spin", cmds);
    row(ui, t, "particles.snap_angle_deg", cmds);
    row(ui, t, "particles.snap_to_blocks", cmds);
    // The settle budget (after the M7 C–D merge): pieces nearest a player settle first, the rest a tick or more later.
    row_box(ui, t, "particles.settle_px_per_tick", cmds);
}

/// Particles and chips: the cap, how hard a landing chips and how much, mining crumbs flying, speeds.
fn particle_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    row_box(ui, t, "particles.max_particles", cmds);
    row_box(ui, t, "particles.chip_impulse", cmds);
    row(ui, t, "particles.chip_max_px", cmds);
    row(ui, t, "particles.crumbs_fly", cmds);
    row(ui, t, "particles.clash_speed", cmds);
    row(ui, t, "particles.chip_speed_share", cmds);
    row(ui, t, "particles.water_drag", cmds);
}

/// Splashes: how much of the pushed water flies (high labelled (!): network traffic), from what speed, how fast.
fn splash_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    row(ui, t, "particles.splash", cmds);
    row(ui, t, "particles.splash_speed", cmds);
    row(ui, t, "particles.splash_throw_share", cmds);
}

/// What settling and the particles did: counts since the start, and the last tick's cost and frame bytes.
fn stats_rows(ui: &mut Ui, k: CrumbleStats, p: ParticleStats) {
    ui.label(
        None,
        &format!(
            "settled {} pieces: {} px, {} rubble, {} clashed; {} wait (most {})",
            k.settled,
            k.settled_px,
            k.rubble_px,
            k.clash_px,
            k.settle_waiting,
            k.max_settle_waiting
        ),
    );
    ui.label(
        None,
        &format!(
            "particles: {} flying (most {}), {} made, {} chipped",
            p.flying,
            p.peak,
            p.made_total(),
            k.chipped_px
        ),
    );
    ui.label(
        None,
        &format!(
            "last tick: particles {} us, frame {} bytes",
            p.step_us, p.last_frame_bytes
        ),
    );
}
