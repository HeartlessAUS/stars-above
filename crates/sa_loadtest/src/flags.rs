//! # The command line: what to run, and every option with its default and help
//!
//! One list ([`FLAGS`]) holds every option's name, default and help text; the help screen is printed from it and the
//! defaults are read from it, so the two can't disagree. A wrong value is an error that says what is allowed: the
//! bench never quietly measures something else than was asked for.

use crate::activity::{Activity, MIXED};
use crate::fair::Fair;
use crate::keeper::Pace;
use std::path::PathBuf;
use std::time::Duration;

/// One option: its name, its default as typed, and what it does.
pub struct Flag {
    pub name: &'static str,
    pub default: &'static str,
    pub help: &'static str,
}

const fn flag(name: &'static str, default: &'static str, help: &'static str) -> Flag {
    Flag {
        name,
        default,
        help,
    }
}

/// Every option.
pub const FLAGS: &[Flag] = &[
    flag(
        "--players",
        "20",
        "paced, bad, rush: how many players, each on a planet of their own (1 to 200). A list runs one after another: \
         1,5,10,20,50,100 (bad and rush use the number nearest 20).",
    ),
    flag(
        "--together",
        "1,5,10,20",
        "together: how many players share ONE planet (1 to 100). A list.",
    ),
    flag(
        "--workers",
        "4",
        "Worker threads that tick the planets (1 to 64). A list. More than the processor's fast cores says little.",
    ),
    flag(
        "--pace",
        "all",
        "How time is kept: locked (every planet waits for the slowest), own (the planet furthest behind goes next, \
         nobody waits), fair (like own, but planets in trouble may only use a part of the workers), a list such as \
         own,fair, both (locked,own) or all.",
    ),
    flag(
        "--hard-budget-ms",
        "8",
        "fair: a planet whose recent ticks average more than this, and that also runs late, goes to the slow lane (1 to \
         1000 ms). Half a tick; a sandstorm averages about 2.",
    ),
    flag(
        "--slow-lane",
        "25",
        "fair: the part of the workers that planets in the slow lane may use (1 to 100 %; at least one worker, and with \
         fewer than four workers a part of one's time). High: they can hurt the others again.",
    ),
    flag(
        "--share",
        "80",
        "fair: the part of the workers' time shared out equally among the planets (1 to 100 %). A planet inside its \
         share always goes before one over it.",
    ),
    flag(
        "--fair-catch-up",
        "3",
        "fair: the most ticks a planet may owe (0 to 600). In the slow lane it owes nothing.",
    ),
    flag(
        "--smooth-ms",
        "1000",
        "fair: over how long recent ticks are averaged (1 to 60000 ms). Short: one dear tick already counts.",
    ),
    flag(
        "--settle-ms",
        "1000",
        "fair: how long a planet must have been too heavy, or light again, before it changes lanes (0 to 60000 ms). \
         Short: planets hop between lanes.",
    ),
    flag(
        "--mix",
        "mixed",
        "What the players do, planet by planet in turn: mixed, or a list such as walk-dig:3,harbour,storm:2. Kinds: \
         stand, walk-dig, harbour, fly, sea, room-cargo, storm, collapse, sandstorm.",
    ),
    flag(
        "--seconds",
        "10",
        "How long each measurement runs (1 to 3600 s). On the clock that is real time, flat out it is game time.",
    ),
    flag(
        "--warmup",
        "30",
        "Game seconds each planet runs, flat out, before it is measured (0 to 600), so caves that fall in when a world \
         wakes are over. The two one-off events (collapse, sandstorm) are always measured from their first tick.",
    ),
    flag(
        "--bad",
        "harbour",
        "bad: what each far too heavy planet does (one kind from --mix).",
    ),
    flag(
        "--bad-times",
        "60",
        "bad: how many ticks' work that planet does every tick (2 to 1000).",
    ),
    flag(
        "--bad-count",
        "1,4",
        "bad: how many of the planets are bad ones (1 to 100). A list. Try as many as there are workers: each bad planet \
         can keep a worker to itself.",
    ),
    flag(
        "--arrive",
        "20",
        "rush: how many new planets are asked for in the same moment (1 to 100).",
    ),
    flag(
        "--build-threads",
        "2",
        "rush: threads that build those planets, beside the workers (1 to 16).",
    ),
    flag(
        "--catch-up",
        "15",
        "The most ticks a planet may owe (0 to 600). Older ones are dropped and its time runs slow. 15 = 0.25 s, the \
         game's own rule.",
    ),
    flag(
        "--stagger",
        "on",
        "Own pace: spread the planets' ticks over the 16.7 ms (on), or let all come due at the same moment (off).",
    ),
    flag(
        "--positions",
        "near",
        "together: whose position each player is sent: near (near players every tick, far ones less often, the game's \
         own way), all (everyone every tick, the old way), or both, one after the other.",
    ),
    flag(
        "--memory-share",
        "50",
        "Stop before this bench uses more than this share of the PC's memory (5 to 50 %).",
    ),
    flag(
        "--scenarios",
        "scenarios",
        "The folder with the scenario files (run in the project folder, or say where it is).",
    ),
    flag(
        "--out",
        "target/agent/loadtest",
        "Where the reports go: <what>.md and <what>.json, written again after every table.",
    ),
];

