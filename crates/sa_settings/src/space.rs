//! # Spike 1 M1 space settings (plan G-0022, run 2)
//!
//! **What it's for.** The choices about flying to space that are YOURS to make (Hearty's rule: options for
//! everything, ⚠ on the ones that can surprise). The `space.*` ones decide what the world does, so the game sends them
//! to the server as F5 commands when a world starts (`apps/mq_client/src/space_settings.rs`), like the water ones; the
//! F5 Space tab changes them live, with every number besides. The `camera.*` ones are only your window's view.
//!
//! ```text
//!  space.lost_to_space         driftmail (to outbox/) | keep frozen at the line   ──► DebugCmd::Space(LostToSpace)
//!  space.drag_on               ships only | every piece                           ──► DebugCmd::Space(DragOn)
//!  space.reentry_heat          glow + gauge | off                                 ──► DebugCmd::Space(ReentryHeat)
//!  space.exit_rule             below the edge of space | inside the world only    ──► DebugCmd::Space(ExitRule)
//!  space.substeps_from         pieces that can hit something | fastest anywhere   ──► DebugCmd::Space(SubstepsFrom)
//!  camera.zoom_follows_height  on | off                                           ──► the camera (this window)
//!  camera.space_zoom_min       1/4 | 1/2 | 1                                      ──► the camera (this window)
//!  camera.zoom_smoothing, camera.zoom_out_on_foot / _in_ship / _in_space (flight track, G-0027 B: the zoom's glide
//!  time and how far the wheel may zoom out in each place)                         ──► the camera (this window)
//!  graphics.planet_view, graphics.edge_of_space_line, graphics.trajectory_line, graphics.trajectory_seconds,
//!  hud.flight_numbers          (run 3, slice D)                                   ──► what this window draws
//! ```
//!
//! The choice words are the server's own names (`sa_net` `space.rs` `name()`), checked by a test in
//! `space_settings.rs`, so a renamed choice can't silently fall back to the default.

use crate::{SettingDef, Value};

/// The furthest-out zoom steps "zoom follows height" may reach (screen pixels per world pixel, as words).
pub const SPACE_ZOOM_MINS: &[&str] = &["1/4", "1/2", "1"];

/// Flight track (G-0027 B.5): the furthest-out steps the WHEEL may reach on foot, in a ship and in space (screen
/// pixels per world pixel, as words; `sa_client` `camera::zoom_limit_index` reads them).
pub const ZOOM_LIMITS: &[&str] = &["1/4", "1/2", "1", "2", "3"];

/// The Spike 1 M1 space settings.
pub fn space_defs() -> Vec<SettingDef> {
    let mut defs = world_defs();
    defs.extend(camera_defs());
    defs.extend(view_defs());
    defs
}

/// Run 3 (slice D): what the window draws when you fly high (this window only; nothing is sent: 0 bytes).
fn view_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "graphics.planet_view",
            category: "Graphics",
            label: "Planet below you in orbit",
            help: "Above the air, a planet is drawn below you, curving away, in place of the flat world strip (a plain placeholder for now; Hearty's stylised planet comes later). It fades in over the last 600 px below the edge of space.",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: Some(
                "off: from orbit you see the flat world strip far below, or nothing at all.",
            ),
        },
        SettingDef {
            key: "graphics.edge_of_space_line",
            category: "Graphics",
            label: "Edge-of-space line",
            help: "A thin line across the sky where the air ends (the F5 Space tab's 'edge of space'), with its height. Above it there's no air, no drag, no heat, and you can't get out of the ship.",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "graphics.trajectory_line",
            category: "Graphics",
            label: "Path line",
            help: "Riding a ship, a line shows where it will coast if you let go of thrust now (no air, no thrust), with its lowest and highest points and their heights. The part inside the air is fainter: drag will bend it.",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "graphics.trajectory_seconds",
            category: "Graphics",
            label: "Path line length (seconds)",
            help: "How far ahead the path line looks, in seconds of flight. It stops sooner where it meets the ground, or after one lap round the planet.",
            default: Value::Int(40),
            range: Some((5.0, 120.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "hud.flight_numbers",
            category: "Display",
            label: "Flight numbers while riding",
            help: "Riding a ship, a short line at the top of the screen: your height, speed over the ground, and the path's lowest and highest points. (F3 shows more.)",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: None,
        },
    ]
}

