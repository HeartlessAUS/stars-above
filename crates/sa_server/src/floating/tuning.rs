//! # The floating settings (Spike 1 M3, plan G-0024 A5)
//!
//! **What it's for.** Every world setting M3 adds lives here, in ONE struct inside the server's [`Tuning`]
//! (`tuning.floating`), so it is saved with the world, sent to guests with the rest of the tuning, and changed live
//! by one command (`DebugCmd::Floating(FloatingCmd)`), as M1's Space tab and M2's Water tab do. Since the bridge
//! (G-0025) the settings table holds its range, help text and F5 label (row `floating.model`).
//!
//! ```text
//!  script / (slice F) F5 Floating tab / settings ──DebugCmd::Floating(cmd) or Set──► Tuning::apply
//!      a setting (Model)  ──► the settings table (its row is in `tuning_table/water.rs`) ──► tuning.floating.*
//!      an action (TestPath, PutOnDeck) ──► Server::floating_action (`floating.rs`), not stored here
//! ```
//!
//! **Slice A: one setting, and it changes nothing yet.** `model` = Spike 1 (default) · ⚠ Spike 0. Slices B–E read
//! it: with Spike 0 every M3 rule is off. The harness flag `--floating-model spike0` sets it before every script.
//! Since the bridge (G-0025), a new floating setting is a field here plus a row in the settings table.
//!
//! **Slice B: walking aboard** ([`AboardTuning`], `tuning.floating.aboard`): which frame a player on a ship is
//! simulated in, how much of the ship's motion they feel (A-0018 #9: half), how a jolt is spread, what they keep of
//! the ship's speed when they leave, what they weigh on it, and the handover margins. Rows: `tuning_table/floating.rs`
//! (on the Water tab's "More" until slice F's Floating tab).
//!
//! **Slice C: density and buoyancy** (the fields below `aboard`): how a piece's mass comes from its materials, whether
//! water holds things up, how strongly it slows them, and whether a floating piece may settle into blocks.

use sa_net::{AboardFrame, DensityModel, FloatingModel, JumpOff};

/// M3's world settings. Saved with the world as part of [`Tuning`], so `#[serde(default)]` like it: a save from
/// before M3 loads with these defaults.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct FloatingTuning {
    /// Which rules floating things follow: Spike 1 (default) or ⚠ Spike 0 (everything M3 adds is off).
    pub model: FloatingModel,
    /// Slice B: walking aboard a ship (see [`AboardTuning`]).
    pub aboard: AboardTuning,
    /// Slice C (C1, GP-06): a piece's mass from every material's own density (default) or ⚠ one average (Spike 0).
    pub density_model: DensityModel,
    /// Slice C (C3): water holds things up (on, default); off = things sink through water as before M3.
    pub buoyancy: bool,
    /// Slice C (C3): how strongly water slows a piece moving or turning in it, × the calibrated rate (1.0 default,
    /// 0–5): a 2 × 2 planks block dropped into still water stops bobbing within 3 s at 1.0.
    pub water_drag: f64,
    /// Slice C (C4): ⚠ may a piece floating on water settle back into blocks (false, default: only on solid ground)?
    /// On: floating pieces freeze into the water as blocks once they rest.
    pub settle_afloat: bool,
    /// Slice D (D3): does the water in a ship's rooms weigh on it (on, default)? Off: it's still counted, but the ship
    /// doesn't list or sink from it.
    pub room_water_weight: bool,
    /// Slice D (D3): how long room water takes to run across a tilting room, seconds (0.3 default, 0–2): the lag of
    /// the water's "down" behind the ship's roll.
    pub slosh_lag_s: f64,
}

impl Default for FloatingTuning {
    fn default() -> Self {
        FloatingTuning {
            model: FloatingModel::Spike1,
            aboard: AboardTuning::default(),
            density_model: DensityModel::PerMaterial,
            buoyancy: true,
            water_drag: 1.0,
            settle_afloat: false,
            room_water_weight: true,
            slosh_lag_s: 0.3,
        }
    }
}

impl FloatingTuning {
    /// Is the Spike 1 floating model on (every M3 rule may run)?
    fn spike1(&self) -> bool {
        self.model == FloatingModel::Spike1
    }

    /// C1: is a piece's mass worked out per material (Spike 1 and the setting both say so)?
    pub fn per_material(&self) -> bool {
        self.spike1() && self.density_model == DensityModel::PerMaterial
    }

    /// C3: does water push up on pieces (Spike 1 and the setting both say so)?
    pub fn buoyancy_on(&self) -> bool {
        self.spike1() && self.buoyancy
    }

    /// D2: are ships' rooms kept (in the pieces' mask, holding room water)? Spike 1's floating.
    pub fn rooms_on(&self) -> bool {
        self.spike1()
    }
}

