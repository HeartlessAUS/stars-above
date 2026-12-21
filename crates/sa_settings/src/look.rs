//! # Look settings: try the game's look live (visual bench, plan G-0028, idea I-0140)
//!
//! Category **Look**: window settings only (they change how THIS window draws, never the world, the server or a
//! save). Defaults are today's look exactly, so nothing changes until Hearty flips one. The F5 **Look** tab shows them
//! (`apps/mq_client/src/debug_panel/look_tab.rs`), and the preset key (F7) cycles four named mixes of them. The maths
//! lives in `sa_client` `look.rs`.

use crate::{SettingDef, Value, key};

/// The Look settings and the preset key (chained into [`crate::spike0_defs`]).
pub(crate) fn look_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "look.snap",
            category: "Look",
            label: "Where moving things sit",
            help: "today: as before the bench. off: nothing snapped (Starbound-like). entities_smooth: world, water and particles on the pixel grid, player and pieces smooth (Terraria-like). all: everything on whole pixels.",
            default: Value::Choice("today".into()),
            range: None,
            choices: &["today", "off", "entities_smooth", "all"],
            risk: None,
        },
        SettingDef {
            key: "look.rotation",
            category: "Look",
            label: "How turning things look",
            help: "smooth: today's turned pictures. pixel_locked: each pixel moved to its nearest grid spot (crisp, jaggy). rotsprite: scaled up 8x, turned, scaled down (cleaner edges). For pieces and ships.",
            default: Value::Choice("smooth".into()),
            range: None,
            choices: &["smooth", "pixel_locked", "rotsprite"],
            risk: Some(
                "pixel_locked and rotsprite build a new picture for each angle a piece turns to; rotsprite costs the most drawing time with many tumbling pieces.",
            ),
        },
        SettingDef {
            key: "look.camera",
            category: "Look",
            label: "Camera movement",
            help: "smooth: today, the camera moves in whole screen pixels. whole_pixels: it moves in whole world pixels, which stops shimmer when things are snapped (zoomed in it steps).",
            default: Value::Choice("smooth".into()),
            range: None,
            choices: &["smooth", "whole_pixels"],
            risk: None,
        },
        SettingDef {
            key: "look.rotation_steps",
            category: "Look",
            label: "Turning steps per turn (0 = any angle)",
            help: "0 draws any angle. Another number steps every drawn angle to that many per full turn (16 = every 22.5 degrees), an old-console look. Drawing only: the piece still turns smoothly.",
            default: Value::Int(0),
            range: Some((0.0, 360.0)),
            choices: &[],
            risk: Some("Low values (under 16) make turning look choppy."),
        },
        key(
            "keys.look_preset",
            "Cycle look presets",
            "Switch the drawing look: Starbound, Terraria, Pixel-perfect, Today (the F5 Look tab mixes your own). The name shows for 2 seconds.",
            "F7",
        ),
    ]
}
