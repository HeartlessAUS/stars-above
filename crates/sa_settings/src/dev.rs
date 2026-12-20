//! # Developer settings: the recorder, the gameplay log and the detectors (report key, plan G-0026)
//!
//! Category **Developer**. The report key (I-0052) records what happened in a session so an agent can replay it, keeps
//! a rolling log of what the player was doing, and notices by itself when something looks wrong (the player inside
//! rock, falling through a boat's deck, jumping position). These are their lengths and how sensitive they are.
//!
//! Run 1 (steps 0–3) uses them in the agent window (`apps/mq_client/src/dev_settings.rs`): the detectors' thresholds,
//! the log's length, and how long a `Record(true)` recording may get. The game's own switches (`dev.recorder`,
//! `dev.report_key`, auto-reports, `keys.report`) come with step 4, when the game starts recording and reporting.

use crate::{SettingDef, Value};

/// The Developer settings (chained into [`crate::spike0_defs`]).
pub(crate) fn dev_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "dev.recorder_max_minutes",
            category: "Developer",
            label: "Recorder: longest recording (minutes)",
            help: "How much play a recording keeps from the moment the world loaded. After this the recording stops (a replay ends there); the gameplay log carries on.",
            default: Value::Int(120),
            range: Some((5.0, 600.0)),
            choices: &[],
            risk: Some(
                "Long recordings use more memory: about 0.5 KB per second of play (1.8 MB an hour).",
            ),
        },
        SettingDef {
            key: "dev.flight_log_seconds",
            category: "Developer",
            label: "Gameplay log: seconds kept",
            help: "How many seconds of the player's per-tick history (position, speed, what they stand on, nearby pieces) a report holds.",
            default: Value::Int(60),
            range: Some((10.0, 600.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "dev.flight_log_events",
            category: "Developer",
            label: "Gameplay log: events kept",
            help: "How many events (getting in or out of a ship, landings, pieces breaking off, suspicious moments…) the log keeps; the oldest go first.",
            default: Value::Int(2000),
            range: Some((100.0, 20000.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "dev.suspicious_ticks",
            category: "Developer",
            label: "Detectors: ticks stuck before it counts",
            help: "How many ticks in a row the player's box must be inside rock or a piece before it counts as suspicious (60 ticks = 1 second).",
            default: Value::Int(3),
            range: Some((1.0, 30.0)),
            choices: &[],
            risk: Some(
                "Lower = more false alarms (a planned push out of sand can take a tick or two).",
            ),
        },
        SettingDef {
            key: "dev.teleport_px",
            category: "Developer",
            label: "Detectors: position jump (px)",
            help: "How far the player may move in one tick beyond what their speed explains before it counts as a suspicious jump.",
            default: Value::Float(12.0),
            range: Some((2.0, 200.0)),
            choices: &[],
            risk: Some("Lower = more false alarms; higher misses small glitches."),
        },
    ]
}