/// Walking aboard a ship (Spike 1 M3 slice B, plan G-0024 B2–B3). Every number here has a row in the settings table.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AboardTuning {
    /// Where a player standing on a ship is simulated: the ship's own frame (default) or ⚠ the world (Spike 0: the
    /// ship slides out from under you).
    pub frame: AboardFrame,
    /// How much of the ship's motion a player aboard feels, 0–100% (A-0018 #9: 50). 0 = the ship is a little world
    /// with its own "down"; 100 = exact (a roll pulls you along the deck, speeding up throws you back) ⚠.
    pub feel: f64,
    /// How long (s) a change of the ship's speed is spread over before you feel it (0 = at once ⚠). WHY: a ship can
    /// change speed in one tick (a scripted path, a hard landing: 300 px/s in 1/60 s is 20 g), which no footing
    /// could hold; spread over 0.25 s it's a push the feet's grip (1,800 px/s²) holds, and the whole change of speed
    /// still arrives (jump off and you fly on at the right speed).
    pub feel_smoothing_s: f64,
    /// What you keep of the ship's speed when you leave it: keep it (default), only its upward part, or nothing.
    pub jump_off: JumpOff,
    /// How heavy a player is on what they stand on: × 3.44 kg (their box full of water). 0 = weightless.
    pub player_weight: f64,
    /// How far (px) above a ship's top a jump still counts as aboard.
    pub air_reach_px: i64,
    /// How far (px) past a ship's side you step before you're back in the world (the handover's hysteresis).
    pub leave_margin_px: i64,
}

impl Default for AboardTuning {
    fn default() -> Self {
        AboardTuning {
            frame: AboardFrame::Ship,
            feel: 50.0,
            feel_smoothing_s: 0.25,
            jump_off: JumpOff::Keep,
            player_weight: 1.0,
            air_reach_px: 48,
            leave_margin_px: 4,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tuning::Tuning;
    use sa_net::{DebugCmd, FloatingCmd};

    /// Each floating setting goes in through `Tuning::apply` and reads back (slice A: the one key, `model`, both
    /// ways), and an action leaves the settings alone.
    #[test]
    fn every_floating_setting_round_trips_through_apply() {
        let mut t = Tuning::default();
        assert_eq!(t.floating.model, FloatingModel::Spike1, "the default");
        for m in [FloatingModel::Spike0, FloatingModel::Spike1] {
            t.apply(DebugCmd::Floating(FloatingCmd::Model(m)));
            assert_eq!(t.floating.model, m);
        }
        let before = t.floating;
        t.apply(DebugCmd::Floating(FloatingCmd::PutOnDeck {
            ship: 0,
            u: 1.0,
        }));
        assert_eq!(t.floating, before, "an action isn't a setting");
    }

    /// `Tuning` as RON (how presets and saves keep it) loads with and without the `floating` part: without it (a save
    /// or preset from before M3) it gets the defaults; with slice A's shape (no `aboard`), the model written and
    /// walking aboard's defaults; with all of it, the values written.
    #[test]
    fn tuning_ron_loads_with_and_without_floating() {
        let mut t = Tuning::default();
        t.floating.model = FloatingModel::Spike0;
        t.floating.aboard.feel = 100.0;
        let text = ron::to_string(&t).unwrap();
        let part = ",floating:(model:Spike0,aboard:(frame:Ship,feel:100.0,feel_smoothing_s:0.25,\
                    jump_off:Keep,player_weight:1.0,air_reach_px:48,leave_margin_px:4),\
                    density_model:PerMaterial,buoyancy:true,water_drag:1.0,settle_afloat:false,\
                    room_water_weight:true,slosh_lag_s:0.3)";
        assert!(text.contains(part), "{text}");
        let back: Tuning = ron::from_str(&text).unwrap();
        assert_eq!(back.floating, t.floating);
        // Slice B's saves: no slice C or D fields; they get their defaults.
        let slice_b = text.replace(
            ",density_model:PerMaterial,buoyancy:true,water_drag:1.0,settle_afloat:false,\
             room_water_weight:true,slosh_lag_s:0.3",
            "",
        );
        let back: Tuning = ron::from_str(&slice_b).unwrap();
        assert_eq!(back.floating, t.floating);
        // Slice A's saves: the model only.
        let slice_a = text.replace(part, ",floating:(model:Spike0)");
        let back: Tuning = ron::from_str(&slice_a).unwrap();
        assert_eq!(back.floating.model, FloatingModel::Spike0);
        assert_eq!(back.floating.aboard, AboardTuning::default());
        // Saves from before M3: nothing.
        let old = text.replace(part, "");
        assert!(
            !old.contains("floating"),
            "the old-save shape has no floating part"
        );
        let back: Tuning = ron::from_str(&old).unwrap();
        assert_eq!(back.floating, FloatingTuning::default());
    }
}
