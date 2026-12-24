//! # The keeper: which planet ticks next, and on which worker thread
//!
//! A hosted server has many planets and a few worker threads. Every planet should tick 60 times a second. This file
//! decides who goes when, in one of three ways ([`Pace`]), and writes down how each tick went ([`Sample`]).
//!
//! ```text
//!   Locked:    round 1: every planet ticks once ─► all finished? ─► round 2 …   everyone waits for the slowest
//!   Own pace:  a free worker takes the planet that is furthest behind ─► ticks it ─► puts it back   nobody waits
//!   Fair:      own pace, but planets in trouble may only use a part of the workers (the rule is in fair.rs)
//! ```
//!
//! **Late** means: a tick ended after that planet's next tick was due. **Falling behind for good:** a planet may owe
//! at most `catch_up_ticks` ticks (the game's own rule is 0.25 s, `Session::update`); older ones are dropped, so the
//! planet's time runs slower than real time instead of the debt growing for ever.
//!
//! **A planet that crashes** (panics) is caught, marked, and never ticked again. The others carry on.
//!
//! It knows nothing about the game: a planet is anything with a `step` ([`Planet`]), so the tests use pretend ones.

use crate::fair::{Fair, Lanes, Take, Went};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// One tick's time at 60 ticks a second.
pub const TICK: Duration = Duration::from_nanos(16_666_667);

/// Something the keeper can tick. `Send` = it may move to another thread between ticks.
pub trait Planet: Send {
    /// Do one tick's work.
    fn step(&mut self);
}

/// The three ways of keeping time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// All planets tick together, round by round; the next round waits for the slowest planet.
    Locked,
    /// Each planet has its own due time; the one furthest behind goes next.
    Own,
    /// Each planet has its own due time; planets inside their share go first, and one in trouble may only use the
    /// slow lane ([`crate::fair`]).
    Fair,
}

impl Pace {
    /// Every way, in the order the reports show them.
    pub const ALL: [Pace; 3] = [Pace::Locked, Pace::Own, Pace::Fair];

    /// The word used in flags and reports.
    pub fn name(self) -> &'static str {
        match self {
            Pace::Locked => "locked",
            Pace::Own => "own",
            Pace::Fair => "fair",
        }
    }
}

/// When a run ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Until {
    /// Every planet has ticked this many times (used to compare results exactly).
    Ticks(u32),
    /// This much real time has passed.
    Time(Duration),
}

/// How a run is kept.
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub pace: Pace,
    pub workers: usize,
    pub until: Until,
    /// True: wait for each tick's due time (60 a second). False: flat out, never wait, nothing is ever dropped.
    pub on_the_clock: bool,
    /// The most ticks a planet may owe before older ones are dropped (the fair pace has its own number for it).
    pub catch_up_ticks: u32,
    /// Own and fair pace: spread the planets' first due times over one tick, so they don't all want a worker at once.
    pub stagger: bool,
    /// The fair pace's numbers (the other two don't read them).
    pub fair: Fair,
}

/// How one tick went. Microseconds; `at_us` counts from the start of the run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sample {
    /// When the work started.
    pub at_us: u32,
    /// How long the work took.
    pub work_us: u32,
    /// How long after its due time it started.
    pub wait_us: u32,
    /// How long after the NEXT tick was due it ended (0 = in time). More than 0 is a late tick.
    pub over_us: u32,
}

/// A planet that panicked: after how many good ticks, and what the panic said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crash {
    pub after_ticks: u32,
    pub why: String,
}

/// One planet and everything the keeper wrote down about it.
pub struct Kept<P> {
    pub planet: P,
    pub samples: Vec<Sample>,
    /// Ticks it completed.
    pub ticks: u32,
    /// Time dropped because it was too far behind (own pace; the locked pace drops for everyone at once).
    pub dropped: Duration,
    pub crash: Option<Crash>,
    /// When it joined the run (0 = from the start).
    pub joined: Duration,
}

/// A finished run: every planet (arrivals last), and how long it took.
pub struct Finished<P> {
    pub planets: Vec<Kept<P>>,
    pub wall: Duration,
    /// Someone set the stop flag before the end (the memory guard).
    pub stopped: bool,
}

