//! # The water switches on the server (Spike 1 M2, part A3; plan G-0023)
//!
//! **What it's for.** Every water choice (settings `water.*` and the F5 Water tab) arrives as one
//! `DebugCmd::Water(WaterCmd)` and lands in [`WaterTuning`], ONE field of the server's `Tuning` (saved with the
//! world as text, `#[serde(default)]`, so older saves load with these defaults). Each tick the server turns it into
//! a plain [`sa_sim::WaterRules`] for the simulation, the way M0 hands it a `Zone`:
//!
//! ```text
//!   WaterCmd / Set ──settings table (ranges: tuning_table/water.rs)──► WaterTuning ──rules()──► sa_sim::WaterRules
//! ```
//!
//! Defaults: Spike 1's water, medium levelling (chosen from B0's screenshots: see the plan's report), 24 rescans a
//! tick, 2 px tolerance, falling speeds up to 600 px/s at 900 px/s². Model Spike 0 = main's water exactly.

use sa_net::{CurrentPush, LevellingSpeed, WaterCmd, WaterModel, WavesPreset};
use sa_sim::WaterRules;
use sa_sim::water::SpringParams;

/// Every water switch and number (see the file header).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct WaterTuning {
    /// Which water rules run (`water.model`).
    pub model: WaterModel,
    /// How fast bodies level (`water.levelling_speed`).
    pub levelling: LevellingSpeed,
    /// The most water chunks whose regions are worked out again in one tick (`water.rescans_per_tick`, 8–128). ⚠
    /// larger = slower frames: about 19 µs a chunk at worst (spike 002).
    pub rescans_per_tick: u32,
    /// How uneven a body may stay, px (`water.level_tolerance_px`, 1–8).
    pub level_tolerance_px: i64,
    /// F5 only: the most pixels the leveller moves for one body in a tick (1–256).
    pub level_max_per_body: i64,
    /// F5 only: the most pixels the leveller moves in a tick, every body together (1–4,096).
    pub level_max_per_tick: i64,
    /// Falling water speeds up the further it falls (`water.falling_speeds_up`).
    pub falling_speeds_up: bool,
    /// The fastest falling water goes, px/s (`water.fall_top_speed`, 210–1,200; 210 = Spike 0's speed).
    pub fall_top_speed: i64,
    /// F5 only: how fast falling water speeds up at 1 g, px/s² (100–3,600).
    pub fall_accel: i64,
    /// F5 only: the leveller leaves water within this many px of a player alone (0–64). WHY: it fought the water a
    /// treading swimmer pushes aside and made them bob.
    pub level_keep_away_px: i64,
    // ---- Run 2: waves (slice D), currents (slice E), splashes under water (review GP-04) ----
    /// Surface waves (`water.waves`): off, calm, lively. Choosing one sets the three spring numbers below.
    pub waves: WavesPreset,
    /// F5 only: the springs' stiffness, damping and spread, in 1/256 (see `sa_sim` `springs.rs`; D0's table).
    pub wave_stiffness: i64,
    pub wave_damping: i64,
    pub wave_spread: i64,
    /// F5 only: a player crossing a surface faster than this (px/s) kicks waves (0–600).
    pub kick_speed: i64,
    /// F5 only: how far a kick pushes the surface per px/s of the crossing speed, in thousandths of a px (0–100; at
    /// most 8 px).
    pub kick_share: i64,
    /// The current map (`water.currents`): wakes behind swimmers, flow, surges at walls.
    pub currents: bool,
    /// How hard currents carry swimmers (`water.currents_push`): off, gently, ⚠ strongly.
    pub currents_push: CurrentPush,
    /// F5 only: how much of a current is lost each tick, in 1/256 (1–128; E0 measured the default).
    pub current_damping: i64,
    /// F5 only: how much of a swimmer's speed goes into the current behind them, in 1/256 (0–256).
    pub wake_share: i64,
    /// F5 only: water flows the current's way first when it's at least this strong (units of 4 px/s; 1–64).
    pub current_steer: i64,
    /// F5 only: a surface pixel rises 1 px where the current under it pushes up at least this hard (4 px/s units).
    pub surge_units: i64,
    /// F5 only (review GP-04): water deeper than this under the surface is pushed aside, never thrown as a splash
    /// (1–64 px). Spike 0's water has no limit.
    pub splash_depth_px: i64,
    // ---- Fix run 2 (G-0032): the player and water. Appended last, so the settings golden can cut them off. ----
    /// E-0007: how hard falling water on a player carries them down (`water.fall_push`, 0–60 per second; 0 = off):
    /// each tick their falling speed is pulled toward the top falling speed by this × how much falling water is on
    /// them (0–1) × the planet's g × the tick (`water_fall.rs`). ⚠ high values pin you under a waterfall.
    pub fall_push: f64,
    /// I-0135: water flows past a player who walks or runs through it (`water.flows_past`): the water the body
    /// moves into goes to the space it just left behind it, at the same height, instead of up over its head. Off =
    /// the water-lite rule (nearest room, up first), which piles water on your head and in front of you.
    pub flows_past: bool,
    // ---- Fix run 3 (G-0033, I-0144): fix run 2's built-in numbers as settings. Appended last (the golden cuts
    //      them off with fix run 2's); defaults = the numbers fix run 2 built in, so nothing changes by default. ----
    /// `water.body_px` ⚠: how far sideways (px) water beside you must reach, away from you, to count as a body you
    /// can swim in rather than a stream (`water_fall::BODY_PX`, 6). Small values let you climb waterfalls again.
    pub body_px: i64,
    /// `water.held_look_px`: how far (px) below your feet the "held up?" test looks before deciding "deep water: a
    /// body" (`water_fall::HELD_LOOK_PX`, 64).
    pub held_look_px: i64,
    /// `water.head_look_px`: how far (px) above your head falling drops count as landing on you
    /// (`water_fall::HEAD_LOOK_PX`, 8).
    pub head_look_px: i64,
    /// `water.flows_past_px`: how strongly water closes in behind a body walking through it: the space behind
    /// counts as this many px nearer (fix run 2 built in the player's width, 10; 0 = no pull behind).
    pub flows_past_px: i64,
    /// `water.fall_push_swim_top`: falling water carries a SWIMMER down at most to the water's top falling speed
    /// (`max_fall` × `water_drag`). Off (default, as fix run 2 built it): toward the dry top speed (`max_fall`), so a
    /// swimmer under a stream sinks up to about 25% faster than water otherwise lets them. Fix run 3 (I-0144 review
    /// point): a switch, not a silent fix, because turning it on changes 18 recorded scripts' fingerprints.
    pub fall_push_swim_top: bool,
    /// `water.flows_round_px` (fix run 9, E-0049): the most water pixels a tick that cross a standing player's box
    /// from the water side to an empty side (`water_round.rs`; 0–22). 0 = off: a player dams water, as before.
    pub flows_round_px: i64,
    /// `water.push_max_rise_px` (fix run 10a, E-0051/E-0065): water a player in the sea pushes aside lands no higher
    /// than this many px above the sea's surface round them; what would go higher goes onto the surface beside them
    /// (`water.rs` `sea_ceiling`). −1 = off: the old rule, which stacked it into a pillar over a sinking player.
    pub push_max_rise_px: i64,
    // ---- Gravity everywhere S2 (G-0049): the water surface follows gravity. Appended last; on by default. ----
    /// `water.waves_follow_gravity`: the surface waves' springs pull back and spread × g (`gravity_here.rs` `WAVES`),
    /// so ripples roll slower on a light planet and faster on a heavy one. Off: Earth's waves everywhere (before S2).
    pub waves_follow_gravity: bool,
    /// `water.splashes_follow_gravity`: the splash, wave-kick, lone-drip and own-splash speeds × √g and the splash
    /// depth window × √g on heavy worlds (`gravity_here.rs` `SPLASH_SPEED` and its neighbours), so splashes happen on
    /// the Moon and on heavy worlds. Off: Earth's numbers (before S2: no splash at either end of the range).
    pub splashes_follow_gravity: bool,
}

