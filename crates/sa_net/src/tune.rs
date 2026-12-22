//! # One setting's value, and the choice lists (Spike 1 bridge, plan G-0025 T1–T2)
//!
//! **What it's for.** The bridge puts every world setting (the ~143 F5 numbers and switches) into ONE table on the
//! server (`sa_server` `tuning_table.rs`). A setting is named by its key (its path in the tuning's RON, e.g.
//! `"space.air_drag"`) and changed with ONE command, `DebugCmd::Set { key, value }`, whose value is a [`TuneValue`].
//! This crate has no dependencies besides serde and postcard, so it can't borrow `sa_settings::Value`; the client
//! converts between the two where your `settings.ron` seeds a world setting.
//!
//! ```text
//!   F5 widget / script Debug(Set(key: "space.air_drag", value: Float(2.0))) ──► server: Tuning::set_key
//!   choice enums (GravityFade, WavesPreset…) ──Choices──► their options in menu order, F5 words, RON names
//! ```
//!
//! A choice travels as its RON name (the variant's name, `Choice("NeverFades")`), the same word saves, presets and
//! scripts already use, so a setting is named the same way everywhere.

use crate::{
    AboardFrame, ChunkEncoding, CurrentPush, DensityModel, DragOn, ExitRule, FarChunks,
    FloatingModel, GravityFade, GuestSpawn, JoinMode, JumpOff, LevellingSpeed, LostToSpace,
    MiningMode, MiningOrder, PlaceIntoLiquid, ReentryHeat, SeatExit, SidewaysPush, SplashAmount,
    SubstepsFrom, ThrustReference, WaterModel, WavesPreset,
};
use serde::{Deserialize, Serialize};
use std::fmt::Debug;

/// One setting's value in `DebugCmd::Set`. Which kind a key takes is the server table's business: a wrong kind is
/// refused with the reason (never guessed).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TuneValue {
    /// A switch.
    Bool(bool),
    /// A whole number (also for the unsigned fields: the table clamps it into the field's range first).
    Int(i64),
    /// A number with a fractional part.
    Float(f64),
    /// One option of a choice, by its RON name (the variant's name, e.g. `"NeverFades"`).
    Choice(String),
}

/// A choice setting's options (`GravityFade`, `WavesPreset`…): every option in the order menus list them, the words
/// the F5 panel shows, and the name RON uses. Implemented here for every choice in the server's tuning.
pub trait Choices: Copy + PartialEq + Debug + 'static {
    /// Every option, in menu order.
    const CHOICES: &'static [Self];
    /// The option's words in the F5 panel.
    fn label(self) -> &'static str;
    /// The option's name in RON (saves, presets, scripts, `Set`): its variant's name, which is its Debug text.
    fn ron_name(self) -> String {
        format!("{self:?}")
    }
}

/// `impl Choices` for an enum that already has `ALL` (menu order) and `name()` (its F5 words).
macro_rules! choices_from_all_and_name {
    ($($t:ty),* $(,)?) => {$(
        impl Choices for $t {
            const CHOICES: &'static [Self] = &<$t>::ALL;
            fn label(self) -> &'static str {
                self.name()
            }
        }
    )*};
}

choices_from_all_and_name!(
    PlaceIntoLiquid,
    FarChunks,
    WaterModel,
    LevellingSpeed,
    WavesPreset,
    CurrentPush,
    GravityFade,
    SidewaysPush,
    DragOn,
    ReentryHeat,
    ThrustReference,
    ExitRule,
    LostToSpace,
    SubstepsFrom,
);

/// `impl Choices` from a list of (option, F5 words), in menu order (for enums with no `ALL`/`name()` of their own;
/// the words are the ones the F5 panel showed before the table).
macro_rules! choices_from_list {
    ($t:ty: $($v:path => $label:expr),* $(,)?) => {
        impl Choices for $t {
            const CHOICES: &'static [Self] = &[$($v),*];
            fn label(self) -> &'static str {
                match self { $($v => $label,)* }
            }
        }
    };
}

