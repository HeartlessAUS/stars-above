//! # Weather looks: rain, wind streaks and the storm sky (this window's looks)
//!
//! Category **Look**: how the weather is drawn in THIS window. Pictures only: the rain wets nothing, and nothing is
//! sent to anyone. The F5 **Wind** tab shows them under "This window"; the maths is `sa_client` `weather_looks.rs`.

use crate::{SettingDef, Value};

/// The weather's look settings (chained into [`crate::spike0_defs`]).
pub(crate) fn weather_look_defs() -> Vec<SettingDef> {
    vec![
        amount(
            "look.rain",
            "Rain",
            "How much of the rain you see, in a drizzle, a storm or a heavy storm: 0 = none, 1 = normal. It stops at roofs, ground and water, and wets nothing yet.",
            3.0,
        ),
        amount(
            "look.wind_streaks",
            "Wind streaks",
            "Faint lines carried along by the wind, so you can see which way and how hard it blows: 0 = none, 1 = normal.",
            3.0,
        ),
        amount(
            "look.storm_sky",
            "Dark storm sky",
            "How dark the sky turns in a drizzle, a storm or a heavy storm: 0 = it stays clear, 1 = normal, the darkest.",
            1.0,
        ),
        // Fix run 22: appended last.
        amount(
            "look.ship_spray",
            "Extra splash of wide ships",
            "Extra drops this window draws beside a ship or a wide chunk that dives into water, so a big hull throws a big splash: 0 = only the water that really moves, 1 = normal. A single block's splash never has any. Only a picture: no water is added.",
            3.0,
        ),
    ]
}

/// One of them: from 0 (off) to `most`, normally 1.
fn amount(key: &'static str, label: &'static str, help: &'static str, most: f64) -> SettingDef {
    SettingDef {
        key,
        category: "Look",
        label,
        help,
        default: Value::Float(1.0),
        range: Some((0.0, most)),
        choices: &[],
        risk: None,
    }
}