impl Default for WaterTuning {
    fn default() -> Self {
        let calm = sa_sim::water::springs::CALM;
        WaterTuning {
            model: WaterModel::Spike1,
            levelling: LevellingSpeed::Medium,
            rescans_per_tick: 24,
            level_tolerance_px: 2,
            level_max_per_body: 64,
            level_max_per_tick: 256,
            falling_speeds_up: true,
            fall_top_speed: 600,
            fall_accel: 900,
            level_keep_away_px: 8,
            waves: WavesPreset::Calm,
            wave_stiffness: calm.stiffness as i64,
            wave_damping: calm.damping as i64,
            wave_spread: calm.spread as i64,
            kick_speed: 60,
            kick_share: 20,
            currents: true,
            currents_push: CurrentPush::Gently,
            current_damping: CURRENT_DAMPING,
            // A swimmer's whole speed goes into their wake (100 px/s = 25 units), and water is steered only by a
            // current stronger than plain pixel flow writes (15 units). WHY 16: at 4, the currents water writes
            // itself steered the water a treading swimmer pushes aside the same way round every tick, and they bobbed
            // 4–6 px (`treading_water_holds_still_with_the_head_out`); flow also kept feeding itself. Only wakes and
            // rushes steer now.
            wake_share: 256,
            current_steer: 16,
            surge_units: 8,
            splash_depth_px: 6,
            // Fix run 2: agent's guesses, Hearty's feel decides. WHY 15: a full waterfall (head and both sides
            // covered) pulls 25% of the way to the top falling speed each tick, which turns swimming up (−120 px/s)
            // into sinking (+35 px/s) in one tick; a thin stream on your head (a share of about 0.2) only shortens a
            // jump.
            fall_push: 15.0,
            flows_past: true,
            // Fix run 3 (I-0144): fix run 2's built-in numbers (`water_fall.rs`, `water.rs`), unchanged.
            body_px: crate::water_fall::BODY_PX,
            held_look_px: crate::water_fall::HELD_LOOK_PX,
            head_look_px: crate::water_fall::HEAD_LOOK_PX,
            flows_past_px: crate::player::PLAYER_W,
            fall_push_swim_top: false,
            flows_round_px: 2,
            // Fix run 10a: the same 3 px fix run 9 measured for floating bodies' pushed water
            // (`floating.beside_max_rise_px`): a mound that small levels out at once.
            push_max_rise_px: 3,
            waves_follow_gravity: true,    // gravity everywhere S2
            splashes_follow_gravity: true, // gravity everywhere S2
        }
    }
}

