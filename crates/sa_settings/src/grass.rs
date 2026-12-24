//! # Grass settings: the shoots that show the wind (this window's looks)
//!
//! Category **Grass**: how the grass shoots stand, bend and get knocked about in THIS window. They are only a picture:
//! nothing here changes the world, a save or what anyone else sees. The F5 **Wind** tab shows them under "This
//! window"; the maths is `sa_client` `grass.rs`.

use crate::{SettingDef, Value};

/// The Grass settings (chained into [`crate::spike0_defs`]).
pub(crate) fn grass_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "grass.shoots",
            category: "Grass",
            label: "Grass shoots",
            help: "Grass ground grows shoots that sway in the wind and are knocked aside when something runs past. Only a picture: they never block or feed anything.",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "grass.nodes",
            category: "Grass",
            label: "Points in a shoot",
            help: "Each shoot is a chain of this many points, the first stuck in the ground. More points = wavier grass; 2 = straight sticks.",
            default: Value::Int(4),
            range: Some((2.0, 12.0)),
            choices: &[],
            risk: Some("More points take more drawing time in big fields."),
        },
        number(
            "grass.density",
            "Pixels that grow a shoot",
            "The share of grass pixels with a shoot on them: 0 = none, 0.5 = every other one, 1 = all.",
            0.5,
            (0.0, 1.0),
        ),
        pixels(
            "grass.short_min_px",
            "Short grass from (px)",
            "The shortest an ordinary shoot can be. If it is more than the longest, every shoot is this long.",
            2,
            (1.0, 16.0),
        ),
        pixels(
            "grass.short_max_px",
            "Short grass to (px)",
            "The longest an ordinary shoot can be.",
            5,
            (1.0, 16.0),
        ),
        pixels(
            "grass.long_min_px",
            "Long grass from (px)",
            "The shortest a shoot in a long-grass patch can be. If it is more than the longest, every one is this long.",
            8,
            (4.0, 48.0),
        ),
        pixels(
            "grass.long_max_px",
            "Long grass to (px)",
            "The longest a shoot in a long-grass patch can be. You are 22 px tall.",
            24,
            (4.0, 48.0),
        ),
        number(
            "grass.long_share",
            "Ground with long grass",
            "How much of the planet's grass is long-grass patches: 0 = none, 0.12 = about an eighth, 1 = everywhere.",
            0.12,
            (0.0, 1.0),
        ),
        number(
            "grass.flower_chance",
            "Shoots with a flower",
            "The share of shoots with one coloured pixel on top: 0 = none, 0.03 = about one in thirty.",
            0.03,
            (0.0, 0.5),
        ),
        number(
            "grass.stiffness",
            "Stiffness",
            "How hard shoots stand back up. Higher = they lean less and settle sooner; 0 = limp grass that stays where it was blown.",
            1.0,
            (0.0, 5.0),
        ),
        number(
            "grass.knock",
            "Knocked by passers",
            "How hard players, falling pieces and ships knock the grass as they pass, on top of how fast they go. 0 = grass only steps aside.",
            1.0,
            (0.0, 5.0),
        ),
        number(
            "grass.shine",
            "Paler when blown over",
            "Bent grass shows its pale side, which is what makes a gust show as a wave rolling over a field. 0 = its colour never changes.",
            1.0,
            (0.0, 3.0),
        ),
        SettingDef {
            key: "grass.max_shoots",
            category: "Grass",
            label: "Most shoots moving at once",
            help: "Past this many in view, the ones furthest from the middle stand still.",
            default: Value::Int(6_000),
            range: Some((500.0, 20_000.0)),
            choices: &[],
            risk: Some("High numbers can slow the picture down when zoomed out over fields."),
        },
    ]
}

/// A Grass setting that is a share or a "times normal" number.
fn number(
    key: &'static str,
    label: &'static str,
    help: &'static str,
    default: f64,
    range: (f64, f64),
) -> SettingDef {
    SettingDef {
        key,
        category: "Grass",
        label,
        help,
        default: Value::Float(default),
        range: Some(range),
        choices: &[],
        risk: None,
    }
}

/// A Grass setting that is a length in whole pixels.
fn pixels(
    key: &'static str,
    label: &'static str,
    help: &'static str,
    default: i64,
    range: (f64, f64),
) -> SettingDef {
    SettingDef {
        default: Value::Int(default),
        ..number(key, label, help, 0.0, range)
    }
}
