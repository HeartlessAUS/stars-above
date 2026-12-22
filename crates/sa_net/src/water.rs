//! # Spike 1 M2 water settings the debug panel sends (plan G-0023)
//!
//! Every water choice the SERVER makes for everyone travels as ONE appended [`crate::DebugCmd`] variant,
//! `DebugCmd::Water(WaterCmd)`, so the server stays the authority (as for every F5 change) and the shared enum grows
//! by a single line (M1 builds beside M2 and appends its own commands after it).
//!
//! ```text
//!   F5 Water tab / settings water.* at world start ──► DebugCmd::Water(WaterCmd::…) ──► sa_server WaterTuning
//!   e.g. Debug(Water(Model(Spike0)))   Debug(Water(Levelling(Fast)))   Debug(Water(RescansPerTick(48)))
//! ```
//!
//! **Adding commands:** new [`WaterCmd`] variants go at the END (postcard writes a variant as its position). Run 2 of
//! M2 appended the waves and currents commands (and the GP-04 splash depth) after `LevelKeepAwayPx`, and the
//! [`WaveKick`] a `ServerMsg::Waves` carries.

use serde::{Deserialize, Serialize};

/// Which water rules run (setting `water.model`). Spike 0's water-lite is kept whole behind this switch, so every
/// Spike 0 script still gives the same result with it, and Hearty can compare the two by feel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaterModel {
    /// Spike 1 (default): bodies of water level through U-bends and tanks, falling water speeds up (and, from run
    /// 2, waves and currents).
    #[default]
    Spike1,
    /// Spike 0's water-lite exactly: pixels fall, slide and flow, and that's all.
    Spike0,
}

impl WaterModel {
    /// The name used in settings files and the F5 panel.
    pub fn name(self) -> &'static str {
        match self {
            WaterModel::Spike1 => "Spike 1",
            WaterModel::Spike0 => "Spike 0",
        }
    }

    /// Every choice, in menu order. ("side by side" arrives with run 2's F2.)
    pub const ALL: [WaterModel; 2] = [WaterModel::Spike1, WaterModel::Spike0];
}

/// How fast a body of water levels (setting `water.levelling_speed`): how many pixels a tick the leveller moves from
/// a body's highest surface to its lowest open spot, as a share of √(height difference × g).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LevellingSpeed {
    /// No levelling at all (bodies behave like Spike 0's water; falling still speeds up).
    Off,
    /// Half of medium: calm, slow levelling.
    Slow,
    /// The default (chosen from the B0 screenshots; see `sa_server`'s `water_tuning.rs`).
    #[default]
    Medium,
    /// Three times medium. ⚠ Can look like pixels popping.
    Fast,
}

impl LevellingSpeed {
    /// The name used in settings files and the F5 panel.
    pub fn name(self) -> &'static str {
        match self {
            LevellingSpeed::Off => "off",
            LevellingSpeed::Slow => "slow",
            LevellingSpeed::Medium => "medium",
            LevellingSpeed::Fast => "fast",
        }
    }

    /// Every choice, in menu order.
    pub const ALL: [LevellingSpeed; 4] = [
        LevellingSpeed::Off,
        LevellingSpeed::Slow,
        LevellingSpeed::Medium,
        LevellingSpeed::Fast,
    ];
}

