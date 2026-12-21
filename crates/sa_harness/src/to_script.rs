//! # A bug report becomes a failing test script (report key run 2, plan G-0026 step 6)
//!
//! **What it's for.** Hearty's rule for bugs: every bug becomes a script in `scripts/` that fails until it's fixed.
//! With a report folder (or the same folder after adoption, `E-0042-files/`):
//!
//! ```text
//! cargo run -p sa_harness -- --replay "<report folder>" --to-script n0031-report [--expect-fail "N-0031 fix"]
//! ```
//! 1. copies the report's `inputs.rec` (and `start.sav` / `start.txt`, for people to read) into
//!    `scripts/fixtures/<name>/`;
//! 2. writes `scripts/<name>.ron`: `Replay` the recording tick for tick, then `Check(Suspicious(max: 0))` and
//!    `Check(NeverInsideSolid)`: while the bug is there, a detector fires (or the player ends up in rock) and the script
//!    FAILS; once fixed, it passes. With `--expect-fail` it's marked as a known failure (XFAIL) until that fix.
//!
//! WHY the recording and not the end save: replay always starts from the session's own start (a load doesn't carry
//! on bit-identically; `recorder.rs` header), and the recording holds that start inside it.
//!
//! Fix run 5 (recordings of real play stay private by construction):
//! - the script names its source by the issue id and a path from the project folder ([`source_label`]), never the
//!   path as typed (`C:/Users/<name>/...`);
//! - it adds the new script to `publish.json`'s `exclude` list itself (`publish_guard.rs`), so it can't reach the
//!   public copy of the project by someone forgetting.

use crate::publish_guard;
use sa_client::recorder::StartPoint;
use sa_client::replay::{Replay, find_recording};
use std::path::{Path, PathBuf};

/// Make the fixtures and the script (see the file header). `scripts_dir`: where scripts live (`scripts/`, or a test's
/// own folder); `project_root`: the folder scripts' paths are measured from; `publish_json`: the project's
/// publish.json to add the new script to (None: leave it alone, as tests writing outside `scripts/` do). Returns the
/// script's path and a line saying what publish.json got. Refuses to overwrite an existing script or fixture folder.
pub fn to_script(
    report: &Path,
    name: &str,
    scripts_dir: &Path,
    project_root: &Path,
    expect_fail_until: Option<&str>,
    publish_json: Option<&Path>,
) -> Result<(PathBuf, String), String> {
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err(format!(
            "script name {name:?}: use lower-case letters, digits and '-'"
        ));
    }
    let script = scripts_dir.join(format!("{name}.ron"));
    let fixtures = scripts_dir.join("fixtures").join(name);
    if script.exists() || fixtures.exists() {
        return Err(format!(
            "{} or {} already exists: pick another name",
            script.display(),
            fixtures.display()
        ));
    }
    let rec_file = if report.is_dir() {
        find_recording(report)?
    } else {
        report.to_path_buf()
    };
    let rec = Replay::read(&rec_file)?;
    std::fs::create_dir_all(&fixtures)
        .map_err(|e| format!("can't make {}: {e}", fixtures.display()))?;
    copy(&rec_file, &fixtures.join("inputs.rec"))?;
    for extra in ["start.sav", "start.txt"] {
        let from = report.join(extra);
        if report.is_dir() && from.is_file() {
            copy(&from, &fixtures.join(extra))?;
        }
    }
    let scenario = match &rec.start.point {
        StartPoint::Scenario { name, .. } => name.clone(),
        StartPoint::Save { .. } => "default".to_string(), // the replay makes its own world from the save inside
    };
    let rec_path = shown(&fixtures.join("inputs.rec"), project_root);
    let text = script_text(
        name,
        &source_label(report, project_root),
        &scenario,
        &rec_path,
        rec.ticks,
        expect_fail_until,
    );
    std::fs::write(&script, text).map_err(|e| format!("can't write {}: {e}", script.display()))?;
    let publish = match publish_json {
        Some(file) => {
            let wanted = [
                shown(&script, project_root),
                format!("{}/**", shown(&fixtures, project_root)),
            ];
            match publish_guard::exclude_in_file(file, &wanted)? {
                added if added.is_empty() => {
                    "publish.json: already private (nothing to add)".into()
                }
                added => format!(
                    "publish.json: added {} to exclude (stays private)",
                    added.join(", ")
                ),
            }
        }
        None => "publish.json: not touched".into(),
    };
    Ok((script, publish))
}

