//! # The F5 Particles tab (M4 slices 3–4, G-0015)
//!
//! **What it's for.** Every setting of settling (pieces turning back into pixels), pixel particles, chips and
//! splashes, live. Each control sends `DebugCmd::Particles(ParticleCmd::...)` to the server, which owns the numbers
//! (`sa_server`'s `particle_tuning.rs`, with the full help text for each). Labels marked (!) can surprise.
//!
//! ```text
//!   Particles tab ──ParticleCmd──► server Tuning.particles ──► settle.rs, chips.rs, splash.rs, particles.rs
//!   last lines: what settling and the particles did (counts since the start, the last tick's cost and bytes)
//! ```
//!
//! WHY its own file: `debug_panel.rs` is shared with other tracks and was already long; this tab only borrows its
//! widget helpers (`number`, `whole`, `big_whole`, `switch`), which keep every label in the wide column.

use super::{big_whole, number, switch, whole};
use macroquad::hash;
use macroquad::ui::Ui;
use sa_net::{DebugCmd, ParticleCmd, SplashAmount};
use sa_server::{CrumbleStats, ParticleStats, Tuning};

/// The splash amounts in the order the drop-down lists them.
const SPLASH_AMOUNTS: [SplashAmount; 4] = [
    SplashAmount::Off,
    SplashAmount::Low,
    SplashAmount::Medium,
    SplashAmount::High,
];

/// One Particles tab command, wrapped for the queue.
fn cmd(c: ParticleCmd) -> DebugCmd {
    DebugCmd::Particles(c)
}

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
    let p = t.particles;
    switch(
        ui,
        hash!(),
        "settle pieces at rest into pixels",
        p.settle,
        cmds,
        |v| cmd(ParticleCmd::Settle(v)),
    );
    whole(
        ui,
        hash!(),
        "rest time (ticks; 30 = 0.5 s)",
        1.0..240.0,
        p.rest_ticks as i64,
        cmds,
        |v| cmd(ParticleCmd::RestTicks(v)),
    );
    number(
        ui,
        hash!(),
        "rest speed (px/s)",
        0.0..60.0,
        p.rest_speed,
        cmds,
        |v| cmd(ParticleCmd::RestSpeed(v)),
    );
    number(
        ui,
        hash!(),
        "rest spin (radians/s)",
        0.0..2.0,
        p.rest_spin,
        cmds,
        |v| cmd(ParticleCmd::RestSpin(v)),
    );
    number(
        ui,
        hash!(),
        "snap to 90 deg within (deg; 0 = off)",
        0.0..45.0,
        p.snap_angle_deg,
        cmds,
        |v| cmd(ParticleCmd::SnapAngleDeg(v)),
    );
    switch(
        ui,
        hash!(),
        "snap to the block grid (up to 4 px)",
        p.snap_to_blocks,
        cmds,
        |v| cmd(ParticleCmd::SnapToBlocks(v)),
    );
    // The settle budget (after the M7 C–D merge): pieces nearest a player settle first, the rest a tick or more later.
    big_whole(
        ui,
        hash!(),
        "settle px a tick (!) 0 = no limit",
        (0, 100_000),
        p.settle_px_per_tick,
        cmds,
        |n| cmd(ParticleCmd::SettlePxPerTick(n as i64)),
    );
}

/// Particles and chips: the cap, how hard a landing chips and how much, mining crumbs flying, speeds.
fn particle_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    let p = t.particles;
    big_whole(
        ui,
        hash!(),
        "max particles (!) more = slower",
        (0, 50_000),
        p.max_particles,
        cmds,
        |n| cmd(ParticleCmd::MaxParticles(n as i64)),
    );
    big_whole(
        ui,
        hash!(),
        "chip impulse (kg m/s) to chip",
        (0, 100_000),
        p.chip_impulse as u32,
        cmds,
        |n| cmd(ParticleCmd::ChipImpulse(n as f64)),
    );
    whole(
        ui,
        hash!(),
        "most px one landing chips (0 = off)",
        0.0..64.0,
        p.chip_max_px as i64,
        cmds,
        |v| cmd(ParticleCmd::ChipMaxPx(v)),
    );
    switch(
        ui,
        hash!(),
        "mining crumbs fly as particles",
        p.crumbs_fly,
        cmds,
        |v| cmd(ParticleCmd::CrumbsFly(v)),
    );
    number(
        ui,
        hash!(),
        "clash throw speed (px/s)",
        0.0..300.0,
        p.clash_speed,
        cmds,
        |v| cmd(ParticleCmd::ClashSpeed(v)),
    );
    number(
        ui,
        hash!(),
        "chip bounce (share of speed lost)",
        0.0..2.0,
        p.chip_speed_share,
        cmds,
        |v| cmd(ParticleCmd::ChipSpeedShare(v)),
    );
    number(
        ui,
        hash!(),
        "water drag on particles (a tick)",
        0.0..1.0,
        p.water_drag,
        cmds,
        |v| cmd(ParticleCmd::ParticleWaterDrag(v)),
    );
}

/// Splashes: how much of the pushed water flies (high labelled (!): network traffic), from what speed, how fast.
fn splash_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    let p = t.particles;
    let mut i = SPLASH_AMOUNTS
        .iter()
        .position(|&a| a == p.splash)
        .unwrap_or(2);
    ui.combo_box(
        hash!(),
        "splash amount",
        &[
            "off",
            "low (25%)",
            "medium (50%)",
            "high (100%) (!) traffic",
        ],
        &mut i,
    );
    if SPLASH_AMOUNTS[i] != p.splash {
        cmds.push(cmd(ParticleCmd::SplashAmount(SPLASH_AMOUNTS[i])));
    }
    number(
        ui,
        hash!(),
        "splash from speed (px/s)",
        0.0..1000.0,
        p.splash_speed,
        cmds,
        |v| cmd(ParticleCmd::SplashSpeed(v)),
    );
    number(
        ui,
        hash!(),
        "splash throw (share of body speed)",
        0.0..2.0,
        p.splash_throw_share,
        cmds,
        |v| cmd(ParticleCmd::SplashThrowShare(v)),
    );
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