/// The current map's default damping (1/256 a tick), from E0 (`sa_sim` `currents.rs`, test
/// `e0_how_long_a_wake_takes_to_empty`): a full swimmer's wake empties within 1.5 s of them stopping.
const CURRENT_DAMPING: i64 = 12;

impl WaterTuning {
    /// Apply one Water tab change. The range checks live in the settings table (`tuning_table/water.rs`), so this
    /// goes through it on a whole tuning and keeps the water part (used by tests and the client's settings check).
    pub fn apply(&mut self, cmd: WaterCmd) {
        let mut t = crate::Tuning {
            water: *self,
            ..Default::default()
        };
        t.apply(sa_net::DebugCmd::Water(cmd));
        *self = t.water;
    }

    /// Choose a waves preset: off, or calm / lively with their spring numbers (`sa_sim` `springs.rs`). The settings
    /// table's `water.waves` row calls this, so one setting sets four fields.
    pub(crate) fn set_waves(&mut self, w: WavesPreset) {
        self.waves = w;
        let p = match w {
            WavesPreset::Lively => sa_sim::water::springs::LIVELY,
            _ => sa_sim::water::springs::CALM,
        };
        (self.wave_stiffness, self.wave_damping, self.wave_spread) =
            (p.stiffness as i64, p.damping as i64, p.spread as i64);
    }

    /// The springs' numbers, or None while there are no waves (waves off, or Spike 0's water).
    pub fn spring_params(&self) -> Option<SpringParams> {
        (self.model == WaterModel::Spike1 && self.waves != WavesPreset::Off).then_some(
            SpringParams {
                stiffness: self.wave_stiffness as i32,
                damping: self.wave_damping as i32,
                spread: self.wave_spread as i32,
            },
        )
    }

