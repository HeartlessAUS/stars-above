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
        // M3 run 6a (E-0021): appended after `look.ship_gaps` (a settings file is read by key, so older files load).
        SettingDef {
            key: "look.air_pocket_px",
            category: "Look",
            label: "Air pockets beside floating things (px)",
            help: "After a sudden move (a boat tipping, a crate falling fast into water) the water takes a moment to flow back into the space a hull has just left, which showed as a dark sliver. With gaps 'filled', air reached from the water under the waterline, within this many px of a floating thing, is drawn as water. 0 = drawn as the world has it (the dark sliver).",
            default: Value::Int(8),
            range: Some((0.0, 32.0)),
            choices: &[],
            risk: Some(
                "High: a real air gap near a floating thing (a dug tunnel under the water) may look like water for a moment.",
            ),
        },
        // Fix run 10b (E-0048, E-0055, E-0060, E-0062..64): appended after `look.air_pocket_px`.
        SettingDef {
            key: "dev.uneven_frames_rule",
            category: "Developer",
            label: "Stutter rule",
            help: "How the window decides a second of frames was uneven (the gameplay log's note and the stutter auto-report). missed_refreshes: more than 'Stutter: missed refreshes per s' screen refreshes showed no new picture (what you see as a hitch). spread: the old rule, the slowest frame start minus the quickest over 'note uneven frames over (ms)'.",
            default: Value::Choice("missed_refreshes".into()),
            range: None,
            choices: &["missed_refreshes", "spread"],
            risk: Some(
                "spread reports stutter on a steady screen whenever about one frame in a hundred is slow (V-sync's queue hides it): most harbour auto-reports were this.",
            ),
        },
        SettingDef {
            key: "dev.uneven_frames_missed",
            category: "Developer",
            label: "Stutter: missed refreshes per s",
            help: "With the missed_refreshes stutter rule: a second counts as uneven when more than this many screen refreshes showed no new picture (3 on a 144 Hz screen = 2%). The refresh is guessed from the steadiest second so far.",
            default: Value::Int(3),
            range: Some((1.0, 60.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "graphics.turn_threads",
            category: "Graphics",
            label: "Threads turning ship pictures",
            help: "With a pixel style that turns pictures itself (look.rotation = rotsprite), a bobbing or flooding boat needs a new turned picture almost every tick. This many processor threads share the work (the picture is exactly the same). 1 = the window's own thread only, as before.",
            default: Value::Int(4),
            range: Some((1.0, 16.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "graphics.turn_async",
            category: "Graphics",
            label: "Turn ship pictures off the window's thread",
            help: "With a pixel style that turns pictures itself (look.rotation = rotsprite), a new turned picture is made on a helper thread while the window keeps drawing: the ship's newest ready picture is shown at its current place and angle for a frame or two until the new one is ready (the same pixels either way). Off: the window waits for every turn, as before.",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: Some(
                "off makes the window wait for each turn: a bobbing or flooding boat in the RotSprite look then makes frames late (stutter).",
            ),
        },
        // Fix run 12 (E-0048/E-0055): appended after `graphics.turn_async`.
        SettingDef {
            key: "graphics.quick_pockets",
            category: "Graphics",
            label: "Quick air pockets",
            help: "Air pockets beside floating things (look.air_pocket_px) are worked out again only when the water near the thing, its place or its waterline changed, with a quicker search, and drawn from the same picture on the graphics card: exactly the same pixels. Off: worked out from scratch into a new picture every tick, as before.",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: Some(
                "off is slower: in the harbour, remaking the pockets of three or four boats took up to ~7 ms of a tick frame (late frames, stutter).",
            ),
        },
        SettingDef {
            key: "graphics.reuse_piece_pictures",
            category: "Graphics",
            label: "Reuse piece pictures",
            help: "When a piece's pixels or its room water change (a boat being dug, a hold flooding), its new picture is written into the picture it already has on the graphics card instead of a new one, and turned copies (look.rotation pixel styles) reuse the graphics-card pictures of older turned copies: exactly the same pixels. Off: a new picture each time, as before.",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: Some(
                "off is slower: each new picture on the graphics card held the window up ~5-7 ms in the harbour (late frames, stutter).",
            ),
        },
        // Fix run 15 (E-0085/E-0086): appended last.
        SettingDef {
            key: "look.swim_gap",
            category: "Look",
            label: "Water round a swimmer",
            help: "In water your body pushes the water out of its space, and you're drawn smoothly between the game's ticks, up to a tick behind that space: falling fast or walking under water showed a sliver of air at your feet or front. On: that air is drawn as the water round it (only where there's water both sides, so the air above the surface stays air). Off: drawn as the world has it, as before fix run 15.",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: None,
        },
        // Fix run 15 (E-0083): appended last.
        SettingDef {
            key: "dev.refresh_guess_steady_pct",
            category: "Developer",
            label: "Stutter: steady second (%)",
            help: "The stutter rule guesses your screen's refresh from the steadiest second of frames so far. Only a second whose average frame is within this many percent of its middle frame counts (3). 0 = every second counts, as before fix run 15: after a hitch the catch-up frames run back-to-back, the guess came out too short, and smooth 144 fps play was reported as stutter (5 'missed' refreshes a second).",
            default: Value::Float(3.0),
            range: Some((0.0, 50.0)),
            choices: &[],
            risk: Some(
                "0: one hitch can make every smooth second after it count as stutter (false auto-reports).",
            ),
        },
        // Fix run 22: appended last.
        SettingDef {
            key: "look.sand_gap",
            category: "Look",
            label: "Sand up to a fast hull",
            help: "Ships are drawn smoothly between the game's ticks, up to a tick behind the ground they have already pushed away: ploughing through sand at 400 px/s showed about 7 px of air ahead of the hull, as if something invisible did the pushing. On: the grains a fast ship or block has just cleared are drawn until it is drawn over them. Off: drawn as the world has it, as before.",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: None,
        },
    ]
}
