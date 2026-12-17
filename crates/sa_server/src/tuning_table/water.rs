//! The F5 **Water** tab's settings (Spike 1 M2, G-0023; `water_tuning.rs`). Ranges = the old clamps exactly. Nine are
//! seeded from your `water.*` settings when a world starts. Also M3's floating model (until M3 F1's Floating tab).

use super::{TuningRow, choice_row};
use sa_net::{Choices, CurrentPush, FloatingModel, LevellingSpeed, WaterModel, WavesPreset};

/// The rows, in the tab's order.
pub(super) fn rows() -> Vec<TuningRow> {
    let mut rows = levelling();
    rows.extend(falling());
    rows.extend(waves());
    rows.extend(currents());
    rows.push(floating());
    rows
}

/// The model and the leveller.
fn levelling() -> Vec<TuningRow> {
    vec![
        choice_row!("water.model", WaterModel, water.model)
            .label("water rules")
            .help("Which water rules run: Spike 1 (levelling, waves, currents) or Spike 0's water exactly.")
            .legacy("Water(Model)")
            .yours("water.model"),
        choice_row!("water.levelling", LevellingSpeed, water.levelling)
            .label("levelling (!) fast can pop")
            .help("How fast connected water bodies level out: off, slow, medium (default) or fast.")
            .risk("fast can make surfaces pop and jump")
            .legacy("Water(Levelling)")
            .yours("water.levelling_speed"),
        TuningRow::uint("water.rescans_per_tick", 8, 128, |t| &mut t.water.rescans_per_tick)
            .label("areas re-checked a tick (!) high = slow")
            .help("The most water chunks whose bodies are worked out again in one tick.")
            .risk("larger = slower frames: about 19 µs a chunk at worst")
            .legacy("Water(RescansPerTick)")
            .yours("water.rescans_per_tick"),
        TuningRow::int("water.level_tolerance_px", 1, 8, |t| &mut t.water.level_tolerance_px)
            .label("level within (px)")
            .help("How uneven (px) a water body may stay before the leveller moves water.")
            .legacy("Water(LevelTolerancePx)")
            .yours("water.level_tolerance_px"),
        TuningRow::int("water.level_max_per_body", 1, 256, |t| &mut t.water.level_max_per_body)
            .label("most px a body a tick")
            .help("The most pixels the leveller moves for one body in one tick.")
            .legacy("Water(LevelMaxPerBody)"),
        TuningRow::int("water.level_max_per_tick", 1, 4096, |t| &mut t.water.level_max_per_tick)
            .label("most px a tick in all")
            .help("The most pixels the leveller moves in one tick, every body together.")
            .legacy("Water(LevelMaxPerTick)"),
        TuningRow::int("water.level_keep_away_px", 0, 64, |t| &mut t.water.level_keep_away_px)
            .label("keep away from players (px)")
            .help("The leveller leaves water within this many px of a player alone, so it doesn't fight a swimmer.")
            .legacy("Water(LevelKeepAwayPx)"),
    ]
}

/// Falling water.
fn falling() -> Vec<TuningRow> {
    vec![
        TuningRow::switch("water.falling_speeds_up", |t| &mut t.water.falling_speeds_up)
            .label("falling water speeds up")
            .help("On: falling water speeds up the further it falls. Off: it falls at Spike 0's steady speed.")
            .legacy("Water(FallingSpeedsUp)")
            .yours("water.falling_speeds_up"),
        TuningRow::int("water.fall_top_speed", 210, 1200, |t| &mut t.water.fall_top_speed)
            .label("top fall speed (px/s)")
            .help("The fastest falling water goes, px/s (210 = Spike 0's speed).")
            .legacy("Water(FallTopSpeed)")
            .yours("water.fall_top_speed"),
        TuningRow::int("water.fall_accel", 100, 3600, |t| &mut t.water.fall_accel)
            .label("speeds up by (px/s²)")
            .help("How fast falling water speeds up at 1 g, px/s² (900 = 0.25 px a tick, every tick).")
            .legacy("Water(FallAccel)"),
    ]
}

