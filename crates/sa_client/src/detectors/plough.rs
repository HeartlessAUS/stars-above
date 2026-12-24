//! # Detectors #21 and #22: grains that act like rock (I-0161 run 2, slice S1; plan G-0058)
//!
//! **What it's for.** Slice S1 promises two things: a body faster than the plough speed ploughs through loose sand,
//! gravel and crumbs (it pays for them, but they never stop it like a wall), and grains never hold a body down. If
//! either breaks, the game should notice by itself and file an auto-report:
//!
//! ```text
//!   #21 stopped by grains   a body that was faster than the plough speed, with only loose grains in its path
//!                           (nothing firm), kept `dev.grains_stop_keep_pct` (10%) or less of its speed over
//!                           `dev.grains_stop_ticks` (3) ticks
//!   #22 pinned under grains the ship you ride, its engine burning and pushing it up (it leans less than 60°), has
//!                           `dev.pinned_grains_px` (16) or more loose grains in the block row on its roof and moved
//!                           less than `dev.pinned_move_px` (1 px) in `dev.pinned_ticks` (60) ticks
//! ```
//!
//! The defaults are the plan's own definitions of "a wall" and "pinned", far from anything the rule does when it
//! works (the tiny ship keeps about 67% through a sand heap, and lifts 190 px from under a pile). Each fires once
//! until its condition clears, like #12 and #18.
//! The numbers #21 and #22 are this slice's: renumbered at the merge (room cargo took #19 and #20).

use super::{DetectorSettings, Suspicion, SuspicionKind, TickFacts, event};
use std::collections::{BTreeMap, VecDeque};

/// What #21 and #22 remember between ticks.
#[derive(Clone, Debug, Default)]
pub(super) struct PloughWatch {
    /// #21: each body's last few (speed, fast, only soft ahead), newest last.
    speeds: BTreeMap<u32, VecDeque<(f64, bool, bool)>>,
    stop_fired: bool,
    /// #22: ticks in a row pinned-looking, where the ship was when the run began, and whether it has fired.
    pin_run: u32,
    pin_from: (f64, f64),
    pin_fired: bool,
}

impl PloughWatch {
    /// Forget the history (a new world).
    pub(super) fn forget(&mut self) {
        *self = PloughWatch::default();
    }

    /// Look at one tick: both detectors, with their lines from `s`.
    pub(super) fn observe(
        &mut self,
        f: &TickFacts,
        s: &DetectorSettings,
        out: &mut Vec<Suspicion>,
    ) {
        self.stopped_by_grains(f, s, out);
        self.pinned_under_grains(f, s, out);
    }

    /// #21 (see the file header).
    fn stopped_by_grains(&mut self, f: &TickFacts, s: &DetectorSettings, out: &mut Vec<Suspicion>) {
        let window = s.grains_stop_ticks.max(1) as usize;
        let keep = s.grains_stop_keep_pct / 100.0;
        let seen: Vec<u32> = f.plough_bodies.iter().map(|b| b.id).collect();
        self.speeds.retain(|id, _| seen.contains(id));
        for b in &f.plough_bodies {
            let h = self.speeds.entry(b.id).or_default();
            while h.len() > window {
                h.pop_front(); // the window was made shorter
            }
            if h.len() == window {
                let (from, fast, soft) = h[0];
                if fast && soft && b.speed <= from * keep && !self.stop_fired {
                    self.stop_fired = true;
                    let text = format!(
                        "body {} was ploughing at {from:.0} px/s with only loose grains in its path and stopped ({:.0} px/s within {window} ticks), as if they were rock",
                        b.id, b.speed
                    );
                    let kind = SuspicionKind::StoppedByGrains {
                        body: b.id,
                        from,
                        to: b.speed,
                    };
                    out.push(event(f, kind, text));
                }
                h.pop_front();
            }
            h.push_back((b.speed, b.fast, b.only_soft_ahead));
        }
    }

