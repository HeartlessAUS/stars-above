//! # Reporting settings: sturdier bug reports (fix run 5)
//!
//! Category **Developer**. Bug reports (F9, auto-reports, crash reports) are how Hearty tells agents what went wrong
//! in play, so they must never make things worse: a crash report can't loop, a report can't fill the disk, and a
//! frame stutter that lasts gets a report of its own. Each number fix run 5 added is a setting here:
//! - `dev.crash_report_max`: the most crash reports one run of the game writes (a panic on several threads, or a
//!   panic that repeats, mustn't write a folder each time);
//! - `dev.report_shot_width`: how wide a report's screenshot is kept (a 1440p screenshot was 3.7 MB);
//! - `dev.report_log_layout`: the gameplay log in a report, one row a line (about half the size) or the old layout;
//! - `dev.uneven_frames_report_s`: how many seconds in a row of uneven frames (over `dev.uneven_frames_ms`) make an
//!   auto-report, so a stutter that lasts reaches an agent without Hearty pressing F9.
//!
//! All of fix run 5's settings live in this file, chained last (append only), so older settings files still load
//! and a merge beside other runs touches one chain line.

use crate::{SettingDef, Value};

/// Fix run 5's reporting settings (chained into [`crate::spike0_defs`], after every older group).
pub(crate) fn reporting_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "dev.crash_report_max",
            category: "Developer",
            label: "Crash reports: most per run",
            help: "The most crash reports one run of the game writes. A crash that repeats (or crashes on several threads at once) writes one folder each, up to this. 0 = never write a crash report (the crash is still printed).",
            default: Value::Int(3),
            range: Some((0.0, 20.0)),
            choices: &[],
            risk: Some("0: a crash leaves nothing in the issues folder for an agent to look at."),
        },
        SettingDef {
            key: "dev.report_shot_width",
            category: "Developer",
            label: "Report screenshot: widest (px, 0 = full size)",
            help: "A report's screenshot is shrunk by a whole number (2, 3…) until it's at most this wide, averaging each block of pixels so nothing small disappears. 1280 keeps a 1920-wide screen at 960 px, about a quarter of the file. 0 = the full screen, pixel for pixel.",
            default: Value::Int(1280),
            range: Some((0.0, 7680.0)),
            choices: &[],
            risk: Some(
                "0 or a big number: a report from a big screen can hold a screenshot of several MB, and every report is kept in the project's history.",
            ),
        },
        SettingDef {
            key: "dev.report_log_layout",
            category: "Developer",
            label: "Report gameplay log layout",
            help: "rows = one tick (or event) a line, about half the size; pretty = every number on its own line, as reports were before 21 Dec. Both read the same way for agents and tools.",
            default: Value::Choice("rows".into()),
            range: None,
            choices: &["rows", "pretty"],
            risk: None,
        },
        SettingDef {
            key: "dev.uneven_frames_report_s",
            category: "Developer",
            label: "Auto-report uneven frames after (seconds in a row)",
            help: "When the frame times spread past 'Gameplay log: note uneven frames over (ms)' for this many seconds in a row, save an auto-report (with the usual cooldown and maximum), so a stutter that lasts reaches an agent. It fires again only after the frames have been even for a while. 0 = never auto-report stutter (the gameplay log still notes it).",
            default: Value::Int(10),
            range: Some((0.0, 600.0)),
            choices: &[],
            risk: Some(
                "Low numbers: loading a world or dragging the window can count as a stutter (false alarms).",
            ),
        },
    ]
}
