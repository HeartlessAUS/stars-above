//! Fix run 20: the command line really keeps real-time budgets out of the ordinary run and really fails them in
//! `--perf`. Runs the built `sa_harness` program itself, in a small project folder of its own under
//! `target/agent/test-perf/`, with three scripts: a budget nobody can meet (0 ms), one everybody meets, and one with
//! no budget at all.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Make the little project: `scripts/` (written here) and `scenarios/default.ron` (the game's own).
fn little_project() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = root
        .join("target/agent/test-perf")
        .join(std::process::id().to_string());
    for folder in ["scripts", "scenarios"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
    }
    std::fs::copy(
        root.join("scenarios/default.ron"),
        dir.join("scenarios/default.ron"),
    )
    .unwrap();
    for (name, checks) in [
        ("broken-budget", "Check(TickBudget(max_ms: 0.0))"),
        ("easy-budget", "Check(TickBudget(max_ms: 600000.0))"),
        ("no-budget", "Check(OnGround(true))"),
    ] {
        let text = format!("(scenario: \"default\", steps: [Wait(30), {checks}])");
        std::fs::write(dir.join(format!("scripts/{name}.ron")), text).unwrap();
    }
    dir
}

/// Run the harness in `dir`; its exit code and everything it printed.
fn harness(dir: &Path, args: &[&str]) -> (Option<i32>, String) {
    let Output { status, stdout, .. } = Command::new(env!("CARGO_BIN_EXE_sa_harness"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("sa_harness starts");
    (status.code(), String::from_utf8_lossy(&stdout).into_owned())
}

/// Does a line of `out` start with `start`?
fn has_line(out: &str, start: &str) -> bool {
    out.lines().any(|l| l.starts_with(start))
}

#[test]
fn perf_fails_a_broken_budget_and_the_ordinary_run_only_prints_it() {
    let dir = little_project();

    // The gate: a broken budget is printed, and doesn't fail anything.
    let (code, out) = harness(&dir, &["--all"]);
    assert_eq!(code, Some(0), "{out}");
    assert!(has_line(&out, "PASS broken-budget"), "{out}");
    let timing = (out.lines()).find(|l| l.starts_with("TIMING broken-budget: TickBudget"));
    assert!(timing.is_some_and(|l| l.contains("OVER BUDGET")), "{out}");
    assert!(has_line(&out, "TIMING easy-budget: TickBudget"), "{out}");

    // The performance run: only the scripts with a budget, and the broken one FAILS it.
    let (code, out) = harness(&dir, &["--perf"]);
    assert_eq!(code, Some(1), "{out}");
    assert!(has_line(&out, "FAIL broken-budget"), "{out}");
    assert!(has_line(&out, "PASS easy-budget"), "{out}");
    assert!(!out.contains("no-budget"), "{out}");
    assert!(
        has_line(&out, "PERF 2 scripts, one at a time: 1 passed, 1 failed"),
        "{out}"
    );

    // One script by name; and judging nothing is an error, never a pass.
    let (code, out) = harness(&dir, &["--perf", "easy-budget"]);
    assert_eq!(code, Some(0), "{out}");
    let (code, out) = harness(&dir, &["--perf", "no-budget"]);
    assert_eq!(code, Some(2), "{out}");
    let (code, _) = harness(&dir, &["--perf", "no-such-script"]);
    assert_eq!(code, Some(2));

    tidy(&dir);
}

/// Delete the little project: its files one at a time, then the empty folders.
fn tidy(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            tidy(&path);
        } else {
            let _ = std::fs::remove_file(path);
        }
    }
    let _ = std::fs::remove_dir(dir);
}
