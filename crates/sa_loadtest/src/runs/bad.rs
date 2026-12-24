//! `bad`: do far too heavy planets slow the others?
//!
//! The same number of planets each time: first all ordinary, then with `--bad-count` of them replaced by planets that do
//! `--bad-times` ticks' work every time they are ticked. That is real work on a real world, so it wears out the
//! processor's caches and memory like a real planet in trouble, not just its time.
//!
//! WHY more than one: at its own pace the planet furthest behind goes next, and that is always a bad one, so each bad
//! planet can keep one worker to itself. With as many bad planets as workers there may be nobody left for the rest. The
//! fair pace (`fair.rs`) mends that: planets in trouble share a slow lane that never gets every worker.

use super::{Bench, NOBODY};
use crate::measure::{speed_pct, summary};
use crate::planet::Spec;
use crate::report::{Table, count, num, others, text};

/// Without and with bad planets, in each pace and for each number of workers.
pub fn run(bench: &mut Bench) -> Result<(), String> {
    let n = bench.about_twenty().max(2);
    let (kind, times) = (bench.o.bad, bench.o.bad_times);
    let mut table = Table::new(
        format!("{n} planets, some of them bad"),
        format!(
            "Only the ordinary planets are counted in the late, too-late and speed columns of \"others\". A bad planet is \
             a {} that does {times} ticks' work every tick; it takes the place of an ordinary one.",
            kind.name()
        ),
        &[
            "pace",
            "workers",
            "bad planets",
            "their tick avg ms",
            "their slowest speed %",
            "others' tick avg ms",
            "others late %",
            "ended too late by ms (p99)",
            "at worst",
            "others' slowest speed %",
            "other programs %",
        ],
    );
    // 0 first, to compare with; and always at least one ordinary planet to look at.
    let mut counts = vec![0];
    counts.extend(bench.o.bad_count.iter().map(|&c| c.min(n - 1)));
    counts.dedup();
    for workers in bench.o.workers.clone() {
        for pace in bench.o.paces.clone() {
            for &bad in &counts {
                let mut specs = bench.ordinary_mix(n);
                for (i, spec) in specs.iter_mut().enumerate().skip(n - bad) {
                    *spec = Spec {
                        times,
                        ..Spec::one(kind, i as u64)
                    };
                }
                let planets = bench.build(&specs)?;
                let rules = bench.on_the_clock(pace, workers);
                let (done, busy) = bench.keep(planets, &rules, NOBODY);
                let (good, bad_ones) = done.planets.split_at(n - bad);
                let slowest = |kept: &[_]| {
                    (kept.iter().map(|k| speed_pct(k, done.wall))).fold(100.0, f64::min)
                };
                let s = summary(good.iter().flat_map(|k| &k.samples));
                let theirs = summary(bad_ones.iter().flat_map(|k| &k.samples));
                table.row(vec![
                    text(pace.name()),
                    count(workers),
                    count(bad),
                    match bad {
                        0 => text("-"),
                        _ => num(theirs.avg_ms, 1),
                    },
                    match bad {
                        0 => text("-"),
                        _ => num(slowest(bad_ones), 0),
                    },
                    num(s.avg_ms, 2),
                    num(s.late_pct, 2),
                    num(s.over_p99_ms, 1),
                    num(s.over_worst_ms, 1),
                    num(slowest(good), 1),
                    others(busy),
                ]);
            }
        }
    }
    bench.report.table(table);
    Ok(())
}
