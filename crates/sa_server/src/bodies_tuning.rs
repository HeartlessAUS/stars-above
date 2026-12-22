//! # "One kind of body" settings (plan G-0045, idea I-0154; slice 1)
//!
//! **What it's for.** Hearty asked why ships and falling pieces are different systems. They already share one
//! physics body; what differs is what a body may DO beyond falling: have rooms that hold air and flood, be walked
//! aboard in its own frame, be dug into. Today only things made as ships may. Plan G-0045 moves each of those
//! decisions to "what the body is" (does it enclose space? is it big enough?), one setting at a time. These are those
//! settings; `crumble/caps.rs` is the one place that reads them.
//!
//! ```text
//!   bodies.model ──today──► every rule below reads "ships only" (the old answers, for comparing; nothing is changed)
//!        └──by shape──► bodies.rooms / bodies.aboard / bodies.dig as chosen ──► crumble/caps.rs BodyCaps::decide
//! ```
//!
//! **Slice 1 (this build) changes nothing:** every choice still gives today's answer ("made as a ship"), because the
//! shape tests that make "any enclosed body" or "big bodies" different arrive in slices 2-4. The settings exist now
//! so their bytes in saves and on the wire are settled once, and so `--body-model today` can already be proven to
//! give main's exact fingerprints. Help texts say which slice brings each one to life.
//!
//! Saved with the world as part of `Tuning` (appended last before the unsaved `planet`), so `#[serde(default)]`: an
//! older save loads with these defaults.

use sa_net::Choices;
use serde::{Deserialize, Serialize};

/// Which rules decide what a body may do (setting `bodies.model`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BodyModel {
    /// What a body is decides (its shape and size; the choices below). In slice 1 this still gives today's answers.
    #[default]
    ByShape,
    /// ⚠ Exactly as before plan G-0045: only things made as ships get rooms, walking aboard and digging. Overrides the
    /// choices below without changing them, so switching back restores them.
    Today,
}

/// Which bodies have rooms that hold air and can flood (setting `bodies.rooms`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoomsRule {
    /// Any body that encloses a pocket big enough (slice 2 adds the shape test; until then: ships only).
    #[default]
    AnyEnclosed,
    /// Only things made as ships (as before).
    ShipsOnly,
}

/// Which bodies you walk on in their own frame (setting `bodies.aboard`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AboardRule {
    /// Any body at least `min_size_blocks` each way (slice 3 adds the size test; until then: ships only).
    #[default]
    BigBodies,
    /// Only things made as ships (as before).
    ShipsOnly,
}

/// Which bodies you can dig into (setting `bodies.dig`; `floating.ships_diggable` stays the master on/off).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DigRule {
    /// Every body that isn't frozen by a safety net (slice 4; until then: ships only).
    #[default]
    EveryBody,
    /// Only things made as ships (as before).
    ShipsOnly,
}

/// What a resting body holding room water does (setting `bodies.wet_settle`; slice 2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WetSettle {
    /// It settles into blocks and its water is written into the world where it was (nothing lost).
    #[default]
    WithWater,
    /// ⚠ It stays a body while it holds water (a sunk wreck never settles and keeps a piece slot).
    StayBody,
}

impl Choices for BodyModel {
    const CHOICES: &'static [Self] = &[BodyModel::ByShape, BodyModel::Today];
    fn label(self) -> &'static str {
        match self {
            BodyModel::ByShape => "by shape",
            BodyModel::Today => "today (ships only)",
        }
    }
}

impl Choices for RoomsRule {
    const CHOICES: &'static [Self] = &[RoomsRule::AnyEnclosed, RoomsRule::ShipsOnly];
    fn label(self) -> &'static str {
        match self {
            RoomsRule::AnyEnclosed => "any enclosed body",
            RoomsRule::ShipsOnly => "ships only",
        }
    }
}

impl Choices for AboardRule {
    const CHOICES: &'static [Self] = &[AboardRule::BigBodies, AboardRule::ShipsOnly];
    fn label(self) -> &'static str {
        match self {
            AboardRule::BigBodies => "big bodies",
            AboardRule::ShipsOnly => "ships only",
        }
    }
}

impl Choices for DigRule {
    const CHOICES: &'static [Self] = &[DigRule::EveryBody, DigRule::ShipsOnly];
    fn label(self) -> &'static str {
        match self {
            DigRule::EveryBody => "every body",
            DigRule::ShipsOnly => "ships only",
        }
    }
}

impl Choices for WetSettle {
    const CHOICES: &'static [Self] = &[WetSettle::WithWater, WetSettle::StayBody];
    fn label(self) -> &'static str {
        match self {
            WetSettle::WithWater => "settle with its water",
            WetSettle::StayBody => "stay a body while wet",
        }
    }
}

/// The "one kind of body" settings (see the file header). Every number's range is in its row
/// (`tuning_table/bodies.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BodiesTuning {
    /// By shape (default) or ⚠ today (ships only, exactly as before).
    pub model: BodyModel,
    /// Which bodies have rooms.
    pub rooms: RoomsRule,
    /// Which bodies you walk aboard in their own frame.
    pub aboard: AboardRule,
    /// Which bodies you can dig into.
    pub dig: DigRule,
    /// The smallest body (blocks each way) that can have rooms or be walked aboard (default 2; 1 to 8).
    pub min_size_blocks: u32,
    /// A pocket smaller than this (px) isn't a room (default 64 = one block; 16 to 512).
    pub room_min_px: u32,
    /// Bodies whose picture (w × h, px) is bigger than this don't get rooms found; ships made from layouts always do
    /// (default 12,000; 2,000 to 65,536). WHY: finding rooms in a 256 × 256 px body took 13 ms (plan G-0045).
    pub rooms_max_area_px: u32,
    /// How many new bodies get their rooms found each tick (default 1; 1 to 8); the rest wait their turn.
    pub room_builds_per_tick: u32,
    /// What a resting body holding room water does.
    pub wet_settle: WetSettle,
}

impl Default for BodiesTuning {
    fn default() -> Self {
        BodiesTuning {
            model: BodyModel::ByShape,
            rooms: RoomsRule::AnyEnclosed,
            aboard: AboardRule::BigBodies,
            dig: DigRule::EveryBody,
            min_size_blocks: 2,
            room_min_px: 64,
            rooms_max_area_px: 12_000,
            room_builds_per_tick: 1,
            wet_settle: WetSettle::WithWater,
        }
    }
}

impl BodiesTuning {
    /// The rules in force: as chosen, or (`model` = today) "ships only" for each, without changing the choices
    /// themselves (so switching back to "by shape" restores them; the `floating.model` pattern).
    pub fn in_force(&self) -> BodiesTuning {
        match self.model {
            BodyModel::ByShape => *self,
            BodyModel::Today => BodiesTuning {
                rooms: RoomsRule::ShipsOnly,
                aboard: AboardRule::ShipsOnly,
                dig: DigRule::ShipsOnly,
                // WHY "stay a body": before G-0045 only ships held room water, and ships never settle.
                wet_settle: WetSettle::StayBody,
                ..*self
            },
        }
    }
}