/// One F5 Water tab change (or a `water.*` setting sent when a world starts). The server clamps every number to the
/// range in its comment.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum WaterCmd {
    /// Which water rules run (`water.model`).
    Model(WaterModel),
    /// How fast bodies level (`water.levelling_speed`).
    Levelling(LevellingSpeed),
    /// The most water chunks whose bodies are worked out again in one tick (`water.rescans_per_tick`, 8–128). ⚠
    /// larger = slower frames.
    RescansPerTick(i64),
    /// How uneven a body may stay, px (`water.level_tolerance_px`, 1–8).
    LevelTolerancePx(i64),
    /// F5 only: the most pixels the leveller moves for one body in one tick (1–256; default 64).
    LevelMaxPerBody(i64),
    /// F5 only: the most pixels the leveller moves in one tick, every body together (1–4,096; default 256).
    LevelMaxPerTick(i64),
    /// Falling water speeds up the further it falls (`water.falling_speeds_up`).
    FallingSpeedsUp(bool),
    /// The fastest falling water goes, px/s (`water.fall_top_speed`, 210–1,200; 210 = Spike 0's speed).
    FallTopSpeed(i64),
    /// F5 only: how fast falling water speeds up at 1 g, px/s² (100–3,600; default 900 = 0.25 px a tick, a tick).
    FallAccel(i64),
    /// F5 only: the leveller leaves water within this many px of a player alone (0–64; default 8), so it doesn't
    /// fight the water a swimmer pushes aside.
    LevelKeepAwayPx(i64),
    // ---- Run 2 (appended: postcard numbers variants by position) ----
    /// Surface waves (`water.waves`): off, calm or lively. Picking one also sets the three spring numbers below.
    Waves(WavesPreset),
    /// F5 only: how hard a wave springs back to the flat surface, in 1/256 of its height a tick (1–64).
    WaveStiffness(i64),
    /// F5 only: how much of a wave's speed is lost each tick, in 1/256 (0–64).
    WaveDamping(i64),
    /// F5 only: how much each surface column shares with its neighbours each tick, in 1/256 (0–96).
    WaveSpread(i64),
    /// F5 only: a player crossing a surface faster than this (px/s) kicks waves (0–600; default 60).
    KickSpeed(i64),
    /// F5 only: how high a kick pushes the surface, in thousandths of a px per px/s of speed (0–100; default 20; at
    /// most 8 px).
    KickShare(i64),
    /// The current map (`water.currents`): wakes behind swimmers, surges at walls.
    Currents(bool),
    /// How hard currents push swimmers (`water.currents_push`): off, gently, ⚠ strongly.
    CurrentsPush(CurrentPush),
    /// F5 only: how much of a current is lost each tick, in 1/256 (1–128).
    CurrentDamping(i64),
    /// F5 only: how much of a swimmer's speed goes into the current behind them, in 1/256 (0–256).
    WakeShare(i64),
    /// F5 only: water flows the current's way first when the current is at least this strong (units of 4 px/s; 1–64).
    CurrentSteer(i64),
    /// F5 only: a surface pixel may rise 1 px when the current under it pushes up at least this hard (units of 4
    /// px/s; 1–64).
    SurgeUnits(i64),
    /// F5 only (review GP-04): water deeper than this many px under the surface is pushed aside, never thrown as a
    /// splash (1–64; default 6).
    SplashDepthPx(i64),
}

/// Surface waves (setting `water.waves`). The numbers behind each are measured in `sa_sim` `springs.rs` (D0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WavesPreset {
    /// No waves at all (the grid's water surface is all there is, as in Spike 0).
    Off,
    /// The default: ripples run out and are gone within about 2.5 s.
    #[default]
    Calm,
    /// Livelier ripples that take 5–8 s to die away.
    Lively,
}

impl WavesPreset {
    /// The name used in settings files and the F5 panel.
    pub fn name(self) -> &'static str {
        match self {
            WavesPreset::Off => "off",
            WavesPreset::Calm => "calm",
            WavesPreset::Lively => "lively",
        }
    }

    /// Every choice, in menu order.
    pub const ALL: [WavesPreset; 3] = [WavesPreset::Off, WavesPreset::Calm, WavesPreset::Lively];
}

/// How hard currents push swimmers (setting `water.currents_push`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CurrentPush {
    /// Currents never move a player.
    Off,
    /// The default: a player in a current drifts with it a little.
    #[default]
    Gently,
    /// ⚠ Four times gently: a strong current can carry you away.
    Strongly,
}

