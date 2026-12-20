//! # Detectors: the game noticing by itself that something looks wrong (report key, plan G-0026 step 3)
//!
//! **What it's for.** Hearty met physics bugs in real play (N-0031: on a boat afloat, getting off the seat or standing
//! on the deck can drop the player through the floor) and can't always press a key at the right moment. These
//! detectors watch the player every tick and name a **suspicious event** when one of five things happens:
//!
//! | # | Detector | Fires when | Setting |
//! |---|---|---|---|
//! | 1 | inside solid | the box overlaps solid world pixels for `suspicious_ticks` ticks in a row, on the planet | `dev.suspicious_ticks` (3) |
//! | 2 | inside a piece | the box overlaps a piece for `suspicious_ticks` ticks in a row, or the server crushed the player | `dev.suspicious_ticks` |
//! | 3 | fell through a deck | within `deck_memory_ticks` (60) of being aboard, riding or standing on ship N, the feet are `deck_sink_px` (2) deep inside N's hull, or cross below its keel while within its width (in N's own frame) | built in |
//! | 4 | position jump | the position moved more than `teleport_px` (12) further than either speed (before or after the tick) explains, on a tick with no handover, boarding, exit, push-out or load | `dev.teleport_px` (12) |
//! | 5 | handover jump or not a number | a walking-aboard handover moved the player's spot more than `handover_jump_px` (2), or a position or speed isn't a number | built in |
//!
//! Each fires ONCE when its condition starts, and again only after it has cleared (a player stuck in rock for ten
//! seconds is one event, not 600). While riding, the box is out of the world (it sits in the seat), so only #5 looks.
//!
//! ```text
//!  every tick: session ──► TickFacts (flight_log::facts) ──► Detectors::observe ──► Vec<Suspicion>
//!                                                                    │
//!                harness: log line + Suspicious / NeverInsideSolid checks · game (step 4): an auto-report
//! ```
//!
//! **Engine-free and session-free:** [`Detectors::observe`] reads only [`TickFacts`], so unit tests feed it made-up
//! states, and the harness and the game run exactly the same code.

use serde::Serialize;
use std::collections::BTreeMap;

/// The detectors' thresholds (the Developer settings, plan G-0026; ⚠ lower = more false alarms).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DetectorSettings {
    /// `dev.suspicious_ticks`: ticks in a row inside solid or inside a piece before it counts (default 3).
    pub suspicious_ticks: u32,
    /// `dev.teleport_px`: how far (px) a position may move beyond what its speed explains in one tick (default 12).
    pub teleport_px: f64,
    /// How long (ticks) after being on a ship a fall through its deck still counts (60 = one second).
    pub deck_memory_ticks: u64,
    /// How deep (px) the feet must be inside a hull to count as "through the deck" (a resting contact is 0–1 px).
    pub deck_sink_px: f64,
    /// The biggest walking-aboard handover jump (px) that's still fine (a transfer keeps the spot: tiny).
    pub handover_jump_px: f64,
}

impl Default for DetectorSettings {
    fn default() -> Self {
        DetectorSettings {
            suspicious_ticks: 3,
            teleport_px: 12.0,
            deck_memory_ticks: 60,
            deck_sink_px: 2.0,
            handover_jump_px: 2.0,
        }
    }
}

/// One ship near the player, as the deck detector sees it (all in the ship's own frame: px from the middle of its
/// picture, u right, v down).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct ShipFacts {
    pub id: u32,
    /// The player's feet (the middle of the box's bottom edge).
    pub feet: (f64, f64),
    /// Half the picture's width and height.
    pub half: (f64, f64),
    /// The hull pixel `deck_sink_px` above the feet is solid: the feet are inside the hull.
    pub feet_in_hull: bool,
    /// On the ground with a hull pixel right under the feet: standing on this ship.
    pub on_deck: bool,
}

