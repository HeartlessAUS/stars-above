//! # Dumby settings: the sandboxed tester that plays the real game window (bench/dumby)
//!
//! Category **Developer**. Dumby is a tester: a small Python driver (`bench/dumby/dumby.py`) that plays the game
//! window like a silly human, through a localhost command channel (`--agent --dumby <port>`), and presses the report
//! button at anything odd. It is either a random bot (no AI) or a local model choosing from the same action menu.
//! These settings only matter in a window started with `--dumby`; every other window ignores them.
//!
//! The sandbox rule: a Dumby window writes its reports (its own presses, the detectors' auto-reports and crash
//! reports) under `target/dumby/reports/<date>/` in the folder the game runs in, never into the project's
//! `notes/issues/incoming/`, whatever `dev.report_key` and `dev.report_folder` say.
//!
//! Appended last (append only), so older settings files still load and a merge beside other runs touches one chain
//! line.

use crate::{SettingDef, Value};

/// Dumby's settings (chained into [`crate::spike0_defs`], after every older group).
pub(crate) fn dumby_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "dev.dumby_reports",
            category: "Developer",
            label: "Dumby: report folder",
            help: "Where a Dumby window (started with --dumby) writes its reports: sandbox = target/dumby/reports/<date>/ in the folder the game runs in (never the project's notes/); off = Dumby plays but writes no reports at all.",
            default: Value::Choice("sandbox".into()),
            range: None,
            choices: &["sandbox", "off"],
            risk: Some("off: nothing Dumby finds is kept."),
        },
        SettingDef {
            key: "dev.dumby_report_cap_mb",
            category: "Developer",
            label: "Dumby: most report MB a night",
            help: "When a night's Dumby report folder holds this many MB, further reports that night are refused (Dumby keeps playing and the refusal goes into the gameplay log).",
            default: Value::Int(500),
            range: Some((10.0, 20000.0)),
            choices: &[],
            risk: Some(
                "High values can fill the disk over many nights; the folder is only cleaned by hand.",
            ),
        },
        SettingDef {
            key: "dev.dumby_max_action_ticks",
            category: "Developer",
            label: "Dumby: longest action (ticks)",
            help: "The longest any one Dumby action (walk, wait, dig...) may hold its keys, in ticks (60 = one second). Longer requests are refused, so one silly line can't freeze the tester.",
            default: Value::Int(600),
            range: Some((60.0, 3600.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "dev.dumby_stuck_s",
            category: "Developer",
            label: "Dumby stuck: seconds in one place",
            help: "The 'Dumby stuck' detector: when Dumby's player stays within the distance below for this many seconds, it counts as suspicious (an auto-report, trigger dumby_stuck). 0 = off.",
            default: Value::Int(180),
            range: Some((0.0, 3600.0)),
            choices: &[],
            risk: Some("Low values report every long dig or wait as 'stuck' (false alarms)."),
        },
        SettingDef {
            key: "dev.dumby_stuck_px",
            category: "Developer",
            label: "Dumby stuck: distance (px)",
            help: "How far (px) Dumby's player must move to count as not stuck.",
            default: Value::Float(24.0),
            range: Some((4.0, 512.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "dev.dumby_window_width",
            category: "Developer",
            label: "Dumby: window width (px)",
            help: "A Dumby window shrinks itself to this width (16:9) when it starts, so it covers less of the screen. Its report screenshots are this size too.",
            default: Value::Int(800),
            range: Some((320.0, 1920.0)),
            choices: &[],
            risk: None,
        },
        // Stage 1b (appended last): how long `dig_hull` digs.
        SettingDef {
            key: "dev.dumby_dig_hull_ticks",
            category: "Developer",
            label: "Dumby: dig_hull hold (ticks)",
            help: "How long Dumby's dig_hull action holds dig on the nearest boat hull below the waterline, in ticks (60 = one second), when the line names no count. A ship block takes about a second to dig through; the first model night's 30-tick digs never opened one.",
            default: Value::Int(70),
            range: Some((10.0, 600.0)),
            choices: &[],
            risk: Some(
                "Low values often leave the hull whole, so the boat never floods (a false 'boat won't sink').",
            ),
        },
    ]
}