/// How the script names its source report (fix run 5): `issue E-0042 (notes/issues/E-0042-files)` for an adopted
/// report, else the path from the project folder; for a report outside the project, only its folder's name. Never an
/// absolute path: the script may be read by others, and a path holds the PC's user name.
pub fn source_label(report: &Path, project_root: &Path) -> String {
    // A `.rec` file names its folder's report; anything else is the report folder itself.
    let is_rec = report.extension().is_some_and(|e| e == "rec");
    let folder = if is_rec {
        report.parent().unwrap_or(report)
    } else {
        report
    };
    let name = folder
        .file_name()
        .map_or(String::new(), |n| n.to_string_lossy().into_owned());
    let relative = relative_to(report, project_root);
    let issue = issue_id(&name);
    match (issue, relative) {
        (Some(id), Some(rel)) => format!("issue {id} ({rel})"),
        (Some(id), None) => format!("issue {id}"),
        (None, Some(rel)) => rel,
        (None, None) => format!("report folder {name} (outside the project)"),
    }
}

/// `E-0042` from a folder named `E-0042-files` (the adopter's name for a report's files).
fn issue_id(folder_name: &str) -> Option<String> {
    let id = folder_name.strip_suffix("-files")?;
    let digits = id.strip_prefix("E-")?;
    (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())).then(|| id.to_string())
}

/// `path` from the project folder with forward slashes, if it's inside it. A relative path is taken as already from
/// the project folder (the harness runs there); an absolute one must start with the project folder (both are
/// resolved first, so `..` and different spellings still match).
fn relative_to(path: &Path, project_root: &Path) -> Option<String> {
    if path.is_relative() && !path.starts_with("..") {
        return Some(path.to_string_lossy().replace('\\', "/"));
    }
    let full = std::fs::canonicalize(path).ok()?;
    let root = std::fs::canonicalize(if project_root.as_os_str().is_empty() {
        Path::new(".")
    } else {
        project_root
    })
    .ok()?;
    let rel = full.strip_prefix(&root).ok()?;
    Some(rel.to_string_lossy().replace('\\', "/"))
}

/// Copy one file, with the reason if it fails.
fn copy(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::copy(from, to)
        .map(|_| ())
        .map_err(|e| format!("can't copy {} to {}: {e}", from.display(), to.display()))
}

/// A path as a script writes it: from the project folder when it's inside it, with forward slashes.
fn shown(path: &Path, project_root: &Path) -> String {
    let rel = path.strip_prefix(project_root).unwrap_or(path);
    rel.to_string_lossy().replace('\\', "/")
}

