//! Run many scripts at once ("side by side") and still print their results in the usual order.
//!
//! WHY (speed-lab, 22 Dec 2026): `--all` ran its 237 scripts one after another on one processor thread and took
//! about 13.5 minutes on a PC with 32 threads. Each script is its own little world (its own `Session`, its own
//! saves folder named after the process id and a counter, `saves.rs`), so nothing is shared between two running
//! scripts. Measured: 16 at once gives the same 237 fingerprints in about 1 minute.
//!
//! HOW it stays readable: workers finish in any order, but [`run_in_order`] hands the results to the caller in the
//! order of the name list, as soon as each next one is ready. So the output of `--all --jobs 16` is line for line
//! what `--all --jobs 1` prints (plus the closing `RAN` line), and tools that read it (`rust-gates.sh`) need no change.
//!
//! WHAT it must not do: a script that measures REAL time (a `TickBudget` check: "no tick took longer than 8 ms")
//! would be slowed by its neighbours and print numbers that aren't its own. `main.rs` runs those few alone, before the
//! others start. (Fix run 20: here they are only measured; `--perf`, `perf.rs`, is where they pass or fail.)
//!
//! Nothing here knows about sessions or scripts: the work is a function from a name to a result (`--all`'s is an
//! [`Outcome`], the gravity sweep's a row of table cells), which keeps this file small and lets its tests run in
//! milliseconds.

use std::collections::{BTreeMap, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

/// The most scripts `--jobs auto` runs at once. WHY 16: measured on the 32-thread PC, 8 at once took 108 s and 16
/// took 65 s; beyond that the longest single script (about 30 s) is the limit, and other agents need threads too.
pub const AUTO_JOBS_MAX: usize = 16;

/// What running one script gave: the text to print for it (its PASS/FAIL line and anything under it), whether it
/// came out as it should, and how long it took (for the closing `SLOWEST` line).
pub struct Outcome {
    pub text: String,
    pub ok: bool,
    pub seconds: f64,
}

/// How many scripts to run at once. `flag` is the value after `--jobs` (if given), `env` is the `SA_HARNESS_JOBS`
/// environment variable (if set), `cores` is how many processor threads the PC has. The flag wins over the
/// variable. `auto` (also the answer when neither is given) is half the threads, at least 1, at most
/// [`AUTO_JOBS_MAX`]: half, because several agents run gates on this PC at the same time.
pub fn jobs_from(flag: Option<&str>, env: Option<&str>, cores: usize) -> Result<usize, String> {
    let auto = (cores / 2).clamp(1, AUTO_JOBS_MAX);
    match flag.or(env).map(str::trim) {
        None | Some("auto") | Some("") => Ok(auto),
        Some(text) => match text.parse::<usize>() {
            Ok(n) if n >= 1 => Ok(n),
            _ => Err(format!(
                "--jobs (or SA_HARNESS_JOBS) needs a whole number from 1 up, or auto; not {text:?}"
            )),
        },
    }
}

/// Run `work` for every name, `jobs` at a time, and give each result to `emit` in the order of `names`.
///
/// Each worker thread takes the next name nobody has taken yet (`next`), runs it, and sends the result back with
/// its place in the list. This thread keeps early finishers in `waiting` and emits whatever is next in line.
/// A script that panics doesn't take the others down: `if_panicked` makes the result that stands in for it (for
/// `--all`, [`panicked`]: an `ERROR` line that counts as a failure; the panic's own message has already been printed
/// by Rust, above it). `R` is any kind of result: `--all`'s is an [`Outcome`], the gravity sweep's a row of cells.
pub fn run_in_order<R, W, P, E>(names: &[String], jobs: usize, work: W, if_panicked: P, mut emit: E)
where
    R: Send,
    W: Fn(&str) -> R + Sync,
    P: Fn(&str) -> R + Sync,
    E: FnMut(&str, R),
{
    let next = AtomicUsize::new(0);
    let (results, inbox) = mpsc::channel::<(usize, R)>();
    std::thread::scope(|scope| {
        for _ in 0..jobs.clamp(1, names.len().max(1)) {
            let results = results.clone();
            let (next, work, if_panicked) = (&next, &work, &if_panicked);
            scope.spawn(move || {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(name) = names.get(i) else { break };
                    let outcome = caught(work, if_panicked, name);
                    if results.send((i, outcome)).is_err() {
                        break; // nobody is listening any more
                    }
                }
            });
        }
        drop(results); // only the workers hold senders now, so `inbox` ends when the last worker does
        let mut waiting = BTreeMap::new();
        let mut due = 0;
        for (i, outcome) in inbox {
            waiting.insert(i, outcome);
            while let Some(outcome) = waiting.remove(&due) {
                emit(&names[due], outcome);
                due += 1;
            }
        }
    });
}

