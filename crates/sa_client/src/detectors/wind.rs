//! # Detectors #23, #35, #36 and #38: the wind jumped, the weather swung, the wind blows something faster than itself,
//! or slides a player who stands still (Spike 1 M4)
//!
//! **What it's for.** Wind may change, but never suddenly: a new weather eases in, longer the bigger the change is. A
//! jump would knock everything it pushes sideways in one tick, and would mean the weather's clock, its settings or a
//! person's change went wrong. So #23: the weather's own wind (before gusts and shelter, which do change quickly) moving
//! more in one tick than any easing can, or not being a number.
//!
//! It is quiet when a jump is what was asked for: a change time of 0, the wind switched on or off, a world loaded, a
//! world whose clock skipped (one that slept). A
//! guest's window doesn't look (its ticks may skip).
//!
//! #35: automatic weather is changing straight from calm to a heavy storm or back, which its rules rule out
//! (`sa_sim` `wind/weather.rs`). By hand that is allowed, so it only looks while the weather is on auto.
//!
//! #36 (slice 2): air can only push a body up to its own speed. One that is more than 20 px/s faster than the wind and
//! is still pushed on would speed up for ever: loose bodies feel no air drag that would stop them. The server asks the
//! question of every push it makes (`sa_server` `wind/bodies.rs` `InWind::past`); this fires once, and again only after
//! a tick without any.
//!
//! #38 (slice 2b): however hard it blows, a player standing on the ground with no key held stays put (unless
//! `wind.players` is "always"). The server looks at every player's step (`sa_server` `wind/players.rs`
//! `stands_in_wind`); this fires once, and again only after a tick without.
//!
//! #39 (slice 2b) lives here too, though it is no wind: a raft with a closed room that turned into blocks all the same
//! (`sa_server` `floating/body_settle.rs` asks it of every body that settles).

use super::{Detectors, Suspicion, SuspicionKind, TickFacts, event};
use sa_server::wind::WeatherState;
use serde::Serialize;

/// The wind on one tick, as the detectors see it (all in px/s).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct WindFacts {
    /// The world's own clock (`world_time`), which the weather goes by.
    pub time: u64,
    /// The weather's own wind.
    pub base_px_s: f64,
    /// The most it may move in one tick; None = don't look (see the file header).
    pub most_change: Option<f64>,
    /// #35: the weather is automatic; what it is changing from; and what it is, or is changing to.
    pub auto: bool,
    pub from: WeatherState,
    pub state: WeatherState,
    /// #36: a body pushed on though it outruns the wind: which one, its speed along the wind, and the wind's.
    pub past: Option<(u32, f64, f64)>,
    /// #38: a player standing still whom the wind sped up, and their speed (right +).
    pub slid: Option<(u32, f64)>,
    /// #39: the last body that settled though a closed room should have kept it.
    pub raft_settled: Option<u32>,
}

impl WindFacts {
    /// The seed is taking the weather straight from one end to the other.
    fn swings(&self) -> bool {
        self.auto && self.from.swings_to(self.state)
    }
}

impl Detectors {
    /// #35 (see the file header): once, when such a change begins.
    pub(super) fn weather_swing(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let already = self.last.as_ref().is_some_and(|l| l.wind.swings());
        if f.wind.swings() && !already {
            let (from, to) = (f.wind.from.name(), f.wind.state.name());
            let text = format!("automatic weather is going straight from {from} to {to}");
            out.push(event(f, SuspicionKind::WeatherSwing { from, to }, text));
        }
    }

    /// #23 (see the file header).
    pub(super) fn wind_jump(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let Some(l) = &self.last else {
            return;
        };
        let (Some(before), Some(now)) = (l.wind.most_change, f.wind.most_change) else {
            return;
        };
        if f.wind.time != l.wind.time + 1 {
            return;
        }
        // The looser of the two: on the tick a setting changes, the wind still moves by the old rules.
        let line = before.max(now);
        let (from, to) = (l.wind.base_px_s, f.wind.base_px_s);
        let fine = (to - from).abs() <= line; // false when either isn't a number, too
        if !fine && !(from.is_nan() && to.is_nan()) {
            let text = format!(
                "the wind jumped from {from:.1} to {to:.1} px/s in one tick (easing allows {line:.2})"
            );
            out.push(event(f, SuspicionKind::WindJump { from, to }, text));
        }
    }

    /// #36 (see the file header): once, when it begins.
    pub(super) fn blown_past(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let before = self.last.as_ref().and_then(|l| l.wind.past);
        if let (Some((body, speed, wind)), None) = (f.wind.past, before) {
            let text = format!(
                "the wind still pushes piece {body} on at {speed:.0} px/s, faster than the wind itself ({wind:.0})"
            );
            out.push(event(
                f,
                SuspicionKind::BlownPast { body, speed, wind },
                text,
            ));
        }
    }