/// A planet taken off the desk for one tick.
struct Turn<P> {
    id: usize,
    due: Duration,
    /// Don't start before this (the due time, or later if the slow lane is closed until then).
    not_before: Duration,
    /// The most ticks it may owe; None = the locked pace, which drops time for everyone at once.
    may_owe: Option<u32>,
    kept: Arc<Mutex<Kept<P>>>,
}

/// How a planet came back from its tick.
struct Back {
    id: usize,
    /// The due time the tick counted from.
    due: Duration,
    alive: bool,
    went: Went,
}

/// What the workers share, behind one lock that is only held for a moment between ticks, never during one.
struct Desk<P> {
    kept: Vec<Arc<Mutex<Kept<P>>>>,
    /// More planets may still arrive, so an idle worker waits instead of going home.
    expecting: bool,
    // ---- own pace ----
    /// Planets nobody is holding, the earliest due (the furthest behind) first; ties go by number.
    queue: BinaryHeap<Reverse<(Duration, usize)>>,
    // ---- fair ----
    lanes: Lanes,
    // ---- locked ----
    /// This round's planets, how many have been handed out, and how many have come back.
    round: Vec<usize>,
    handed_out: usize,
    came_back: usize,
    round_due: Duration,
    rounds_done: u32,
    /// Planets that join at the next round, and ones that crashed in this round.
    joining: Vec<usize>,
    crashed: Vec<usize>,
    over: bool,
}

/// The keeper of one run. Outside this file it is only seen by whoever brings new planets ([`run_with_arrivals`]).
pub struct Keeper<'a, P> {
    desk: Mutex<Desk<P>>,
    changed: Condvar,
    rules: Rules,
    started: Instant,
    stop: &'a AtomicBool,
}

