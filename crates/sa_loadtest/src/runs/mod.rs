//! # The runs: one file for each question the bench answers
//!
//! ```text
//!   exact     do planets end the same on any number of threads?      alone     each activity by itself
//!   paced     N planets at 60 ticks a second                         bad       one far too heavy planet
//!   together  many players on one planet                             rush      many planets built at once
//!   bytes     what one player is sent                                memory    what one planet takes
//! ```
//!
//! This file holds what they share: building planets on several threads, keeping them with the memory guard watching,
//! and saying so in the report when something isn't as it should be (a crash, players who hardly moved).

mod alone;
mod bad;
mod bytes;
mod exact;
mod memory;
mod paced;
mod rush;
mod together;

use crate::activity::{Activity, ROUND_S, SECOND};
use crate::flags::{Options, RUNS, What};
use crate::keeper::{Finished, Keeper, Pace, Rules, Until, run_with_arrivals};
use crate::pc::{self, Busy, Watch};
use crate::planet::{GamePlanet, Spec};
use crate::report::Report;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

/// The first budgets for one awake planet, on a developer's PC: what the numbers are compared with. They were set
/// before anything was measured; the bench is there to confirm or correct them.
pub mod budget {
    /// An ordinary planet's tick, on average (ms).
    pub const ORDINARY_MS: f64 = 0.5;
    /// A busy planet's tick (harbour, storm), on average and at worst (ms).
    pub const BUSY_MS: f64 = 3.0;
    pub const BUSY_WORST_MS: f64 = 8.0;
    /// Memory on the server (MB) and bytes to one player (KB a second, 1 KB = 1,000 bytes).
    pub const MEMORY_MB: f64 = 64.0;
    pub const PLAYER_KB_S: f64 = 60.0;
}

/// How much slower one core of a rented server is taken to be. A guess, used only in columns marked "estimate".
pub const RENTED_CORE: f64 = 2.0;

/// One use of the bench: the options, and the report being written.
pub struct Bench {
    pub o: Options,
    pub report: Report,
    /// Bytes this program may use; None = this system can't say how much there is.
    memory_limit: Option<u64>,
}

/// Do the run the options ask for. False if planets did NOT end the same on every number of threads.
pub fn run_all(o: Options, command: &str) -> bool {
    let share = o.memory_share as u64;
    let mut bench = Bench {
        report: Report::new(o.what.name(), &o.out, command),
        memory_limit: pc::memory_total().map(|b| b / 100 * share),
        o,
    };
    let mut same = true;
    let wanted: Vec<What> = match bench.o.what {
        What::All => (RUNS.iter().map(|(w, _, _)| *w))
            .filter(|w| *w != What::All)
            .collect(),
        one => vec![one],
    };
    for what in wanted {
        println!("\n=== {} ===", what.name());
        let result = match what {
            What::Exact => exact::run(&mut bench).map(|ok| same = ok),
            What::Alone => alone::run(&mut bench),
            What::Paced => paced::run(&mut bench),
            What::Bad => bad::run(&mut bench),
            What::Together => together::run(&mut bench),
            What::Rush => rush::run(&mut bench),
            What::Bytes => bytes::run(&mut bench),
            What::Memory => memory::run(&mut bench),
            What::All => Ok(()), // taken apart above
        };
        if let Err(e) = result {
            bench
                .report
                .remark(format!("{} was cut short: {e}", what.name()));
        }
    }
    println!("\nReport: {}", bench.report.files());
    same
}

impl Bench {
    /// The planets for `n` players on `n` planets: the mix, taken in turn.
    fn mix(&self, n: usize) -> Vec<Spec> {
        (0..n)
            .map(|i| Spec::one(self.o.mix[i % self.o.mix.len()], i as u64))
            .collect()
    }

    /// Like [`Bench::mix`], with only the ordinary activities in it (all of them if there are none).
    fn ordinary_mix(&self, n: usize) -> Vec<Spec> {
        let light: Vec<Activity> = (self.o.mix.iter().copied())
            .filter(|a| a.is_ordinary())
            .collect();
        let kinds = if light.is_empty() {
            &self.o.mix
        } else {
            &light
        };
        (0..n)
            .map(|i| Spec::one(kinds[i % kinds.len()], i as u64))
            .collect()
    }

    /// The `--players` number nearest 20, for the runs that use only one.
    fn about_twenty(&self) -> usize {
        (self.o.players.iter().copied())
            .min_by_key(|&n| n.abs_diff(20))
            .unwrap_or(20)
    }

    /// `--seconds` as ticks and as time.
    fn ticks(&self) -> u64 {
        self.o.seconds as u64 * SECOND
    }

    fn time(&self) -> Duration {
        Duration::from_secs(self.o.seconds as u64)
    }

    /// How planets are kept on the clock for `--seconds`.
    fn on_the_clock(&self, pace: Pace, workers: usize) -> Rules {
        Rules {
            pace,
            workers,
            until: Until::Time(self.time()),
            on_the_clock: true,
            catch_up_ticks: self.o.catch_up,
            stagger: self.o.stagger,
            fair: self.o.fair,
        }
    }

