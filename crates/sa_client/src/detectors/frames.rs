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
        if limit_ms <= 0.0 {
            self.frames = FrameSpread::default();
            return None;
        }
        let words = format!("frame times spread over {limit_ms:.0} ms");
        self.judge_second(tick, spread_ms > limit_ms, spread_ms, need_s, &words, line)
    }

    /// Fix run 10b (E-0048): [`Detectors::frame_second`] with the window's rule (`dev.uneven_frames_rule`; None = off):
    /// by default a second is uneven when more than `dev.uneven_frames_missed` refreshes showed no new frame, not when
    /// the frame-start spread is wide (which a steady V-sync screen shows whenever ~1 frame in 100 is slow).
    pub fn frame_second_by(
        &mut self,
        tick: u64,
        second: &crate::frame_pacing::FrameSummary,
        rule: Option<crate::frame_pacing::UnevenRule>,
        need_s: u32,
    ) -> Option<Suspicion> {
        let Some(rule) = rule else {
            self.frames = FrameSpread::default();
            return None;
        };
        let uneven = rule.uneven(second);
        self.judge_second(
            tick,
            uneven,
            second.spread_ms,
            need_s,
            &rule.words(),
            &second.line(),
        )
    }

    /// The run-counting part shared by both rules (see the file header).
    fn judge_second(
        &mut self,
        tick: u64,
        uneven: bool,
        spread_ms: f64,
        need_s: u32,
        rule_words: &str,
        line: &str,
    ) -> Option<Suspicion> {
        let w = &mut self.frames;
        if need_s == 0 {
            *w = FrameSpread::default();
            return None;
        }
        if uneven {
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
                "uneven frames for {need_s} s in a row ({rule_words} every second): {line}"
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

    /// Fix run 10b (E-0048, E-0060, E-0063, E-0064): the harbour's auto-reports at a steady 143-144 fps (a slow frame
    /// now and then, caught up by a quick one) are NOT uneven by the missed-refresh rule, while a second that really
    /// drops pictures (E-0062: 126 fps on a 144 Hz screen) still is, and the old spread rule still fires on both.
    #[test]
    fn missed_refreshes_tell_a_steady_screen_from_a_stuttering_one() {
        use crate::frame_pacing::{FrameRow, FrameSummary, UnevenRule};
        let second = |walls: &[f64]| {
            let rows: Vec<FrameRow> = (walls.iter())
                .map(|&w| FrameRow {
                    frame_ms: w,
                    ..FrameRow::default()
                })
                .collect();
            FrameSummary::of(&rows)
                .unwrap()
                .with_refresh(1000.0 / 144.0)
        };
        // 144 frame starts in a second: mostly a refresh apart, two slow frames each caught up by a quick one.
        let mut steady = vec![1000.0 / 144.0; 140];
        steady.extend([13.0, 1000.0 / 72.0 - 13.0, 13.0, 1000.0 / 72.0 - 13.0]);
        let steady = second(&steady);
        assert!(steady.spread_ms > 8.0, "the old rule's false alarm");
        assert_eq!(steady.missed, Some(0));
        // 126 frames over a second: 18 refreshes showed the old picture again.
        let stutter = second(&[1000.0 / 126.0; 126]);
        assert_eq!(stutter.missed, Some(18));
        let missed = UnevenRule::from_settings("missed_refreshes", 3, 8.0);
        let spread = UnevenRule::from_settings("spread", 3, 8.0);
        let mut d = Detectors::default();
        assert!((0..20).all(|t| d.frame_second_by(t, &steady, missed, 3).is_none()));
        let mut d = Detectors::default();
        let fires: Vec<_> = (0..5)
            .filter_map(|t| d.frame_second_by(t, &stutter, missed, 3))
            .collect();
        assert_eq!(fires.len(), 1);
        assert!(
            fires[0]
                .text
                .contains("more than 3 refreshes missed every second"),
            "{}",
            fires[0].text
        );
        let mut d = Detectors::default();
        assert!((0..5).any(|t| d.frame_second_by(t, &steady, spread, 3).is_some()));
        assert!(
            UnevenRule::from_settings("missed_refreshes", 3, 0.0).is_none(),
            "0 ms = off"
        );
    }

    /// Run `seconds` (each a list of frame times, ms) through the window's chain (record → once-a-second watch with
    /// the refresh guess → detector #9, missed-refresh rule, 3 per s, 10 s), with `dev.refresh_guess_steady_pct` =
    /// `steady_pct`; return how many stutter events it made.
    fn stutter_events(seconds: &[Vec<f64>], steady_pct: f64) -> usize {
        use crate::frame_pacing::{FrameRow, FrameStats, UnevenRule, UnevenWatch};
        let rule = UnevenRule::from_settings("missed_refreshes", 3, 8.0);
        let (mut stats, mut watch) = (FrameStats::default(), UnevenWatch::default());
        watch.set_steady_pct(steady_pct);
        let mut d = Detectors::default();
        let mut events = 0;
        for (t, ms) in seconds.iter().flatten().enumerate() {
            stats.push(FrameRow {
                frame_ms: *ms,
                ..FrameRow::default()
            });
            watch.frame_with(ms / 1000.0, &stats, rule);
            if let Some(s) = watch.take_second()
                && d.frame_second_by(t as u64, &s, rule, 10).is_some()
            {
                events += 1;
            }
        }
        events
    }

    /// Fix run 15 (E-0083, Hearty's "auto uneven frames for 10 s in a row" at a smooth 144 fps, worst frame 7.7 ms,
    /// "missed refreshes 5"): a hitch second (74 fps: catch-up frames 6.7 ms apart, then four long ones) taught the
    /// refresh guess 6.7 ms, so every smooth second after it "missed" 5 refreshes. Now only a steady second teaches
    /// the guess (`dev.refresh_guess_steady_pct` 3): the smooth seconds miss none, while seconds that really drop
    /// pictures (one frame in 7 taking two refreshes: 126 fps) are still reported. 0 = before fix run 15: it fires.
    #[test]
    fn a_hitch_second_does_not_turn_smooth_frames_into_stutter() {
        let refresh = 1000.0 / 144.0;
        let smooth = vec![refresh; 144];
        let mut hitch = vec![6.7; 70];
        hitch.extend([132.0; 4]);
        let mut e0083 = vec![smooth.clone(), smooth.clone(), hitch];
        e0083.extend(std::iter::repeat_n(smooth.clone(), 15));
        assert_eq!(
            stutter_events(&e0083, 0.0),
            1,
            "before fix run 15: the false alarm"
        );
        assert_eq!(stutter_events(&e0083, 3.0), 0, "smooth frames are smooth");
        let mut dropping: Vec<f64> = Vec::new();
        for i in 0..126 {
            dropping.push(if i % 7 == 6 { 2.0 * refresh } else { refresh });
        }
        let mut real = e0083.clone();
        real.extend(std::iter::repeat_n(dropping, 12));
        assert_eq!(
            stutter_events(&real, 3.0),
            1,
            "real dropped pictures still fire"
        );
    }
}
