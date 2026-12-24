//! `rush`: everyone lands somewhere new at once. While `--players` planets play, `--arrive` new ones are asked for in
//! the same moment and built on `--build-threads` threads beside the workers; each joins as soon as it is ready.
//!
//! What to look at: how long one planet takes to build, how long the last player waits, and whether the planets that
//! were already playing feel any of it.

use super::Bench;
use crate::keeper::{Keeper, Kept, Sample};
use crate::measure::{Summary, summary};
use crate::planet::{GamePlanet, Spec};
use crate::report::{Table, count, num, others, text};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// How one new planet's building went.
struct Built {
    took: Duration,
    generate: Duration,
    ready_at: Duration,
}

/// One rush in each pace, for each number of workers.
pub fn run(bench: &mut Bench) -> Result<(), String> {
    let n = bench.about_twenty();
    let (arrive, threads) = (bench.o.arrive, bench.o.build_threads);
    let ask_at = bench.time().mul_f64(0.25);
    let mut table = Table::new(
        format!("{arrive} new planets asked for at once while {n} play ({threads} build threads)"),
        format!(
            "They are asked for {:.1} s into the run. \"Before\", \"while building\" and \"after\" count only the {n} \
             planets that were there from the start. \"New\" = the new planets' own first ticks (nothing warmed them \
             up). \"Of that, the planet\" = making the bare world from its seed; the rest is its structures, server, \
             physics ground and water.",
            ask_at.as_secs_f64()
        ),
        &[
            "pace",
            "workers",
            "ready",
            "one took s (avg)",
            "of that, the planet s",
            "longest wait s",
            "late % before",
            "while building",
            "after",
            "too late by ms (p99), building",
            "new: worst tick ms",
            "new: late %",
            "other programs %",
        ],
    );
    for workers in bench.o.workers.clone() {
        for pace in bench.o.paces.clone() {
            let planets = bench.build(&bench.ordinary_mix(n))?;
            let new: Vec<Spec> = (bench.ordinary_mix(n + arrive).into_iter().skip(n)).collect();
            let scenarios = bench.o.scenarios.clone();
            let log: Mutex<Vec<Built>> = Mutex::new(Vec::new());
            let bring = |keeper: &Keeper<'_, GamePlanet>| {
                std::thread::sleep(ask_at);
                let next = AtomicUsize::new(0);
                std::thread::scope(|s| {
                    for _ in 0..threads {
                        s.spawn(|| {
                            while !keeper.is_over() {
                                let i = next.fetch_add(1, Ordering::Relaxed);
                                let Some(spec) = new.get(i) else { break };
                                let Ok(p) = GamePlanet::build(*spec, &scenarios) else {
                                    break; // the same scenarios just worked for the first planets
                                };
                                if let Ok(mut log) = log.lock() {
                                    log.push(Built {
                                        took: p.built.total,
                                        generate: p.built.generate,
                                        ready_at: keeper.now(),
                                    });
                                }
                                keeper.add(p);
                            }
                        });
                    }
                });
            };
            let rules = bench.on_the_clock(pace, workers);
            let (done, busy) = bench.keep(planets, &rules, Some(bring));
            let log = log.into_inner().unwrap_or_default();
            let last = (log.iter().map(|b| b.ready_at))
                .max()
                .unwrap_or(ask_at)
                .min(done.wall);
            let (old, fresh) = done.planets.split_at(n);
            let before = between(old, Duration::ZERO, ask_at);
            let during = between(old, ask_at, last);
            let after = between(old, last, done.wall);
            let first_ticks = summary(fresh.iter().flat_map(|k| &k.samples));
            let average = |of: fn(&Built) -> Duration| {
                log.iter().map(|b| of(b).as_secs_f64()).sum::<f64>() / log.len().max(1) as f64
            };
            table.row(vec![
                text(pace.name()),
                count(workers),
                text(format!("{} of {arrive}", log.len())),
                num(average(|b| b.took), 2),
                num(average(|b| b.generate), 2),
                num((last - ask_at.min(last)).as_secs_f64(), 1),
                num(before.late_pct, 2),
                num(during.late_pct, 2),
                num(after.late_pct, 2),
                num(during.over_p99_ms, 1),
                num(first_ticks.worst_ms, 1),
                num(first_ticks.late_pct, 2),
                others(busy),
            ]);
            if log.len() < arrive {
                bench.report.remark(format!(
                    "only {} of {arrive} new planets were ready before the run ended; a longer --seconds shows the rest",
                    log.len()
                ));
            }
        }
    }
    bench.report.table(table);
    Ok(())
}

/// The ticks these planets started between two moments of the run.
fn between(planets: &[Kept<GamePlanet>], from: Duration, to: Duration) -> Summary {
    let (from, to) = (from.as_micros() as u32, to.as_micros() as u32);
    let inside = |s: &&Sample| (from..to).contains(&s.at_us);
    summary(planets.iter().flat_map(|k| &k.samples).filter(inside))
}