    /// Is there room for more? An error says what is used and what is allowed.
    fn room_left(&self, planets_so_far: usize) -> Result<(), String> {
        let (Some(limit), Some(ours)) = (self.memory_limit, pc::memory_ours()) else {
            // This system can't say: allow about 4 GB, at a careful 100 MB a planet.
            return if planets_so_far < 40 {
                Ok(())
            } else {
                Err(
                    "this system can't say how much memory is used, so 40 planets is the most"
                        .into(),
                )
            };
        };
        if ours < limit {
            return Ok(());
        }
        let mb = |b: u64| b >> 20;
        Err(format!(
            "{} MB used with {planets_so_far} planets built; the limit is {} MB ({} % of the PC's memory)",
            mb(ours),
            mb(limit),
            self.o.memory_share
        ))
    }

    /// Build `specs` side by side and warm them up (`--warmup`; one-off events aren't). In the order asked for.
    fn build(&self, specs: &[Spec]) -> Result<Vec<GamePlanet>, String> {
        let threads =
            (self.o.workers.iter().copied().max().unwrap_or(1)).clamp(4, pc::threads().max(4));
        let next = AtomicUsize::new(0);
        let failed = AtomicBool::new(false);
        let built: Vec<Mutex<Option<Result<GamePlanet, String>>>> =
            specs.iter().map(|_| Mutex::new(None)).collect();
        std::thread::scope(|s| {
            for _ in 0..threads.min(specs.len()) {
                s.spawn(|| {
                    while !failed.load(Ordering::Relaxed) {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(spec) = specs.get(i) else { break };
                        let planet = (self.room_left(i))
                            .and_then(|()| build_one(*spec, &self.o.scenarios, self.o.warmup));
                        if planet.is_err() {
                            failed.store(true, Ordering::Relaxed);
                        }
                        if let Ok(mut place) = built[i].lock() {
                            *place = Some(planet);
                        }
                    }
                });
            }
        });
        let results: Vec<_> = (built.into_iter())
            .filter_map(|m| m.into_inner().ok().flatten())
            .collect();
        let planets = results.into_iter().collect::<Result<Vec<_>, _>>()?;
        Ok(planets)
    }

    /// Keep `planets` as `rules` say, with the memory guard and the "how busy is this PC" watch beside them. `bring`
    /// may add planets on the way.
    fn keep<B>(
        &mut self,
        planets: Vec<GamePlanet>,
        rules: &Rules,
        bring: Option<B>,
    ) -> (Finished<GamePlanet>, Option<Busy>)
    where
        B: FnOnce(&Keeper<'_, GamePlanet>) + Send,
    {
        let stop = AtomicBool::new(false);
        let ended = AtomicBool::new(false);
        let watch = Watch::start();
        let n = planets.len();
        let (done, busy) = std::thread::scope(|s| {
            s.spawn(|| {
                while !ended.load(Ordering::Relaxed) {
                    if self.memory_limit.is_some() && self.room_left(n).is_err() {
                        stop.store(true, Ordering::Relaxed);
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            });
            let done = run_with_arrivals(planets, rules, &stop, bring);
            let busy = watch.read();
            ended.store(true, Ordering::Relaxed);
            (done, busy)
        });
        if done.stopped {
            self.report
                .remark("a run stopped itself: the memory limit was reached");
        }
        for k in &done.planets {
            let what = k.planet.spec.activity.name();
            if let Some(c) = &k.crash {
                self.report.remark(format!(
                    "planet {} ({what}) CRASHED after {} ticks: {}; the others carried on",
                    k.planet.spec.number, c.after_ticks, c.why
                ));
            }
        }
        (done, busy)
    }

    /// Say so if a planet's players did too little for its numbers to mean anything. (Not judged in very short runs,
    /// nor for a planet that got less than one round of its players' timetable.)
    fn check_not_idle(&mut self, planet: &GamePlanet) {
        if planet.costs.ticks < ROUND_S * SECOND * 9 / 10 {
            return;
        }
        if let Some(why) = planet.idle_reason() {
            self.report.remark(format!(
                "IDLE: planet {} ({}) did too little to count: {why}",
                planet.spec.number,
                planet.spec.activity.name()
            ));
        }
    }
}

/// No planets arrive.
const NOBODY: Option<fn(&Keeper<'_, GamePlanet>)> = None;

/// Build one planet and warm it up. A crash while doing so is an error with its words.
fn build_one(spec: Spec, scenarios: &Path, warmup_s: u32) -> Result<GamePlanet, String> {
    let made = catch_unwind(AssertUnwindSafe(|| {
        let mut planet = GamePlanet::build(spec, scenarios)?;
        if !spec.activity.is_event() {
            planet.run_ticks(warmup_s as u64 * SECOND);
        }
        planet.begin_measuring();
        Ok(planet)
    }));
    made.unwrap_or_else(|_| {
        Err(format!(
            "the {} planet crashed while it was built or warmed up (its message is above)",
            spec.activity.name()
        ))
    })
}

/// "0.31 of 0.5: ok" or "0.71 of 0.5: OVER".
fn against(value: f64, budget: f64) -> &'static str {
    if value <= budget { "ok" } else { "OVER" }
}