/// [`run_in_order`], except that the names `alone` picks run FIRST, one by one, before any other run starts.
/// WHY: a script that measures real time (a `TickBudget` check) would be slowed by its neighbours, and its numbers
/// would be theirs. The results are kept and handed out at their usual place in the list, so the printed order doesn't
/// change. Returns how many ran alone (for the closing `RAN` line).
pub fn run_alone_first<R, A, W, P, E>(
    names: &[String],
    jobs: usize,
    alone: A,
    work: W,
    if_panicked: P,
    emit: E,
) -> usize
where
    R: Send,
    A: Fn(&str) -> bool,
    W: Fn(&str) -> R + Sync,
    P: Fn(&str) -> R + Sync,
    E: FnMut(&str, R),
{
    let mut done = HashMap::new();
    for name in names.iter().filter(|n| alone(n)) {
        done.insert(name.clone(), caught(&work, &if_panicked, name));
    }
    let alone_count = done.len();
    // A worker that is handed one of those names gives back the result made above instead of running it again.
    let done = Mutex::new(done);
    let work_or_done = |name: &str| {
        let kept = done.lock().ok().and_then(|mut map| map.remove(name));
        kept.unwrap_or_else(|| work(name))
    };
    run_in_order(names, jobs, work_or_done, &if_panicked, emit);
    alone_count
}

/// Run `work` for one name; if it panics, give `if_panicked`'s stand-in result instead.
fn caught<R>(work: &impl Fn(&str) -> R, if_panicked: &impl Fn(&str) -> R, name: &str) -> R {
    catch_unwind(AssertUnwindSafe(|| work(name))).unwrap_or_else(|_| if_panicked(name))
}

/// The result that stands in for a script whose run panicked (`--all`'s `if_panicked`).
pub fn panicked(name: &str) -> Outcome {
    Outcome {
        text: format!("ERROR {name}: the run panicked (Rust printed the reason above this line)"),
        ok: false,
        seconds: 0.0,
    }
}

