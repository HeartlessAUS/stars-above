//! # Detectors #33 and #34: settled debris that acts like rock, and bodies that won't come to rest (slice S2)
//!
//! **What it's for.** Slice S2 promises two things: a fast body knocks small settled debris loose instead of stopping
//! dead against it, and the bounce between bodies never makes calm things rattle. If either breaks, the game should
//! notice by itself and file an auto-report:
//!
//! ```text
//!   #33 stopped by settled debris   a body faster than the knock speed kept `dev.settled_stop_keep_pct` (10%) or less
//!                                   of its speed within 3 ticks, with only remembered debris beside it (nothing else
//!                                   firm): it should have been knocked loose. (Not while the piece limit is reached:
//!                                   the flight log says so itself, but the stop still counts here.)
//!   #34 bodies keep rattling        on every tick for `dev.rattle_ticks` (600, 10 s) some two bodies met fast enough
//!                                   to bounce: they never come to rest
//! ```
//!
//! #33 fires once until a second (60 ticks) passes without such a stop; #34 once until a tick with no fast meeting.
//! The numbers #33 and #34 are this slice's (S4 has #27, S3 #30 on).

use super::{DetectorSettings, Suspicion, SuspicionKind, TickFacts, event};
use serde::Serialize;

/// Ticks without a stop after which #33 can fire again.
const CLEAR_TICKS: u32 = 60;

/// What the two detectors read each tick (`flight_log/knock.rs` fills it in).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct KnockFacts {
    /// A body up against remembered debris alone, at under half the speed it had: (piece id, speed before, speed now).
    pub blocked: Option<(u32, f64, f64)>,
    /// Fast meetings of two bodies since the start, counted every substep.
    pub fast_pairs: u64,
}

/// What #33 and #34 remember between ticks.
#[derive(Clone, Debug, Default)]
pub(super) struct KnockWatch {
    /// Ticks until #33 may fire again (0 = it may).
    stop_wait: u32,
    /// #34: the count last tick, ticks in a row it has risen, and whether it has fired.
    pairs: Option<u64>,
    run: u32,
    rattle_fired: bool,
}

impl KnockWatch {
    /// Forget the history (a new world).
    pub(super) fn forget(&mut self) {
        *self = KnockWatch::default();
    }

    /// Look at one tick: both detectors, with their lines from `s`.
    pub(super) fn observe(
        &mut self,
        f: &TickFacts,
        s: &DetectorSettings,
        out: &mut Vec<Suspicion>,
    ) {
        self.stopped_by_debris(f, s, out);
        self.keeps_rattling(f, s, out);
    }

    /// #33 (see the file header).
    fn stopped_by_debris(&mut self, f: &TickFacts, s: &DetectorSettings, out: &mut Vec<Suspicion>) {
        let keep = s.settled_stop_keep_pct / 100.0;
        match f.knock.blocked {
            Some((body, from, to)) if to <= from * keep => {
                if self.stop_wait == 0 {
                    let text = format!(
                        "body {body} hit small settled debris at {from:.0} px/s and stopped ({to:.0} px/s) instead of knocking it loose"
                    );
                    let kind = SuspicionKind::StoppedByDebris { body, from, to };
                    out.push(event(f, kind, text));
                }
                self.stop_wait = CLEAR_TICKS;
            }
            _ => self.stop_wait = self.stop_wait.saturating_sub(1),
        }
    }

    /// #34 (see the file header).
    fn keeps_rattling(&mut self, f: &TickFacts, s: &DetectorSettings, out: &mut Vec<Suspicion>) {
        let now = f.knock.fast_pairs;
        if self.pairs.replace(now).is_none_or(|before| now <= before) {
            (self.run, self.rattle_fired) = (0, false);
            return;
        }
        self.run += 1;
        let ticks = s.rattle_ticks.max(1);
        if self.run >= ticks && !self.rattle_fired {
            self.rattle_fired = true;
            let text = format!(
                "bodies have been bouncing off each other on every one of the last {ticks} ticks: something won't come to rest"
            );
            out.push(event(f, SuspicionKind::BodiesRattle { ticks }, text));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(ticks: impl IntoIterator<Item = KnockFacts>, s: &DetectorSettings) -> Vec<Suspicion> {
        let (mut w, mut out) = (KnockWatch::default(), Vec::new());
        for (t, knock) in ticks.into_iter().enumerate() {
            let f = TickFacts {
                tick: t as u64,
                knock,
                ..TickFacts::default()
            };
            w.observe(&f, s, &mut out);
        }
        out
    }

    /// #33: 400 → 20 px/s against settled debris fires once, however long it stays there; slowing to 125 px/s doesn't,
    /// unless the line is raised to 40%.
    #[test]
    fn a_fast_body_stopped_by_settled_debris_fires_once() {
        let stop = |to: f64| KnockFacts {
            blocked: Some((3, 400.0, to)),
            ..KnockFacts::default()
        };
        let d = DetectorSettings::default();
        let got = run([stop(20.0); 30], &d);
        assert_eq!(got.len(), 1);
        assert_eq!(
            got[0].kind,
            SuspicionKind::StoppedByDebris {
                body: 3,
                from: 400.0,
                to: 20.0
            }
        );
        assert!(run([stop(125.0); 30], &d).is_empty(), "31% kept");
        let loose = DetectorSettings {
            settled_stop_keep_pct: 40.0,
            ..d
        };
        assert_eq!(run([stop(125.0); 30], &loose).len(), 1);
    }

    /// #34: fast meetings on 600 ticks in a row fire once; a calm tick in between starts the count again; a longer
    /// window doesn't fire.
    #[test]
    fn bodies_that_never_come_to_rest_fire_once() {
        let at = |n: u64| KnockFacts {
            fast_pairs: n,
            ..KnockFacts::default()
        };
        let d = DetectorSettings::default();
        let got = run((0..900).map(at), &d);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].kind, SuspicionKind::BodiesRattle { ticks: 600 });
        // A pause at ticks 500 and 501: two runs of 500, neither long enough.
        let paused = (0..1000u64).map(|t| at(if t <= 500 { t } else { t - 1 }));
        assert!(run(paused, &d).is_empty());
        let long = DetectorSettings {
            rattle_ticks: 1_000,
            ..d
        };
        assert!(run((0..900).map(at), &long).is_empty());
    }
}
