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
        let values = ["spike0", "spike1"];
        (args.iter())
            .filter(|a| !a.starts_with("--") && !values.contains(&a.as_str()))
            .cloned()
            .collect()
    };
    if names.is_empty() {
        eprintln!(
            "Usage: cargo run -p sa_harness -- <script name> | --all  [--water-model spike0|spike1]   (run in the project folder)"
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

/// The steps the command line puts before every script's own: `--water-model spike0` (or `spike1`, the default).
fn first_steps(args: &[String]) -> Result<Vec<Step>, String> {
    let Some(i) = args.iter().position(|a| a == "--water-model") else {
        return Ok(Vec::new());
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
    Ok(vec![Step::Debug(DebugCmd::Water(WaterCmd::Model(model)))])
}