/// Tick `planets` as `rules` say until the end, or until someone sets `stop`.
pub fn run<P: Planet>(planets: Vec<P>, rules: &Rules, stop: &AtomicBool) -> Finished<P> {
    run_with_arrivals(planets, rules, stop, None::<fn(&Keeper<'_, P>)>)
}

/// Like [`run`], with `bring` running on a thread of its own beside the workers: it may add planets while the others
/// play ([`Keeper::add`]). The run still ends on time; `bring` should look at [`Keeper::is_over`].
pub fn run_with_arrivals<P: Planet, B: FnOnce(&Keeper<'_, P>) + Send>(
    planets: Vec<P>,
    rules: &Rules,
    stop: &AtomicBool,
    bring: Option<B>,
) -> Finished<P> {
    let keeper = Keeper::new(planets, *rules, stop, bring.is_some());
    std::thread::scope(|scope| {
        if let Some(bring) = bring {
            let keeper = &keeper;
            scope.spawn(move || {
                // Even if bringing a planet panics, the waiting workers must be told that nothing more is coming.
                let _ = catch_unwind(AssertUnwindSafe(|| bring(keeper)));
                keeper.desk().expecting = false;
                keeper.changed.notify_all();
            });
        }
        for _ in 0..rules.workers.max(1) {
            scope.spawn(|| keeper.work());
        }
    });
    let wall = keeper.started.elapsed();
    let desk = keeper
        .desk
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
    let planets = (desk.kept.into_iter())
        .filter_map(Arc::into_inner) // every worker has gone, so nobody else holds one
        .map(|k| k.into_inner().unwrap_or_else(PoisonError::into_inner))
        .collect();
    Finished {
        planets,
        wall,
        stopped: stop.load(Ordering::Relaxed),
    }
}

impl<'a, P: Planet> Keeper<'a, P> {
    fn new(planets: Vec<P>, rules: Rules, stop: &'a AtomicBool, expecting: bool) -> Self {
        let n = planets.len();
        let room = match rules.until {
            Until::Ticks(t) => t as usize,
            Until::Time(d) => (d.as_secs_f64() * 60.0) as usize + 2,
        };
        let first_due = |i: usize| {
            if rules.stagger && rules.pace != Pace::Locked {
                TICK.mul_f64(i as f64 / n.max(1) as f64)
            } else {
                Duration::ZERO
            }
        };
        let mut queue = BinaryHeap::new();
        let mut lanes = Lanes::new(rules.fair, rules.workers, rules.on_the_clock);
        match rules.pace {
            Pace::Own => queue.extend((0..n).map(|i| Reverse((first_due(i), i)))),
            Pace::Fair => (0..n).for_each(|i| lanes.add(first_due(i))),
            Pace::Locked => {}
        }
        let kept = (planets.into_iter())
            .map(|p| Arc::new(Mutex::new(Kept::new(p, room, Duration::ZERO))))
            .collect();
        Keeper {
            desk: Mutex::new(Desk {
                kept,
                expecting,
                queue,
                lanes,
                round: (0..n).collect(),
                handed_out: 0,
                came_back: 0,
                round_due: Duration::ZERO,
                rounds_done: 0,
                joining: Vec::new(),
                crashed: Vec::new(),
                over: n == 0 || rules.until == Until::Ticks(0),
            }),
            changed: Condvar::new(),
            rules,
            started: Instant::now(),
            stop,
        }
    }

    /// The time since the run started.
    pub fn now(&self) -> Duration {
        self.started.elapsed()
    }

    /// Has the run ended (its time is up, or someone stopped it)?
    pub fn is_over(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
            || matches!(self.rules.until, Until::Time(end) if self.now() >= end)
    }

    /// A new planet joins now: its first tick is due one tick from now (own, fair) or with the next round (locked).
    pub fn add(&self, planet: P) {
        let now = self.now();
        let mut desk = self.desk();
        let id = desk.kept.len();
        desk.kept
            .push(Arc::new(Mutex::new(Kept::new(planet, 0, now))));
        match self.rules.pace {
            Pace::Own => desk.queue.push(Reverse((now + TICK, id))),
            Pace::Fair => desk.lanes.add(now + TICK),
            Pace::Locked => desk.joining.push(id),
        }
        drop(desk);
        self.changed.notify_one(); // one more planet: one more idle worker is wanted, if there is one
    }

    /// The shared desk. A panic never happens while it is held (planets tick outside it), so a poisoned lock is fine.
    fn desk(&self) -> MutexGuard<'_, Desk<P>> {
        self.desk.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// One worker's life: take a planet, wait until it is due, tick it, put it back.
    fn work(&self) {
        while let Some(turn) = self.next_turn() {
            if self.rules.on_the_clock {
                // WHY sleep here and not in a timed wait on the desk: a condition variable's timeout is only good to
                // about 15 ms on Windows; `thread::sleep` uses a precise timer.
                if let Some(early) = turn.not_before.checked_sub(self.now()) {
                    std::thread::sleep(early);
                }
            }
            let back = self.tick(&turn);
            self.hand_back(back);
        }
        self.changed.notify_all(); // going home: anyone still waiting should look again
    }

    /// The next planet to tick, or None when it is time to go home.
    fn next_turn(&self) -> Option<Turn<P>> {
        let mut desk = self.desk();
        loop {
            if self.is_over() {
                return None;
            }
            // The planet, when it is due, when it may start, and how much it may owe.
            let mut lane_full = false;
            let next = match self.rules.pace {
                Pace::Own => (desk.queue.pop())
                    .map(|Reverse((due, id))| (id, due, due, Some(self.rules.catch_up_ticks))),
                Pace::Fair => match desk.lanes.take(self.now()) {
                    Take::Planet {
                        id,
                        due,
                        not_before,
                        may_owe,
                    } => Some((id, due, not_before, Some(may_owe))),
                    Take::LaneFull => {
                        lane_full = true;
                        None
                    }
                    Take::Nobody => None,
                },
                Pace::Locked if desk.over => return None,
                Pace::Locked => desk.round.get(desk.handed_out).map(|&id| {
                    (id, desk.round_due, desk.round_due, None) // handed out in order, so the lowest number first
                }),
            };
            if let Some((id, due, not_before, may_owe)) = next {
                desk.handed_out += 1; // (only the locked pace reads it)
                let kept = desk.kept[id].clone();
                return Some(Turn {
                    id,
                    due,
                    not_before,
                    may_owe,
                    kept,
                });
            }
            // Fair pace, only planets in trouble left and their lane is full: this worker stays, because one of them may
            // get well and leave the lane. Whoever hands a slow-lane planet back wakes it.
            // Own pace, nothing on the desk: every planet is in another worker's hands. That worker takes the next
            // planet itself right after putting one back, so this one is only needed if more planets arrive.
            // WHY a worker may sleep holding a planet: nothing on the desk is ever due before a planet someone is
            // holding asleep. It took the earliest there was, and a planet put back with an earlier due time is
            // compared at once with the rest by the worker who put it there. So "furthest behind goes next" holds.
            // The fair pace leans on the same thing: a worker only ever sleeps with the planet that may start first.
            if self.rules.pace != Pace::Locked && !desk.expecting && !lane_full {
                return None;
            }
            desk = (self.changed.wait(desk)).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Tick one planet, catching a panic.
    fn tick(&self, turn: &Turn<P>) -> Back {
        let mut kept = turn.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let start = self.now();
        let mut due = turn.due;
        if let Some(may_owe) = turn.may_owe
            && let Some(dropped) = self.too_far_behind(start, due, may_owe)
        {
            due += dropped;
            kept.dropped += dropped;
        }
        // AssertUnwindSafe: a planet that panicked is never touched by the keeper again.
        let result = catch_unwind(AssertUnwindSafe(|| kept.planet.step()));
        let end = self.now();
        let back = |alive| Back {
            id: turn.id,
            due,
            alive,
            went: Went {
                start,
                end,
                late: due > turn.due || end > due + TICK,
            },
        };
        if let Err(panic) = result {
            kept.crash = Some(Crash {
                after_ticks: kept.ticks,
                why: panic_text(&*panic),
            });
            return back(false);
        }
        kept.ticks += 1;
        kept.samples.push(Sample {
            at_us: start.as_micros() as u32,
            work_us: (end - start).as_micros() as u32,
            wait_us: start.saturating_sub(due).as_micros() as u32,
            over_us: end.saturating_sub(due + TICK).as_micros() as u32,
        });
        back(true)
    }

    /// The time to drop if `due` is further back than the `may_owe` ticks a planet may owe.
    fn too_far_behind(&self, now: Duration, due: Duration, may_owe: u32) -> Option<Duration> {
        if !self.rules.on_the_clock {
            return None;
        }
        now.saturating_sub(due)
            .checked_sub(TICK * may_owe)
            .filter(|d| !d.is_zero())
    }

    /// A planet comes back from its tick: queue its next one, or (locked) start the next round if it was the last.
    fn hand_back(&self, back: Back) {
        let Back {
            id,
            due,
            alive,
            went,
        } = back;
        let mut desk = self.desk();
        match self.rules.pace {
            Pace::Fair => {
                let more = alive && !self.has_all_its_ticks(&desk, id);
                let room = desk.lanes.give_back(id, went, more.then_some(due + TICK));
                drop(desk);
                if room {
                    self.changed.notify_one();
                }
            }
            Pace::Own => {
                if alive && !self.has_all_its_ticks(&desk, id) {
                    desk.queue.push(Reverse((due + TICK, id)));
                }
            }
            Pace::Locked => {
                if !alive {
                    desk.crashed.push(id);
                }
                desk.came_back += 1;
                if desk.came_back == desk.round.len() {
                    self.next_round(&mut desk);
                    drop(desk);
                    self.changed.notify_all();
                }
            }
        }
    }

    fn has_all_its_ticks(&self, desk: &Desk<P>, id: usize) -> bool {
        let Until::Ticks(wanted) = self.rules.until else {
            return false;
        };
        let kept = desk.kept[id].lock().unwrap_or_else(PoisonError::into_inner);
        kept.ticks >= wanted
    }

    /// Locked: everyone is back. Crashed planets leave, new ones join, and the next round is due one tick later.
    fn next_round(&self, desk: &mut Desk<P>) {
        let crashed = std::mem::take(&mut desk.crashed);
        desk.round.retain(|id| !crashed.contains(id));
        let joining = std::mem::take(&mut desk.joining);
        desk.round.extend(joining);
        desk.handed_out = 0;
        desk.came_back = 0;
        desk.rounds_done += 1;
        desk.round_due += TICK;
        let may_owe = self.rules.catch_up_ticks;
        if let Some(dropped) = self.too_far_behind(self.now(), desk.round_due, may_owe) {
            desk.round_due += dropped;
        }
        desk.over = desk.round.is_empty()
            || matches!(self.rules.until, Until::Ticks(n) if desk.rounds_done >= n);
    }
}

impl<P> Kept<P> {
    fn new(planet: P, room: usize, joined: Duration) -> Kept<P> {
        Kept {
            planet,
            samples: Vec::with_capacity(room), // made now, so no tick pays for the list growing
            ticks: 0,
            dropped: Duration::ZERO,
            crash: None,
            joined,
        }
    }
}

/// What a panic said, if it said anything readable.
fn panic_text(panic: &(dyn std::any::Any + Send)) -> String {
    (panic.downcast_ref::<&str>().map(|s| s.to_string()))
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic without a message".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pretend planet: each step takes `work` (asleep, so tests don't need a free core), and it may panic.
    struct Pretend {
        work: Duration,
        steps: u32,
        panic_at: Option<u32>,
    }

    impl Planet for Pretend {
        fn step(&mut self) {
            assert_ne!(Some(self.steps), self.panic_at, "this planet fell over");
            self.steps += 1;
            if !self.work.is_zero() {
                std::thread::sleep(self.work);
            }
        }
    }

    fn pretend(ms: u64) -> Pretend {
        Pretend {
            work: Duration::from_millis(ms),
            steps: 0,
            panic_at: None,
        }
    }

    fn rules(pace: Pace, workers: usize, until: Until, on_the_clock: bool) -> Rules {
        Rules {
            pace,
            workers,
            until,
            on_the_clock,
            catch_up_ticks: 15,
            stagger: true,
            fair: Fair::default(),
        }
    }

    const BOTH: [Pace; 3] = Pace::ALL;

    /// The fair pace on real threads: as many far too slow planets as workers, and the light ones still get most of
    /// their ticks. Compared with the furthest-behind-first pace on the same work, not with a clock limit.
    #[test]
    fn slow_planets_cannot_take_every_worker_in_the_fair_pace() {
        let ticks_of_the_light_ones = |pace| {
            let stop = AtomicBool::new(false);
            let planets = (0..6).map(|i| pretend(if i < 2 { 60 } else { 0 }));
            let time = Duration::from_millis(1500);
            let done = run(
                planets.collect(),
                &rules(pace, 2, Until::Time(time), true),
                &stop,
            );
            assert!(
                done.planets.iter().all(|k| k.ticks > 0),
                "nobody is forgotten"
            );
            done.planets[2..].iter().map(|k| k.ticks).min().unwrap_or(0)
        };
        let (own, fair) = (
            ticks_of_the_light_ones(Pace::Own),
            ticks_of_the_light_ones(Pace::Fair),
        );
        // On a free PC about 85 against 30; the line is low so that a busy PC can't fail it.
        assert!(fair > own + 10, "fair {fair} ticks, own pace {own}");
    }

    /// Flat out, every planet gets exactly the ticks asked for, with fewer and more workers than planets.
    #[test]
    fn every_planet_gets_exactly_its_ticks() {
        for pace in BOTH {
            for workers in [1, 2, 4, 8] {
                let planets = (0..5).map(|_| pretend(0)).collect();
                let stop = AtomicBool::new(false);
                let done = run(
                    planets,
                    &rules(pace, workers, Until::Ticks(50), false),
                    &stop,
                );
                assert_eq!(done.planets.len(), 5);
                for k in &done.planets {
                    assert_eq!((k.planet.steps, k.ticks, k.samples.len()), (50, 50, 50));
                }
            }
        }
    }

    /// On the clock, a light planet ticks about 60 times a second, never early.
    #[test]
    fn the_clock_holds_planets_to_sixty_a_second() {
        for pace in BOTH {
            let stop = AtomicBool::new(false);
            let time = Duration::from_millis(500);
            let done = run(
                vec![pretend(0), pretend(0)],
                &rules(pace, 2, Until::Time(time), true),
                &stop,
            );
            for k in &done.planets {
                // 500 ms = 30 ticks. A busy PC may run fewer (so only "some" is asked for), never more.
                assert!((1..=31).contains(&k.ticks), "{pace:?}: {} ticks", k.ticks);
            }
        }
    }

    /// One planet far too slow (60 ms a tick). Locked: everyone runs at its speed. Own pace: only it is late.
    /// (Compared with each other, not with a clock limit, so a busy PC can't fail it.)
    #[test]
    fn a_late_planet_holds_the_others_only_when_locked() {
        let ticks_of_the_light_one = |pace| {
            let stop = AtomicBool::new(false);
            let time = Duration::from_millis(900);
            let done = run(
                vec![pretend(60), pretend(0)],
                &rules(pace, 2, Until::Time(time), true),
                &stop,
            );
            assert!(
                done.planets[0].samples.iter().any(|s| s.over_us > 0),
                "the slow planet must be counted late"
            );
            done.planets[1].ticks
        };
        let (locked, own) = (
            ticks_of_the_light_one(Pace::Locked),
            ticks_of_the_light_one(Pace::Own),
        );
        assert!(locked <= 16, "900 ms ÷ 60 ms = 15 rounds, not {locked}");
        // On a free PC it is about 54 against 14; the line is low so that a busy PC can't fail it.
        assert!(own > locked + 3, "own pace {own} ticks, locked {locked}");
    }

    /// Own pace drops time a planet can't catch up on, so its debt stays bounded.
    #[test]
    fn a_planet_never_owes_more_than_the_limit() {
        let stop = AtomicBool::new(false);
        let mut r = rules(Pace::Own, 1, Until::Time(Duration::from_millis(600)), true);
        r.catch_up_ticks = 2;
        let done = run(vec![pretend(50)], &r, &stop);
        let k = &done.planets[0];
        assert!(k.dropped > Duration::ZERO);
        let most = (TICK * 2).as_micros() as u32 + 1;
        assert!(k.samples.iter().all(|s| s.wait_us <= most));
    }

    /// A planet that panics is reported with its words; the others get all their ticks.
    #[test]
    fn a_crashing_planet_does_not_take_the_others_down() {
        for pace in BOTH {
            for workers in [1, 3] {
                let mut bad = pretend(0);
                bad.panic_at = Some(7);
                let stop = AtomicBool::new(false);
                let done = run(
                    vec![pretend(0), bad, pretend(0)],
                    &rules(pace, workers, Until::Ticks(40), false),
                    &stop,
                );
                let crash = done.planets[1].crash.as_ref().expect("it crashed");
                assert_eq!(crash.after_ticks, 7);
                assert!(crash.why.contains("fell over"), "{}", crash.why);
                for i in [0, 2] {
                    assert_eq!(done.planets[i].ticks, 40, "{pace:?}, {workers} workers");
                    assert!(done.planets[i].crash.is_none());
                }
            }
        }
    }

    /// Every planet crashing ends the run instead of hanging it.
    #[test]
    fn a_run_where_everything_crashes_still_ends() {
        for pace in BOTH {
            let mut bad = pretend(0);
            bad.panic_at = Some(0);
            let stop = AtomicBool::new(false);
            let done = run(vec![bad], &rules(pace, 2, Until::Ticks(5), false), &stop);
            assert_eq!(done.planets[0].ticks, 0);
        }
    }

    /// Planets that arrive during a run are ticked too, in every way of keeping time.
    #[test]
    fn arrivals_join_a_running_server() {
        for pace in BOTH {
            let stop = AtomicBool::new(false);
            let done = run_with_arrivals(
                vec![pretend(0)],
                &rules(pace, 3, Until::Time(Duration::from_millis(600)), true),
                &stop,
                Some(|k: &Keeper<'_, Pretend>| {
                    std::thread::sleep(Duration::from_millis(50));
                    k.add(pretend(0));
                    k.add(pretend(0));
                }),
            );
            assert_eq!(done.planets.len(), 3);
            for k in &done.planets[1..] {
                assert!(k.ticks > 0 && k.joined > Duration::ZERO, "{pace:?}");
            }
        }
    }

    /// The stop flag (the memory guard uses it) ends a long run at once.
    #[test]
    fn the_stop_flag_ends_a_run_early() {
        for pace in BOTH {
            let stop = AtomicBool::new(false);
            let hour = Until::Time(Duration::from_secs(3600));
            let done = std::thread::scope(|s| {
                s.spawn(|| {
                    std::thread::sleep(Duration::from_millis(60));
                    stop.store(true, Ordering::Relaxed);
                });
                run(
                    vec![pretend(0), pretend(1)],
                    &rules(pace, 3, hour, true),
                    &stop,
                )
            });
            assert!(done.stopped && done.wall < Duration::from_secs(60));
        }
    }
}
