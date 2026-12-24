//! # The fair rule: planets in trouble slow down, the others don't
//!
//! A tick can't be interrupted, so a planet whose tick takes 60 ms holds its worker for 60 ms. "The planet furthest
//! behind goes next" always picks such a planet, so four of them on four workers hold every worker and everyone runs
//! in slow motion. This file is the other way to choose. A free worker looks at the planets that are due and takes:
//!
//! ```text
//!   1. a planet INSIDE its share of the workers          (earliest due first)
//!   2. then one OVER its share                           (earliest due first)
//!   3. a planet in the SLOW LANE, only if the lane has room: a quarter of the workers, at least one
//! ```
//!
//! **Who goes to the slow lane:** a planet over the hard budget (its recent ticks average more than half a tick) that
//! also really runs late. A dear planet that keeps 60 ticks a second hurts nobody and is left alone. One single tick
//! longer than two whole ticks is proof enough by itself, so a planet in deep trouble is caught after its first one.
//! **Who comes back:** a planet that has been light, or in time, for a whole second.
//!
//! **What it can't do:** nobody knows that a tick will be long before it has been long. Planets that go bad in the
//! same instant hold their workers once.
//!
//! **No threads and no clock in here.** Every time is handed in, so the tests run whole servers in pretend time and
//! get the same answer on any PC. The threads are in [`crate::keeper`].

use crate::keeper::TICK;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::time::Duration;

/// The rule's numbers. On a hosted server each is a setting; here each is a flag (`sa_loadtest help`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fair {
    /// Recent ticks averaging more than this put a planet that also runs late in the slow lane.
    pub hard_budget: Duration,
    /// The slow lane's part of the workers, in %. Under one worker's worth it is a part of one worker's time.
    pub slow_lane_pct: u32,
    /// The part of the workers' time that is shared out equally among the planets, in %. What is left over is slack.
    pub share_pct: u32,
    /// The most ticks a planet outside the slow lane may owe. In the slow lane a planet owes nothing: catching up
    /// would add load at the worst moment.
    pub catch_up_ticks: u32,
    /// Over how long recent ticks are averaged, so that one dear tick is forgiven.
    pub smooth: Duration,
    /// A planet changes lanes only after this long, both ways, so that it doesn't hop between them.
    pub settle: Duration,
}

impl Default for Fair {
    fn default() -> Fair {
        Fair {
            hard_budget: Duration::from_millis(8),
            slow_lane_pct: 25,
            share_pct: 80,
            catch_up_ticks: 3,
            smooth: Duration::from_secs(1),
            settle: Duration::from_secs(1),
        }
    }
}

/// One tick longer than this many whole ticks puts a planet in the slow lane at once. WHY 2: the dearest ordinary tick
/// measured is 10 ms, so about 20 on a core half as fast. 33 ms can only be a planet that is far too heavy.
const PROOF_TICKS: u32 = 2;

/// A planet inside its share leaves that class above the share, and comes back under this part of it.
const BACK_INSIDE: f64 = 0.8;

/// A planet in the slow lane counts as light again under this part of the hard budget.
const LIGHT_AGAIN: f64 = 0.6;

/// Which queue a planet waits in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Inside,
    Over,
    Slow,
}

/// What the rule remembers about one planet.
#[derive(Clone, Copy, Debug)]
struct Standing {
    class: Class,
    /// Its recent tick cost, smoothed, in seconds. None before its first tick.
    recent: Option<f64>,
    /// Since when the reason to change lanes has held without a break.
    leaning_since: Option<Duration>,
}

/// How a tick went, as the rule needs to know it.
#[derive(Clone, Copy, Debug)]
pub struct Went {
    pub start: Duration,
    pub end: Duration,
    /// It ended after the planet's next tick was due, or time had to be dropped before it began.
    pub late: bool,
}

/// What a free worker is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    /// Tick planet `id`, not before `not_before`. It may owe `may_owe` ticks; older ones are dropped.
    Planet {
        id: usize,
        due: Duration,
        not_before: Duration,
        may_owe: u32,
    },
    /// Planets are waiting, but the slow lane is full: wait until a planet comes back.
    LaneFull,
    /// Every planet is in another worker's hands.
    Nobody,
}

