//! # Detector #27: the pull inside a ship swings to and fro (Spike 1 M3, ship tests S4)
//!
//! **What it's for.** Since ship tests S4 the water and sand in a ship lie along the pull the ship feels, and their weight
//! moves the ship. If those two ever drove each other, a ship with a full hold would shake its own water from wall to wall
//! with nobody steering. The server counts how often the pull inside a body has swung back by 30° or more in the last
//! 5 seconds (`sa_server` `floating/room_down.rs`, `RoomDownStats::swings`); this fires once when that reaches
//! `dev.room_swings` (10, so two swings a second), and again only after the pull has gone quiet (under half of it).
//!
//! WHY 10: a pilot turning a ship over and back makes one or two swings, a crash one or two more.

use super::{Detectors, Suspicion, SuspicionKind, TickFacts, event};

impl Detectors {
    pub(super) fn room_swinging(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let line = self.settings.room_swings.max(1);
        let swings = f.room_swings;
        if swings >= line && !self.swings_fired {
            self.swings_fired = true;
            let text = format!(
                "the pull inside a ship swung to and fro {swings} times in 5 s (its water or sand and the ship may be driving each other)"
            );
            out.push(event(f, SuspicionKind::RoomSwings { swings }, text));
        } else if swings * 2 < line {
            self.swings_fired = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 9 swings in 5 s never fire, 10 fire once; it fires again only after the pull has gone quiet.
    #[test]
    fn a_pull_swinging_twice_a_second_fires_once() {
        let mut d = Detectors::default();
        let mut seen = Vec::new();
        for (t, &room_swings) in [0, 9, 10, 12, 9, 10, 4, 10].iter().enumerate() {
            let facts = TickFacts {
                tick: t as u64,
                room_swings,
                ..Default::default()
            };
            let fired = d.observe(&facts).into_iter().filter_map(|e| match e.kind {
                SuspicionKind::RoomSwings { swings } => Some((t, swings)),
                _ => None,
            });
            seen.extend(fired);
        }
        assert_eq!(seen, vec![(2, 10), (7, 10)]);
    }
}
