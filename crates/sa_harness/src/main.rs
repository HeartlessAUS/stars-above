//! Run test scripts without a window, from the command line.
//!
//! ```text
//! cargo run -p sa_harness -- dig-hole                        one script (scripts/dig-hole.ron)
//! cargo run -p sa_harness -- --all                           every script in scripts/
//! cargo run -p sa_harness -- --all --water-model spike0      every script on Spike 0's water (Spike 1 M2)
//! ```
//! Run it in the project folder. Prints one PASS/FAIL line per script (plus the log of any failure) and saves
//! each full report to `target/agent/reports/<name>.ron`. Exits with code 1 if anything failed, so agents and
//! scripts can tell at a glance.
//!
//! `--water-model spike0` adds `Debug(Water(Model(Spike0)))` before every script's first step: with it, every script
//! written before Spike 1 M2 must print exactly main's fingerprint (the proof that Spike 0's water is kept whole).
//!
//! `--first '<step>'` (Spike 1 M1 run 2; repeatable) adds any step, written as in a script, before every script's
//! first step, e.g. `--first 'Debug(Space(SubstepsFrom(FastestAnywhere)))'` or `--first 'Debug(Space(AirDrag(0.0)))'`.
//! WHY: to prove which setting a changed fingerprint comes from, run everything with that setting switched back and
//! compare with the old fingerprints.

use sa_harness::{Step, list, run_headless_with};
use sa_net::{DebugCmd, WaterCmd, WaterModel};
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let scripts = Path::new("scripts");
    let scenarios = Path::new("scenarios");
    let first = match first_steps(&args) {
        Ok(steps) => steps,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let names = if args.iter().any(|a| a == "--all") {
        list(scripts)
    } else {
        script_names(&args)
    };
    if names.is_empty() {
        eprintln!(
            "Usage: cargo run -p sa_harness -- <script name> | --all  [--water-model spike0|spike1] [--first '<step>']   (run in the project folder)"
        );
        return ExitCode::from(2);
    }
    let mut failed = 0;
    for name in &names {
        match run_headless_with(scripts, scenarios, name, &first) {
            Ok((report, _)) => {
                println!("{}", report.summary(name));
                if !report.passed {
                    failed += 1;
                    for line in &report.log {
                        println!("    {line}");
                    }
                }
                match report.save(Path::new("target/agent/reports"), name) {
                    Ok(p) => println!("    report: {}", p.display()),
                    Err(e) => eprintln!("    couldn't save the report: {e}"),
                }
            }
            Err(e) => {
                failed += 1;
                println!("ERROR {name}: {e}");
            }
        }
    }
    if failed > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// The script names on the command line: every argument that isn't a `--flag` or a flag's value.
fn script_names(args: &[String]) -> Vec<String> {
    let mut names = Vec::new();
    let mut skip_next = false;
    for a in args {
        if skip_next {
            skip_next = false;
        } else if a == "--water-model" || a == "--first" {
            skip_next = true; // its value follows
        } else if !a.starts_with("--") {
            names.push(a.clone());
        }
    }
    names
}

/// The steps the command line puts before every script's own: `--water-model spike0` (or `spike1`, the default) and
/// every `--first '<step>'`, in the order given.
fn first_steps(args: &[String]) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    for (i, a) in args.iter().enumerate() {
        if a == "--first" {
            let text = args
                .get(i + 1)
                .ok_or("--first needs a step, e.g. 'Wait(1)'")?;
            let step: Step =
                ron::from_str(text).map_err(|e| format!("--first {text:?} isn't a step: {e}"))?;
            steps.push(step);
        }
    }
    let Some(i) = args.iter().position(|a| a == "--water-model") else {
        return Ok(steps);
    };
    let model = match args.get(i + 1).map(String::as_str) {
        Some("spike0") => WaterModel::Spike0,
        Some("spike1") => WaterModel::Spike1,
        other => {
            return Err(format!(
                "--water-model needs spike0 or spike1, not {other:?}"
            ));
        }
    };
    steps.insert(0, Step::Debug(DebugCmd::Water(WaterCmd::Model(model))));
    Ok(steps)
}
