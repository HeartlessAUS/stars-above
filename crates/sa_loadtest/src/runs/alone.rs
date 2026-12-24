//! `alone`: what each activity costs by itself: one planet, one worker, flat out (no waiting for the clock).
//!
//! These are the bench's cleanest times: nothing else of ours runs beside them. The biggest parts of the tick say
//! where in the server to look.

use super::{Bench, NOBODY, against, budget};
use crate::activity::Activity;
use crate::keeper::{Pace, Rules, Until};
use crate::measure::summary;
use crate::planet::{PARTS, Spec, part_name};
use crate::report::{Table, num, others, text};

/// Measure each activity in the mix once, in the usual order.
pub fn run(bench: &mut Bench) -> Result<(), String> {
    let mut table = Table::new(
        "Each activity alone, flat out on one worker (ms a tick)",
        format!(
            "Budgets for one planet: ordinary {} ms on average; busy {} ms on average and {} ms at worst. \"CPU\" is \
             the processor time used by the whole program for each tick: more than the average means work on threads \
             other than the worker's. Collapse and sandstorm are one-off events, measured from their first tick, so \
             their averages depend on --seconds.",
            budget::ORDINARY_MS,
            budget::BUSY_MS,
            budget::BUSY_WORST_MS
        ),
        &[
            "activity",
            "avg",
            "p99",
            "worst",
            "budget",
            "verdict",
            "CPU",
            "biggest parts (ms)",
            "other programs %",
        ],
    );
    let mut parts = Table::new(
        "Every part of the tick (ms, average / worst)",
        "The server's own split, then building each player's messages and packing them into bytes. The bots are the \
         bench's own work, not a server's.",
        &["activity", "part", "avg", "worst"],
    );
    parts.on_screen = false;
    let mut did = Table::new(
        "What the players and the planet really did",
        "Counted while measuring: proof that the times above are not of idle planets.",
        &["activity", "did"],
    );
    let wanted = Activity::ALL
        .into_iter()
        .filter(|a| bench.o.mix.contains(a));
    for activity in wanted.collect::<Vec<_>>() {
        let planets = bench.build(&[Spec::one(activity, 0)])?;
        let rules = Rules {
            pace: Pace::Own,
            workers: 1,
            until: Until::Ticks(bench.ticks() as u32),
            on_the_clock: false,
            catch_up_ticks: 0,
            stagger: false,
            fair: bench.o.fair,
        };
        let (done, busy) = bench.keep(planets, &rules, NOBODY);
        let Some(k) = done.planets.first() else {
            continue;
        };
        let s = summary(k.samples.iter());
        let (limit, ok) = if activity.is_ordinary() {
            let ok = against(s.avg_ms, budget::ORDINARY_MS);
            (format!("{}", budget::ORDINARY_MS), ok)
        } else {
            let worst = against(s.worst_ms, budget::BUSY_WORST_MS);
            let avg = against(s.avg_ms, budget::BUSY_MS);
            let text = format!("{} / {}", budget::BUSY_MS, budget::BUSY_WORST_MS);
            (text, if avg == "ok" { worst } else { avg })
        };
        table.row(vec![
            text(activity.name()),
            num(s.avg_ms, 2),
            num(s.p99_ms, 2),
            num(s.worst_ms, 1),
            text(limit),
            text(ok),
            busy.map_or(text("?"), |b| {
                num(b.ours_s * 1000.0 / s.ticks.max(1) as f64, 2)
            }),
            text(k.planet.costs.top_text(3)),
            others(busy),
        ]);
        let costs = &k.planet.costs;
        for i in (0..PARTS).filter(|&i| costs.part_us[i] > 0) {
            parts.row(vec![
                text(activity.name()),
                text(part_name(i)),
                num(costs.avg_ms(i), 3),
                num(costs.part_max_us[i] as f64 / 1000.0, 2),
            ]);
        }
        bench.check_not_idle(&k.planet);
        did.row(vec![text(activity.name()), text(k.planet.deeds().words())]);
    }
    bench.report.table(table);
    bench.report.table(did);
    bench.report.table(parts);
    Ok(())
}
