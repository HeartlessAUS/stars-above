//! `sa_harness -- --perf`: the run where real-time budgets pass or fail.
//!
//! ```text
//! cargo run --profile play --target-dir target/agent -p sa_harness -- --perf             every script with a budget
//! cargo run --profile play --target-dir target/agent -p sa_harness -- --perf net-orbit   just this one
//! ```
//!
//! WHY a run of its own (fix run 20): a `TickBudget` check ("no tick took longer than 8 ms") reads the PC's clock, so
//! its answer depends on what else the PC is doing. In the gate it failed good code whenever another build was
//! running, which teaches people to rerun until it's green. So `--all` only prints what those checks measured
//! (`TIMING` lines), and this run judges them: only the scripts that hold one (`TIMING_CHECKS` in `lib.rs`), one at a
//! time. The budgets themselves are the same numbers, in the same scripts.
//!
//! Run it with nothing else working on the PC, when speed is the question: before a milestone closes and after a
//! change to the tick. Exit code 1 if a budget is broken (or any other check in those scripts fails), 2 if there was
//! nothing to judge.

use crate::print_report;
use sa_harness::{Step, run_judging_timing};
use std::path::Path;
use std::process::ExitCode;

/// Run `names` one after another with their real-time checks judged; print each one's line and what it measured, then
/// a closing `PERF` line. Every name must hold such a check: judging nothing must never look like a pass.
pub fn perf_main(
    scripts: &Path,
    scenarios: &Path,
    names: &[String],
    first: &[Step],
    suffix: &str,
) -> ExitCode {
    let without: Vec<&str> = (names.iter())
        .filter(|n| !crate::measures_real_time(scripts, n))
        .map(String::as_str)
        .collect();
    if names.is_empty() || !without.is_empty() {
        println!(
            "ERROR --perf: no real-time check ({}) to judge{}",
            sa_harness::TIMING_CHECKS.join(", "),
            if without.is_empty() {
                " in any script".to_string()
            } else {
                format!(" in: {} (or it can't be read)", without.join(", "))
            }
        );
        return ExitCode::from(2);
    }
    let mut failed = 0;
    for name in names {
        match run_judging_timing(scripts, scenarios, name, first) {
            Ok((report, _)) => failed += usize::from(!print_report(name, &report, suffix)),
            Err(e) => {
                failed += 1;
                println!("ERROR {name}: {e}");
            }
        }
    }
    println!("{}", closing_line(names.len(), failed));
    if failed > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// The last line: how many scripts kept to their budgets, and what to do about one that didn't.
fn closing_line(scripts: usize, failed: usize) -> String {
    let build = if cfg!(debug_assertions) {
        " (dev build: slower than the game you play; add `--profile play` for real numbers)"
    } else {
        ""
    };
    let advice = if failed > 0 {
        "; if anything else was working on the PC, stop it and run this again before believing a broken budget"
    } else {
        ""
    };
    format!(
        "PERF {scripts} scripts, one at a time: {} passed, {failed} failed{build}{advice}",
        scripts - failed
    )
}
