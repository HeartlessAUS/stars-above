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

use sa_net::FloatingModel;

/// M3's world settings. Saved with the world as part of [`Tuning`], so `#[serde(default)]` like it: a save from
/// before M3 loads with these defaults.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct FloatingTuning {
    /// Which rules floating things follow: Spike 1 (default) or ⚠ Spike 0 (everything M3 adds is off).
    pub model: FloatingModel,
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
    /// or preset from before M3) it gets the defaults; with it, the value written.
    #[test]
    fn tuning_ron_loads_with_and_without_floating() {
        let mut t = Tuning::default();
        t.floating.model = FloatingModel::Spike0;
        let text = ron::to_string(&t).unwrap();
        assert!(text.contains("floating:(model:Spike0)"), "{text}");
        let back: Tuning = ron::from_str(&text).unwrap();
        assert_eq!(back.floating.model, FloatingModel::Spike0);
        let old = text.replace(",floating:(model:Spike0)", "");
        assert!(
            !old.contains("floating"),
            "the old-save shape has no floating part"
        );
        let back: Tuning = ron::from_str(&old).unwrap();
        assert_eq!(back.floating, FloatingTuning::default());
    }
}
