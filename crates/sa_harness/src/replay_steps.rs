//! # Recording and replaying inside a test script (report key, plan G-0026 step 2)
//!
//! **What it's for.** Two steps and one script field let a script use the game's recorder (`sa_client`'s
//! `recorder.rs` and `replay.rs`):
//! - `Record(true)` switches the recorder on. It must come before the first tick (a recording starts right after a
//!   load), so put it first; `Record(false)` switches it off.
//! - `Replay("self")` replays this script's own recording so far; `Replay("<path>")` replays a recording file (a
//!   `.rec` file, or a folder holding one: `inputs.rec` in a bug report's folder, `recording.rec` from `--record`;
//!   relative paths are from the project folder). The replay gets a
//!   session of its own, made at the recording's start, which then REPLACES the script's session: one tick per
//!   `advance`, so the agent window shows it moving and later checks look at the replayed world. When it ends, the
//!   step passes only if every tick's check hash and the end fingerprint equal the recording's.
//! - `start_save: "<path>"` (a script field, in `lib.rs`'s `start_session`): the script starts from that `.sav` file
//!   instead of a fresh scenario (a report's start save, step 6). The file is copied into the harness's own folder
//!   under `target/` first, so a failed load can't move the original aside.

use sa_client::replay::{Replay, ReplayResult};
use sa_client::session::Session;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// A replay in progress inside a script.
pub(crate) struct ReplayRun {
    pub(crate) replay: Replay,
    /// What the step named (`self` or a path), for its result line.
    pub(crate) what: String,
    /// `Replay` (true): every tick must equal the recording. `ReplayInputs` (false, fix run 1): the recording's inputs
    /// are played and a difference is only reported, because a bug fixed since the report was made SHOULD change
    /// what happens (the script's own checks then say whether the bug is gone).
    pub(crate) exact: bool,
}

impl ReplayRun {
    /// The step's result line and whether it passed.
    pub(crate) fn verdict(&self, s: &Session) -> (bool, String) {
        let r: ReplayResult = self.replay.result(s);
        if self.exact {
            return (r.exact(), format!("Replay('{}'): {}", self.what, r.line()));
        }
        let ended = r.ticks == r.recorded_ticks;
        let line = format!(
            "ReplayInputs('{}'): {} (inputs only: a difference is allowed)",
            self.what,
            r.line()
        );
        (ended, line)
    }
}

/// Start `Replay(what)` (`exact`) or `ReplayInputs(what)`: read the recording (this session's own for `self`), make
/// the replay's session and put it in place of `s`. `outbox`: the script's own driftmail folder.
pub(crate) fn start(
    what: &str,
    exact: bool,
    s: &mut Session,
    outbox: PathBuf,
) -> Result<ReplayRun, String> {
    let rec = if what == "self" {
        s.recording()
            .ok_or("Replay(\"self\") needs Record(true) as the script's first step")?
    } else {
        Replay::read(&from_project(what, s))?
    };
    let (replay, session) = Replay::start(s.scenario_dir.clone(), rec, Some(outbox))?;
    *s = session;
    Ok(ReplayRun {
        replay,
        what: what.to_string(),
        exact,
    })
}

/// A path from a script: as it is if absolute, else from the project folder (the scenarios folder's parent).
pub(crate) fn from_project(path: &str, s: &Session) -> PathBuf {
    let p = Path::new(path);
    if p.is_absolute() {
        return p.to_path_buf();
    }
    let root = s.scenario_dir.parent().map(Path::to_path_buf);
    root.unwrap_or_default().join(p)
}

/// Counts the start saves loaded in this process, so each gets its own folder.
static STARTS: AtomicU64 = AtomicU64::new(0);

/// `start_save`: load the `.sav` file at `path` (from the project folder) into `s`, through a copy in a fresh
/// folder under `target/agent/harness-saves/` that is deleted afterwards. Returns a line for the log.
pub(crate) fn load_start_save(s: &mut Session, path: &str) -> Result<String, String> {
    let file = from_project(path, s);
    let name = file
        .file_stem()
        .and_then(|n| n.to_str())
        .filter(|n| sa_save::valid_name(n))
        .ok_or(format!(
            "start_save '{path}': the file name must be <name>.sav"
        ))?
        .to_string();
    let n = STARTS.fetch_add(1, Ordering::Relaxed);
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/agent/harness-saves")
        .join(format!("start-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let copy = sa_save::save_path(&dir, &name);
    let loaded = std::fs::copy(&file, &copy)
        .map_err(|e| format!("start_save '{path}': {e}"))
        .and_then(|_| s.load_save(&dir, &name));
    // Delete the copy (and anything a failed load moved aside), one file at a time, then the empty folder.
    for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let _ = std::fs::remove_file(f.path());
    }
    let _ = std::fs::remove_dir(&dir);
    let report = loaded.map_err(|e| format!("start_save '{path}': {e}"))?;
    Ok(format!(
        "started from save '{path}' (tick {}): {} bytes, {} chunks, {} pieces{}",
        s.tick_count(),
        report.bytes,
        report.chunks,
        report.pieces,
        if report.warnings.is_empty() {
            String::new()
        } else {
            format!("; warnings: {}", report.warnings.join("; "))
        }
    ))
}