    /// How deep under the surface water may still be thrown as a splash (review GP-04): None = any depth (Spike 0).
    pub fn splash_depth(&self) -> Option<i64> {
        (self.model == WaterModel::Spike1).then_some(self.splash_depth_px)
    }

    /// Fix run 10a: how far above the sea's surface water a player pushes may land (`water.push_max_rise_px`); −1 =
    /// no limit, also with Spike 0's water (so `--water-model spike0` runs exactly as before).
    pub fn push_rise_px(&self) -> i64 {
        if self.model == WaterModel::Spike1 {
            self.push_max_rise_px
        } else {
            -1
        }
    }

    /// Does the current map run? (Spike 1 with `water.currents` on.)
    pub fn currents_on(&self) -> bool {
        self.model == WaterModel::Spike1 && self.currents
    }

    /// How hard currents carry a swimmer: the share of the current's speed they drift at (0 = off).
    pub fn push_share(&self) -> f64 {
        match self.currents_push {
            CurrentPush::Off => 0.0,
            CurrentPush::Gently => 0.25,
            CurrentPush::Strongly => 1.0,
        }
    }

    /// The levelling speed as a share of √(height difference × g), in 1/256: off 0, slow ½, medium 1, fast 3.
    fn level_speed_q8(&self) -> i64 {
        match self.levelling {
            LevellingSpeed::Off => 0,
            LevellingSpeed::Slow => 128,
            LevellingSpeed::Medium => 256,
            LevellingSpeed::Fast => 768,
        }
    }

    /// This tick's rules for the simulation (whole numbers: 1/256 px a tick; 60 ticks a second).
    pub fn rules(&self) -> WaterRules {
        WaterRules {
            spike1: self.model == WaterModel::Spike1,
            falling_speeds_up: self.falling_speeds_up,
            fall_accel_q8: self.fall_accel * 256 / 3600,
            fall_top_q8: self.fall_top_speed * 256 / 60,
            level_speed_q8: self.level_speed_q8(),
            level_tolerance_px: self.level_tolerance_px,
            level_max_per_body: self.level_max_per_body,
            level_max_per_tick: self.level_max_per_tick,
            rescans_per_tick: self.rescans_per_tick as usize,
            level_keep_away_px: self.level_keep_away_px,
            currents: self.currents,
            current_steer: self.current_steer,
            surge_units: self.surge_units,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_become_spike_1_rules() {
        let r = WaterTuning::default().rules();
        assert!(r.spike1 && r.levels() && r.speeds_up());
        assert_eq!(
            (r.fall_accel_q8, r.fall_top_q8),
            (64, 2560),
            "0.25 px a tick², 10 px a tick"
        );
        assert_eq!((r.level_speed_q8, r.rescans_per_tick), (256, 24));
    }

    #[test]
    fn commands_are_clamped_and_spike_0_turns_everything_off() {
        let mut t = WaterTuning::default();
        t.apply(WaterCmd::RescansPerTick(1000));
        t.apply(WaterCmd::LevelTolerancePx(0));
        t.apply(WaterCmd::FallTopSpeed(5));
        assert_eq!(
            (t.rescans_per_tick, t.level_tolerance_px, t.fall_top_speed),
            (128, 1, 210)
        );
        t.apply(WaterCmd::Model(WaterModel::Spike0));
        let r = t.rules();
        assert!(!r.levels() && !r.speeds_up());
    }

    /// `Tuning` is saved as RON text: the water part reads back, and text without it gets the defaults.
    #[test]
    fn water_tuning_reads_back_and_defaults_when_missing() {
        let mut t = crate::Tuning::default();
        t.water.apply(WaterCmd::Levelling(LevellingSpeed::Fast));
        let text = ron::to_string(&t).unwrap();
        assert_eq!(ron::from_str::<crate::Tuning>(&text).unwrap(), t);
        let old: crate::Tuning = ron::from_str("(run_speed: 120.0)").unwrap();
        assert_eq!(old.water, WaterTuning::default());
    }
}
