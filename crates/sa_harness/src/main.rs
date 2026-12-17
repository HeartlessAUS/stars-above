//! Run test scripts without a window, from the command line.
//!
//! ```text
//! cargo run -p sa_harness -- dig-hole          one script (scripts/dig-hole.ron)
//! cargo run -p sa_harness -- --all             every script in scripts/
//! ```
//! Run it in the project folder. Prints one PASS/FAIL line per script (plus the log of any failure) and saves
//! each full report to `target/agent/reports/<name>.ron`. Exits with code 1 if anything failed, so agents and
//! scripts can tell at a glance.

use sa_harness::{list, run_headless};
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let scripts = Path::new("scripts");
    let scenarios = Path::new("scenarios");
    let names = if args.iter().any(|a| a == "--all") {
        list(scripts)
    } else {
        args.iter()
            .filter(|a| !a.starts_with("--"))
            .cloned()
            .collect()
    };
    if names.is_empty() {
        eprintln!(
            "Usage: cargo run -p sa_harness -- <script name> | --all   (run in the project folder)"
        );
        return ExitCode::from(2);
    }
    let mut failed = 0;
    for name in &names {
        match run_headless(scripts, scenarios, name) {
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
