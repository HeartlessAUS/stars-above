//! # The F5 Water tab (Spike 1 M2, plan G-0023)
//!
//! **What it's for.** Every water choice the SERVER makes for everyone, changed live, plus what the water is doing
//! right now. Each control sends `DebugCmd::Water(WaterCmd::…)`, so the server stays the authority. The main ones are
//! settings too (`sa_settings` `water.rs`), sent when a world starts (`apps/mq_client/src/water_settings.rs`); a
//! change here lasts for this world. Labels marked (!) can surprise.
//!
//! ```text
//!   Water tab ──DebugCmd::Water──► server Tuning.water (water_tuning.rs) ──► sa_sim WaterRules each tick
//!   run 2: waves (preset + springs' numbers), currents (on, carry swimmers, numbers), splash depth (GP-04)
//!   last lines: bodies, rescans, levelling, falling, waves and currents in the last tick (server WaterStats)
//! ```
//!
//! WHY its own file: `debug_panel.rs` is shared with other tracks (M1 adds its Space tab); this tab only borrows the
//! panel's widget helpers.

use super::whole;
use macroquad::hash;
use macroquad::ui::Ui;
use sa_net::{CurrentPush, DebugCmd, LevellingSpeed, WaterCmd, WaterModel, WavesPreset};
use sa_server::{Tuning, WaterStats};

/// Draw the tab: the model and levelling, falling, waves and currents (run 2), then the live counts.
pub(super) fn section(ui: &mut Ui, t: &Tuning, st: WaterStats, cmds: &mut Vec<DebugCmd>) {
    model_rows(ui, t, cmds);
    ui.separator();
    level_rows(ui, t, cmds);
    ui.separator();
    fall_rows(ui, t, cmds);
    ui.separator();
    wave_rows(ui, t, cmds);
    ui.separator();
    current_rows(ui, t, cmds);
    ui.separator();
    counts(ui, st);
}

/// Run 2 (slice D): surface waves (off, calm, lively) and the springs' numbers behind them.
fn wave_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    let w = t.water;
    let names: Vec<&str> = WavesPreset::ALL.iter().map(|p| p.name()).collect();
    let mut i = (WavesPreset::ALL.iter())
        .position(|p| *p == w.waves)
        .unwrap_or(1);
    ui.combo_box(hash!(), "surface waves", &names, &mut i);
    let chosen = WavesPreset::ALL[i.min(WavesPreset::ALL.len() - 1)];
    if chosen != w.waves {
        cmds.push(DebugCmd::Water(WaterCmd::Waves(chosen)));
    }
    let rows: [SliderRow; 5] = [
        (
            hash!(),
            "wave stiffness (/256)",
            1.0..64.0,
            w.wave_stiffness,
            |v| DebugCmd::Water(WaterCmd::WaveStiffness(v)),
        ),
        (
            hash!(),
            "wave damping (/256)",
            0.0..64.0,
            w.wave_damping,
            |v| DebugCmd::Water(WaterCmd::WaveDamping(v)),
        ),
        (
            hash!(),
            "wave spread (/256)",
            0.0..96.0,
            w.wave_spread,
            |v| DebugCmd::Water(WaterCmd::WaveSpread(v)),
        ),
        (
            hash!(),
            "kick above (px/s)",
            0.0..600.0,
            w.kick_speed,
            |v| DebugCmd::Water(WaterCmd::KickSpeed(v)),
        ),
        (
            hash!(),
            "kick size (px per 1000 px/s)",
            0.0..100.0,
            w.kick_share,
            |v| DebugCmd::Water(WaterCmd::KickShare(v)),
        ),
    ];
    for (id, label, range, now, make) in rows {
        whole(ui, id, label, range, now, cmds, make);
    }
}

