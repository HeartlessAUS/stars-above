//! # Detectors #30 and #31: water that acts like a wall, and momentum that goes missing (I-0161 run 2 S3; G-0058)
//!
//! **What it's for.** Slice S3 promises that a fast body hitting water pays for the water it meets and ploughs on: it is
//! slowed, but water never throws it back, and what the body lost is exactly what the water got. If either breaks, the
//! game should notice by itself and file an auto-report:
//!
//! ```text
//!   #30 bounced off water   a body that was faster than the meet speed, with only water near it (nothing solid, no
//!                           other body), was going BACK the way it came at `dev.water_bounce_pct` (30%) or more of its
//!                           speed `dev.water_bounce_ticks` (3) ticks later
//!   #31 momentum lost       the momentum ledger (`sa_server` `crumble/plough.rs`) was off by more than
//!                           [`LEDGER_LIMIT`] in one tick: bodies paid more or less than the grains and water they met
//!                           got (exact)
//! ```
//!
//! WHY 30% in 3 ticks: paying for water can only slow a body, never turn it round, and buoyancy needs longer (a planks
//! block comes back up at 40 px/s ten ticks after hitting the water at 270). Each fires once until it clears.
//! The numbers #30 and #31 are this slice's own (S4 took #26 on): the merge renumbers.

use super::{DetectorSettings, Suspicion, SuspicionKind, TickFacts, event};
use std::collections::{BTreeMap, VecDeque};

/// #31: the ledger's error (kg·px/s, both components) that counts as momentum made or lost. WHY not 0: sums of hundreds
/// of pixels round (4e-12 measured on S1's rams); a single water pixel at the meet speed carries about 2.
pub const LEDGER_LIMIT: f64 = 1e-3;

/// One body at one tick: its velocity (px/s, y DOWN), faster than the meet speed?, only water ahead of it?
type Look = ((f64, f64), bool, bool);

/// What #30 and #31 remember between ticks.
#[derive(Clone, Debug, Default)]
pub(super) struct WaterMeetWatch {
    /// #30: each body's last few (velocity, fast, only water ahead), newest last.
    seen: BTreeMap<u32, VecDeque<Look>>,
    bounce_fired: bool,
    ledger_fired: bool,
}

impl WaterMeetWatch {
    /// Forget the history (a new world).
    pub(super) fn forget(&mut self) {
        *self = WaterMeetWatch::default();
    }

    /// Look at one tick: both detectors, with #30's lines from `s`.
    pub(super) fn observe(
        &mut self,
        f: &TickFacts,
        s: &DetectorSettings,
        out: &mut Vec<Suspicion>,
    ) {
        self.bounced_off_water(f, s, out);
        self.momentum_lost(f, out);
    }

    /// #30 (see the file header).
    fn bounced_off_water(&mut self, f: &TickFacts, s: &DetectorSettings, out: &mut Vec<Suspicion>) {
        let window = s.water_bounce_ticks.max(1) as usize;
        let ids: Vec<u32> = f.water_bodies.iter().map(|b| b.id).collect();
        self.seen.retain(|id, _| ids.contains(id));
        let mut bouncing = false;
        for b in &f.water_bodies {
            let h = self.seen.entry(b.id).or_default();
            while h.len() > window {
                h.pop_front(); // the window was made shorter
            }
            if h.len() == window {
                let ((vx, vy), fast, _) = h[0];
                let from = vx.hypot(vy);
                // Only water near it on every tick of the window: a rock or another body may really throw it back.
                let water_only = b.only_water_ahead && h.iter().all(|t| t.2);
                let back = -(vx * b.v.0 + vy * b.v.1) / from.max(1e-9);
                if fast && water_only && back >= from * s.water_bounce_pct / 100.0 {
                    bouncing = true;
                    if !self.bounce_fired {
                        let text = format!(
                            "body {} hit water at {from:.0} px/s and was going back the way it came at {back:.0} px/s {window} ticks later, as if the water were a wall",
                            b.id
                        );
                        let kind = SuspicionKind::BouncedOffWater {
                            body: b.id,
                            from,
                            back,
                        };
                        out.push(event(f, kind, text));
                    }
                }
                h.pop_front();
            }
            h.push_back((b.v, b.fast, b.only_water_ahead));
        }
        self.bounce_fired = bouncing;
    }

    /// #31 (see the file header).
    fn momentum_lost(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let off = f.ledger_err > LEDGER_LIMIT;
        if off && !self.ledger_fired {
            let err = f.ledger_err;
            let text = format!(
                "the momentum ledger is off by {err:.3} kg·px/s in one tick: what bodies paid for the grains and water they hit isn't what those got"
            );
            out.push(event(f, SuspicionKind::MomentumLost { err }, text));
        }
        self.ledger_fired = off;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::WaterBodyFact;

    /// Ticks of one body falling at these speeds (px/s, down +), with only water near it or not.
    fn run(speeds: &[f64], only_water: bool, s: &DetectorSettings) -> Vec<SuspicionKind> {
        let mut w = WaterMeetWatch::default();
        let mut out = Vec::new();
        for (t, &vy) in speeds.iter().enumerate() {
            let f = TickFacts {
                tick: t as u64,
                water_bodies: vec![WaterBodyFact {
                    id: 3,
                    v: (0.0, vy),
                    fast: vy.abs() > 120.0,
                    only_water_ahead: only_water,
                }],
                ..TickFacts::default()
            };
            w.observe(&f, s, &mut out);
        }
        out.into_iter().map(|s| s.kind).collect()
    }

    /// #30: thrown back at half its speed within 3 ticks fires once; the same off rock doesn't; being stopped, or a
    /// planks block bobbing up again at 40 px/s ten ticks later, doesn't; with the line at 90%, half doesn't.
    #[test]
    fn a_body_thrown_back_by_water_fires_once() {
        let d = DetectorSettings::default();
        let bounce = [400.0, 400.0, 100.0, -200.0, -200.0, -190.0, -180.0];
        assert_eq!(
            run(&bounce, true, &d),
            vec![SuspicionKind::BouncedOffWater {
                body: 3,
                from: 400.0,
                back: 200.0
            }]
        );
        assert!(run(&bounce, false, &d).is_empty(), "rock or a body near");
        let bob = [
            270.0, 180.0, 110.0, 60.0, 30.0, 5.0, -10.0, -20.0, -30.0, -40.0,
        ];
        assert!(run(&bob, true, &d).is_empty(), "a bob");
        let lax = DetectorSettings {
            water_bounce_pct: 90.0,
            ..d
        };
        assert!(run(&bounce, true, &lax).is_empty(), "90%");
    }

    /// #31: a ledger off by a pixel's worth fires once until it is right again; rounding (1e-9) never does.
    #[test]
    fn a_ledger_that_is_off_fires_once() {
        let mut w = WaterMeetWatch::default();
        let mut out = Vec::new();
        for err in [0.0, 1e-9, 2.0, 2.0, 0.0, 2.0] {
            let f = TickFacts {
                ledger_err: err,
                ..TickFacts::default()
            };
            w.observe(&f, &DetectorSettings::default(), &mut out);
        }
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].kind, SuspicionKind::MomentumLost { err: 2.0 });
    }
}