    /// #38 and #39 (see the file header): once, when it begins.
    pub(super) fn slid_or_settled(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let before = self.last.as_ref().map(|l| l.wind).unwrap_or_default();
        if let (Some((player, speed)), None) = (f.wind.slid, before.slid) {
            let text = format!(
                "the wind slides player {player}, who is standing still on the ground, at {speed:.1} px/s"
            );
            out.push(event(f, SuspicionKind::WindSlide { player, speed }, text));
        }
        if let Some(body) = f
            .wind
            .raft_settled
            .filter(|_| f.wind.raft_settled != before.raft_settled)
        {
            let text =
                format!("piece {body} turned into blocks though it has a closed room inside");
            out.push(event(f, SuspicionKind::RaftSettled { body }, text));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tick(t: u64, base_px_s: f64, most_change: Option<f64>) -> TickFacts {
        TickFacts {
            tick: t,
            wind: WindFacts {
                time: t,
                base_px_s,
                most_change,
                ..WindFacts::default()
            },
            ..Default::default()
        }
    }

    /// Auto going from calm straight to a heavy storm fires once however long it takes, and again the other way; held
    /// by hand, or with a storm in between, never.
    #[test]
    fn only_automatic_weather_that_swings_fires() {
        use WeatherState::{Calm, HeavyStorm, Storm};
        let run = |auto: bool, changes: &[(WeatherState, WeatherState)]| {
            let mut d = Detectors::default();
            let mut n = 0;
            for (k, &(from, state)) in changes.iter().enumerate() {
                for t in 0..50 {
                    let mut f = tick(k as u64 * 50 + t, 0.0, None);
                    (f.wind.auto, f.wind.from, f.wind.state) = (auto, from, state);
                    n += (d.observe(&f).iter())
                        .filter(|e| matches!(e.kind, SuspicionKind::WeatherSwing { .. }))
                        .count();
                }
            }
            n
        };
        let there_and_back = [
            (Calm, HeavyStorm),
            (HeavyStorm, HeavyStorm),
            (HeavyStorm, Calm),
        ];
        assert_eq!(run(true, &there_and_back), 2);
        assert_eq!(run(false, &there_and_back), 0, "by hand it's allowed");
        assert_eq!(run(true, &[(Calm, Storm), (Storm, HeavyStorm)]), 0);
    }

    fn jumps(facts: impl IntoIterator<Item = TickFacts>) -> Vec<(f64, f64)> {
        let mut d = Detectors::default();
        (facts.into_iter())
            .flat_map(|f| d.observe(&f))
            .filter_map(|e| match e.kind {
                SuspicionKind::WindJump { from, to } => Some((from, to)),
                _ => None,
            })
            .collect()
    }

    /// Easing never fires, one jump fires once; a sudden change that was asked for, wind switched on, a skipped tick
    /// and a new world don't.
    #[test]
    fn only_a_jump_nobody_asked_for_fires() {
        let line = Some(0.5);
        let easing = (0..400).map(|t| tick(t, t as f64 * 0.45, line));
        assert!(jumps(easing).is_empty());
        let jump = (0..60).map(|t| tick(t, if t < 30 { 40.0 } else { -40.0 }, line));
        assert_eq!(jumps(jump), vec![(40.0, -40.0)]);
        assert!(jumps([tick(0, 0.0, line), tick(1, 200.0, None)]).is_empty());
        assert!(jumps([tick(0, 0.0, None), tick(1, 200.0, line)]).is_empty());
        assert!(jumps([tick(0, 0.0, line), tick(9, 200.0, line)]).is_empty());
        let loaded = TickFacts {
            generation: 1,
            ..tick(1, 200.0, line)
        };
        assert!(jumps([tick(0, 0.0, line), loaded]).is_empty());
    }

    /// A wind that stops being a number fires once, not every tick after.
    #[test]
    fn a_wind_that_is_not_a_number_fires_once() {
        let line = Some(0.5);
        let broken = (0..50).map(|t| tick(t, if t < 5 { 1.0 } else { f64::NAN }, line));
        assert_eq!(jumps(broken).len(), 1);
    }

    /// #36 fires once while a body is blown past the wind, and again after a tick without.
    #[test]
    fn a_body_blown_past_the_wind_fires_once_a_time() {
        let mut d = Detectors::default();
        let mut fired = Vec::new();
        for t in 0..30u64 {
            let mut f = tick(t, 120.0, None);
            f.wind.past = (t >= 5 && t != 20).then_some((7, 150.0, 120.0));
            let kinds = d.observe(&f).into_iter().map(|e| e.kind);
            fired.extend(kinds.map(|k| (t, k)));
        }
        let what = SuspicionKind::BlownPast {
            body: 7,
            speed: 150.0,
            wind: 120.0,
        };
        assert_eq!(fired, vec![(5, what.clone()), (21, what)]);
    }

    /// #38 fires once while the wind slides someone and again after a tick without; #39 once for each body.
    #[test]
    fn a_slide_and_a_settled_raft_fire_once_a_time() {
        let mut d = Detectors::default();
        let mut fired = Vec::new();
        for t in 0..30u64 {
            let mut f = tick(t, 120.0, None);
            f.wind.slid = (t >= 5 && t != 20).then_some((0, 3.0));
            f.wind.raft_settled = (t >= 10).then_some(if t < 25 { 7 } else { 9 });
            fired.extend((d.observe(&f).into_iter()).map(|e| (t, e.kind)));
        }
        let slide = SuspicionKind::WindSlide {
            player: 0,
            speed: 3.0,
        };
        let raft = |body| SuspicionKind::RaftSettled { body };
        assert_eq!(
            fired,
            vec![
                (5, slide.clone()),
                (10, raft(7)),
                (21, slide),
                (25, raft(9))
            ]
        );
    }
}
