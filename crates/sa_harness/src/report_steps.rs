//! # Bug reports inside a test script (report key run 2, plan G-0026 step 4)
//!
//! **What it's for.** The game writes a report folder when Hearty presses F9 (`apps/mq_client/src/report.rs`). A
//! script does the same with two steps and a check, so agents can test reports without a person at the keyboard:
//! - `ReportBox("words")`: agent window only: show the "What happened?" box with these words typed (for a
//!   `Screenshot`); headless runs just note it.
//! - `FileReport("words")`: write a report exactly as F9 + Enter would (the same `sa_client::report` code: start
//!   point, recording, gameplay log, end save, tuning), into `target/agent/reports/incoming/` (NEVER `notes/`: a
//!   script's report isn't a real bug). The window shows "Report saved: <folder>" afterwards.
//! - `Check(ReportWritten)`: the last `FileReport`'s folder follows the issues contract (13 frontmatter keys, every
//!   linked file there) and, if it holds `inputs.rec`, that recording replays tick for tick to the same end.

use sa_client::detectors::Suspicion;
use sa_client::flight_log::FlightLog;
use sa_client::replay::Replay;
use sa_client::report::gather::{Request, write_report};
use sa_client::report::{ReportSource, ReportTime, check::check_folder};
use sa_client::session::Session;
use std::path::{Path, PathBuf};

/// The project folder (two up from this crate), without `..` in it: the log and the window show these paths.
fn project_root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    here.parent()
        .and_then(Path::parent)
        .unwrap_or(here)
        .to_path_buf()
}

/// Where scripts' reports go (under the git-ignored `target/`).
pub fn reports_dir() -> PathBuf {
    project_root().join("target/agent/reports/incoming")
}

/// `FileReport(words)`: write the report and return its folder.
pub(crate) fn file_report(
    words: &str,
    script: &str,
    s: &mut Session,
    log: &FlightLog,
    suspicions: &[Suspicion],
) -> Result<PathBuf, String> {
    let unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let time = ReportTime::from_unix_utc(unix);
    let r = Request {
        source: ReportSource::F9,
        words: words.to_string(),
        trigger: String::new(),
        area: String::new(),
        found_in: "sa_harness (agent test; time in UTC)".into(),
        end_save: true,
        settings_ron: None,
        pretty_log: false, // fix run 5: one row a line, as the game writes it
        extra_where: vec![format!("harness script: {script}")],
        log,
        suspicions,
        created: time.date(),
    };
    let root = project_root();
    write_report(&reports_dir(), &time, s, &r, Some(&root), &mut |_| Ok(()))
}

/// `Check(ReportWritten)`: the contract holds, and the recording (if any) replays exactly. `scenarios`: for the
/// replay's session.
pub(crate) fn check_written(folder: Option<&Path>, scenarios: &Path) -> (bool, String) {
    let Some(folder) = folder else {
        return (false, "ReportWritten: no FileReport step has run".into());
    };
    let line = match check_folder(folder) {
        Ok(line) => line,
        Err(e) => return (false, format!("ReportWritten: {e}")),
    };
    if !folder
        .join(sa_client::replay::REPORT_RECORDING_FILE)
        .is_file()
    {
        return (
            true,
            format!("ReportWritten: {line}; no inputs.rec (recorder off)"),
        );
    }
    let outbox = project_root().join("target/agent/harness-saves/report-replay-outbox");
    let replayed = Replay::read(folder).and_then(|rec| {
        let (mut replay, mut session) = Replay::start(scenarios.to_path_buf(), rec, Some(outbox))?;
        replay.run_to_end(&mut session)
    });
    match replayed {
        Ok(r) => (
            r.exact(),
            format!("ReportWritten: {line}; inputs.rec {}", r.line()),
        ),
        Err(e) => (
            false,
            format!("ReportWritten: {line}; the replay failed: {e}"),
        ),
    }
}
