//! Run test scripts without a window, from the command line.
//!
//! ```text
//! cargo run -p sa_harness -- dig-hole                        one script (scripts/dig-hole.ron)
//! cargo run -p sa_harness -- --all                           every script in scripts/
//! cargo run -p sa_harness -- --all --water-model spike0      every script on Spike 0's water (Spike 1 M2)
//! ```
//! Run it in the project folder. Prints one PASS/FAIL line per script (plus the log of any failure) and saves
//! each full report to `target/agent/reports/<name>.ron`. Exits with code 1 if anything failed, so agents and
//! scripts can tell at a glance. A fail-first script (Spike 1 M3, `expect_fail` in the script) that fails exactly as
//! it says prints XFAIL with its log and doesn't count as a failure; if it passes, that's a FAIL (remove the marker).
//!
//! `--water-model spike0` adds `Debug(Water(Model(Spike0)))` before every script's first step: with it, every script
//! written before Spike 1 M2 must print exactly main's fingerprint (the proof that Spike 0's water is kept whole).
//!
//! `--floating-model spike0` (Spike 1 M3, A5) adds `Debug(Floating(Model(Spike0)))` the same way: with it, every
//! script written before M3 must print exactly M3 A0's fingerprints (Spike 0's floating kept whole).
//!
//! `--first '<step>'` (Spike 1 M1 run 2; repeatable) adds any step, written as in a script, before every script's
//! first step, e.g. `--first 'Debug(Space(SubstepsFrom(FastestAnywhere)))'` or `--first 'Debug(Space(AirDrag(0.0)))'`.
//! WHY: to prove which setting a changed fingerprint comes from, run everything with that setting switched back and
//! compare with the old fingerprints.

use sa_harness::{Step, list, run_headless_with};
use sa_net::{DebugCmd, FloatingCmd, FloatingModel, WaterCmd, WaterModel};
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
            "Usage: cargo run -p sa_harness -- <script name> | --all  [--water-model spike0|spike1] [--floating-model spike0|spike1] [--first '<step>']   (run in the project folder)"
        );
        return ExitCode::from(2);
    }
    let mut failed = 0;
    for name in &names {
        match run_headless_with(scripts, scenarios, name, &first) {
            Ok((report, _)) => {
                println!("{}", report.summary(name));
                // A fail-first script that failed as expected (XFAIL, Spike 1 M3) still shows what it measured.
                if !report.passed || !report.ok() {
                    for line in &report.log {
                        println!("    {line}");
                    }
                }
                if !report.ok() {
                    failed += 1;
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
        } else if a == "--water-model" || a == "--floating-model" || a == "--first" {
            skip_next = true; // its value follows
        } else if !a.starts_with("--") {
            names.push(a.clone());
        }
    }
    names
}

/// The steps the command line puts before every script's own: `--water-model spike0` (or `spike1`, the default),
/// `--floating-model spike0` (or `spike1`, the default; Spike 1 M3) and every `--first '<step>'`, in the order given.
/// The model switches go first, so a `--first` step already sees them.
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
    if let Some(model) = floating_model(args)? {
        steps.insert(
            0,
            Step::Debug(DebugCmd::Floating(FloatingCmd::Model(model))),
        );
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

/// The model `--floating-model <name>` asks for (Spike 1 M3, A5), if the flag is there. The names are
/// `FloatingModel::name`'s (`spike1`, `spike0`).
fn floating_model(args: &[String]) -> Result<Option<FloatingModel>, String> {
    let Some(i) = args.iter().position(|a| a == "--floating-model") else {
        return Ok(None);
    };
    let name = args.get(i + 1).map(String::as_str);
    match name.and_then(FloatingModel::from_name) {
        Some(m) => Ok(Some(m)),
        None => Err(format!(
            "--floating-model needs spike0 or spike1, not {name:?}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(text: &str) -> Vec<String> {
        text.split(' ').map(String::from).collect()
    }

    /// `--floating-model spike0` puts the model switch before every script's first step (ahead of any `--first`),
    /// its value isn't taken for a script name, and a wrong name is refused.
    #[test]
    fn the_floating_model_flag_goes_before_every_script() {
        let a = args("--all --first Wait(1) --floating-model spike0");
        let steps = first_steps(&a).unwrap();
        let switch = Step::Debug(DebugCmd::Floating(FloatingCmd::Model(
            FloatingModel::Spike0,
        )));
        assert_eq!(format!("{:?}", steps[0]), format!("{switch:?}"));
        assert_eq!(steps.len(), 2);
        assert!(script_names(&a).is_empty(), "spike0 isn't a script");
        assert!(first_steps(&args("--floating-model spike9")).is_err());
        assert!(first_steps(&args("--floating-model")).is_err());
        assert_eq!(
            first_steps(&args("dig-hole")).unwrap().len(),
            0,
            "no flag, no steps"
        );
    }
}
