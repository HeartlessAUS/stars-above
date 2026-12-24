//! `memory`: how much memory one planet takes, counted byte by byte (`counting.rs`).
//!
//! A run of its own, one planet at a time: counting costs a little on every request for memory, so no time is
//! measured here, and with one planet at a time every byte counted is that planet's.

use super::{Bench, against, budget};
use crate::activity::{Activity, SECOND};
use crate::counting;
use crate::planet::{GamePlanet, Spec, Spots};
use crate::report::{Table, count, num, text};

/// Each activity with one player, then the ordinary planet with many.
pub fn run(bench: &mut Bench) -> Result<(), String> {
    counting::start();
    let mut table = Table::new(
        "Memory for one planet (1 MB = 1,000,000 bytes)",
        format!(
            "Budget: {} MB. \"After playing\" = after the warm-up and --seconds of play. \"While building\" = the most in \
             use at once while it was made; some of that is the window's own copy of the world, which a server without \
             windows wouldn't make. \"One more player\" = joining and playing for --seconds.",
            budget::MEMORY_MB
        ),
        &[
            "activity",
            "players",
            "built MB",
            "after playing MB",
            "verdict",
            "while building MB",
            "one more player MB",
        ],
    );
    // The game keeps a few read-only tables that all planets share, made when first used: make them now, so the
    // first planet measured isn't charged for them.
    let mut first = GamePlanet::build(Spec::one(Activity::WalkDig, 0), &bench.o.scenarios)?;
    first.run_ticks(5 * SECOND);
    drop(first);
    let one = (Activity::ALL.into_iter())
        .filter(|a| bench.o.mix.contains(a))
        .map(|a| Spec::one(a, 0));
    let most = bench.o.together.iter().copied().max().unwrap_or(1);
    let many = [Spots::Crowded, Spots::Spread].map(|spots| Spec {
        players: most,
        spots,
        ..Spec::one(Activity::WalkDig, 0)
    });
    let specs: Vec<Spec> = one.chain(many.into_iter().filter(|_| most > 1)).collect();
    for spec in specs {
        bench.room_left(0)?;
        let empty = counting::live();
        counting::reset_peak();
        let mut p = GamePlanet::build(spec, &bench.o.scenarios)?;
        let (built, peak) = (counting::live() - empty, counting::peak() - empty);
        let warm = if spec.activity.is_event() {
            0
        } else {
            bench.o.warmup as u64 * SECOND
        };
        p.run_ticks(warm + bench.ticks());
        let played = counting::live() - empty;
        let at = p.player_at(1).ok_or("player 1 is gone")?;
        p.add_player((at.0 + 16.0, at.1));
        p.run_ticks(bench.ticks());
        let one_more = counting::live() - empty - played;
        let place = if spec.players > 1 {
            format!("{} ({})", spec.activity.name(), spec.spots.name())
        } else {
            spec.activity.name().to_string()
        };
        table.row(vec![
            text(place),
            count(spec.players),
            num(mb(built), 1),
            num(mb(played), 1),
            text(against(mb(played), budget::MEMORY_MB)),
            num(mb(peak), 1),
            num(mb(one_more), 2),
        ]);
    }
    bench.report.table(table);
    Ok(())
}

fn mb(bytes: i64) -> f64 {
    bytes as f64 / 1e6
}
