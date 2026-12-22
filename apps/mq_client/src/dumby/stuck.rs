//! # The "Dumby stuck" detector: the tester's player hasn't moved for minutes
//!
//! **What it's for.** Bug reporting is a living feature (Hearty's rule): a new feature logs its state and gets a
//! detector for its obvious failure. Dumby's obvious failure is being stuck: wedged in a wall, trapped in a hole it
//! dug, sunk under a boat, or a model that only ever says "wait". When the player's middle stays within
//! `dev.dumby_stuck_px` (24 px) for `dev.dumby_stuck_s` (180 s), the window raises a suspicious event (trigger
//! `dumby_stuck`), which becomes an auto-report in the sandbox like any detector's. It fires once, and again only
//! after the player has moved away (or Dumby pressed reset).
//!
//! ```text
//!  each frame: where is the player? ── moved past the distance ──► new anchor (here, now), re-armed
//!                                   └─ still near the anchor for the time ──► fire once
//! ```
//!
//! Engine-free (seconds and pixels in), tested below. It's fed only by a Dumby window, so no harness script sees it.

/// The detector's memory.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stuck {
    /// Where the player was when they last moved, and when (seconds, the caller's clock).
    anchor: Option<((f64, f64), f64)>,
    fired: bool,
}

impl Stuck {
    /// Look at the player's middle `at` at time `now_s`. `limit_s` 0 = off. Returns (seconds in place, px moved
    /// from the anchor) when it fires.
    pub fn observe(
        &mut self,
        at: (f64, f64),
        now_s: f64,
        limit_s: f64,
        px: f64,
    ) -> Option<(f64, f64)> {
        if limit_s <= 0.0 || !at.0.is_finite() || !at.1.is_finite() {
            return None;
        }
        let Some((anchor, since)) = self.anchor else {
            self.anchor = Some((at, now_s));
            return None;
        };
        let moved = ((at.0 - anchor.0).powi(2) + (at.1 - anchor.1).powi(2)).sqrt();
        if moved > px {
            *self = Stuck {
                anchor: Some((at, now_s)),
                fired: false,
            };
            return None;
        }
        let stayed = now_s - since;
        if stayed >= limit_s && !self.fired {
            self.fired = true;
            return Some((stayed, moved));
        }
        None
    }

    /// Forget the anchor (a reset loaded a fresh world: the player is somewhere else).
    pub fn forget(&mut self) {
        *self = Stuck::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fires_once_after_the_time_in_one_place() {
        let mut s = Stuck::default();
        assert_eq!(s.observe((0.0, 0.0), 0.0, 180.0, 24.0), None);
        assert_eq!(s.observe((10.0, 0.0), 100.0, 180.0, 24.0), None);
        let fired = s.observe((10.0, 5.0), 180.0, 180.0, 24.0).unwrap();
        assert_eq!(fired.0, 180.0);
        assert_eq!(s.observe((10.0, 5.0), 400.0, 180.0, 24.0), None, "once");
    }

    #[test]
    fn moving_away_re_arms_it() {
        let mut s = Stuck::default();
        s.observe((0.0, 0.0), 0.0, 60.0, 24.0);
        assert!(s.observe((0.0, 0.0), 60.0, 60.0, 24.0).is_some());
        assert_eq!(s.observe((100.0, 0.0), 61.0, 60.0, 24.0), None); // moved: new anchor
        assert!(s.observe((100.0, 0.0), 121.0, 60.0, 24.0).is_some());
    }

    #[test]
    fn walking_about_never_fires_and_zero_is_off() {
        let mut s = Stuck::default();
        for i in 0..1000 {
            let t = i as f64;
            assert_eq!(s.observe((t * 30.0, 0.0), t, 60.0, 24.0), None);
        }
        let mut off = Stuck::default();
        off.observe((0.0, 0.0), 0.0, 0.0, 24.0);
        assert_eq!(off.observe((0.0, 0.0), 1e6, 0.0, 24.0), None);
    }
}
