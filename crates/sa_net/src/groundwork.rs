//! # Spike 1 M0 "Groundwork" settings the debug panel sends (plan G-0020)
//!
//! Two choices the server makes for everyone, so they travel as [`crate::DebugCmd`]s (the server stays the
//! authority, as for every F5 change):
//! - [`PlaceIntoLiquid`]: what placing a block into water does (it never deletes the water any more).
//! - [`FarChunks`]: how often chunks far from every player are simulated (the simulation zone, I-0075).

use serde::{Deserialize, Serialize};

/// What placing a block into a cell that holds liquid (water) does. Neither choice deletes liquid (before Spike 1 M0
/// the block simply overwrote it: placing stone in a pool lost 64 water pixels).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaceIntoLiquid {
    /// The liquid in the cell is pushed out to the nearest free spots (the same search a sinking piece uses), then
    /// the block is placed. If there's no room for all of it, the block isn't placed.
    #[default]
    PushAside,
    /// A block can only go where there's no liquid at all.
    Refused,
}

/// How often the falling-sand and water simulation steps chunks far from EVERY player (further than the zone
/// radius). Chunks near any player always step every tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FarChunks {
    /// Every tick, like near chunks (Spike 0: no zone at all).
    FullSpeed,
    /// Every second tick.
    Every2nd,
    /// Every fourth tick (default): far sand still falls and settles, at a quarter of the speed nobody is watching.
    #[default]
    Every4th,
    /// Not at all until a player comes near. ⚠ Sand can hang in mid-air until someone comes back.
    Asleep,
}

impl FarChunks {
    /// Every how many ticks a far chunk steps (None = never, while it stays far).
    pub fn every(self) -> Option<u64> {
        match self {
            FarChunks::FullSpeed => Some(1),
            FarChunks::Every2nd => Some(2),
            FarChunks::Every4th => Some(4),
            FarChunks::Asleep => None,
        }
    }

    /// The name used in settings files and the F5 panel.
    pub fn name(self) -> &'static str {
        match self {
            FarChunks::FullSpeed => "full speed",
            FarChunks::Every2nd => "every 2nd tick",
            FarChunks::Every4th => "every 4th tick",
            FarChunks::Asleep => "asleep",
        }
    }

    /// Every choice, in menu order.
    pub const ALL: [FarChunks; 4] = [
        FarChunks::FullSpeed,
        FarChunks::Every2nd,
        FarChunks::Every4th,
        FarChunks::Asleep,
    ];
}

impl PlaceIntoLiquid {
    /// The name used in settings files and the F5 panel.
    pub fn name(self) -> &'static str {
        match self {
            PlaceIntoLiquid::PushAside => "push aside",
            PlaceIntoLiquid::Refused => "refused",
        }
    }

    /// Every choice, in menu order.
    pub const ALL: [PlaceIntoLiquid; 2] = [PlaceIntoLiquid::PushAside, PlaceIntoLiquid::Refused];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn far_chunk_rates_and_names() {
        assert_eq!(FarChunks::default(), FarChunks::Every4th);
        let every: Vec<Option<u64>> = FarChunks::ALL.iter().map(|f| f.every()).collect();
        assert_eq!(every, vec![Some(1), Some(2), Some(4), None]);
        assert_eq!(PlaceIntoLiquid::default().name(), "push aside");
    }
}
