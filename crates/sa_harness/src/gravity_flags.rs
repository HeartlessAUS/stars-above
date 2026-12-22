//! # Running scripts at other gravities (gravity-everywhere plan, slice S0)
//!
//! **What it's for.** Hearty: gravity "will be changing alot", so every system must be checked at other gravities,
//! not only Earth's. Two command-line flags do it without touching any script:
//!
//! ```text
//! --gravity 0.16                      every script runs at 0.16 g (sugar for --first 'Debug(Gravity(0.16))');
//!                                     each PASS/FAIL line ends "| at 0.16 g (Moon)"
//! --gravity-sweep 0.16,0.38,1,2.5,4   every script at every gravity; one table: script × g → PASS / FAIL n / XFAIL,
//!                                     then each failure's first line (what it measured). Also written to
//!                                     target/agent/gravity-sweep.md
//! ```
//!
//! **The sweep is a report, not a gate.** Most scripts were written with Earth's timings (a jump that clears a gap at
//! 1 g falls short at 4 g), so many fail elsewhere for honest reasons. The table shows which systems hold up, and the
//! exit code is 0 unless a script couldn't run at all.
//!
//! The gravity step goes AFTER the other `--first` steps (and the model switches), so a script's own gravity
//! step, if it has one, still wins: the 8 gravity scripts keep their own gravity.

use crate::side_by_side;
use sa_harness::{Report, Step, run_headless_with};
use sa_net::DebugCmd;
use std::fmt::Write as _;
use std::path::Path;

/// Where `--gravity-sweep` also writes its table (Markdown, for plans and reports).
const SWEEP_FILE: &str = "target/agent/gravity-sweep.md";

/// The gravity `--gravity <g>` asks for, if the flag is there (held to the game's own 0.05..5 g range by the server,
/// like the F5 row). An unreadable number is an error.
pub fn gravity_flag(args: &[String]) -> Result<Option<f64>, String> {
    let Some(i) = args.iter().position(|a| a == "--gravity") else {
        return Ok(None);
    };
    let text = args.get(i + 1).map(String::as_str).unwrap_or("");
    match text.parse::<f64>() {
        Ok(g) if g.is_finite() && g > 0.0 => Ok(Some(g)),
        _ => Err(format!(
            "--gravity needs a number of g above 0, e.g. 0.16, not {text:?}"
        )),
    }
}

/// The gravities `--gravity-sweep 0.16,1,2.5` asks for, if the flag is there.
pub fn sweep_flag(args: &[String]) -> Result<Option<Vec<f64>>, String> {
    let Some(i) = args.iter().position(|a| a == "--gravity-sweep") else {
        return Ok(None);
    };
    let text = args.get(i + 1).map(String::as_str).unwrap_or("");
    let gs: Result<Vec<f64>, _> = text.split(',').map(|p| p.trim().parse::<f64>()).collect();
    match gs {
        Ok(gs) if !gs.is_empty() && gs.iter().all(|g| g.is_finite() && *g > 0.0) => Ok(Some(gs)),
        _ => Err(format!(
            "--gravity-sweep needs gravities above 0 separated by commas, e.g. 0.16,1,2.5, not {text:?}"
        )),
    }
}

/// The step that sets gravity `g` before a script (what `--gravity` adds).
pub fn gravity_step(g: f64) -> Step {
    Step::Debug(DebugCmd::Gravity(g))
}

/// The end of a PASS/FAIL line run with `--gravity`: " | at 0.16 g (Moon)". After the fingerprint, so
/// `bench/agent/fingerprints.sh` still reads the name and fingerprint.
pub fn line_suffix(g: f64) -> String {
    format!(" | at {}", sa_server::gravity_label(g))
}

/// One cell of the sweep table.
struct Cell {
    /// "PASS", "XFAIL", "FAIL 2" (failed checks) or "ERROR".
    text: String,
    /// The first failure (what it measured), for the details below the table.
    first_failure: Option<String>,
}