/// The script file's text. `source`: the report as [`source_label`] names it.
fn script_text(
    name: &str,
    source: &str,
    scenario: &str,
    rec_path: &str,
    ticks: u64,
    expect_fail_until: Option<&str>,
) -> String {
    let quote = |s: &str| ron::to_string(s).unwrap_or_else(|_| "\"\"".into());
    let marker = match expect_fail_until {
        Some(until) => format!(
            "    expect_fail: (until: {}, checks: [\"Suspicious\", \"NeverInsideSolid\"]),\n",
            quote(until)
        ),
        None => String::new(),
    };
    format!(
        "// Generated by `sa_harness --replay <report> --to-script {name}` (report key, plan G-0026 step 6).\n\
         // It replays the report's recording ({ticks} ticks, copied into {rec_path}) tick for tick, and FAILS while\n\
         // the bug it shows is still there: a suspicious detector event, or the player inside solid ground.\n\
         // Source report: {source}. Add checks freely; keep the Replay step first.\n\
         // Once the bug is fixed the exact replay differs (the fix changes what happens): then swap `Replay` for\n\
         // `ReplayInputs` (the recording's inputs, a difference allowed) and delete the expect_fail line.\n\
         #![enable(implicit_some)]\n(\n    title: {title},\n    description: {desc},\n    scenario: {scenario_q},\n{marker}    steps: [\n        Replay({rec_q}),\n        Check(Suspicious(max: 0)),\n        Check(NeverInsideSolid),\n    ],\n)\n",
        title = quote(&format!("Report replay: {name}")),
        desc = quote(
            "A bug report's recording, replayed tick for tick: no suspicious event and never inside solid ground."
        ),
        scenario_q = quote(scenario),
        rec_q = quote(rec_path),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Step, run_headless, run_headless_with};

    /// Round trip: record a script, put its recording in a report-like folder, make a script from it, and the
    /// generated script reproduces the original's fingerprint and passes.
    #[test]
    fn a_recorded_script_round_trips_through_to_script() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let (scripts, scenarios) = (root.join("scripts"), root.join("scenarios"));
        let (orig, session) =
            run_headless_with(&scripts, &scenarios, "dig-hole", &[Step::Record(true)]).unwrap();
        let unique = format!("{}-{}", std::process::id(), orig.ticks);
        let tmp = root.join("target/agent/tmp/to-script").join(&unique);
        let report = tmp.join("2026-12-20-184501-f9");
        std::fs::create_dir_all(&report).unwrap();
        std::fs::write(
            report.join("inputs.rec"),
            session.recording().unwrap().to_bytes(),
        )
        .unwrap();
        std::fs::write(report.join("start.txt"), "scenario: default\n").unwrap();
        let gen_dir = tmp.join("scripts");
        // Fix run 5: a publish.json of the test's own (never the project's), so the exclude line can be checked.
        let publish = tmp.join("publish.json");
        std::fs::write(
            &publish,
            "{\n  \"exclude\": [\n    \"scripts/fixtures/**\"\n  ]\n}\n",
        )
        .unwrap();
        let (file, said) = to_script(
            &report,
            "dig-hole-report",
            &gen_dir,
            &root,
            None,
            Some(&publish),
        )
        .unwrap();
        assert!(
            gen_dir
                .join("fixtures/dig-hole-report/inputs.rec")
                .is_file()
        );
        assert!(gen_dir.join("fixtures/dig-hole-report/start.txt").is_file());
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("Replay(\"target/agent/tmp/to-script/"));
        // Fix run 5: the source is named from the project folder, never as an absolute path.
        assert!(
            text.contains("// Source report: target/agent/tmp/to-script/"),
            "{text}"
        );
        assert!(!text.contains(":/Users") && !text.contains("C:"), "{text}");
        // Fix run 5: the new script is in publish.json's exclude list (its fixtures were already covered).
        let listed = std::fs::read_to_string(&publish).unwrap();
        let script_line =
            format!("\"target/agent/tmp/to-script/{unique}/scripts/dig-hole-report.ron\"");
        assert!(listed.contains(&script_line), "{listed}");
        assert!(said.starts_with("publish.json: added"), "{said}");
        let (gen_report, _) = run_headless(&gen_dir, &scenarios, "dig-hole-report").unwrap();
        assert!(
            gen_report.ok(),
            "{}\n{}",
            gen_report.summary("gen"),
            gen_report.log.join("\n")
        );
        assert_eq!(
            gen_report.fingerprint, orig.fingerprint,
            "the same world and pieces at the end"
        );
        assert!(
            to_script(&report, "dig-hole-report", &gen_dir, &root, None, None).is_err(),
            "never overwrites"
        );
        assert!(to_script(&report, "Bad Name", &gen_dir, &root, None, None).is_err());
    }

    /// Fix run 5: how a script names its report: the issue id for an adopted folder, a path from the project, or
    /// only the folder's name when it's outside the project (never an absolute path).
    #[test]
    fn the_source_is_named_without_an_absolute_path() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        assert_eq!(
            source_label(Path::new("notes/issues/E-0010-files"), &root),
            "issue E-0010 (notes/issues/E-0010-files)"
        );
        let outside = std::env::temp_dir().join("E-0099-files");
        let label = source_label(&outside, &root);
        assert!(label.starts_with("issue E-0099"), "{label}");
        assert!(!label.contains(':') && !label.contains("Users"), "{label}");
        let plain = std::env::temp_dir().join("2026-12-20-184501-f9");
        assert_eq!(
            source_label(&plain, &root),
            "report folder 2026-12-20-184501-f9 (outside the project)"
        );
    }

    /// `--expect-fail` writes the marker naming exactly the two generated checks.
    #[test]
    fn expect_fail_marks_the_generated_checks() {
        let text = script_text(
            "x",
            "issue E-0001",
            "default",
            "scripts/fixtures/x/inputs.rec",
            5,
            Some("N-0031 fix"),
        );
        assert!(text.contains(
            "expect_fail: (until: \"N-0031 fix\", checks: [\"Suspicious\", \"NeverInsideSolid\"]),"
        ));
        let script = crate::parse(&text).unwrap();
        assert_eq!(script.expect_fail.unwrap().until, "N-0031 fix");
    }
}
