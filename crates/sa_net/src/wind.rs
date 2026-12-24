//! # Wind commands (Spike 1 M4, slice 1)
//!
//! **What it's for.** The wind's settings are ordinary settings (`Debug(Set(key: "weather.force", …))`). What a setting
//! can't say is "put a box of blowing air HERE": that is a [`WindCmd`]. The game itself has no fans yet, so only test
//! scripts and agents send these; fan blocks will make the same kind of source later.
//!
//! ```text
//!   Debug(Wind(AddSource(x0: 4000.0, y0: 400.0, x1: 4080.0, y1: 600.0, vx: 0.0, vy: -300.0)))   a box blowing up
//!   Debug(Wind(ClearSources))                                                                   all of them gone
//!   Debug(Wind(SkipChange))                                              the weather is at once what it is turning into
//! ```

use serde::{Deserialize, Serialize};

/// A command about local winds (see the file header). New ones go at the end: their place is their number on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum WindCmd {
    /// A box of air (world pixels, y down) that blows on top of the weather, indoors too. Not saved with the world.
    AddSource {
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        /// The wind inside it (px/s; vy negative = up).
        vx: f64,
        vy: f64,
        /// How far in from the box's edge the wind reaches its full speed (px; 0 = full right up to the edge).
        #[serde(default)]
        edge_px: f64,
        /// How hard it runs, 0 to 1.
        #[serde(default = "full")]
        strength: f64,
    },
    /// Every local wind gone.
    ClearSources,
    /// Slice 4c: the change of weather going on now is over at once: the weather is what it was turning into, for
    /// everybody. Nothing changing = nothing happens. (The button under F5 > Wind's weather picker.)
    SkipChange,
}

/// A source runs at full strength unless a script says otherwise.
fn full() -> f64 {
    1.0
}
