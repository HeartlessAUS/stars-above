//! `physbench`: run the physics tests and print a results table.
//!
//! Usage: `physbench --threads 4 [--engine rapier|avian|both] [--only name,name] [--out results.tsv]`
//! Each thread count must run in its own process (Bevy's thread pools are global): `bench.cmd` does that.

use physbench::avian_backend::AvianBackend;
use physbench::backend::Backend;
use physbench::rapier_backend::RapierBackend;
use physbench::run::{Outcome, run};
use physbench::scene;
use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let threads: usize = arg("--threads").and_then(|t| t.parse().ok()).unwrap_or(1);
    let engine = arg("--engine").unwrap_or_else(|| "both".into());
    let only: Option<Vec<String>> = arg("--only").map(|s| s.split(',').map(String::from).collect());
    let out = arg("--out");

    let mut results: Vec<Outcome> = Vec::new();
    for s in scene::all() {
        if only.as_ref().is_some_and(|o| !o.contains(&s.name)) {
            continue;
        }
        for e in ["rapier", "avian"] {
            if engine != "both" && engine != e {
                continue;
            }
            let mut backend: Box<dyn Backend> = if e == "rapier" {
                Box::new(RapierBackend::new(threads))
            } else {
                Box::new(AvianBackend::new(threads))
            };
            let mut o = run(&s, backend.as_mut(), threads);
            // Determinism: run the collapse again from scratch; the fingerprint must match.
            if s.name == "collapse" {
                let mut again: Box<dyn Backend> = if e == "rapier" {
                    Box::new(RapierBackend::new(threads))
                } else {
                    Box::new(AvianBackend::new(threads))
                };
                let o2 = run(&s, again.as_mut(), threads);
                o.checks.push((
                    "same result twice".into(),
                    if o2.hash == o.hash {
                        "yes".into()
                    } else {
                        "NO".into()
                    },
                ));
            }
            // Ship flights are chaotic: fly 4 more slightly different times and count crate escapes overall.
            if s.name.starts_with("ship-") {
                let mut lost = escaped_count(&o);
                for v in 1..5 {
                    let sv = scene::ship_cargo_variant(s.name == "ship-crash", v);
                    let mut b: Box<dyn Backend> = if e == "rapier" {
                        Box::new(RapierBackend::new(threads))
                    } else {
                        Box::new(AvianBackend::new(threads))
                    };
                    lost += escaped_count(&run(&sv, b.as_mut(), threads));
                }
                o.checks.insert(
                    0,
                    (
                        "over 5 flights, crates lost".into(),
                        format!("{lost} of 60"),
                    ),
                );
            }
            // The dig test again WITHOUT waking bodies near the dig: shows what the engine does on its own.
            if s.name == "dig-under-pile" {
                let mut raw_b: Box<dyn Backend> = if e == "rapier" {
                    Box::new(RapierBackend::new(threads))
                } else {
                    Box::new(AvianBackend::new(threads))
                };
                raw_b.set_wake_on_dig(false);
                let o2 = run(&s, raw_b.as_mut(), threads);
                let v = o2
                    .checks
                    .iter()
                    .find(|(k, _)| k.starts_with("floating"))
                    .map(|(_, v)| v.clone())
                    .unwrap_or_default();
                o.checks.push(("floating without our wake rule".into(), v));
            }
            print_row(&o);
            results.push(o);
        }
    }
    if let Some(path) = out {
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .expect("results file");
        for o in &results {
            let checks: Vec<String> = o.checks.iter().map(|(k, v)| format!("{k}: {v}")).collect();
            writeln!(
                f,
                "{}\t{}\t{}\t{}\t{:.3}\t{:.3}\t{:.3}\t{}\t{:.0}\t{}\t{}\t{}\t{}",
                o.scene,
                o.engine,
                o.threads,
                o.bodies,
                o.ms_mean,
                o.ms_p95,
                o.ms_max,
                o.settled_s
                    .map(|s| format!("{s:.1}"))
                    .unwrap_or("never".into()),
                o.asleep_pct,
                o.in_ground,
                o.fell_out,
                o.broken,
                checks.join("; ")
            )
            .unwrap();
        }
    }
}

/// The number from the "crates left the hold" check.
fn escaped_count(o: &Outcome) -> u32 {
    o.checks
        .iter()
        .find(|(k, _)| k == "crates left the hold")
        .and_then(|(_, v)| v.split_whitespace().next()?.parse().ok())
        .unwrap_or(0)
}

fn print_row(o: &Outcome) {
    let checks: Vec<String> = o.checks.iter().map(|(k, v)| format!("{k}: {v}")).collect();
    println!(
        "{:<15} {:<13} t{} {:>5} bodies | {:>7.2} ms avg {:>7.2} p95 {:>7.2} max | settled {:>5} | asleep {:>3.0}% | in ground {} fell {} broken {} | {}",
        o.scene,
        o.engine,
        o.threads,
        o.bodies,
        o.ms_mean,
        o.ms_p95,
        o.ms_max,
        o.settled_s
            .map(|s| format!("{s:.1}s"))
            .unwrap_or("never".into()),
        o.asleep_pct,
        o.in_ground,
        o.fell_out,
        o.broken,
        checks.join("; ")
    );
}