/// Everything the detectors look at for one tick (built from a session by `flight_log::facts`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TickFacts {
    /// The server tick, and the session's world generation (it changes when a world is loaded).
    pub tick: u64,
    pub generation: u32,
    /// The player's box (top-left) and speed, px and px/s.
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub on_ground: bool,
    /// The ship ridden (box out of the world) and the ship walked aboard (in its frame).
    pub riding: Option<u32>,
    pub aboard: Option<u32>,
    /// The box overlaps solid world pixels / a piece's pixels.
    pub inside_solid: bool,
    pub inside_piece: bool,
    /// Running counters: players moved out of pieces, pixels of crushing, handovers (aboard + ship boarding and
    /// exits) and the biggest handover jump so far.
    pub players_moved: u64,
    pub crushed_px: u64,
    pub handovers: u64,
    pub handover_jump_max_px: f64,
    /// The planet's width (px), for positions across the wrap seam.
    pub width: f64,
    /// Ships near the player.
    pub ships: Vec<ShipFacts>,
}

/// Which detector fired.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum SuspicionKind {
    InsideSolid,
    InsidePiece,
    Crushed,
    FellThroughDeck { ship: u32 },
    PositionJump { px: f64 },
    HandoverJump { px: f64 },
    NotANumber,
}

/// One suspicious event: when, which detector, and a sentence for people.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Suspicion {
    pub tick: u64,
    pub kind: SuspicionKind,
    pub text: String,
}

/// The detectors' memory between ticks.
#[derive(Clone, Debug, Default)]
pub struct Detectors {
    pub settings: DetectorSettings,
    /// The tick before (None at the start and after a load).
    last: Option<TickFacts>,
    /// Ticks in a row inside solid / inside a piece.
    solid_run: u32,
    piece_run: u32,
    /// The last tick the player was on each ship (aboard, riding or standing on it), and the ships whose deck event
    /// has fired (it fires again only after the player is on that ship again).
    on_ship: BTreeMap<u32, u64>,
    deck_fired: BTreeMap<u32, bool>,
    nan_fired: bool,
    /// Every event so far.
    pub events: Vec<Suspicion>,
}

impl Detectors {
    /// Fresh detectors with these thresholds.
    pub fn new(settings: DetectorSettings) -> Detectors {
        Detectors {
            settings,
            ..Default::default()
        }
    }

    /// Look at one tick. Returns the events that fired on it (also kept in [`Detectors::events`]).
    pub fn observe(&mut self, f: &TickFacts) -> Vec<Suspicion> {
        if self
            .last
            .as_ref()
            .is_some_and(|l| l.generation != f.generation)
        {
            self.forget(); // a new world: nothing before it counts
        }
        let mut out = Vec::new();
        self.not_a_number(f, &mut out);
        self.handover_jump(f, &mut out);
        if f.riding.is_none() {
            self.inside(f, &mut out);
            self.decks(f, &mut out);
            self.position_jump(f, &mut out);
        } else {
            (self.solid_run, self.piece_run) = (0, 0);
        }
        for s in &f.ships {
            if f.aboard == Some(s.id) || f.riding == Some(s.id) || s.on_deck {
                self.on_ship.insert(s.id, f.tick);
                self.deck_fired.insert(s.id, false);
            }
        }
        self.last = Some(f.clone());
        self.events.extend(out.iter().cloned());
        out
    }

    /// Forget the history (a new world was loaded); events so far are kept.
    pub fn forget(&mut self) {
        self.last = None;
        (self.solid_run, self.piece_run) = (0, 0);
        self.on_ship.clear();
        self.deck_fired.clear();
    }

    /// #5b: a position or speed that isn't a number (once).
    fn not_a_number(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let bad = ![f.x, f.y, f.vx, f.vy].iter().all(|v| v.is_finite());
        if bad && !self.nan_fired {
            out.push(event(
                f,
                SuspicionKind::NotANumber,
                format!(
                    "the player's position or speed isn't a number: ({}, {}) moving ({}, {})",
                    f.x, f.y, f.vx, f.vy
                ),
            ));
        }
        self.nan_fired |= bad;
    }

