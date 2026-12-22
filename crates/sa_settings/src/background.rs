//! # Background-wall settings (plan G-0039): what right click does, and how back walls look
//!
//! Window settings only (this window's input and drawing; nothing here changes the world's rules, which live in the
//! server's settings table). The F5 Look tab shows `look.background_shade` and `edit.right_click`
//! (`apps/mq_client/src/debug_panel/look_tab.rs`).

use crate::{SettingDef, Value};

/// The words `edit.right_click` allows, in menu order (the first is the default).
pub const RIGHT_CLICK_CHOICES: [&str; 3] = ["mine_background", "place_block", "place_background"];

/// The background-wall settings (chained into [`crate::spike0_defs`]).
pub(crate) fn background_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "look.background_shade",
            category: "Look",
            label: "Back wall brightness",
            help: "How bright back walls (the layer behind the world) are drawn, as a share of the same material in front: 0.45 = a little under half. Lower reads more clearly as 'behind'.",
            default: Value::Float(0.45),
            range: Some((0.1, 1.0)),
            choices: &[],
            risk: Some(
                "Near 1.0 back walls look as bright as the ground in front, so you can't tell an open cave from solid rock.",
            ),
        },
        SettingDef {
            key: "edit.right_click",
            category: "Controls",
            label: "Right click (place key) does",
            help: "mine_background (default): mine the back wall behind empty space, pixel by pixel (the pixel in front must be dug out first). place_block: put the selected block in front, the old way. place_background: build a back wall of the selected block (it holds up blocks in front of it). Spike 5's hotbar replaces this.",
            default: Value::Choice("mine_background".into()),
            range: None,
            choices: &RIGHT_CLICK_CHOICES,
            risk: Some(
                "With mine_background, right click no longer places blocks: switch to place_block to build as before.",
            ),
        },
    ]
}
