//! # Spike 1 M0 "Groundwork" settings (plan G-0020)
//!
//! **What it's for.** The choices Spike 1's first milestone adds (Hearty's rule: options for everything, ⚠ on the
//! ones that can surprise). Three decide what the world does, so the game sends them to the server as F5 commands
//! when a world starts (`apps/mq_client/src/groundwork.rs`), and the F5 Groundwork tab can change them live; two are
//! about this window only.
//!
//! ```text
//!  editing.place_into_liquid          push aside | refused            ──► DebugCmd::PlaceIntoLiquid  (server)
//!  performance.zone_radius   (exists) 1–16 render tiles, default 4    ──► DebugCmd::ZoneRadius       (server)
//!  performance.far_chunks             every 4th tick | …              ──► DebugCmd::FarChunks        (server)
//!  graphics.chunk_pictures_per_frame  4–256, default 32               ──► world_view.rs picture queue (this window)
//!  debug.conservation_check           off | F3 warning                ──► the F3 overlay (this window)
//! ```
//!
//! WHY 32 pictures a frame by default (measured 17 Dec 2026, RTX 4090 / i9-14900KS, `speed-sandstorm`, V-sync off,
//! the heavy first second = frames 10–74): one chunk picture costs about 55 µs here; the storm wants about 61 a frame
//! (96 at most). With no budget the worst frame was 11.3 ms (3.3 ms of it pictures); 64 a frame barely bites (10.3 ms);
//! 32 a frame: worst 8.4 ms, pictures capped near 2 ms, and the backlog (87 chunks at most) is drawn within half a
//! second (no chunk waits more than 30 frames). On a slower PC the same budget saves proportionally more.
//!
//! WHY `performance.zone_radius` stays in render tiles (512 px = 8 chunks), not "4 chunks" as the plan's table says:
//! the setting already existed in tiles, so saved settings keep their meaning, and 4 chunks (256 px) would be smaller
//! than the screen: sand you can see would slow down.

use crate::{SettingDef, Value};

/// The Spike 1 M0 settings (the zone radius is in `spike0_defs`, where it always was).
pub fn groundwork_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "editing.place_into_liquid",
            category: "Editing",
            label: "Placing a block into water",
            help: "What happens when you place a block where there's water. push aside: the water moves to the nearest free spots, then the block goes in (no room for all of it: no block). refused: blocks only go where there's no water. Neither deletes water.",
            default: Value::Choice("push aside".into()),
            range: None,
            choices: &["push aside", "refused"],
            risk: None,
        },
        SettingDef {
            key: "performance.far_chunks",
            category: "Performance",
            label: "Sand and water far from everyone",
            help: "How often falling sand and flowing water are worked out outside every player's simulation zone. Nearer than the zone size they always move every tick. every 4th tick saves the most work while far sand still settles; full speed is how Spike 0 worked.",
            default: Value::Choice("every 4th tick".into()),
            range: None,
            choices: &["full speed", "every 2nd tick", "every 4th tick", "asleep"],
            risk: Some(
                "asleep: sand and water far from everyone stop moving until someone comes near, so sand can hang in mid-air until then.",
            ),
        },
        SettingDef {
            key: "graphics.chunk_pictures_per_frame",
            category: "Graphics",
            label: "Pictures redrawn per frame",
            help: "The most 64 × 64 pieces of the world's picture redrawn in one frame after sand, water or digging changed them; nearest first, and none waits more than half a second. Lower keeps big sand falls smooth; higher keeps far-off changes up to date sooner.",
            default: Value::Int(32),
            range: Some((4.0, 256.0)),
            choices: &[],
            risk: Some(
                "Low values: far-off parts of the picture can lag a moment behind during a big fall.",
            ),
        },
        SettingDef {
            key: "debug.conservation_check",
            category: "Debug",
            label: "Check nothing is made or lost",
            help: "F3 warning: the F3 overlay checks every material's total against what the tools did, and every 10 seconds also counts every pixel, and turns red if anything was made or lost by mistake. The test scripts always check.",
            default: Value::Choice("off".into()),
            range: None,
            choices: &["off", "F3 warning"],
            risk: None,
        },
    ]
}