    /// #5a: the biggest handover jump went up past the limit.
    fn handover_jump(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let before = self.last.as_ref().map_or(0.0, |l| l.handover_jump_max_px);
        let px = f.handover_jump_max_px;
        if px > before && px > self.settings.handover_jump_px {
            let text = format!(
                "a walking-aboard handover moved the player {px:.1} px (more than {} px)",
                self.settings.handover_jump_px
            );
            out.push(event(f, SuspicionKind::HandoverJump { px }, text));
        }
    }

    /// #1 and #2: inside solid world pixels (on the planet) or inside a piece for `suspicious_ticks` in a row, or
    /// crushed.
    fn inside(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let need = self.settings.suspicious_ticks.max(1);
        let on_planet = f.aboard.is_none();
        self.solid_run = if f.inside_solid && on_planet {
            self.solid_run + 1
        } else {
            0
        };
        if self.solid_run == need {
            let text = format!(
                "the player's box has been inside solid ground for {need} ticks at ({:.1}, {:.1})",
                f.x, f.y
            );
            out.push(event(f, SuspicionKind::InsideSolid, text));
        }
        let moved_out = self
            .last
            .as_ref()
            .is_some_and(|l| f.players_moved > l.players_moved);
        self.piece_run = if f.inside_piece || moved_out {
            self.piece_run + 1
        } else {
            0
        };
        if self.piece_run == need {
            let place = match (f.aboard, f.on_ground) {
                (Some(id), _) => format!("aboard ship {id}"),
                (None, true) => "on the ground".to_string(),
                (None, false) => "in the air".to_string(),
            };
            let text = format!(
                "the player's box has been inside a piece for {need} ticks at ({:.1}, {:.1}), {place}",
                f.x, f.y
            );
            out.push(event(f, SuspicionKind::InsidePiece, text));
        }
        let crushed_before = self.last.as_ref().map_or(f.crushed_px, |l| l.crushed_px);
        if f.crushed_px > crushed_before {
            let text = format!(
                "a piece crushed the player ({} px)",
                f.crushed_px - crushed_before
            );
            out.push(event(f, SuspicionKind::Crushed, text));
        }
    }

    /// #3: fell through the deck of a ship the player was on within the last `deck_memory_ticks`.
    fn decks(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        for s in &f.ships {
            let recent = self
                .on_ship
                .get(&s.id)
                .is_some_and(|&t| f.tick.saturating_sub(t) <= self.settings.deck_memory_ticks);
            if !recent
                || self.deck_fired.get(&s.id) == Some(&true)
                || f.aboard == Some(s.id) && !s.feet_in_hull
            {
                continue;
            }
            let within = s.feet.0.abs() < s.half.0;
            let was_above = (self.last.as_ref())
                .and_then(|l| l.ships.iter().find(|o| o.id == s.id))
                .is_some_and(|o| o.feet.1 <= o.half.1);
            let below_keel = within && was_above && s.feet.1 > s.half.1;
            if s.feet_in_hull || below_keel {
                let how = if s.feet_in_hull {
                    "inside its hull"
                } else {
                    "below its keel"
                };
                let text = format!(
                    "fell through a deck: the feet are {how} (ship {}, at u {:.1}, v {:.1} in its frame) within {} ticks of being on it",
                    s.id, s.feet.0, s.feet.1, self.settings.deck_memory_ticks
                );
                out.push(event(
                    f,
                    SuspicionKind::FellThroughDeck { ship: s.id },
                    text,
                ));
                self.deck_fired.insert(s.id, true);
            }
        }
    }