/// The closing lines of a run of many scripts: how many, how long, how many at once, and the slowest few (so a
/// script that makes every gate run longer is seen the day it arrives). They start with `RAN` and `SLOWEST`, never
/// with PASS or FAIL, so anything counting result lines is not confused.
pub fn closing_lines(
    times: &[(String, f64)],
    wall_seconds: f64,
    jobs: usize,
    alone: usize,
) -> String {
    let mut slowest: Vec<&(String, f64)> = times.iter().collect();
    slowest.sort_by(|a, b| b.1.total_cmp(&a.1));
    let names: Vec<String> = slowest
        .iter()
        .take(5)
        .map(|(name, s)| format!("{name} {s:.0} s"))
        .collect();
    let one_by_one: f64 = times.iter().map(|(_, s)| s).sum();
    format!(
        "RAN {} scripts in {wall_seconds:.0} s, {jobs} at a time ({alone} alone first: they measure real time); one by one they add up to {one_by_one:.0} s\nSLOWEST: {}",
        times.len(),
        names.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn names(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("s{i:02}")).collect()
    }

    /// Results come out in list order even when later scripts finish first, and every script runs exactly once.
    #[test]
    fn results_come_out_in_list_order_whatever_finishes_first() {
        let list = names(12);
        let work = |name: &str| {
            // the earlier the name, the longer it takes: the worst case for keeping order
            let i: u64 = name[1..].parse().unwrap();
            std::thread::sleep(Duration::from_millis((12 - i) * 3));
            Outcome {
                text: name.to_string(),
                ok: true,
                seconds: 0.0,
            }
        };
        let mut seen = Vec::new();
        run_in_order(&list, 4, work, panicked, |name, out| {
            assert_eq!(name, out.text);
            seen.push(out.text);
        });
        assert_eq!(seen, list);
    }

    /// One panicking script becomes one ERROR result; the others still run and are still reported.
    #[test]
    fn a_panicking_script_is_an_error_and_the_rest_still_run() {
        let list = names(6);
        let work = |name: &str| {
            assert!(name != "s02", "boom (this panic is the test)");
            Outcome {
                text: format!("PASS {name}"),
                ok: true,
                seconds: 0.0,
            }
        };
        let mut lines = Vec::new();
        let mut failed = 0;
        run_in_order(&list, 3, work, panicked, |_, out| {
            failed += usize::from(!out.ok);
            lines.push(out.text);
        });
        assert_eq!(lines.len(), 6);
        assert_eq!(failed, 1);
        assert!(lines[2].starts_with("ERROR s02"));
    }

    /// One job is the old one-after-another run; an empty list is fine.
    #[test]
    fn one_job_and_no_names_both_work() {
        let mut n = 0;
        let work = |_: &str| Outcome {
            text: String::new(),
            ok: true,
            seconds: 0.0,
        };
        run_in_order(&names(3), 1, work, panicked, |_, _| n += 1);
        assert_eq!(n, 3);
        run_in_order(&[], 8, work, panicked, |_, _| n += 1);
        assert_eq!(n, 3);
    }

    /// `--jobs`: the flag beats the variable, auto is half the threads capped at 16, nonsense is refused.
    #[test]
    fn jobs_come_from_the_flag_then_the_variable_then_auto() {
        assert_eq!(jobs_from(None, None, 32), Ok(16));
        assert_eq!(jobs_from(None, None, 8), Ok(4));
        assert_eq!(jobs_from(None, None, 1), Ok(1));
        assert_eq!(jobs_from(Some("auto"), Some("3"), 64), Ok(16));
        assert_eq!(jobs_from(None, Some("3"), 32), Ok(3));
        assert_eq!(jobs_from(Some("1"), Some("3"), 32), Ok(1));
        assert!(jobs_from(Some("0"), None, 32).is_err());
        assert!(jobs_from(Some("lots"), None, 32).is_err());
    }

    /// The closing lines name the slowest scripts first and never start with PASS or FAIL.
    #[test]
    fn closing_lines_list_the_slowest_first() {
        let times = vec![("quick".to_string(), 1.0), ("slow".to_string(), 30.0)];
        let text = closing_lines(&times, 31.0, 16, 0);
        assert!(text.starts_with("RAN 2 scripts in 31 s, 16 at a time"));
        assert!(text.contains("SLOWEST: slow 30 s, quick 1 s"));
    }

    /// The names picked to run alone run before any other starts (and before each other's neighbours), every name
    /// runs once, the results still come out in list order, and the count of lone runs is returned.
    #[test]
    fn the_lone_scripts_run_first_and_still_print_in_place() {
        let list = names(10);
        let started = Mutex::new(Vec::new());
        let work = |name: &str| {
            started.lock().unwrap().push(name.to_string());
            name.to_string()
        };
        let lone = |name: &str| name == "s03" || name == "s07";
        let mut seen = Vec::new();
        let count = run_alone_first(
            &list,
            4,
            lone,
            work,
            |n: &str| format!("ERROR {n}"),
            |_, r| seen.push(r),
        );
        assert_eq!(count, 2);
        assert_eq!(seen, list, "printed in list order");
        let started = started.into_inner().unwrap();
        assert_eq!(started[..2], ["s03", "s07"], "the lone ones first");
        assert_eq!(started.len(), 10, "each name ran exactly once");
    }
}