/// What to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Exact,
    Alone,
    Paced,
    Bad,
    Together,
    Rush,
    Bytes,
    Memory,
    All,
}

/// Every run: its word, and what it answers. `All` runs the others in this order (memory last: only that one counts
/// memory, which must not slow the timed runs).
pub const RUNS: &[(What, &str, &str)] = &[
    (
        What::Exact,
        "exact",
        "do planets end the same on 1, 2, 4 and 8 workers, in every way of keeping time?",
    ),
    (
        What::Alone,
        "alone",
        "what does each activity cost by itself, flat out on one worker?",
    ),
    (
        What::Paced,
        "paced",
        "how many planets hold 60 ticks a second?",
    ),
    (
        What::Bad,
        "bad",
        "do one or several far too heavy planets slow the others?",
    ),
    (
        What::Together,
        "together",
        "what do many players on ONE planet cost, crowded and spread out?",
    ),
    (
        What::Rush,
        "rush",
        "what do the others feel while many new planets are built at once?",
    ),
    (
        What::Bytes,
        "bytes",
        "how many bytes does one player take, joining and playing?",
    ),
    (
        What::Memory,
        "memory",
        "how much memory does one planet take?",
    ),
    (What::All, "all", "all of these, one after another"),
];

impl What {
    /// The word on the command line; also the report's file name.
    pub fn name(self) -> &'static str {
        (RUNS.iter())
            .find(|(w, _, _)| *w == self)
            .map_or("?", |(_, name, _)| name)
    }
}

/// Everything the command line said, checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub what: What,
    pub players: Vec<usize>,
    pub together: Vec<usize>,
    pub workers: Vec<usize>,
    pub paces: Vec<Pace>,
    pub fair: Fair,
    pub mix: Vec<Activity>,
    pub seconds: u32,
    pub warmup: u32,
    pub bad: Activity,
    pub bad_times: u32,
    pub bad_count: Vec<usize>,
    pub arrive: usize,
    pub build_threads: usize,
    pub catch_up: u32,
    pub stagger: bool,
    /// The ways to send positions, by `Spec::all_positions`.
    pub positions: Vec<bool>,
    pub memory_share: u32,
    pub scenarios: PathBuf,
    pub out: PathBuf,
}

