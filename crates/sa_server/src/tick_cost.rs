//! # Where a tick's time went (Spike 1 M3 run 5b, the sea tick's speed)
//!
//! **What it's for.** A stutter report should explain itself: "the tick took 9 ms" says little, "6 ms of it was the
//! water leveller" says where to look. So [`Server::tick`] times each of its parts with a [`Clock`] and keeps the
//! last tick's split as a [`TickCost`]. The harness, the speed CSV, F3 and the flight log read it.
//!
//! ```text
//!   tick ─► Clock::start()
//!        ─► players move ─► lap(Players)
//!        ─► waterline + buoyancy ─► lap(FloatBefore)
//!        ─► pieces + Rapier ─► lap(Pieces)  …and so on, in the tick's own order…
//!        ─► news out ─► lap(News) ─► finish(): the TickCost of this tick
//! ```
//!
//! **Why a fixed list of parts, not names on the fly.** The list is the same every tick, costs nothing to keep (an
//! array of 12 numbers) and is easy to add up across ticks. Times are microseconds and never steer the game: they
//! only describe it, so they can't change a fingerprint.

use std::time::Instant;

/// One part of a tick, in the order the tick runs them. Append new parts at the end (`ALL` and `name` too).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TickPart {
    /// Ships' seats, currents on swimmers, players moving, digging and placing, crumbs, ship thrust, test bench.
    Players = 0,
    /// The waterline beside every piece and buoyancy for the physics step (`floating/`).
    FloatBefore,
    /// Falling pieces: Rapier's step, footprints pushing sand and water aside (`crumble.rs`).
    Pieces,
    /// Ships' frames, felt accelerations and handovers, riders, flown ships (`place.rs`, `floating/`, `ship.rs`).
    FloatAfter,
    /// Chips, splashes and crumbs flying (`particles.rs`).
    Particles,
    /// The sand and water pixel simulation and the crumb check (`sa_sim`).
    Sim,
    /// Bodies of water catching up with changed chunks, and the leveller (`water_tick.rs`).
    Water,
    /// The support check (`sa_sim` support).
    Support,
    /// Resting pieces settling into pixels (`crumble/settle.rs`).
    Settle,
    /// The physics terrain catching up and islands breaking off; held sand letting go.
    BreakOff,
    /// Surface waves and currents (`water_waves.rs`).
    Waves,
    /// News into every outbox (`clients.rs`).
    News,
    /// Plan G-0045 slice 5: the room finder (rooms by shape for bodies that aren't ships, `floating/body_rooms.rs`).
    /// Appended last; in the tick it runs between `Players` and `FloatBefore`.
    Rooms,
    /// Fix run 16 (E-0080): a settle's leftover pixels (clashes) joining the flying particles, each from the
    /// nearest free cell (`particle_search.rs`). Appended last; in the tick it runs right after `Settle` (it was
    /// part of it: the 30 ms wet-settle tick was this).
    SettleDrops,
}

/// How many parts there are.
pub const PARTS: usize = 14;

impl TickPart {
    /// Every part, in tick order.
    pub const ALL: [TickPart; PARTS] = [
        TickPart::Players,
        TickPart::FloatBefore,
        TickPart::Pieces,
        TickPart::FloatAfter,
        TickPart::Particles,
        TickPart::Sim,
        TickPart::Water,
        TickPart::Support,
        TickPart::Settle,
        TickPart::BreakOff,
        TickPart::Waves,
        TickPart::News,
        TickPart::Rooms,
        TickPart::SettleDrops,
    ];

    /// A short name for logs and the speed CSV (no spaces or commas).
    pub fn name(self) -> &'static str {
        match self {
            TickPart::Players => "players",
            TickPart::FloatBefore => "float_before",
            TickPart::Pieces => "pieces",
            TickPart::FloatAfter => "float_after",
            TickPart::Particles => "particles",
            TickPart::Sim => "sim",
            TickPart::Water => "water",
            TickPart::Support => "support",
            TickPart::Settle => "settle",
            TickPart::BreakOff => "break_off",
            TickPart::Waves => "waves",
            TickPart::News => "news",
            TickPart::Rooms => "rooms",
            TickPart::SettleDrops => "settle_drops",
        }
    }
}

/// The last tick's split, microseconds per part (see [`TickPart`]) and the whole tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TickCost {
    pub us: [u32; PARTS],
    pub total_us: u32,
}

impl TickCost {
    /// Microseconds spent in one part.
    pub fn of(&self, part: TickPart) -> u32 {
        self.us[part as usize]
    }

    /// The parts that took the most time, biggest first, as "water 3.1 ms, sim 1.2 ms" (at most `n`, only parts that
    /// took any time). For the flight log's slow-tick line and the F9 report.
    pub fn top_text(&self, n: usize) -> String {
        let mut parts: Vec<(TickPart, u32)> = TickPart::ALL
            .iter()
            .map(|&p| (p, self.of(p)))
            .filter(|&(_, us)| us > 0)
            .collect();
        parts.sort_by_key(|&(_, us)| std::cmp::Reverse(us)); // biggest first (stable: ties keep tick order)
        let shown: Vec<String> = (parts.iter().take(n))
            .map(|(p, us)| format!("{} {:.1} ms", p.name(), *us as f64 / 1000.0))
            .collect();
        shown.join(", ")
    }
}

/// A stopwatch for one tick: [`Clock::lap`] charges the time since the last lap to a part.
pub(crate) struct Clock {
    started: Instant,
    last: Instant,
    cost: TickCost,
}

impl Clock {
    /// Start timing a tick.
    pub fn start() -> Clock {
        let now = Instant::now();
        Clock {
            started: now,
            last: now,
            cost: TickCost::default(),
        }
    }

    /// Charge the time since the previous lap (or the start) to `part`. A part may be charged more than once.
    pub fn lap(&mut self, part: TickPart) {
        let now = Instant::now();
        let us = now.duration_since(self.last).as_micros() as u32;
        self.cost.us[part as usize] = self.cost.us[part as usize].saturating_add(us);
        self.last = now;
    }

    /// The whole tick's split.
    pub fn finish(mut self) -> TickCost {
        self.cost.total_us = self.started.elapsed().as_micros() as u32;
        self.cost
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every part has its own index and name, in the order of `ALL`.
    #[test]
    fn parts_are_listed_once_in_order() {
        for (i, p) in TickPart::ALL.iter().enumerate() {
            assert_eq!(*p as usize, i);
        }
        let mut names: Vec<&str> = TickPart::ALL.iter().map(|p| p.name()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), PARTS);
    }

    /// The top-parts text names the biggest first and skips parts that took nothing.
    #[test]
    fn top_text_orders_biggest_first() {
        let mut c = TickCost::default();
        c.us[TickPart::Sim as usize] = 1200;
        c.us[TickPart::Water as usize] = 3100;
        assert_eq!(c.top_text(3), "water 3.1 ms, sim 1.2 ms");
    }
}
