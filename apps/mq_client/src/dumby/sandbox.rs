//! # Dumby's report sandbox: where a Dumby window's reports go, and the size cap
//!
//! **What it's for.** Hearty: reports from Dumby are "sandboxed until nightly checks in". So a window started with
//! `--dumby` writes every report (its own presses, the detectors' auto-reports, crash reports) into
//! `target/dumby/reports/<date>/` under the folder the game runs in (the project folder when the driver starts it),
//! NEVER into the project's `notes/issues/incoming/`, whatever `dev.report_key` and `dev.report_folder` say. A night's
//! folder is capped (`dev.dumby_report_cap_mb`, 500 MB): past it, reports that night are refused.
//!
//! ```text
//!  dev.dumby_reports = sandbox ──► target/dumby/reports/<night>/<stamp>-f9|auto|crash/
//!                    = off     ──► no reports at all (Dumby still plays)
//!  before each write: the night's folder ≥ cap? ──► refused ("Dumby's report cap …"), noted in the gameplay log
//! ```
//!
//! WHY one night's folder: a night runs over midnight (1-3 am) and holds several runs; the driver passes the night's
//! START date (`--dumby-night`, stage 1b), so every run and report of one night stays in one folder. Without the flag
//! the window uses the date of the write.

use std::path::{Component, Path, PathBuf};

/// The sandbox's root, relative to the folder the game runs in.
pub const SANDBOX_ROOT: &str = "target/dumby/reports";

/// The night's report folder for `dev.dumby_reports` = `choice` and the date `date` (`YYYY-MM-DD`), or None when
/// Dumby's reports are off.
pub fn night_folder(choice: &str, date: &str) -> Option<PathBuf> {
    match choice {
        "off" => None,
        _ => Some(Path::new(SANDBOX_ROOT).join(date)),
    }
}

/// Is `folder` inside the sandbox (relative, under `target/dumby/`, no `..`, nothing named `notes`)? The report
/// hooks check this before every write, so no future change to the folder rule can leak a Dumby report into notes/.
pub fn inside_sandbox(folder: &Path) -> bool {
    let parts: Vec<Component> = folder.components().collect();
    let all_normal = parts.iter().all(|c| matches!(c, Component::Normal(_)));
    let names: Vec<String> = parts
        .iter()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect();
    all_normal
        && names.len() >= 2
        && names[0] == "target"
        && names[1] == "dumby"
        && !names.iter().any(|n| n == "notes")
}

/// Refuse a new report when the night's folder already holds `cap_mb` MB or more. Returns the MB used.
pub fn check_cap(folder: &Path, cap_mb: i64) -> Result<f64, String> {
    let used_mb = folder_bytes(folder) as f64 / 1e6;
    if used_mb >= cap_mb.max(0) as f64 {
        return Err(format!(
            "Dumby's report cap for this night is reached ({used_mb:.0} MB of {cap_mb} MB, dev.dumby_report_cap_mb)"
        ));
    }
    Ok(used_mb)
}

/// Every file's size under `folder`, added up (0 if it doesn't exist yet). Reads only.
pub fn folder_bytes(folder: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => folder_bytes(&e.path()),
            Ok(_) => e.metadata().map_or(0, |m| m.len()),
            Err(_) => 0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_night_folder_is_in_target_dumby() {
        let f = night_folder("sandbox", "2026-12-22").unwrap();
        assert_eq!(f, Path::new("target/dumby/reports/2026-12-22"));
        assert!(inside_sandbox(&f));
        assert_eq!(night_folder("off", "2026-12-22"), None);
    }

    #[test]
    fn nothing_outside_the_sandbox_counts_as_inside() {
        assert!(!inside_sandbox(Path::new("notes/issues/incoming")));
        assert!(!inside_sandbox(Path::new(
            "target/dumby/../../notes/issues/incoming"
        )));
        assert!(!inside_sandbox(Path::new("target/dumby/notes")));
        assert!(!inside_sandbox(Path::new("target/agent/reports")));
        assert!(!inside_sandbox(Path::new(
            "C:\\Users\\example\\target\\dumby"
        )));
        assert!(!inside_sandbox(Path::new("/target/dumby/x")));
    }

    #[test]
    fn the_cap_counts_every_file_under_the_folder() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/agent/test-dumby-cap");
        let sub = dir.join("2026-12-22-010203-f9");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("shot.png"), vec![0u8; 1_500_000]).unwrap();
        assert!(folder_bytes(&dir) >= 1_500_000);
        assert!(check_cap(&dir, 500).is_ok());
        assert!(check_cap(&dir, 1).unwrap_err().contains("cap"));
        assert_eq!(folder_bytes(&dir.join("missing")), 0);
        std::fs::remove_file(sub.join("shot.png")).unwrap();
    }
}