/// Read the command line (without the program's name). `Ok(None)` = help was asked for.
pub fn parse(args: &[String]) -> Result<Option<Options>, String> {
    let mut what = None;
    let mut given: Vec<(&str, &str)> = Vec::new();
    let mut rest = args.iter().map(String::as_str);
    while let Some(arg) = rest.next() {
        if matches!(arg, "help" | "--help" | "-h") {
            return Ok(None);
        }
        if !arg.starts_with('-') {
            let run = RUNS.iter().find(|(_, name, _)| *name == arg);
            let (run, _, _) =
                run.ok_or_else(|| format!("no run called {arg:?}; {}", run_names()))?;
            if what.replace(*run).is_some() {
                return Err(format!("only one run at a time; {}", run_names()));
            }
            continue;
        }
        // "--flag value" or "--flag=value".
        let (name, value) = match arg.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (arg, None),
        };
        let known = FLAGS.iter().find(|f| f.name == name).ok_or_else(|| {
            let names: Vec<&str> = FLAGS.iter().map(|f| f.name).collect();
            format!("no option called {name}; there are {}", names.join(", "))
        })?;
        if given.iter().any(|(n, _)| *n == known.name) {
            return Err(format!("{name} is there twice"));
        }
        let value = (value.or_else(|| rest.next()))
            .ok_or_else(|| format!("{name} needs a value, for example {}", known.default))?;
        given.push((known.name, value));
    }
    let what = what.ok_or_else(|| format!("say what to run; {}", run_names()))?;
    // The value given, or the list's own default.
    let text = |name: &str| {
        (given.iter().find(|(n, _)| *n == name).map(|(_, v)| *v))
            .or_else(|| FLAGS.iter().find(|f| f.name == name).map(|f| f.default))
            .unwrap_or_default()
    };
    let number = |name, least, most| one_number(name, text(name), least, most);
    let list = |name, most| numbers(name, text(name), most);
    Ok(Some(Options {
        what,
        players: list("--players", 200)?,
        together: list("--together", 100)?,
        workers: list("--workers", 64)?,
        paces: paces("--pace", text("--pace"))?,
        fair: Fair {
            hard_budget: ms(number("--hard-budget-ms", 1, 1000)?),
            slow_lane_pct: number("--slow-lane", 1, 100)?,
            share_pct: number("--share", 1, 100)?,
            catch_up_ticks: number("--fair-catch-up", 0, 600)?,
            smooth: ms(number("--smooth-ms", 1, 60_000)?),
            settle: ms(number("--settle-ms", 0, 60_000)?),
        },
        mix: mix("--mix", text("--mix"))?,
        seconds: number("--seconds", 1, 3600)?,
        warmup: number("--warmup", 0, 600)?,
        bad: activity("--bad", text("--bad"))?,
        bad_times: number("--bad-times", 2, 1000)?,
        bad_count: list("--bad-count", 100)?,
        arrive: number("--arrive", 1, 100)? as usize,
        build_threads: number("--build-threads", 1, 16)? as usize,
        catch_up: number("--catch-up", 0, 600)?,
        stagger: match text("--stagger") {
            "on" => true,
            "off" => false,
            other => return Err(format!("--stagger is on or off, not {other:?}")),
        },
        positions: match text("--positions") {
            "near" => vec![false],
            "all" => vec![true],
            "both" => vec![true, false],
            other => return Err(format!("--positions is near, all or both, not {other:?}")),
        },
        memory_share: number("--memory-share", 5, 50)?,
        scenarios: PathBuf::from(text("--scenarios")),
        out: PathBuf::from(text("--out")),
    }))
}

fn ms(n: u32) -> Duration {
    Duration::from_millis(n as u64)
}

/// "all", "both" (the two older ones), or a list such as "own,fair".
fn paces(name: &str, text: &str) -> Result<Vec<Pace>, String> {
    match text {
        "all" => return Ok(Pace::ALL.to_vec()),
        "both" => return Ok(vec![Pace::Locked, Pace::Own]),
        _ => {}
    }
    (text.split(','))
        .map(|word| {
            (Pace::ALL.into_iter().find(|p| p.name() == word)).ok_or_else(|| {
                format!(
                    "{name} is locked, own or fair (or a list of them), both or all, not {text:?}"
                )
            })
        })
        .collect()
}

fn run_names() -> String {
    let names: Vec<&str> = RUNS.iter().map(|(_, name, _)| *name).collect();
    format!("the runs are {}", names.join(", "))
}

fn one_number(name: &str, text: &str, least: u32, most: u32) -> Result<u32, String> {
    (text.trim().parse().ok())
        .filter(|n| (least..=most).contains(n))
        .ok_or_else(|| format!("{name} is a whole number from {least} to {most}, not {text:?}"))
}

/// A list such as "1,5,20": each from 1 to `most`.
fn numbers(name: &str, text: &str, most: u32) -> Result<Vec<usize>, String> {
    (text.split(','))
        .map(|part| one_number(name, part, 1, most).map(|n| n as usize))
        .collect()
}

fn activity(name: &str, text: &str) -> Result<Activity, String> {
    Activity::from_name(text.trim()).ok_or_else(|| {
        let all: Vec<&str> = Activity::ALL.iter().map(|a| a.name()).collect();
        format!(
            "{name}: no activity called {text:?}; there are {}",
            all.join(", ")
        )
    })
}

/// "mixed", or a list such as "walk-dig:3,harbour": each activity as many times as it says.
fn mix(name: &str, text: &str) -> Result<Vec<Activity>, String> {
    if text == "mixed" {
        return Ok(MIXED.to_vec());
    }
    let mut out = Vec::new();
    for part in text.split(',') {
        let (kind, times) = part.split_once(':').unwrap_or((part, "1"));
        let kind = activity(name, kind)?;
        let times = one_number(name, times, 1, 200)?;
        out.extend(std::iter::repeat_n(kind, times as usize));
    }
    Ok(out)
}

