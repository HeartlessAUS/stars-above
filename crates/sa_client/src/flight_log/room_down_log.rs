//! # Flight log: the pull inside ships (Spike 1 M3, ship tests S4)
//!
//! **What it's for.** Bug reporting is a living feature (Hearty): when a hold empties itself or sand slides the wrong way,
//! a report should say what the water and sand felt at that moment, and how much went over the edge. This file turns the
//! server's numbers (`FloodStats::down` and `spill_total`) into events:
//!
//! ```text
//!   the pull leans 30° or more       ──► "room pull: ship 7's water and sand pushed at 3.1 g, leaning 72° right"
//!   … and is back under 15° for 1 s  ──► "room pull: back to straight down (leaned up to 72°, up to 3.1 g, for 0.4 s)"
//!   water went over a lip, then none
//!   for half a second                ──► "room water spilled over an opening's edge: 118 px"
//!   nothing pulls on it for half a s ──► "room pull: nothing pulls on the water and sand in 1 ships" (orbit, a long fall)
//! ```
//!
//! WHY 30° and 15°: small pushes happen all the time in a turning ship; only a lean that moves the water across a hold is
//! worth a line, and the gap between the two keeps a lean wavering round one number from filling the log.

use super::FlightLog;
use sa_server::FloodStats;

/// A lean of this much (degrees) starts a spell; under [`QUIET_DEG`] for [`QUIET_TICKS`] ends it.
const LEAN_DEG: f64 = 30.0;
const QUIET_DEG: f64 = 15.0;
const QUIET_TICKS: u64 = 60;

/// Ticks with nothing more going over a lip before a spill is written as one event (half a second).
const SPILL_QUIET_TICKS: u64 = 30;

/// Ticks what ships carry must be weightless (or not) before the log says so (half a second).
const WEIGHTLESS_TICKS: u64 = 30;

/// A spell of leaning pull: since when, the last tick it leaned, and the most it leaned (degrees) and pulled (g).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spell {
    began: u64,
    last: u64,
    lean_deg: f64,
    pull_g: f64,
}

/// What the log remembers between ticks: the lean's spell, the spilled count last tick, and the current spill (its count
/// before it began, and the last tick a pixel went over).
#[derive(Clone, Debug, Default)]
pub(super) struct RoomDownWatch {
    spell: Option<Spell>,
    spilled: u64,
    spill: Option<(u64, u64)>,
    /// What the log last said about weightless ships (true: some are), and since when that has been otherwise.
    floating: bool,
    changing_since: u64,
}

impl FlightLog {
    /// Ship tests S4: this tick's events (see the file header).
    pub(super) fn room_down_events(&mut self, st: &FloodStats, tick: u64) {
        let d = st.down;
        let lean = d.lean_deg.abs();
        match &mut self.room_down.spell {
            None if lean >= LEAN_DEG => {
                self.room_down.spell = Some(Spell {
                    began: tick,
                    last: tick,
                    lean_deg: lean,
                    pull_g: d.pull_g,
                });
                let way = if d.lean_deg > 0.0 { "right" } else { "left" };
                let what = format!(
                    "room pull: ship {}'s water and sand pushed at {:.1} g, leaning {lean:.0}° {way}",
                    d.body, d.pull_g
                );
                self.note(tick, what);
            }
            Some(s) if lean >= QUIET_DEG => {
                s.last = tick;
                s.lean_deg = s.lean_deg.max(lean);
                s.pull_g = s.pull_g.max(d.pull_g);
            }
            // Saturating: a `Load` can wind the tick back.
            Some(s) if tick.saturating_sub(s.last) >= QUIET_TICKS || tick < s.began => {
                let what = format!(
                    "room pull: back to straight down (leaned up to {:.0}°, up to {:.1} g, for {:.1} s)",
                    s.lean_deg,
                    s.pull_g,
                    s.last.saturating_sub(s.began) as f64 / 60.0
                );
                self.room_down.spell = None;
                self.note(tick, what);
            }
            _ => {}
        }
        self.spill_events(st.spill_total, tick);
        self.weightless_events(d.weightless, tick);
    }

    /// Fix run 22: when nothing pulls on what ships carry any more, and when something does again. WHY both wait half a
    /// second: a boat hopping over a wave is weightless for a few ticks.
    fn weightless_events(&mut self, now: u32, tick: u64) {
        let w = &mut self.room_down;
        if (now > 0) == w.floating || tick < w.changing_since {
            w.changing_since = tick;
        } else if tick - w.changing_since >= WEIGHTLESS_TICKS {
            (w.floating, w.changing_since) = (now > 0, tick);
            let what = match now {
                0 => "room pull: the water and sand in ships weigh something again".into(),
                n => format!("room pull: nothing pulls on the water and sand in {n} ships"),
            };
            self.note(tick, what);
        }
    }

    /// Water over an opening's edge: one event for each spill, once it has stopped. `total`: px since the start.
    fn spill_events(&mut self, total: u64, tick: u64) {
        let was = std::mem::replace(&mut self.room_down.spilled, total);
        if total < was {
            self.room_down.spill = None; // a world was loaded: the server's count started again
        } else if total > was {
            let from = self.room_down.spill.map_or(was, |(from, _)| from);
            self.room_down.spill = Some((from, tick));
        } else if let Some((from, last)) = self.room_down.spill
            && tick > last + SPILL_QUIET_TICKS
        {
            self.room_down.spill = None;
            let px = total - from;
            self.note(
                tick,
                format!("room water spilled over an opening's edge: {px} px"),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two seconds in orbit are two events; a hop over a wave (10 ticks) is none.
    #[test]
    fn weightless_for_a_while_is_two_events() {
        let mut log = FlightLog::default();
        for t in 0..400u64 {
            let mut st = FloodStats::default();
            st.down.weightless = ((50..60).contains(&t) || (100..220).contains(&t)) as u32;
            log.room_down_events(&st, t);
        }
        let said: Vec<&str> = log.events.iter().map(|e| e.what.as_str()).collect();
        assert_eq!(
            said,
            vec![
                "room pull: nothing pulls on the water and sand in 1 ships",
                "room pull: the water and sand in ships weigh something again",
            ]
        );
    }

    /// One hard brake that spills 40 px makes three events, however long it lasts; a bob of 10° makes none.
    #[test]
    fn a_brake_and_its_spill_are_three_events() {
        let mut log = FlightLog::default();
        for t in 0..400u64 {
            let braking = (100..120).contains(&t);
            let mut st = FloodStats::default();
            st.down.body = 7;
            st.down.lean_deg = if braking { 72.0 } else { 10.0 };
            st.down.pull_g = if braking { 3.1 } else { 1.0 };
            st.spill_total = 2 * t.clamp(110, 130) - 220;
            log.room_down_events(&st, t);
        }
        let said: Vec<&str> = log.events.iter().map(|e| e.what.as_str()).collect();
        assert_eq!(
            said,
            vec![
                "room pull: ship 7's water and sand pushed at 3.1 g, leaning 72° right",
                "room water spilled over an opening's edge: 40 px",
                "room pull: back to straight down (leaned up to 72°, up to 3.1 g, for 0.3 s)",
            ]
        );
    }
}
