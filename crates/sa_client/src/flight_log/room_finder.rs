//! # Flight log: rooms found by shape (plan G-0045 "one kind of body", slice 2)
//!
//! **What it's for.** Bug reporting is a living feature (Hearty, N-0036): when a raft floods oddly, a report should
//! say when its rooms were found, how long the room finder's queue got, which pockets it refused (sand inside) and
//! when a wet body settled with its water. This file turns the server's room-finder counts
//! (`sa_server::RoomFinderStats`) into flight-log events, comparing this tick's numbers with last tick's:
//!
//! ```text
//!   builds went up        ──► "rooms found by shape: 1 body (2 rooms built so far, 0 refused, queue 0, 180 µs)"
//!   refused went up       ──► "room finder: 1 pocket wasn't a room (sand, rock or another body inside)"
//!   water_in_px went up   ──► "room finder: 256 water px inside became room water"
//!   wet_settled went up   ──► "a body settled with its room water: 1001 water px written into the world"
//!   cut_px went up        ──► "chips/crushing took 6 px off a body with rooms (its rooms follow)"
//!   kept changed          ──► "2 bodies stay bodies: a closed room inside" (Spike 1 M4 slice 2b: rafts ashore)
//!   the queue ≥ 8         ──► "room finder queue: 9 bodies waiting" (detector-ish: a collapse that outruns it)
//! ```

use super::FlightLog;
use sa_server::RoomFinderStats;

/// A queue this long is worth a line (the finder does `bodies.room_builds_per_tick` a tick: 8 waiting = a collapse).
const LONG_QUEUE: usize = 8;

impl FlightLog {
    /// Plan G-0045 slice 2: the room finder's events for this tick (see the file header). `now`: the server's
    /// numbers this tick; `was` (kept in the log) last tick's.
    pub(super) fn room_finder_events(&mut self, now: RoomFinderStats, tick: u64) {
        let was = std::mem::replace(&mut self.room_finder, now);
        // A `Load` starts the counts again: never subtract below zero.
        let up = |n: u64, w: u64| n.saturating_sub(w);
        if now.bodies_given_rooms > was.bodies_given_rooms {
            let n = up(now.bodies_given_rooms, was.bodies_given_rooms);
            let what = format!(
                "rooms found by shape: {n} body(ies) ({} builds so far, {} refused pockets, queue {}, {} µs)",
                now.builds, now.refused, now.queued, now.us
            );
            self.note(tick, what);
        }
        if now.refused > was.refused {
            let n = up(now.refused, was.refused);
            let what = format!(
                "room finder: {n} pocket(s) weren't rooms (sand, rock or another body inside)"
            );
            self.note(tick, what);
        }
        if now.water_in_px > was.water_in_px {
            let n = up(now.water_in_px, was.water_in_px);
            self.note(
                tick,
                format!("room finder: {n} water px inside became room water"),
            );
        }
        if now.wet_settled > was.wet_settled {
            let px = up(now.wet_settled_px, was.wet_settled_px);
            let what =
                format!("a body settled with its room water: {px} water px written into the world");
            self.note(tick, what);
        }
        if now.cut_px > was.cut_px {
            let n = up(now.cut_px, was.cut_px);
            let what =
                format!("chips/crushing took {n} px off a body with rooms (its rooms follow)");
            self.note(tick, what);
        }
        if now.kept != was.kept {
            let what = format!(
                "{} body(ies) stay bodies when they lie still: a closed room inside",
                now.kept
            );
            self.note(tick, what);
        }
        if now.queued >= LONG_QUEUE && was.queued < LONG_QUEUE {
            let what = format!(
                "room finder queue: {} bodies waiting ({} a tick; F5 Floating > Rafts, chunks and other bodies)",
                now.queued,
                now.max_tick_builds.max(1)
            );
            self.note(tick, what);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each kind of change is one event; nothing changing is none; a load (counts back to 0) says nothing.
    #[test]
    fn room_finder_changes_are_events() {
        let mut log = FlightLog::default();
        let mut now = RoomFinderStats::default();
        log.room_finder_events(now, 1);
        assert_eq!(log.events.len(), 0);
        now.builds = 1;
        now.bodies_given_rooms = 1;
        now.water_in_px = 256;
        log.room_finder_events(now, 2);
        assert_eq!(log.events.len(), 2, "{:?}", log.events);
        assert!(
            log.events[0]
                .what
                .starts_with("rooms found by shape: 1 body")
        );
        log.room_finder_events(now, 3);
        assert_eq!(log.events.len(), 2, "nothing new");
        log.room_finder_events(RoomFinderStats::default(), 4);
        assert_eq!(
            log.events.len(),
            2,
            "a load starts the counts again: no event"
        );
    }
}