/// Run 2 (slice E): the current map, how hard it carries swimmers, and its numbers; and the splash depth (GP-04).
fn current_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    let w = t.water;
    let mut on = w.currents;
    ui.checkbox(hash!(), "currents", &mut on);
    if on != w.currents {
        cmds.push(DebugCmd::Water(WaterCmd::Currents(on)));
    }
    let names: Vec<&str> = CurrentPush::ALL.iter().map(|p| p.name()).collect();
    let mut i = (CurrentPush::ALL.iter())
        .position(|p| *p == w.currents_push)
        .unwrap_or(1);
    ui.combo_box(hash!(), "carry swimmers (!) strongly", &names, &mut i);
    let chosen = CurrentPush::ALL[i.min(CurrentPush::ALL.len() - 1)];
    if chosen != w.currents_push {
        cmds.push(DebugCmd::Water(WaterCmd::CurrentsPush(chosen)));
    }
    let rows: [SliderRow; 5] = [
        (
            hash!(),
            "current damping (/256)",
            1.0..128.0,
            w.current_damping,
            |v| DebugCmd::Water(WaterCmd::CurrentDamping(v)),
        ),
        (
            hash!(),
            "wake share (/256)",
            0.0..256.0,
            w.wake_share,
            |v| DebugCmd::Water(WaterCmd::WakeShare(v)),
        ),
        (
            hash!(),
            "steer water above (x4 px/s)",
            1.0..64.0,
            w.current_steer,
            |v| DebugCmd::Water(WaterCmd::CurrentSteer(v)),
        ),
        (
            hash!(),
            "surge above (x4 px/s)",
            1.0..64.0,
            w.surge_units,
            |v| DebugCmd::Water(WaterCmd::SurgeUnits(v)),
        ),
        (
            hash!(),
            "splash only top px (GP-04)",
            1.0..64.0,
            w.splash_depth_px,
            |v| DebugCmd::Water(WaterCmd::SplashDepthPx(v)),
        ),
    ];
    for (id, label, range, now, make) in rows {
        whole(ui, id, label, range, now, cmds, make);
    }
}

/// Which water rules run, and how fast bodies level.
fn model_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    let w = t.water;
    let names: Vec<&str> = WaterModel::ALL.iter().map(|m| m.name()).collect();
    let mut i = WaterModel::ALL
        .iter()
        .position(|m| *m == w.model)
        .unwrap_or(0);
    ui.combo_box(hash!(), "water rules", &names, &mut i);
    let chosen = WaterModel::ALL[i.min(WaterModel::ALL.len() - 1)];
    if chosen != w.model {
        cmds.push(DebugCmd::Water(WaterCmd::Model(chosen)));
    }
    let names: Vec<&str> = LevellingSpeed::ALL.iter().map(|l| l.name()).collect();
    let mut i = (LevellingSpeed::ALL.iter())
        .position(|l| *l == w.levelling)
        .unwrap_or(2);
    ui.combo_box(hash!(), "levelling (!) fast can pop", &names, &mut i);
    let chosen = LevellingSpeed::ALL[i.min(LevellingSpeed::ALL.len() - 1)];
    if chosen != w.levelling {
        cmds.push(DebugCmd::Water(WaterCmd::Levelling(chosen)));
    }
}

/// One slider row: its widget id, label, range, current value, and the command a new value sends.
type SliderRow = (
    u64,
    &'static str,
    std::ops::Range<f32>,
    i64,
    fn(i64) -> DebugCmd,
);

/// The leveller's numbers: rescans a tick, tolerance, caps, and how far it keeps from players.
fn level_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    let w = t.water;
    let rows: [SliderRow; 5] = [
        (
            hash!(),
            "areas re-checked a tick (!) high = slow",
            8.0..128.0,
            w.rescans_per_tick as i64,
            |v| DebugCmd::Water(WaterCmd::RescansPerTick(v)),
        ),
        (
            hash!(),
            "level within (px)",
            1.0..8.0,
            w.level_tolerance_px,
            |v| DebugCmd::Water(WaterCmd::LevelTolerancePx(v)),
        ),
        (
            hash!(),
            "most px a body a tick",
            1.0..256.0,
            w.level_max_per_body,
            |v| DebugCmd::Water(WaterCmd::LevelMaxPerBody(v)),
        ),
        (
            hash!(),
            "most px a tick in all",
            1.0..4096.0,
            w.level_max_per_tick,
            |v| DebugCmd::Water(WaterCmd::LevelMaxPerTick(v)),
        ),
        (
            hash!(),
            "keep away from players (px)",
            0.0..64.0,
            w.level_keep_away_px,
            |v| DebugCmd::Water(WaterCmd::LevelKeepAwayPx(v)),
        ),
    ];
    for (id, label, range, now, make) in rows {
        whole(ui, id, label, range, now, cmds, make);
    }
}

/// Falling water: on or off, its top speed and how fast it speeds up.
fn fall_rows(ui: &mut Ui, t: &Tuning, cmds: &mut Vec<DebugCmd>) {
    let w = t.water;
    let mut on = w.falling_speeds_up;
    ui.checkbox(hash!(), "falling water speeds up", &mut on);
    if on != w.falling_speeds_up {
        cmds.push(DebugCmd::Water(WaterCmd::FallingSpeedsUp(on)));
    }
    whole(
        ui,
        hash!(),
        "top fall speed (px/s)",
        210.0..1200.0,
        w.fall_top_speed,
        cmds,
        |v| DebugCmd::Water(WaterCmd::FallTopSpeed(v)),
    );
    whole(
        ui,
        hash!(),
        "speeds up by (px/s²)",
        100.0..3600.0,
        w.fall_accel,
        cmds,
        |v| DebugCmd::Water(WaterCmd::FallAccel(v)),
    );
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