choices_from_list!(MiningMode:
    MiningMode::Block => "Block (takes time)",
    MiningMode::Circle => "Circle (instant, old)",
);
choices_from_list!(MiningOrder:
    MiningOrder::FromAir => "Nearest air first",
    MiningOrder::FromCentre => "From the centre",
    MiningOrder::FromCursor => "From the cursor",
);
choices_from_list!(ChunkEncoding:
    ChunkEncoding::SmallerOf => "smaller of whole / XOR",
    ChunkEncoding::WholeOnly => "whole only",
);
choices_from_list!(JoinMode:
    JoinMode::Rebuild => "rebuild, then changes",
    JoinMode::StreamAll => "stream every chunk (slower)",
);
choices_from_list!(GuestSpawn:
    GuestSpawn::NextToHost => "next to the host",
    GuestSpawn::ScenarioStart => "at the start",
);
choices_from_list!(SplashAmount:
    SplashAmount::Off => "off",
    SplashAmount::Low => "low (25%)",
    SplashAmount::Medium => "medium (50%)",
    SplashAmount::High => "high (100%) (!) traffic",
);
choices_from_list!(FloatingModel:
    FloatingModel::Spike1 => "Spike 1",
    FloatingModel::Spike0 => "Spike 0 (!)",
);
// Spike 1 M3 slice B: walking aboard (`floating.rs`).
choices_from_list!(AboardFrame:
    AboardFrame::Ship => "the ship's own frame",
    AboardFrame::World => "the world (Spike 0) (!)",
);
choices_from_all_and_name!(JumpOff);
// Spike 1 M3 run 3 (slice C): how a piece's mass comes from its pixels (`floating.rs`).
choices_from_all_and_name!(DensityModel);
// Fix run 3 (I-0144): where E out of a seat puts you (`floating.rs`).
choices_from_all_and_name!(SeatExit);
// Gravity everywhere S1 (G-0049): real or arcade floating (`floating.rs`).
choices_from_all_and_name!(crate::FloatGravityModel);

#[cfg(test)]
mod tests {
    use super::*;

    /// Every option of a choice is listed exactly once, so a menu (and a `Set` by name) can reach all of them.
    fn each_option_once<C: Choices>(all_variants: &[C]) {
        assert_eq!(C::CHOICES.len(), all_variants.len(), "{:?}", C::CHOICES);
        for v in all_variants {
            let n = C::CHOICES.iter().filter(|c| *c == v).count();
            assert_eq!(n, 1, "{v:?}");
            assert!(!v.label().is_empty());
        }
    }

    #[test]
    fn every_choice_lists_each_option_once_with_words() {
        each_option_once(&[MiningMode::Block, MiningMode::Circle]);
        each_option_once(&[
            MiningOrder::FromAir,
            MiningOrder::FromCentre,
            MiningOrder::FromCursor,
        ]);
        each_option_once(&[ChunkEncoding::WholeOnly, ChunkEncoding::SmallerOf]);
        each_option_once(&[JoinMode::Rebuild, JoinMode::StreamAll]);
        each_option_once(&[GuestSpawn::NextToHost, GuestSpawn::ScenarioStart]);
        each_option_once(&[
            SplashAmount::Off,
            SplashAmount::Low,
            SplashAmount::Medium,
            SplashAmount::High,
        ]);
        each_option_once(&FloatingModel::ALL);
        each_option_once(&AboardFrame::ALL);
        each_option_once(&JumpOff::ALL);
        each_option_once(&DensityModel::ALL);
        each_option_once(&SeatExit::ALL);
        each_option_once(&GravityFade::ALL);
        assert_eq!(GravityFade::NeverFades.ron_name(), "NeverFades");
    }

    /// `Set` travels as postcard bytes like every other command and comes back the same.
    #[test]
    fn a_set_command_round_trips_as_bytes() {
        for value in [
            TuneValue::Bool(true),
            TuneValue::Int(-3),
            TuneValue::Float(2.5),
            TuneValue::Choice("NeverFades".into()),
        ] {
            let msg = crate::ClientMsg::Debug(crate::DebugCmd::Set {
                key: "space.air_drag".into(),
                value,
            });
            let bytes = crate::codec::to_bytes(&msg);
            assert_eq!(
                crate::codec::from_bytes::<crate::ClientMsg>(&bytes).unwrap(),
                msg
            );
        }
    }
}