/// The waiting planets, sorted by the fair rule.
pub struct Lanes {
    rule: Fair,
    workers: usize,
    /// False: flat out. Nothing waits for a time, and the slow lane has no closing hours.
    on_the_clock: bool,
    standings: Vec<Standing>,
    /// Planets that haven't crashed or finished: the share is divided among these.
    awake: usize,
    /// One queue for each [`Class`]: earliest due first, ties by number.
    waiting: [BinaryHeap<Reverse<(Duration, usize)>>; 3],
    slow_running: usize,
    /// Under four workers the lane is a part of one worker's time: closed until then.
    slow_opens: Duration,
}

impl Lanes {
    /// No planets yet.
    pub fn new(rule: Fair, workers: usize, on_the_clock: bool) -> Lanes {
        Lanes {
            rule,
            workers: workers.max(1),
            on_the_clock,
            standings: Vec::new(),
            awake: 0,
            waiting: Default::default(),
            slow_running: 0,
            slow_opens: Duration::ZERO,
        }
    }

    /// A new planet, whose first tick is due at `due`. Planets are numbered in the order they come.
    pub fn add(&mut self, due: Duration) {
        let id = self.standings.len();
        self.standings.push(Standing {
            class: Class::Inside,
            recent: None,
            leaning_since: None,
        });
        self.awake += 1;
        self.waiting[Class::Inside as usize].push(Reverse((due, id)));
    }

    /// The class planet `id` is in now.
    pub fn class(&self, id: usize) -> Class {
        self.standings[id].class
    }

    /// How many slow-lane ticks may run side by side.
    fn slow_workers(&self) -> usize {
        (self.workers * self.rule.slow_lane_pct as usize / 100).max(1)
    }

    /// The time one tick may take while its planet is inside its share, in seconds.
    fn share(&self) -> f64 {
        let all = self.workers as f64 * TICK.as_secs_f64() * self.rule.share_pct as f64 / 100.0;
        all / self.awake.max(1) as f64
    }

    /// Which planet a free worker takes at the time `now`. If none is due yet it gets the one due first, to wait for.
    pub fn take(&mut self, now: Duration) -> Take {
        let front = |class: Class| {
            let (due, _) = self.waiting[class as usize].peek()?.0;
            match class {
                Class::Slow if self.slow_running >= self.slow_workers() => None,
                Class::Slow => Some(due.max(self.slow_opens)),
                _ => Some(due),
            }
        };
        let fronts = [Class::Inside, Class::Over, Class::Slow]
            .into_iter()
            .filter_map(|c| front(c).map(|at| (c, at)));
        // `min_by_key` keeps the first of equals, and the classes are listed best first: so any planet that is due
        // beats one that isn't, the better class beats the worse, and among not-yet-due ones the earliest wins.
        let Some((class, not_before)) = fronts.min_by_key(|(_, at)| (*at).max(now)) else {
            let blocked = !self.waiting[Class::Slow as usize].is_empty();
            return if blocked {
                Take::LaneFull
            } else {
                Take::Nobody
            };
        };
        let Some(Reverse((due, id))) = self.waiting[class as usize].pop() else {
            return Take::Nobody; // (never: this queue's front was just looked at)
        };
        let slow = class == Class::Slow;
        self.slow_running += usize::from(slow);
        Take::Planet {
            id,
            due,
            not_before,
            may_owe: if slow { 0 } else { self.rule.catch_up_ticks },
        }
    }

    /// Planet `id` comes back from the tick that `went`. `next_due` = when its next tick is due; None = it crashed, or
    /// has all its ticks. True if a worker that was told [`Take::LaneFull`] should look again.
    pub fn give_back(&mut self, id: usize, went: Went, next_due: Option<Duration>) -> bool {
        let was = self.standings[id].class;
        if was == Class::Slow {
            self.slow_running -= 1;
            self.close_the_lane_for_a_while(went);
        }
        self.judge(id, went);
        match next_due {
            Some(due) => {
                let class = self.standings[id].class;
                self.waiting[class as usize].push(Reverse((due, id)));
            }
            None => self.awake -= 1,
        }
        was == Class::Slow
    }

    /// With so few workers that the lane is less than one of them, it rests after each tick, so that it uses only its
    /// part of that worker's time.
    fn close_the_lane_for_a_while(&mut self, went: Went) {
        let part = self.workers as f64 * self.rule.slow_lane_pct as f64 / 100.0;
        if self.on_the_clock && part < 1.0 {
            let work = went.end.saturating_sub(went.start);
            self.slow_opens = went.start + work.div_f64(part.max(0.01));
        }
    }

