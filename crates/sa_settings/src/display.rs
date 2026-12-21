//! # Display settings: frame pacing (fix run 4, plan G-0034, issue E-0014)
//!
//! Category **Display** (beside `display.vsync`, which lives in `lib.rs`). Hearty's report E-0014: in the sea scene
//! the fps "skyrockets past 144" and frames stutter while physics runs. These settings are the fixes, each one a
//! choice rather than a fixed number (Hearty's options rule), shown on the F5 **Look** tab under "Frame pacing":
//! - `display.max_fps`: a frame cap the game keeps itself, for drivers that ignore the V-sync request;
//! - `display.smooth_frames`: an even game clock (the average of the last few frame times), so a slow frame followed
//!   by a quick one doesn't make moving things jump;
//! - `display.spread_pictures`: frames that run a world tick leave most chunk-picture redrawing to the frames between
//!   ticks (the sea's tick frames were the slow ones);
//! - `dev.uneven_frames_ms` (category Developer): when the gameplay log notes "uneven frames", so an F9 report shows
//!   stutter next time (bug reporting is a living feature);
//! - `look.ship_gaps` (category Look, E-0011): ships' rooms drawn with a dark backdrop and the world's own view of a
//!   floating piece drawn under its picture, so no sky shows between a hull and the water.
//!
//! All of fix run 4's new settings live in this file (appended after every older group), so a merge beside other
//! runs that append settings elsewhere touches one chain line.
//!
//! Window settings only: they change how THIS window times its frames, never the world, the server or a save, so
//! every harness fingerprint stays the same. The maths is `sa_client` `frame_pacing.rs`.

use crate::{SettingDef, Value};

/// The frame-pacing settings (chained into [`crate::spike0_defs`], after every older group: append only).
pub(crate) fn display_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "display.max_fps",
            category: "Display",
            label: "Frame cap (fps, 0 = none)",
            help: "The most frames a second the game draws; 0 = no cap of its own (V-sync still applies). Set it to your monitor's refresh rate (e.g. 144) if F3's fps goes above it with V-sync on: some graphics drivers ignore a game's V-sync request.",
            default: Value::Int(0),
            range: Some((0.0, 1000.0)),
            choices: &[],
            risk: Some(
                "A cap below your monitor's refresh rate makes movement less smooth; with V-sync off the picture can still tear.",
            ),
        },
        SettingDef {
            key: "display.smooth_frames",
            category: "Display",
            label: "Even game clock (frames averaged, 0 = off)",
            help: "Moves the game clock by the average of the last few frame times instead of each frame's own time, so movement stays even when one frame is slow and the next is quick (as when the water simulation runs). 0 = off: each frame's own time. The world still runs exactly 60 ticks a second.",
            default: Value::Int(8),
            range: Some((0.0, 60.0)),
            choices: &[],
            risk: Some(
                "High values react late to a real slow-down: the game then plays slightly slow and catches up over that many frames.",
            ),
        },
        SettingDef {
            key: "display.spread_pictures",
            category: "Display",
            label: "Redraw water and sand between ticks",
            help: "On a screen faster than 60 Hz most frames run no world tick. With this on, a frame that runs a tick redraws only a few changed chunk pictures and the frames between ticks redraw the rest, so a busy tick (the sea's water) doesn't make its frame late. Off: every frame redraws up to the full picture budget, as before.",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "dev.uneven_frames_ms",
            category: "Developer",
            label: "Gameplay log: note uneven frames over (ms)",
            help: "Once a second the window checks how far its frame times spread (the slowest 1% minus the fastest 1%, in ms). Over this, the gameplay log notes 'uneven frames' with the numbers (at most every 10 s), so a bug report shows stutter. 0 = never.",
            default: Value::Float(8.0),
            range: Some((0.0, 100.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "look.ship_gaps",
            category: "Look",
            label: "Gaps between ships and water",
            help: "filled: a ship's holds and cabin are drawn with a dark backdrop, and under anything floating the window draws the pixels the world itself counts as it, so no sky or cave colour shows between a hull and the water (E-0011). see_through: as before, the world behind shows through the rooms and at the hull's edges.",
            default: Value::Choice("filled".into()),
            range: None,
            choices: &["filled", "see_through"],
            risk: None,
        },
    ]
}
