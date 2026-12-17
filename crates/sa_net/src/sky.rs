//! # The sky's two world settings (Spike 1 bridge run 3, L5; plan G-0025)
//!
//! **What it's for.** Since the bridge the sky above the planet strip is real world (Hearty's Q-0022): you can build
//! up there, pour sand on a platform in orbit and leave wreckage. Two rules about it are world settings, saved with
//! the world in `Tuning.sky` (`sa_server`'s `sky_tuning.rs`) and changed through the settings table like any other
//! (`DebugCmd::Set { key: "sky.blocks_hold", value: Choice("Anywhere") }`; F5 Space tab, under "More"):
//!
//! ```text
//!   sky.blocks_hold    above the edge of space (default, Hearty's Q-0029) · anywhere in the sky ⚠
//!   sky.sand_gravity   where it is (default: slow high up) · the planet's (full gravity everywhere)
//! ```
//!
//! This file holds only the two choice types (the wire knows them by position, so they are frozen in
//! `tests/enum_order.txt`: append, never reorder).

use crate::tune::Choices;
use serde::{Deserialize, Serialize};

/// What holds blocks up in the sky (`sky.blocks_hold`; Hearty's Q-0029, default option 1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkyBlocksHold {
    /// Above the edge of space blocks stay where you leave them (in orbit, like asteroids); below it, in the air over
    /// the planet, the normal crumble rule (an unsupported shelf breaks off and falls). Default.
    #[default]
    AboveEdgeOfSpace,
    /// ⚠ Anywhere in the sky: blocks float in the air over the planet too, and nothing above the old top edge (y = 0)
    /// ever crumbles. Cheaper (no support band), but surprising.
    Anywhere,
}

/// How fast loose sand, water and crumbs fall in the sky (`sky.sand_gravity`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkySandGravity {
    /// At the gravity where they are (default): full gravity up to the hold height, less above it, so sand poured on
    /// a platform in orbit drifts down slowly. Never below 0.05 g.
    #[default]
    WhereItIs,
    /// The planet's full gravity everywhere, however high.
    Planets,
}

impl Choices for SkyBlocksHold {
    const CHOICES: &'static [Self] = &[SkyBlocksHold::AboveEdgeOfSpace, SkyBlocksHold::Anywhere];
    fn label(self) -> &'static str {
        match self {
            SkyBlocksHold::AboveEdgeOfSpace => "above the edge of space",
            SkyBlocksHold::Anywhere => "anywhere in the sky (!)",
        }
    }
}

impl Choices for SkySandGravity {
    const CHOICES: &'static [Self] = &[SkySandGravity::WhereItIs, SkySandGravity::Planets];
    fn label(self) -> &'static str {
        match self {
            SkySandGravity::WhereItIs => "where it is",
            SkySandGravity::Planets => "the planet's",
        }
    }
}
