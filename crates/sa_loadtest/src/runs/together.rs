//! `together`: many players on ONE planet, walking and digging, crowded at one place or spread round the planet.
//!
//! Threads for each planet don't help here: a planet ticks on one worker at a time, so its tick has to fit in
//! 16.7 ms however many players are on it.

use super::{Bench, NOBODY};
use crate::activity::Activity;
use crate::keeper::{Pace, Rules, TICK, Until};
use crate::measure::summary;
use crate::planet::{Spec, Spots};
use crate::report::{Table, count, num, others, text};

/// Each number of players, crowded and spread out, flat out on one worker.
pub fn run(bench: &mut Bench) -> Result<(), String> {
    let mut table = Table::new(
        "Many players on one planet, walking and digging (flat out on one worker, ms a tick)",
        "\"Over 16.7\" = ticks that alone took longer than the time there is. KB a second is what one player is sent \
         (on average, and the player who got the most), inside each player's byte budget. \"Positions\": near = near \
         players every tick and far ones less often, all = everyone every tick.",
        &[
            "players",
            "where",
            "positions",
            "avg",
            "p99",
            "worst",
            "over 16.7 %",
            "avg a player",
            "KB/s a player",
            "KB/s most",
            "biggest parts (ms)",
            "other programs %",
        ],
    );
    let mut ways = Vec::new();
    for players in bench.o.together.clone() {
        for spots in [Spots::Crowded, Spots::Spread] {
            if players == 1 && spots == Spots::Spread {
                continue; // one player is one player
            }
            ways.extend((bench.o.positions.iter()).map(|&all| (players, spots, all)));
        }
    }
    for (players, spots, all_positions) in ways {
        let spec = Spec {
            players,
            spots,
            all_positions,
            ..Spec::one(Activity::WalkDig, 0)
        };
        let planets = bench.build(&[spec])?;
        let sent = |p: &crate::planet::GamePlanet| -> Vec<u64> {
            (1..=players as u32).map(|id| p.packed_bytes(id)).collect()
        };
        let before = planets.first().map(sent).unwrap_or_default();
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
        let too_long = (k.samples.iter())
            .filter(|s| s.work_us as u128 > TICK.as_micros())
            .count();
        let seconds = s.ticks.max(1) as f64 / 60.0;
        let kb_s: Vec<f64> = (sent(&k.planet).iter().zip(&before))
            .map(|(now, then)| (now - then) as f64 / 1000.0 / seconds)
            .collect();
        table.row(vec![
            count(players),
            text(if players == 1 { "-" } else { spots.name() }),
            text(if all_positions { "all" } else { "near" }),
            num(s.avg_ms, 2),
            num(s.p99_ms, 2),
            num(s.worst_ms, 1),
            num(100.0 * too_long as f64 / s.ticks.max(1) as f64, 2),
            num(s.avg_ms / players as f64, 2),
            num(kb_s.iter().sum::<f64>() / players as f64, 1),
            num(kb_s.iter().copied().fold(0.0, f64::max), 1),
            text(k.planet.costs.top_text(4)),
            others(busy),
        ]);
        bench.check_not_idle(&k.planet);
    }
    bench.report.table(table);
    Ok(())
}
