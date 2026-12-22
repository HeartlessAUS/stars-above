//! # The sky's world settings (Spike 1 bridge run 3, L5; plan G-0025)
//!
//! **What it's for.** Two rules about the sky are world settings (saved with the world, changed live from F5): what
//! holds blocks up in the sky (Hearty's Q-0029) and how fast loose sand falls up there. They live in one small
//! struct inside the server's [`Tuning`](crate::Tuning) (`tuning.sky`) and reach F5, saves, presets and scripts
//! through the settings table like every other world setting: their two rows are in `tuning_table/space.rs`, and
//! with no hand-placed widget they appear on the F5 **Space** tab under **More**.
//!
//! ```text
//!   sky.blocks_hold  ──► sky.rs `sky_line` / `holds_itself`: where support's band ends (above the edge of space
//!                        blocks hold themselves; with "anywhere" ⚠ there is no band and every sky block holds itself)
//!   sky.sand_gravity ──► sky/gravity.rs: one gravity number per sky chunk row for the sand simulation
//! ```
//!
//! **Adding a setting here takes 2 edits:** a field with its default (below) and a row in `tuning_table/space.rs`.
//! WHY its own struct rather than two more fields in `space`: the sky's rules are world rules (blocks, sand), not
//! flight rules, and M3's `floating` settings follow the same pattern.

use sa_net::{SkyBlocksHold, SkySandGravity};

/// The sky's world settings. Saved with the world as part of `Tuning`, so `#[serde(default)]` like it: a save from
/// before the bridge's run 3 loads with these defaults.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SkyTuning {
    /// What holds blocks up in the sky: above the edge of space they hold themselves and below it the normal crumble
    /// rule (default, Q-0029), or ⚠ anywhere in the sky (nothing above y = 0 ever crumbles).
    pub blocks_hold: SkyBlocksHold,
    /// How fast loose sand, water and crumbs fall in the sky: at the gravity where they are (default; slow high up,
    /// never below 0.05 g) or the planet's full gravity everywhere.
    pub sand_gravity: SkySandGravity,
    /// Fix run 10c (E-0062): chunk rows (64 px each) of air support's sky band is built with above the highest block
    /// in the sky, so something rising through the sky rebuilds the support grid once every few rows instead of at
    /// every row (each rebuild was ~20 ms). Changes no answer (`sa_sim` `support/band.rs`). Appended last, so older
    /// saved tunings load with the default. The server copies it into the support numbers every tick.
    pub band_headroom_rows: u32,
}

impl Default for SkyTuning {
    fn default() -> Self {
        SkyTuning {
            blocks_hold: SkyBlocksHold::default(),
            sand_gravity: SkySandGravity::default(),
            band_headroom_rows: sa_sim::BAND_HEADROOM_ROWS,
        }
    }
}