/// Run one script at gravity `g` (after `first`) and sum it up as a cell.
fn run_cell(scripts: &Path, scenarios: &Path, name: &str, first: &[Step], g: f64) -> Cell {
    let mut steps = first.to_vec();
    steps.push(gravity_step(g));
    match run_headless_with(scripts, scenarios, name, &steps) {
        Ok((report, _)) => cell_of(&report),
        Err(e) => Cell {
            text: "ERROR".into(),
            first_failure: Some(e),
        },
    }
}

/// A finished run as a cell: its verdict, with the failed-check count on a FAIL.
fn cell_of(report: &Report) -> Cell {
    let verdict = report.verdict();
    let text = match verdict {
        "FAIL" => format!("FAIL {}", report.failures.len().max(1)),
        other => other.to_string(),
    };
    let first_failure = (verdict == "FAIL").then(|| {
        report
            .failures
            .first()
            .cloned()
            .unwrap_or_else(|| "(no failed check named: see the script's log)".into())
    });
    Cell {
        text,
        first_failure,
    }
}

/// `--gravity-sweep`: every script in `names` at every gravity in `gs`. Prints one `SWEEP` line per script (in name
/// order), the `RAN` / `SLOWEST` lines, then the table (and the first failure of each failing cell), and writes it
/// to [`SWEEP_FILE`]. Returns how many runs couldn't start at all (ERROR).
///
/// Side by side (speed-lab, 22 Dec 2026): one script's row (all its gravities, one after another) is one piece of
/// work, and `jobs` rows run at once (`side_by_side.rs`), with the scripts `alone` picks (they measure real time) run
/// first, one by one, as in `--all`. WHY: the sweep runs every script several times; one after another it took about
/// 95 minutes for 231 scripts at 5 gravities.
pub fn sweep_main(
    scripts: &Path,
    scenarios: &Path,
    names: &[String],
    first: &[Step],
    gs: &[f64],
    jobs: usize,
    alone: impl Fn(&str) -> bool,
) -> usize {
    let started = std::time::Instant::now();
    let row_of = |name: &str| {
        let row_started = std::time::Instant::now();
        let cells: Vec<Cell> = gs
            .iter()
            .map(|&g| run_cell(scripts, scenarios, name, first, g))
            .collect();
        (cells, row_started.elapsed().as_secs_f64())
    };
    let mut rows: Vec<(String, Vec<Cell>)> = Vec::new();
    let mut times = Vec::new();
    let alone_count = side_by_side::run_alone_first(
        names,
        jobs,
        alone,
        row_of,
        |_| (panicked_row(gs.len()), 0.0),
        |name, (cells, seconds)| {
            println!("SWEEP {name}: {}", row_text(&cells));
            times.push((name.to_string(), seconds));
            rows.push((name.to_string(), cells));
        },
    );
    let wall = started.elapsed().as_secs_f64();
    println!(
        "{}",
        side_by_side::closing_lines(&times, wall, jobs, alone_count)
    );
    let table = sweep_table(&rows, gs);
    println!("{table}");
    match std::fs::create_dir_all("target/agent").and_then(|()| std::fs::write(SWEEP_FILE, &table))
    {
        Ok(()) => println!("(also written to {SWEEP_FILE})"),
        Err(e) => eprintln!("couldn't write {SWEEP_FILE}: {e}"),
    }
    rows.iter()
        .flat_map(|(_, cells)| cells)
        .filter(|c| c.text == "ERROR")
        .count()
}

/// The row that stands in for a script whose sweep run panicked: an ERROR cell at every gravity (so it counts in
/// the exit code), the panic's own message having been printed by Rust above.
fn panicked_row(gravities: usize) -> Vec<Cell> {
    (0..gravities)
        .map(|_| Cell {
            text: "ERROR".into(),
            first_failure: Some(
                "the run panicked (Rust printed the reason above the table)".into(),
            ),
        })
        .collect()
}

/// One script's cells as a line ("PASS · FAIL 2 · PASS").
fn row_text(cells: &[Cell]) -> String {
    let texts: Vec<&str> = cells.iter().map(|c| c.text.as_str()).collect();
    texts.join(" · ")
}