    /// #22 (see the file header). The player's position stands for the ship's (riding, they sit in its seat).
    fn pinned_under_grains(
        &mut self,
        f: &TickFacts,
        s: &DetectorSettings,
        out: &mut Vec<Suspicion>,
    ) {
        if f.riding.is_none() || f.pinned_grains_px < s.pinned_grains_px.max(1) {
            (self.pin_run, self.pin_fired) = (0, false);
            return;
        }
        if self.pin_run == 0 {
            self.pin_from = (f.x, f.y);
        }
        self.pin_run += 1;
        let moved = (f.x - self.pin_from.0).hypot(f.y - self.pin_from.1);
        if moved >= s.pinned_move_px {
            (self.pin_run, self.pin_from) = (1, (f.x, f.y));
            return;
        }
        let ticks = s.pinned_ticks.max(1);
        if self.pin_run >= ticks && !self.pin_fired {
            self.pin_fired = true;
            let px = f.pinned_grains_px;
            let text = format!(
                "your ship, engine burning, hasn't moved ({moved:.1} px in {ticks} ticks) with {px} px of loose grains on its roof: pinned under them"
            );
            out.push(event(f, SuspicionKind::PinnedUnderGrains { px }, text));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::PloughBodyFact;

    fn tick(t: u64, speed: f64, soft: bool) -> TickFacts {
        TickFacts {
            tick: t,
            plough_bodies: vec![PloughBodyFact {
                id: 3,
                speed,
                fast: speed > 300.0,
                only_soft_ahead: soft,
            }],
            ..TickFacts::default()
        }
    }

    /// #21: 400 → 20 px/s in 3 ticks with only grains ahead fires once; the same stop against rock (something
    /// firm ahead) and a slowing to 200 px/s don't; with the line at 1%, 20 px/s (5% of 400) doesn't fire.
    #[test]
    fn a_fast_body_stopped_dead_by_grains_fires_once() {
        let run = |speeds: &[f64], soft: bool, s: &DetectorSettings| {
            let mut w = PloughWatch::default();
            let mut out = Vec::new();
            for (t, &v) in speeds.iter().enumerate() {
                w.observe(&tick(t as u64, v, soft), s, &mut out);
            }
            out.into_iter().map(|s| s.kind).collect::<Vec<_>>()
        };
        let d = DetectorSettings::default();
        let stop = [400.0, 400.0, 300.0, 150.0, 20.0, 10.0, 5.0, 2.0];
        assert_eq!(
            run(&stop, true, &d),
            vec![SuspicionKind::StoppedByGrains {
                body: 3,
                from: 400.0,
                to: 20.0
            }]
        );
        assert!(run(&stop, false, &d).is_empty(), "rock ahead: a real wall");
        assert!(run(&[400.0, 380.0, 300.0, 260.0, 200.0], true, &d).is_empty());
        let strict = DetectorSettings {
            grains_stop_keep_pct: 1.0,
            ..d
        };
        assert!(
            run(&[400.0, 400.0, 400.0, 20.0, 20.0], true, &strict).is_empty(),
            "1%: 20 px/s is 5%"
        );
    }

    /// #22: riding with grains on the roof and not moving for 60 ticks fires once; moving, or no grains, doesn't;
    /// with `dev.pinned_ticks` 200 the same 130 ticks don't.
    #[test]
    fn a_ship_pinned_under_grains_fires_once() {
        let at = |t: u64, y: f64, px: u32| TickFacts {
            tick: t,
            riding: Some(1),
            y,
            pinned_grains_px: px,
            ..TickFacts::default()
        };
        let run = |ticks: Vec<TickFacts>, s: &DetectorSettings| {
            let mut w = PloughWatch::default();
            let mut out = Vec::new();
            for f in &ticks {
                w.observe(f, s, &mut out);
            }
            out.len()
        };
        let d = DetectorSettings::default();
        assert_eq!(run((0..130).map(|t| at(t, 100.0, 200)).collect(), &d), 1);
        assert_eq!(
            run((0..130).map(|t| at(t, 100.0 - t as f64, 200)).collect(), &d),
            0
        );
        assert_eq!(run((0..130).map(|t| at(t, 100.0, 4)).collect(), &d), 0);
        let long = DetectorSettings {
            pinned_ticks: 200,
            ..d
        };
        assert_eq!(run((0..130).map(|t| at(t, 100.0, 200)).collect(), &long), 0);
    }
}
