//! `exact`: do planets end the same on any number of threads?
//!
//! The long version of the check the gates run (`tests/same_on_any_threads.rs`): every setting starts from freshly
//! built planets and runs for `--seconds` of game time, and one leg of each pace runs on the real clock too. The
//! answer everything is compared with comes from one plain loop on one thread.

use super::{Bench, NOBODY};
use crate::keeper::{Pace, Rules, Until};
use crate::planet::GamePlanet;
use crate::report::{Table, count, text};
use sa_net::PlayerState;

const PLANETS: usize = 8;

/// How a planet ended: its world, its players, and the bytes sent to player 1.
type End = (u64, Vec<PlayerState>, u64);

fn end_of(p: &GamePlanet) -> End {
    (p.fingerprint(), p.players(), p.packed_bytes(1))
}

/// True if every setting ended every planet the same way.
pub fn run(bench: &mut Bench) -> Result<bool, String> {
    let specs = bench.mix(PLANETS);
    let ticks = bench.ticks();
    let mut plain = bench.build(&specs)?;
    plain.iter_mut().for_each(|p| p.run_ticks(ticks));
    let expected: Vec<End> = plain.iter().map(end_of).collect();
    drop(plain);
    let mut table = Table::new(
        format!("{PLANETS} planets, {ticks} ticks each, against one plain loop"),
        "\"Same\" = every pixel, body, flying grain, player and byte sent is identical.",
        &["pace", "workers", "clock", "planets the same", "verdict"],
    );
    let mut all_same = true;
    for pace in Pace::ALL {
        for (workers, on_the_clock) in [(1, false), (2, false), (4, false), (8, false), (4, true)] {
            let rules = Rules {
                pace,
                workers,
                until: Until::Ticks(ticks as u32),
                on_the_clock,
                catch_up_ticks: bench.o.catch_up,
                stagger: bench.o.stagger,
                fair: bench.o.fair,
            };
            let planets = bench.build(&specs)?;
            let (done, _) = bench.keep(planets, &rules, NOBODY);
            let same = (done.planets.iter().zip(&expected))
                .filter(|(k, end)| end_of(&k.planet) == **end)
                .count();
            all_same &= same == PLANETS;
            table.row(vec![
                text(pace.name()),
                count(workers),
                text(if on_the_clock {
                    "60 a second"
                } else {
                    "flat out"
                }),
                text(format!("{same} of {PLANETS}")),
                text(if same == PLANETS { "same" } else { "DIFFERENT" }),
            ]);
        }
    }
    bench.report.table(table);
    if !all_same {
        bench
            .report
            .remark("THREADS CHANGE THE RESULT: nothing else in this report matters until that is understood");
    }
    Ok(all_same)
}