/// The whole sweep as Markdown: a header, one row per script, a PASS count per gravity, then the first failure of
/// every failing cell (cut to one line).
fn sweep_table(rows: &[(String, Vec<Cell>)], gs: &[f64]) -> String {
    let labels: Vec<String> = gs.iter().map(|&g| sa_server::gravity_label(g)).collect();
    let mut out = String::from(
        "## Gravity sweep (a report, not a gate: most scripts have Earth timings)\n\n",
    );
    let _ = writeln!(out, "| script | {} |", labels.join(" | "));
    let _ = writeln!(out, "|---|{}", "---|".repeat(gs.len()));
    for (name, cells) in rows {
        let _ = writeln!(
            out,
            "| {name} | {} |",
            row_text(cells).replace(" · ", " | ")
        );
    }
    let passes: Vec<String> = (0..gs.len())
        .map(|i| {
            let ok = (rows.iter())
                .filter(|(_, c)| matches!(c[i].text.as_str(), "PASS" | "XFAIL"))
                .count();
            format!("{ok}/{}", rows.len())
        })
        .collect();
    let _ = writeln!(out, "| **pass (or XFAIL)** | {} |", passes.join(" | "));
    out.push_str("\n### First failure of each failing run\n");
    for (name, cells) in rows {
        for (cell, label) in cells.iter().zip(&labels) {
            if let Some(f) = &cell.first_failure {
                let one: String = f.split_whitespace().collect::<Vec<_>>().join(" ");
                let cut: String = one.chars().take(160).collect();
                let _ = writeln!(out, "- {name} at {label}: {cut}");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(text: &str) -> Vec<String> {
        text.split(' ').map(String::from).collect()
    }

    /// `--gravity` reads one number above 0; `--gravity-sweep` a comma list; wrong values are refused.
    #[test]
    fn the_gravity_flags_read_their_numbers() {
        assert_eq!(
            gravity_flag(&args("--all --gravity 0.16")).unwrap(),
            Some(0.16)
        );
        assert_eq!(gravity_flag(&args("--all")).unwrap(), None);
        assert!(gravity_flag(&args("--gravity moon")).is_err());
        assert!(gravity_flag(&args("--gravity 0")).is_err());
        assert!(gravity_flag(&args("--gravity")).is_err());
        assert_eq!(
            sweep_flag(&args("--gravity-sweep 0.16,1,2.5 dig-hole")).unwrap(),
            Some(vec![0.16, 1.0, 2.5])
        );
        assert!(sweep_flag(&args("--gravity-sweep 0.16,,1")).is_err());
        assert!(sweep_flag(&args("--gravity-sweep -1")).is_err());
        assert_eq!(line_suffix(0.16), " | at 0.16 g (Moon)");
    }

    /// The sweep table: a column per gravity, a pass count per column, and each failure's first line below.
    #[test]
    fn the_sweep_table_counts_and_explains() {
        let cell = |t: &str, f: Option<&str>| Cell {
            text: t.into(),
            first_failure: f.map(String::from),
        };
        let rows = vec![
            (
                "a".to_string(),
                vec![
                    cell("PASS", None),
                    cell("FAIL 1", Some("Splashed: 0 (want ≥ 100)")),
                ],
            ),
            (
                "b".to_string(),
                vec![cell("XFAIL", None), cell("PASS", None)],
            ),
        ];
        let t = sweep_table(&rows, &[1.0, 0.16]);
        assert!(
            t.contains("| script | 1 g (Earth) | 0.16 g (Moon) |"),
            "{t}"
        );
        assert!(t.contains("| a | PASS | FAIL 1 |"), "{t}");
        assert!(t.contains("| **pass (or XFAIL)** | 2/2 | 1/2 |"), "{t}");
        assert!(
            t.contains("- a at 0.16 g (Moon): Splashed: 0 (want ≥ 100)"),
            "{t}"
        );
    }
}
