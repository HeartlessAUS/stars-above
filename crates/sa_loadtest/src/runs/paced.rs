//! `paced`: how many planets hold 60 ticks a second? N players on N planets, on the clock, for each number of
//! planets, each way of keeping time and each number of workers asked for.

use super::{Bench, NOBODY, RENTED_CORE};
use crate::keeper::{Finished, Pace, TICK};
use crate::measure::{speed_pct, summary, workers_busy_pct};
use crate::pc;
use crate::planet::{Costs, GamePlanet};
use crate::report::{Table, count, num, others, text};

/// Run every combination asked for.
pub fn run(bench: &mut Bench) -> Result<(), String> {
    let mut table = Table::new(
        "Planets at 60 ticks a second",
        format!(
            "One player on each planet. \"Late\" = ticks that ended after that planet's next tick was due. \"Speed\" = \
             how fast the game ran on the planet that kept up worst (100 % = real time). \"Workers busy\" = work done ÷ \
             the time the workers had. The last column is an ESTIMATE, not a measurement: how many workers the same work \
             would fill on a rented server whose cores are {RENTED_CORE} times slower.",
        ),
        &[
            "planets",
            "pace",
            "workers",
            "tick avg ms",
            "p99",
            "worst",
            "late %",
            "worst planet late %",
            "ended too late by ms (p99)",
            "slowest speed %",
            "workers busy %",
            "MB a planet",
            "other programs %",
            "rented: workers filled (estimate)",
        ],
    );
    let mut each = Table::new(
        "Every planet",
        "The same runs, planet by planet.",
        &[
            "planets",
            "pace",
            "workers",
            "planet",
            "activity",
            "ticks",
            "avg ms",
            "p99",
            "worst",
            "late %",
            "speed %",
            "biggest parts (ms)",
        ],
    );
    each.on_screen = false;
    let mut result = Ok(());
    let mut went = Table::new(
        "Where the work went, all planets of a run together (% of it)",
        "The share of all the time spent, by part of the tick: what to make faster first for a whole server.",
        &["planets", "pace", "workers", "biggest parts"],
    );
    'all: for n in bench.o.players.clone() {
        for pace in bench.o.paces.clone() {
            for workers in bench.o.workers.clone() {
                println!("  {n} planets, {} pace, {workers} workers…", pace.name());
                let before = pc::memory_ours();
                let planets = match bench.build(&bench.mix(n)) {
                    Ok(p) => p,
                    Err(e) => {
                        // What was measured so far is still worth its table.
                        result = Err(format!("at {n} planets: {e}"));
                        break 'all;
                    }
                };
                let memory = before.zip(pc::memory_ours());
                let rules = bench.on_the_clock(pace, workers);
                let (done, busy) = bench.keep(planets, &rules, NOBODY);
                let all = summary(done.planets.iter().flat_map(|k| &k.samples));
                let speeds = done.planets.iter().map(|k| speed_pct(k, done.wall));
                let late = |k| summary(samples_of(k)).late_pct;
                let used = workers_busy_pct(&done.planets, workers, done.wall);
                table.row(vec![
                    count(n),
                    text(pace.name()),
                    count(workers),
                    num(all.avg_ms, 2),
                    num(all.p99_ms, 2),
                    num(all.worst_ms, 1),
                    num(all.late_pct, 2),
                    num(done.planets.iter().map(late).fold(0.0, f64::max), 1),
                    num(all.over_p99_ms, 1),
                    num(speeds.fold(100.0, f64::min), 1),
                    num(used, 1),
                    memory.map_or(text("?"), |(a, b)| {
                        num(b.saturating_sub(a) as f64 / 1e6 / n as f64, 0)
                    }),
                    others(busy),
                    num(all.avg_ms * n as f64 * RENTED_CORE / ms(), 1),
                ]);
                planet_rows(&mut each, &done, n, pace, workers);
                let mut costs = Costs::default();
                for k in &done.planets {
                    costs.merge(&k.planet.costs);
                }
                went.row(vec![
                    count(n),
                    text(pace.name()),
                    count(workers),
                    text(costs.shares_text(6)),
                ]);
                for k in done.planets.iter().filter(|k| k.crash.is_none()) {
                    bench.check_not_idle(&k.planet);
                }
            }
        }
    }
    bench.report.table(table);
    bench.report.table(went);
    bench.report.table(each);
    result
}

fn ms() -> f64 {
    TICK.as_secs_f64() * 1000.0
}

fn samples_of(k: &crate::keeper::Kept<GamePlanet>) -> impl Iterator<Item = &crate::keeper::Sample> {
    k.samples.iter()
}

fn planet_rows(
    table: &mut Table,
    done: &Finished<GamePlanet>,
    n: usize,
    pace: Pace,
    workers: usize,
) {
    for k in &done.planets {
        let s = summary(k.samples.iter());
        table.row(vec![
            count(n),
            text(pace.name()),
            count(workers),
            count(k.planet.spec.number as usize),
            text(k.planet.spec.activity.name()),
            count(s.ticks),
            num(s.avg_ms, 2),
            num(s.p99_ms, 2),
            num(s.worst_ms, 1),
            num(s.late_pct, 2),
            num(speed_pct(k, done.wall), 1),
            text(k.planet.costs.top_text(3)),
        ]);
    }
}
