//! # Detector #9: frames that stay uneven (fix run 5)
//!
//! **What it's for.** Hearty's E-0014 ("choppyness in frames ... fps wildly changing") was only found because
//! Hearty pressed F9 at the right moment. Fix run 4 made the window note "uneven frames" in the gameplay log once a
//! second's frame times spread past `dev.uneven_frames_ms` (8 ms). This detector goes one step further: when the
//! spread stays over that limit for `dev.uneven_frames_report_s` (10) seconds IN A ROW, it names a suspicious event,
//! which the game turns into an auto-report (cooldown and maximum as for every detector).
//!
//! ```text
//!  window, once a second: that second's frame spread (p99 − p1, ms) ──► Detectors::frame_second
//!      over the limit ──► run += 1 ── run reaches need ──► UnevenFrames event (once)
//!      even second   ──► run = 0;  after `need` even seconds in a row the detector may fire again
//! ```
//!
//! WHY seconds in a row and not one bad second: loading a world, dragging the window or a single slow save makes one
//! uneven second; only a stutter that lasts is worth a report. WHY re-arm after as many even seconds: a scene that
//! flickers between smooth and choppy is one stutter, not a report every few seconds.
//!
//! Frame times exist only in a window, so the harness never feeds this detector: every script's suspicious count
//! (and fingerprint) stays as it was.

use super::{Detectors, Suspicion, SuspicionKind};

/// The detector's memory: seconds in a row over the limit, and whether it has fired (and how long it's been even).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameSpread {
    uneven_run: u32,
    even_run: u32,
    fired: bool,
}

impl Detectors {
    /// Look at one second of frames (fix run 5, detector #9): `spread_ms` = that second's frame-time spread,
    /// `limit_ms` = `dev.uneven_frames_ms`, `need_s` = `dev.uneven_frames_report_s` (0 = off), `line` = the
    /// second's numbers in words (`FrameSummary::line`). Returns the event when it fires (also kept in
    /// [`Detectors::events`]).
    pub fn frame_second(
        &mut self,
        tick: u64,
        spread_ms: f64,
        limit_ms: f64,
        need_s: u32,
        line: &str,
    ) -> Option<Suspicion> {
        let w = &mut self.frames;
        if limit_ms <= 0.0 || need_s == 0 {
            *w = FrameSpread::default();
            return None;
        }
        if spread_ms > limit_ms {
            w.uneven_run += 1;
            w.even_run = 0;
        } else {
            w.uneven_run = 0;
            w.even_run += 1;
            if w.even_run >= need_s {
                w.fired = false; // smooth for as long as it took to fire: a new stutter may report again
            }
        }
        if w.fired || w.uneven_run < need_s {
            return None;
        }
        w.fired = true;
        let e = Suspicion {
            tick,
            kind: SuspicionKind::UnevenFrames {
                spread_ms,
                seconds: need_s,
            },
            text: format!(
                "uneven frames for {need_s} s in a row (frame times spread over {limit_ms:.0} ms every second): {line}"
            ),
        };
        self.events.push(e.clone());
        Some(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feed seconds with these spreads (ms) at an 8 ms limit, 3 s needed; return the seconds (1-based) that fired.
    fn fired(d: &mut Detectors, spreads: &[f64]) -> Vec<usize> {
        let mut out = Vec::new();
        for (i, &s) in spreads.iter().enumerate() {
            if d.frame_second(i as u64 * 60, s, 8.0, 3, "numbers")
                .is_some()
            {
                out.push(i + 1);
            }
        }
        out
    }

    /// Three uneven seconds in a row fire once; two don't; one bad second (a load) never does.
    #[test]
    fn a_lasting_stutter_fires_once() {
        let mut d = Detectors::default();
        assert_eq!(
            fired(&mut d, &[20.0, 1.0, 20.0, 20.0, 1.0, 1.0]),
            Vec::<usize>::new()
        );
        let mut d = Detectors::default();
        assert_eq!(
            fired(&mut d, &[20.0, 20.0, 20.0, 20.0, 20.0, 20.0]),
            vec![3]
        );
        assert_eq!(d.events.len(), 1);
        assert!(
            d.events[0].text.contains("uneven frames for 3 s"),
            "{}",
            d.events[0].text
        );
    }

    /// After firing it re-arms only once the frames were even for as long; a flicker doesn't re-fire.
    #[test]
    fn it_fires_again_only_after_even_frames() {
        let mut d = Detectors::default();
        let flicker = [
            20.0, 20.0, 20.0, 1.0, 20.0, 20.0, 20.0, 1.0, 1.0, 20.0, 20.0, 20.0,
        ];
        assert_eq!(fired(&mut d, &flicker), vec![3]);
        let mut d = Detectors::default();
        let calm_between = [20.0, 20.0, 20.0, 1.0, 1.0, 1.0, 20.0, 20.0, 20.0];
        assert_eq!(fired(&mut d, &calm_between), vec![3, 9]);
    }

    /// Exactly the limit isn't over it; 0 seconds or a 0 ms limit switch it off.
    #[test]
    fn the_limit_and_the_off_switches() {
        let mut d = Detectors::default();
        assert_eq!(fired(&mut d, &[8.0; 10]), Vec::<usize>::new());
        let mut d = Detectors::default();
        assert!((0..20).all(|i| d.frame_second(i, 50.0, 8.0, 0, "x").is_none()));
        assert!((0..20).all(|i| d.frame_second(i, 50.0, 0.0, 3, "x").is_none()));
    }
}