    /// Put a planet in the class its recent ticks have earned.
    fn judge(&mut self, id: usize, went: Went) {
        let (rule, share) = (self.rule, self.share());
        let s = &mut self.standings[id];
        let work = went.end.saturating_sub(went.start);
        // The time this tick stood for: at least one tick, longer if it took longer. So a planet's average moves at
        // the same pace in real time, whether its ticks are short or long.
        let stood_for = work.max(TICK).as_secs_f64();
        let weight = 1.0 - (-stood_for / rule.smooth.as_secs_f64().max(1e-3)).exp();
        let before = s.recent.unwrap_or(work.as_secs_f64());
        let recent = before + (work.as_secs_f64() - before) * weight;
        s.recent = Some(recent);

        let hard = rule.hard_budget.as_secs_f64();
        let in_the_lane = s.class == Class::Slow;
        // Does something speak for changing lanes?
        let leaning = if in_the_lane {
            recent < hard * LIGHT_AGAIN || !went.late
        } else {
            recent > hard && went.late
        };
        if !leaning {
            s.leaning_since = None;
        }
        let since = leaning.then(|| *s.leaning_since.get_or_insert(went.start));
        let long_enough = since.is_some_and(|t| went.end.saturating_sub(t) >= rule.settle);
        let proof = work > TICK * PROOF_TICKS;
        let slow = if in_the_lane {
            proof || !long_enough
        } else {
            proof || long_enough
        };
        if slow != in_the_lane {
            s.leaning_since = None;
        }
        let limit = match s.class {
            Class::Inside => share,
            _ => share * BACK_INSIDE,
        };
        s.class = match slow {
            true => Class::Slow,
            false if recent <= limit => Class::Inside,
            false => Class::Over,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(x: f64) -> Duration {
        Duration::from_secs_f64(x / 1000.0)
    }

    /// A pretend server in pretend time: planet `i`'s ticks take `cost(i, tick)` ms. Returns each planet's ticks as a
    /// share of the ticks it should have had, and the longest any of them waited between two ticks (ms).
    fn play(
        n: usize,
        workers: usize,
        rule: Fair,
        seconds: f64,
        cost: impl Fn(usize, u32) -> f64,
    ) -> (Vec<f64>, Lanes) {
        let mut lanes = Lanes::new(rule, workers, true);
        (0..n).for_each(|i| lanes.add(TICK.mul_f64(i as f64 / n as f64)));
        let end = Duration::from_secs_f64(seconds);
        let mut ticks = vec![0u32; n];
        /// A worker in the test: when it is free again, and what it hands back then.
        type Hand = (Duration, Option<(usize, Went, Duration)>);
        let mut hands: Vec<Hand> = vec![(Duration::ZERO, None); workers];
        loop {
            // The worker that is free first goes next; one that must wait looks again when another comes back.
            let w = (0..workers).min_by_key(|&w| hands[w].0).expect("a worker");
            let now = hands[w].0;
            if now >= end {
                break;
            }
            if let (_, Some((id, went, due))) = &mut hands[w] {
                let (id, went, due) = (*id, *went, *due);
                hands[w].1 = None;
                lanes.give_back(id, went, Some(due + TICK));
            }
            match lanes.take(now) {
                Take::Planet {
                    id,
                    due,
                    not_before,
                    may_owe,
                } => {
                    let start = now.max(not_before);
                    let kept_due = due.max(start.saturating_sub(TICK * may_owe));
                    let stop = start + ms(cost(id, ticks[id]));
                    ticks[id] += 1;
                    let late = kept_due > due || stop > kept_due + TICK;
                    let went = Went {
                        start,
                        end: stop,
                        late,
                    };
                    hands[w] = (stop, Some((id, went, kept_due)));
                }
                _ => {
                    let next = (hands.iter())
                        .filter(|(at, held)| held.is_some() && *at >= now)
                        .map(|(at, _)| *at)
                        .min();
                    hands[w].0 = next.unwrap_or(end) + Duration::from_nanos(1);
                }
            }
        }
        let wanted = seconds * 60.0;
        let speed = ticks.iter().map(|&t| (t as f64 / wanted).min(1.0));
        (speed.collect(), lanes)
    }

    fn slowest(speeds: &[f64]) -> f64 {
        speeds.iter().copied().fold(1.0, f64::min)
    }

    /// The promise: with 1 to 8 bad planets (60 ms a tick) on 4 workers, or 1 on a single worker's quarter, the good
    /// ones keep more than 95 % of their speed. (The old rule: 28 % with four bad ones, measured on a quiet PC.)
    #[test]
    fn bad_planets_never_slow_the_good_ones() {
        for (workers, bad) in [(4, 1), (4, 3), (4, 4), (4, 8), (8, 8), (2, 2)] {
            let cost = |i: usize, _| if i < bad { 60.0 } else { 0.4 };
            let (speeds, lanes) = play(20, workers, Fair::default(), 20.0, cost);
            let good = slowest(&speeds[bad..]);
            assert!(good > 0.95, "{bad} bad on {workers} workers: {good}");
            assert!((0..bad).all(|i| lanes.class(i) == Class::Slow));
            assert!((bad..20).all(|i| lanes.class(i) == Class::Inside));
            // ... and nobody is forgotten in the slow lane.
            let least = slowest(&speeds[..bad]);
            assert!(least > 0.01, "{bad} bad on {workers} workers: {least}");
        }
    }

    /// The same servers without the slow lane (a lane as wide as the server) and without the shares: the good planets
    /// are held up. So the test above can fail, and the lane is what makes it pass.
    #[test]
    fn without_the_lane_the_same_planets_are_held_up() {
        let open = Fair {
            slow_lane_pct: 100,
            ..Fair::default()
        };
        let cost = |i: usize, _| if i < 8 { 60.0 } else { 0.4 };
        let (speeds, _) = play(20, 4, open, 20.0, cost);
        let good = slowest(&speeds[8..]);
        assert!(good < 0.95, "{good}");
    }

    /// Dear but in time: 12 ms a tick is over the hard budget, yet on an idle server it keeps 60 and is left alone.
    #[test]
    fn a_dear_planet_that_keeps_up_is_left_alone() {
        let cost = |i: usize, _| if i == 0 { 12.0 } else { 0.4 };
        let (speeds, lanes) = play(10, 4, Fair::default(), 10.0, cost);
        assert_ne!(lanes.class(0), Class::Slow);
        assert!(slowest(&speeds) > 0.99, "{speeds:?}");
    }

    /// A planet that was far too heavy for three seconds and is light again gets out of the lane, back to full speed.
    #[test]
    fn a_planet_comes_back_from_the_slow_lane() {
        let cost = |i: usize, tick: u32| if i < 4 && tick < 20 { 60.0 } else { 0.4 };
        let (_, lanes) = play(20, 4, Fair::default(), 20.0, cost);
        assert!((0..20).all(|i| lanes.class(i) == Class::Inside));
    }

    /// A sandstorm's rare 10 ms tick, or one 30 ms hitch, doesn't send a light planet to the slow lane.
    #[test]
    fn one_dear_tick_is_forgiven() {
        let mut lanes = Lanes::new(Fair::default(), 4, true);
        (0..20).for_each(|_| lanes.add(Duration::ZERO));
        let mut now = Duration::ZERO;
        for tick in 0..300 {
            let work = ms(if tick % 50 == 49 { 30.0 } else { 2.0 });
            let went = Went {
                start: now,
                end: now + work,
                late: work > TICK,
            };
            lanes.judge(0, went);
            assert_ne!(lanes.class(0), Class::Slow, "tick {tick}");
            now += TICK;
        }
    }

    /// More work than the workers can do, but nobody far over: the light planets keep their speed and the dear ones
    /// pay. (100 planets on 4 workers at furthest-behind-first: everyone at 69 %.)
    #[test]
    fn when_the_server_is_full_the_dear_planets_pay() {
        // 80 planets of 0.3 ms and 20 of 4 ms: 104 ms of work for 66.7 ms of workers.
        let cost = |i: usize, _| if i < 80 { 0.3 } else { 4.0 };
        let (speeds, _) = play(100, 4, Fair::default(), 20.0, cost);
        assert!(slowest(&speeds[..80]) > 0.98, "{}", slowest(&speeds[..80]));
        let dear = speeds[80..].iter().sum::<f64>() / 20.0;
        assert!((0.4..0.6).contains(&dear), "{dear}");
    }

    /// On one worker the lane is a quarter of its TIME: after a 60 ms tick it rests for 180 ms.
    #[test]
    fn on_one_worker_the_lane_is_a_part_of_its_time() {
        let cost = |i: usize, _| if i == 0 { 60.0 } else { 0.4 };
        let (speeds, _) = play(20, 1, Fair::default(), 30.0, cost);
        // One 60 ms tick in 240 ms: 4.2 ticks a second = 7 %. The good ones wait 60 ms for each and catch up on 50.
        assert!((0.05..0.08).contains(&speeds[0]), "{}", speeds[0]);
        assert!(slowest(&speeds[1..]) > 0.85, "{}", slowest(&speeds[1..]));
    }
}
