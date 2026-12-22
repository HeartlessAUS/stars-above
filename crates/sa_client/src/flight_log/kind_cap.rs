//! # A cap per kind of event, so one kind can't flood the gameplay log (M3 run 6a, E-0025)
//!
//! **What it's for.** The flight log keeps the last 2,000 events (`dev.flight_log_events`). In the agent window one
//! bug logged "driftmail on" and "driftmail off" once a frame each (about 1,950 events in 36 s), which pushed every
//! real event (digging, sinking, the detectors) out of an F9 report. The bug is fixed where it happened
//! (`apps/mq_client/src/world_saves.rs`), but any future chatty event would do the same. So each KIND of event may
//! add at most `cap` events in a window of `window` ticks; past that, further ones are only counted, and when the
//! window ends one line says how many were left out.
//!
//! ```text
//!   note("driftmail on")  ──kind "driftmail on"──► under the cap? ──yes──► into the log
//!                                                     │ no (the 31st in 10 s)
//!                                                     ├─ the first time: "driftmail on: more than 30 in 10 s; the rest are counted, not listed"
//!                                                     └─ counted ──(window over)──► "driftmail on: 945 more in 10 s were left out"
//! ```
//!
//! **A kind** is the event's text with every number replaced by `#`, up to its first `:` or `(`: "ship 3 room 1: 64
//! opening px…" is kind "ship # room #", "slow tick: 18.2 ms (…)" is "slow tick". So the same event about another
//! ship or another number still counts as the same kind.

use std::collections::BTreeMap;

/// The longest kind name kept (a long sentence with no `:` or `(` is cut here).
const KIND_CHARS: usize = 48;

/// One kind's current window: when it began, how many events were let in, how many were left out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Window {
    start: u64,
    kept: usize,
    dropped: usize,
}

/// The per-kind counts (see the file header). Empty kinds are forgotten when their window ends, so it stays small.
#[derive(Clone, Debug, Default)]
pub struct KindCap {
    windows: BTreeMap<String, Window>,
}

impl KindCap {
    /// An event `what` at `tick`: the lines to add to the log, in order (the event itself; or, when its kind is over
    /// the cap, the one-time "the rest are counted" line, or nothing). `cap` 0 = no cap. `window` = ticks.
    pub fn admit(&mut self, tick: u64, what: String, cap: usize, window: u64) -> Vec<String> {
        if cap == 0 {
            return vec![what];
        }
        let kind = kind_of(&what);
        let mut out = Vec::new();
        let w = self.windows.entry(kind.clone()).or_insert(Window {
            start: tick,
            ..Default::default()
        });
        // A window that is over (or a new world whose ticks start again at 0) begins afresh.
        if tick >= w.start + window.max(1) || tick < w.start {
            if w.dropped > 0 {
                out.push(left_out_line(&kind, w.dropped, window));
            }
            *w = Window {
                start: tick,
                ..Default::default()
            };
        }
        if w.kept < cap {
            w.kept += 1;
            out.push(what);
        } else {
            if w.dropped == 0 {
                out.push(format!(
                    "{kind}: more than {cap} in {}; the rest are counted, not listed",
                    seconds_text(window)
                ));
            }
            w.dropped += 1;
        }
        out
    }

    /// Call once a tick: the "N more were left out" lines for every kind whose window has ended, and those kinds
    /// forgotten.
    pub fn flush(&mut self, tick: u64, window: u64) -> Vec<String> {
        let mut out = Vec::new();
        self.windows.retain(|kind, w| {
            let over = tick >= w.start + window.max(1) || tick < w.start;
            if over && w.dropped > 0 {
                out.push(left_out_line(kind, w.dropped, window));
            }
            !over
        });
        out
    }
}

/// An event's kind: numbers become `#`, cut at the first `:` or `(` (see the file header).
pub fn kind_of(what: &str) -> String {
    let head = what.split([':', '(']).next().unwrap_or("");
    let mut kind = String::new();
    let mut in_number = false;
    for c in head.chars() {
        if c.is_ascii_digit() || (in_number && (c == '.' || c == ',')) {
            if !in_number {
                kind.push('#');
            }
            in_number = true;
        } else {
            in_number = false;
            kind.push(c);
        }
    }
    kind.trim().chars().take(KIND_CHARS).collect()
}

/// "driftmail on: 945 more in 10 s were left out".
fn left_out_line(kind: &str, dropped: usize, window: u64) -> String {
    format!(
        "{kind}: {dropped} more in {} were left out",
        seconds_text(window)
    )
}

/// A window in words ("10 s"; ticks are 60 a second).
fn seconds_text(window: u64) -> String {
    let s = window as f64 / 60.0;
    if s.fract() == 0.0 {
        format!("{s:.0} s")
    } else {
        format!("{s:.1} s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers become one `#`; the kind stops at the first `:` or `(`.
    #[test]
    fn kinds_ignore_numbers_and_details() {
        assert_eq!(kind_of("driftmail on"), "driftmail on");
        assert_eq!(kind_of("ship 3 room 12: 64 opening px"), "ship # room #");
        assert_eq!(
            kind_of("slow tick: 18.2 ms (server: sim 3 ms)"),
            "slow tick"
        );
        assert_eq!(kind_of("ship 2 sunk (98% under)"), "ship # sunk");
        assert_eq!(kind_of("ship 2: 80% under water"), "ship #");
        assert_eq!(kind_of("landed at 1,234.5 px/s"), "landed at # px/s");
    }

    /// The flood E-0025 saw: 1,000 "driftmail on" in 10 s keep 30, one "counted" line, and one "left out" line when
    /// the window ends; another kind in the same window is untouched.
    #[test]
    fn a_flood_of_one_kind_keeps_the_cap_and_says_how_many_went() {
        let mut cap = KindCap::default();
        let mut log = Vec::new();
        for tick in 0..600 {
            log.extend(cap.admit(tick, "driftmail on".into(), 30, 600));
            if tick == 300 {
                log.extend(cap.admit(tick, "ship 1 sunk (99% under)".into(), 30, 600));
            }
            log.extend(cap.flush(tick, 600));
        }
        log.extend(cap.flush(600, 600));
        assert_eq!(log.iter().filter(|l| *l == "driftmail on").count(), 30);
        assert!(log.contains(&"ship 1 sunk (99% under)".to_string()));
        assert!(log.contains(
            &"driftmail on: more than 30 in 10 s; the rest are counted, not listed".to_string()
        ));
        assert!(
            log.contains(&"driftmail on: 570 more in 10 s were left out".to_string()),
            "{:?}",
            &log[log.len() - 3..]
        );
        assert_eq!(log.len(), 30 + 1 + 1 + 1, "nothing else");
    }

    /// After the window the kind may log again; cap 0 lets everything in; a new world (ticks from 0 again) starts
    /// afresh.
    #[test]
    fn windows_end_and_cap_zero_is_off() {
        let mut cap = KindCap::default();
        assert_eq!(cap.admit(0, "a".into(), 1, 60).len(), 1);
        assert_eq!(cap.admit(1, "a".into(), 1, 60).len(), 1, "the counted line");
        assert!(cap.admit(2, "a".into(), 1, 60).is_empty());
        let next = cap.admit(60, "a".into(), 1, 60);
        assert_eq!(next, vec!["a: 2 more in 1 s were left out", "a"]);
        assert_eq!(
            cap.admit(5, "a".into(), 1, 60),
            vec!["a"],
            "ticks went back: a new world"
        );
        let mut off = KindCap::default();
        for t in 0..100 {
            assert_eq!(off.admit(t, "a".into(), 0, 60), vec!["a"]);
        }
    }
}