    /// #4: moved further than the speed explains, on a tick with nothing that moves a player by itself.
    fn position_jump(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let Some(l) = self.last.as_ref() else {
            return;
        };
        let excused = l.riding.is_some()
            || l.aboard.is_some()
            || f.aboard.is_some()
            || f.handovers != l.handovers
            || f.players_moved != l.players_moved;
        if excused {
            return;
        }
        let dt = sa_server::TICK_DT;
        let dx = sa_world::shortest_dx(l.x, f.x, f.width.max(1.0));
        let dy = f.y - l.y;
        let off = |vx: f64, vy: f64| (dx - vx * dt).hypot(dy - vy * dt);
        let px = off(l.vx, l.vy).min(off(f.vx, f.vy));
        if px > self.settings.teleport_px {
            let text = format!(
                "the player jumped {px:.1} px more than their speed explains (from ({:.1}, {:.1}) to ({:.1}, {:.1}))",
                l.x, l.y, f.x, f.y
            );
            out.push(event(f, SuspicionKind::PositionJump { px }, text));
        }
    }
}

/// A suspicion at this tick.
fn event(f: &TickFacts, kind: SuspicionKind, text: String) -> Suspicion {
    Suspicion {
        tick: f.tick,
        kind,
        text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A player standing still on the planet at tick `t`.
    fn still(t: u64) -> TickFacts {
        TickFacts {
            tick: t,
            x: 100.0,
            y: 50.0,
            on_ground: true,
            width: 65536.0,
            ..Default::default()
        }
    }

    /// Feed ticks; return every event's kind.
    fn run(d: &mut Detectors, ticks: impl IntoIterator<Item = TickFacts>) -> Vec<SuspicionKind> {
        ticks
            .into_iter()
            .flat_map(|f| d.observe(&f))
            .map(|s| s.kind)
            .collect()
    }

    #[test]
    fn standing_still_is_never_suspicious() {
        let mut d = Detectors::default();
        assert!(run(&mut d, (0..600).map(still)).is_empty());
    }

    /// #1: inside solid for 3 ticks fires once; 2 ticks don't; it fires again only after clearing.
    #[test]
    fn inside_solid_fires_once_after_its_ticks() {
        let mut d = Detectors::default();
        let solid = |t, on| TickFacts {
            inside_solid: on,
            ..still(t)
        };
        let two = [solid(1, true), solid(2, true), solid(3, false)];
        assert!(run(&mut d, two).is_empty(), "2 ticks are allowed");
        let long = (4..20).map(|t| solid(t, true));
        assert_eq!(run(&mut d, long), vec![SuspicionKind::InsideSolid]);
        let again = [
            solid(20, false),
            solid(21, true),
            solid(22, true),
            solid(23, true),
        ];
        assert_eq!(run(&mut d, again), vec![SuspicionKind::InsideSolid]);
        let riding = (30..40).map(|t| TickFacts {
            riding: Some(7),
            ..solid(t, true)
        });
        assert!(
            run(&mut d, riding).is_empty(),
            "a rider's box is out of the world"
        );
    }

    /// #2: inside a piece (or moved out of one) 3 ticks running, and any crushing.
    #[test]
    fn inside_a_piece_and_crushing() {
        let mut d = Detectors::default();
        let moved = |t, n| TickFacts {
            players_moved: n,
            ..still(t)
        };
        assert_eq!(
            run(&mut d, [moved(1, 0), moved(2, 1), moved(3, 2), moved(4, 3)]),
            vec![SuspicionKind::InsidePiece]
        );
        let crush = TickFacts {
            crushed_px: 40,
            players_moved: 3,
            ..still(5)
        };
        assert_eq!(run(&mut d, [crush]), vec![SuspicionKind::Crushed]);
    }

    /// #3 (N-0031): standing on a boat's deck, then the feet sink into the hull: fires once; standing on it again
    /// re-arms it. Below the keel only counts when crossing it within the width.
    #[test]
    fn falling_through_a_deck() {
        let mut d = Detectors::default();
        let ship = |t, v: f64, on_deck, in_hull| TickFacts {
            ships: vec![ShipFacts {
                id: 9,
                feet: (0.0, v),
                half: (20.0, 10.0),
                feet_in_hull: in_hull,
                on_deck,
            }],
            ..still(t)
        };
        let fall = [
            ship(1, -10.0, true, false),
            ship(2, -6.0, false, true),
            ship(3, -2.0, false, true),
        ];
        assert_eq!(
            run(&mut d, fall),
            vec![SuspicionKind::FellThroughDeck { ship: 9 }]
        );
        let keel = [
            ship(4, -10.0, true, false),
            ship(5, 9.0, false, false),
            ship(6, 12.0, false, false),
        ];
        assert_eq!(
            run(&mut d, keel),
            vec![SuspicionKind::FellThroughDeck { ship: 9 }],
            "crossed the keel line"
        );
        let mut d = Detectors::default();
        let late = [ship(1, -10.0, true, false), ship(100, -2.0, false, true)];
        assert!(run(&mut d, late).is_empty(), "too long after being on it");
        let mut d = Detectors::default();
        let never = [ship(1, 30.0, false, false), ship(2, 32.0, false, true)];
        assert!(run(&mut d, never).is_empty(), "never on it");
    }

    /// #4: a jump beyond the speed fires; moving at the speed, a handover, a push-out or a load doesn't.
    #[test]
    fn position_jumps() {
        let dt = sa_server::TICK_DT;
        let mut d = Detectors::default();
        let at = |t, x: f64, vx: f64| TickFacts { x, vx, ..still(t) };
        let run_right = (0..60).map(|t| at(t, 100.0 + t as f64 * 600.0 * dt, 600.0));
        assert!(run(&mut d, run_right).is_empty(), "running at 600 px/s");
        let landing = [
            TickFacts {
                vy: 900.0,
                ..still(100)
            },
            TickFacts {
                y: 57.0,
                ..still(101)
            },
        ];
        assert!(
            run(&mut Detectors::default(), landing).is_empty(),
            "a landing stops part-way through a tick"
        );
        let mut d = Detectors::default();
        assert!(matches!(
            run(&mut d, [at(1, 100.0, 0.0), at(2, 130.0, 0.0)])[..],
            [SuspicionKind::PositionJump { .. }]
        ));
        let mut d = Detectors::default();
        let handover = [
            at(1, 100.0, 0.0),
            TickFacts {
                handovers: 1,
                ..at(2, 130.0, 0.0)
            },
        ];
        assert!(run(&mut d, handover).is_empty());
        let mut d = Detectors::default();
        let load = [
            at(1, 100.0, 0.0),
            TickFacts {
                generation: 1,
                ..at(2, 900.0, 0.0)
            },
        ];
        assert!(run(&mut d, load).is_empty(), "a load starts afresh");
        let mut d = Detectors::default();
        let seam = [at(1, 65535.0, 0.0), at(2, 0.5, 60.0)];
        assert!(run(&mut d, seam).is_empty(), "across the wrap seam");
    }

    /// #5: a handover jump over 2 px, and a position that isn't a number (once).
    #[test]
    fn handover_jumps_and_not_a_number() {
        let mut d = Detectors::default();
        let h = |t, px| TickFacts {
            handover_jump_max_px: px,
            ..still(t)
        };
        assert!(run(&mut d, [h(1, 0.5), h(2, 1.9)]).is_empty());
        assert!(matches!(
            run(&mut d, [h(3, 3.5), h(4, 3.5)])[..],
            [SuspicionKind::HandoverJump { .. }]
        ));
        let nan = |t| TickFacts {
            x: f64::NAN,
            ..still(t)
        };
        assert_eq!(
            run(&mut d, [nan(5), nan(6)]),
            vec![SuspicionKind::NotANumber]
        );
    }
}