/// The help screen.
pub fn help() -> String {
    let mut out = String::from(
        "sa_loadtest: how many planets can one hosted server keep at 60 ticks a second?\n\n\
         sa_loadtest <run> [options]     (use an optimised build: cargo run --profile play …)\n\nRuns:\n",
    );
    for (_, name, about) in RUNS {
        out.push_str(&format!("  {name:<10}{about}\n"));
    }
    out.push_str("\nOptions (default in brackets):\n");
    for f in FLAGS {
        out.push_str(&format!("  {} [{}]\n      {}\n", f.name, f.default, f.help));
    }
    out.push_str("\nCtrl+C stops it at once; every table finished before that is already in the report files.\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Result<Option<Options>, String> {
        let args: Vec<String> = line.split_whitespace().map(String::from).collect();
        parse(&args)
    }

    fn good(line: &str) -> Options {
        read(line).expect("readable").expect("not help")
    }

    /// Every default is itself an allowed value (they go through the same checks as typed ones).
    #[test]
    fn the_defaults_are_the_documented_ones() {
        let o = good("paced");
        assert_eq!(
            (o.what, o.players, o.workers),
            (What::Paced, vec![20], vec![4])
        );
        assert_eq!(o.paces, Pace::ALL);
        assert_eq!(
            o.fair,
            Fair::default(),
            "the flags' defaults are the rule's"
        );
        assert_eq!(
            good("paced --pace both").paces,
            [Pace::Locked, Pace::Own],
            "what older commands say still works"
        );
        assert_eq!(good("paced --pace own,fair").paces, [Pace::Own, Pace::Fair]);
        assert_eq!(
            (o.seconds, o.warmup, o.catch_up, o.stagger),
            (10, 30, 15, true)
        );
        assert_eq!(o.mix, MIXED);
        assert_eq!(o.bad_count, [1, 4]);
        for f in FLAGS {
            assert!(f.help.len() > 20, "{} needs help text", f.name);
            assert!(help().contains(f.name));
        }
    }

    #[test]
    fn values_are_read() {
        let o = good(
            "all --players 1,5,50 --workers=2,8 --pace own --mix walk-dig:2,sea --stagger off --out some/folder",
        );
        assert_eq!(
            (o.what, o.players, o.workers),
            (What::All, vec![1, 5, 50], vec![2, 8])
        );
        assert_eq!((o.paces, o.stagger), (vec![Pace::Own], false));
        assert_eq!(o.mix, [Activity::WalkDig, Activity::WalkDig, Activity::Sea]);
        assert_eq!(o.out, PathBuf::from("some/folder"));
    }

    /// A mistake is an error that says what is allowed.
    #[test]
    fn mistakes_say_what_is_allowed() {
        for (line, says) in [
            ("", "exact, alone, paced"),
            ("dance", "exact, alone, paced"),
            ("paced bad", "one run at a time"),
            ("paced --players 0", "1 to 200"),
            ("paced --players 5,x", "1 to 200"),
            ("paced --players 5,", "1 to 200"),
            ("paced --workers 65", "1 to 64"),
            ("paced --workers", "needs a value"),
            ("paced --pace slow", "locked, own or fair"),
            ("paced --pace own,", "locked, own or fair"),
            ("bad --slow-lane 0", "1 to 100"),
            ("bad --hard-budget-ms 0", "1 to 1000"),
            ("paced --mix dancing", "walk-dig"),
            ("paced --mix sea:0", "1 to 200"),
            ("paced --bad dancing", "walk-dig"),
            ("bad --bad-count 0", "1 to 100"),
            ("paced --seconds -3", "1 to 3600"),
            ("paced --memory-share 80", "5 to 50"),
            ("paced --stagger maybe", "on or off"),
            ("together --positions far", "near, all or both"),
            ("paced --colour red", "--players"),
            ("paced --seconds 3 --seconds 4", "twice"),
        ] {
            let e = read(line).expect_err(line);
            assert!(e.contains(says), "{line:?} said {e:?}");
        }
    }

    #[test]
    fn help_is_help_wherever_it_stands() {
        for line in ["help", "--help", "paced -h"] {
            assert_eq!(read(line), Ok(None));
        }
    }
}