/// Surface waves (run 2, slice D). Picking a preset also sets the three spring numbers below it (one row, several
/// fields: the custom setter is `WaterTuning::set_waves`).
fn waves() -> Vec<TuningRow> {
    vec![
        TuningRow::choice::<WavesPreset>(
            "water.waves",
            |t| index_of(t.water.waves),
            |t, i| t.water.set_waves(WavesPreset::CHOICES[i]),
        )
        .label("surface waves")
        .help("Surface waves: off, calm (default; ripples gone in about 2.5 s) or lively. Picking one sets the springs below.")
        .legacy("Water(Waves)")
        .yours("water.waves"),
        TuningRow::int("water.wave_stiffness", 1, 64, |t| &mut t.water.wave_stiffness)
            .label("wave stiffness (/256)")
            .help("How hard a wave springs back to the flat surface, in 1/256 of its height a tick.")
            .legacy("Water(WaveStiffness)"),
        TuningRow::int("water.wave_damping", 0, 64, |t| &mut t.water.wave_damping)
            .label("wave damping (/256)")
            .help("How much of a wave's speed is lost each tick, in 1/256.")
            .legacy("Water(WaveDamping)"),
        TuningRow::int("water.wave_spread", 0, 96, |t| &mut t.water.wave_spread)
            .label("wave spread (/256)")
            .help("How much each surface column shares with its neighbours each tick, in 1/256.")
            .legacy("Water(WaveSpread)"),
        TuningRow::int("water.kick_speed", 0, 600, |t| &mut t.water.kick_speed)
            .label("kick above (px/s)")
            .help("A player crossing a water surface faster than this (px/s) kicks up waves.")
            .legacy("Water(KickSpeed)"),
        TuningRow::int("water.kick_share", 0, 100, |t| &mut t.water.kick_share)
            .label("kick size (px per 1000 px/s)")
            .help("How high a kick pushes the surface, in thousandths of a px per px/s of speed (at most 8 px).")
            .legacy("Water(KickShare)"),
    ]
}

/// The current map (run 2, slice E) and the splash depth (review GP-04).
fn currents() -> Vec<TuningRow> {
    vec![
        TuningRow::switch("water.currents", |t| &mut t.water.currents)
            .label("currents")
            .help("The current map: wakes behind swimmers, flow, and surges at walls.")
            .legacy("Water(Currents)")
            .yours("water.currents"),
        choice_row!("water.currents_push", CurrentPush, water.currents_push)
            .label("carry swimmers (!) strongly")
            .help("How hard currents carry swimmers: off, gently (default) or strongly.")
            .risk("strongly = four times gently: a strong current can carry you away")
            .legacy("Water(CurrentsPush)")
            .yours("water.currents_push"),
        TuningRow::int("water.current_damping", 1, 128, |t| &mut t.water.current_damping)
            .label("current damping (/256)")
            .help("How much of a current is lost each tick, in 1/256.")
            .legacy("Water(CurrentDamping)"),
        TuningRow::int("water.wake_share", 0, 256, |t| &mut t.water.wake_share)
            .label("wake share (/256)")
            .help("How much of a swimmer's speed goes into the current behind them, in 1/256.")
            .legacy("Water(WakeShare)"),
        TuningRow::int("water.current_steer", 1, 64, |t| &mut t.water.current_steer)
            .label("steer water above (x4 px/s)")
            .help("Water flows the current's way first when the current is at least this strong (units of 4 px/s).")
            .legacy("Water(CurrentSteer)"),
        TuningRow::int("water.surge_units", 1, 64, |t| &mut t.water.surge_units)
            .label("surge above (x4 px/s)")
            .help("A surface pixel rises 1 px where the current under it pushes up at least this hard (units of 4 px/s).")
            .legacy("Water(SurgeUnits)"),
        TuningRow::int("water.splash_depth_px", 1, 64, |t| &mut t.water.splash_depth_px)
            .label("splash only top px (GP-04)")
            .help("Water deeper than this many px under the surface is pushed aside, never thrown as a splash.")
            .legacy("Water(SplashDepthPx)"),
    ]
}

/// M3's floating model (slice A has only this one setting; M3 F1 moves it to its own Floating tab).
fn floating() -> TuningRow {
    choice_row!("floating.model", FloatingModel, floating.model)
        .label("floating rules (M3)")
        .help("Which rules floating things follow: Spike 1 (default) or Spike 0, where everything M3 adds is off.")
        .risk("Spike 0 turns every M3 rule off")
        .legacy("Floating(Model)")
}

/// A waves preset's place in the menu.
fn index_of(w: WavesPreset) -> usize {
    WavesPreset::CHOICES
        .iter()
        .position(|c| *c == w)
        .unwrap_or(0)
}
