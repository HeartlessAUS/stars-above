//! # `WaitUntil(check, ticks)`: scripts assert outcomes, not timetables (outside review P-05, rule 4)
//!
//! **Why.** A script that checks an exact outcome at a FIXED tick after chaotic physics ("0 pieces left at tick 628"
//! after 300 islands pile up) breaks when the pile settles a few ticks later, and that can happen on another PC (a
//! last-bit difference in `sin` on Linux) or after an unrelated change. The game did nothing wrong; the timetable
//! did. `net-many-pieces` failed on Linux exactly this way.
//!
//! **What it does.** `WaitUntil(Pieces(min: 0, max: 0), 1800)` runs ticks until the check holds, at most 1800. When
//! it holds, the check passes and the log and the PASS line say how many ticks it took (`, waited: Pieces 0..0:
//! 0 pieces after 92 ticks`), so a drift shows up as a number, not a red build. If it never holds, the check fails
//! with its last reading. Any `Check` can be waited for; it is looked at once per tick, so keep to cheap ones.

use crate::{Check, Runner};
use sa_client::session::Session;

/// A `WaitUntil` in progress: what it waits for, and the runner's tick count when it started.
pub(crate) struct Until {
    check: Check,
    from: u64,
}

impl Runner {
    /// The `WaitUntil` step: wait up to `ticks` ticks for `check` to hold (done at once if it already does).
    pub(crate) fn start_wait_until(&mut self, check: Check, ticks: u32, s: &Session) {
        self.until = Some(Until {
            check,
            from: self.ticks,
        });
        self.ticks_left = ticks;
        self.watch_until(s);
    }

    /// After each tick of a `WaitUntil`: once its check holds, stop waiting, pass, and note how long it took.
    pub(crate) fn watch_until(&mut self, s: &Session) {
        let Some(u) = &self.until else {
            return;
        };
        let (check, from) = (u.check.clone(), u.from);
        let (ok, what) = self.evaluate(&check, s);
        if !ok {
            return;
        }
        let ticks = self.ticks - from;
        self.until = None;
        self.ticks_left = 0;
        self.waited.push(format!("{what} after {ticks} ticks"));
        self.check_result(
            true,
            format!(
                "WaitUntil: {what}, after {ticks} ticks (tick {})",
                s.tick_count()
            ),
        );
    }

    /// The wait ran out: fail with the check's last reading.
    pub(crate) fn end_wait_until(&mut self, s: &Session) {
        let Some(u) = self.until.take() else {
            return;
        };
        let ticks = self.ticks - u.from;
        let (_, what) = self.evaluate(&u.check, s);
        self.fail(format!(
            "WaitUntil: still not true after {ticks} ticks: {what}"
        ));
    }
}

/// The PASS line's part for `WaitUntil`: `, waited: Pieces 0..0: 0 pieces after 92 ticks` (nothing if none).
pub(crate) fn waited_text(waited: &[String]) -> String {
    if waited.is_empty() {
        return String::new();
    }
    format!(", waited: {}", waited.join(" + "))
}

#[cfg(test)]
mod tests {
    use crate::{Runner, parse, start_session};
    use std::path::PathBuf;

    /// Run a script on the default scenario; returns the runner (log, failures, waits).
    fn run(steps: &str) -> Runner {
        let scenarios = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let script = parse(&format!(r#"(scenario: "default", steps: [{steps}])"#)).unwrap();
        let mut s = start_session(&script, &scenarios).unwrap();
        let mut r = Runner::new(script);
        r.run_to_end(&mut s);
        r
    }

    #[test]
    fn a_wait_stops_as_soon_as_its_check_holds_and_says_when() {
        // Walk right: the player passes 40 px some ticks in, well before the 600-tick limit, and the script goes on
        // from there at once (the check after the wait runs with no tick in between).
        let r = run(
            "Hold(Right), WaitUntil(MovedX(min: 40, max: 1000), 600), Check(MovedX(min: 40, max: 60))",
        );
        assert!(r.failures.is_empty(), "{:?}", r.log);
        assert_eq!(r.waited.len(), 1);
        let ticks: u64 = r.waited[0]
            .rsplit(" after ")
            .next()
            .and_then(|t| t.trim_end_matches(" ticks").parse().ok())
            .unwrap();
        assert!((1..600).contains(&ticks), "{:?}", r.waited);
        assert_eq!(r.ticks, ticks, "no ticks ran after the wait ended");
    }

    #[test]
    fn a_wait_that_runs_out_fails_with_the_last_reading() {
        let r = run("WaitUntil(MovedX(min: 500, max: 600), 30)");
        assert_eq!(r.failures.len(), 1, "{:?}", r.log);
        assert!(
            r.failures[0].starts_with("WaitUntil: still not true after 30 ticks: MovedX 500..600"),
            "{:?}",
            r.failures
        );
        assert_eq!(r.ticks, 30);
    }
}