/// The world's space choices (sent to the server when a world starts).
fn world_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "space.lost_to_space",
            category: "Space",
            label: "What flies off into space",
            help: "A piece nobody rides that climbs past the lost-above line (F5 Space tab, 20,000 px up) has left the planet. driftmail: it is written as one small file into the outbox folder next to saves, then leaves the world (one day it may turn up in another world). keep frozen: it stays frozen at the line, as in run 1.",
            default: Value::Choice("driftmail (to outbox/)".into()),
            range: None,
            choices: &["driftmail (to outbox/)", "keep frozen at the line"],
            risk: Some(
                "driftmail writes files into outbox/ (a few hundred bytes each); nothing reads them back yet.",
            ),
        },
        SettingDef {
            key: "space.drag_on",
            category: "Space",
            label: "Air drag slows",
            help: "Which pieces the air slows: ships (a crate in the hold is slowed with its ship, as one, so the air never tips the ship), or every piece (falling rock too).",
            default: Value::Choice("ships only".into()),
            range: None,
            choices: &["ships only", "every piece"],
            risk: Some(
                "every piece: falling rock takes new paths; one stress test lost a piece out of the world's bottom.",
            ),
        },
        SettingDef {
            key: "space.reentry_heat",
            category: "Space",
            label: "Re-entry heat",
            help: "A ship coming back fast through the air heats up: it glows and a gauge shows how hot. It never damages anything yet.",
            default: Value::Choice("glow + gauge".into()),
            range: None,
            choices: &["glow + gauge", "off"],
            risk: None,
        },
        SettingDef {
            key: "space.exit_rule",
            category: "Space",
            label: "Getting out of a ship",
            help: "Where E gets you out: anywhere below the edge of space (you fall to the ground), or only inside the world strip (Spike 0).",
            default: Value::Choice("below the edge of space".into()),
            range: None,
            choices: &["below the edge of space", "inside the world only (Spike 0)"],
            risk: Some("Getting out high up means a long fall."),
        },
        SettingDef {
            key: "space.substeps_from",
            category: "Performance",
            label: "Physics substeps decided by",
            help: "Fast pieces need the physics step cut into smaller steps so they don't pass through things. pieces that can hit something: only pieces near something this tick count (a ship in orbit no longer slows a collapse on the ground). fastest piece anywhere: Spike 0's rule.",
            default: Value::Choice("pieces that can hit something".into()),
            range: None,
            choices: &[
                "pieces that can hit something",
                "fastest piece anywhere (Spike 0)",
            ],
            risk: Some(
                "fastest piece anywhere: one ship in orbit makes every collapse cost 2-3 times as much.",
            ),
        },
    ]
}

/// The camera's choices for flying high (this window only).
fn camera_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "camera.zoom_follows_height",
            category: "Camera",
            label: "Zoom out as you climb",
            help: "Riding a ship, the camera zooms out step by step as you fly higher, so the ground below stays in view (about three-quarters of the way down the screen), and back in as you come down. The wheel still zooms in or out on top of that, all the way back in if you like.",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "camera.space_zoom_min",
            category: "Camera",
            label: "Furthest zoom-out while flying",
            help: "How far 'Zoom out as you climb' may go: 1/4 (one screen pixel shows 4 world pixels; Hearty's choice: only part of the planet is ever in view), 1/2 or 1.",
            default: Value::Choice("1/4".into()),
            range: None,
            choices: SPACE_ZOOM_MINS,
            risk: None,
        },
        // ---- Flight track run 1 (plan G-0027 part B, Hearty's I-0139): a smooth, connected zoom ----
        SettingDef {
            key: "camera.zoom_smoothing",
            category: "Camera",
            label: "Zoom glide time (seconds)",
            help: "How long a zoom step takes to glide in or out (the wheel, + / -, and zooming out as you climb), in seconds. 0 = jump straight to the step (the old cut). 0.15 is quick but smooth.",
            default: Value::Float(0.15),
            range: Some((0.0, 1.0)),
            choices: &[],
            risk: Some(
                "Above about 0.5 s the zoom lags well behind the wheel and can feel sluggish.",
            ),
        },
        SettingDef {
            key: "camera.zoom_out_on_foot",
            category: "Camera",
            label: "Furthest wheel zoom-out on foot",
            help: "How far the wheel may zoom out while you walk about: 1/4 (the widest, as before), 1/2, 1, 2 or 3 (one world pixel = that many screen pixels). Hearty plans a small on-foot zoom-out after the spikes.",
            default: Value::Choice("1/4".into()),
            range: None,
            choices: ZOOM_LIMITS,
            risk: None,
        },
        SettingDef {
            key: "camera.zoom_out_in_ship",
            category: "Camera",
            label: "Furthest wheel zoom-out in a ship",
            help: "How far the wheel may zoom out while you ride a ship inside the air: 1/4 (the widest, as before), 1/2, 1, 2 or 3. Zooming out as you climb can still go further, up to 'Furthest zoom-out while flying'.",
            default: Value::Choice("1/4".into()),
            range: None,
            choices: ZOOM_LIMITS,
            risk: None,
        },
        SettingDef {
            key: "camera.zoom_out_in_space",
            category: "Camera",
            label: "Furthest wheel zoom-out in space",
            help: "How far the wheel may zoom out while you ride a ship above the edge of space: 1/4 (the widest, as before), 1/2, 1, 2 or 3.",
            default: Value::Choice("1/4".into()),
            range: None,
            choices: ZOOM_LIMITS,
            risk: None,
        },
    ]
}