impl CurrentPush {
    /// The name used in settings files and the F5 panel.
    pub fn name(self) -> &'static str {
        match self {
            CurrentPush::Off => "off",
            CurrentPush::Gently => "gently",
            CurrentPush::Strongly => "strongly",
        }
    }

    /// Every choice, in menu order.
    pub const ALL: [CurrentPush; 3] =
        [CurrentPush::Off, CurrentPush::Gently, CurrentPush::Strongly];
}

/// One wave kick (Spike 1 M2, D2): something crossed a water surface fast, so the surface springs over `width`
/// columns from `x`, at surface row `y`, were pushed by `strength` (1/256 px; negative = down, a trough). About 8
/// bytes on the wire. Every window runs the same springs from the same kicks (whole numbers), so the server never
/// sends wave heights (`ServerMsg::Waves`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaveKick {
    pub x: i32,
    pub y: i32,
    pub width: u16,
    pub strength: i16,
}

/// Gravity everywhere S2: `ServerMsg::Waves`'s `g` for exactly 1 g. The message says the gravity its tick's springs
/// stepped at in 1/2,048 g, so every preset (0.16 to 4 g, and anything up to 7.99 g) costs 2 bytes on the wire.
pub const WAVE_G_ONE: u16 = 2048;

/// Gravity everywhere S2: g (× Earth's) as `ServerMsg::Waves` carries it: × 2,048, rounded, 0 to 65,535.
pub fn wave_g_to_wire(g: f64) -> u16 {
    (g.max(0.0) * WAVE_G_ONE as f64)
        .round()
        .min(u16::MAX as f64) as u16
}

/// Gravity everywhere S2: the wire's g as the springs' whole-number gravity (1/65,536 g; 1 g = 65,536 exactly). WHY
/// the server steps at this rounded number too, not its exact g: then every window, which only knows the wire's,
/// gets bit-identical springs.
pub fn wave_g_q16(wire: u16) -> i64 {
    wire as i64 * (65_536 / WAVE_G_ONE as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_names() {
        assert_eq!(WaterModel::default(), WaterModel::Spike1);
        assert_eq!(LevellingSpeed::default().name(), "medium");
        let names: Vec<&str> = WaterModel::ALL.iter().map(|m| m.name()).collect();
        assert_eq!(names, vec!["Spike 1", "Spike 0"]);
    }

    /// Gravity everywhere S2: 1 g is exactly the springs' 1 g (65,536) both ways; every F5 preset fits 2 bytes on
    /// the wire and comes back within 1/2,048 g; nothing below 0 or past u16.
    #[test]
    fn wave_gravity_on_the_wire() {
        assert_eq!(wave_g_to_wire(1.0), WAVE_G_ONE);
        assert_eq!(wave_g_q16(WAVE_G_ONE), 65_536);
        for g in [0.16, 0.38, 1.0, 2.5, 4.0] {
            let wire = wave_g_to_wire(g);
            assert!((wire as f64 / 2048.0 - g).abs() <= 0.5 / 2048.0, "{g}");
            assert_eq!(postcard::to_stdvec(&wire).unwrap().len(), 2, "{g}: 2 bytes");
        }
        assert_eq!(wave_g_to_wire(-1.0), 0);
        assert_eq!(wave_g_to_wire(1e9), u16::MAX);
    }

    /// The commands travel as postcard bytes like every other message, and come back the same.
    #[test]
    fn commands_round_trip_as_bytes() {
        for cmd in [
            WaterCmd::Model(WaterModel::Spike0),
            WaterCmd::Levelling(LevellingSpeed::Fast),
            WaterCmd::RescansPerTick(48),
            WaterCmd::FallingSpeedsUp(false),
            WaterCmd::FallTopSpeed(600),
        ] {
            let msg = crate::ClientMsg::Debug(crate::DebugCmd::Water(cmd));
            let bytes = postcard::to_stdvec(&msg).unwrap();
            assert_eq!(
                postcard::from_bytes::<crate::ClientMsg>(&bytes).unwrap(),
                msg
            );
        }
    }
}
