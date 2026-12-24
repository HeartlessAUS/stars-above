//! Run test scripts without a window, from the command line.
//!
//! ```text
//! cargo run -p sa_harness -- dig-hole                        one script (scripts/dig-hole.ron)
//! cargo run -p sa_harness -- --all                           every script in scripts/
//! cargo run -p sa_harness -- --all --water-model spike0      every script on Spike 0's water (Spike 1 M2)
//! ```
//! Run it in the project folder. Prints one PASS/FAIL line per script (plus the log of any failure) and saves
//! each full report to `target/agent/reports/<name>.ron`. Exits with code 1 if anything failed, so agents and
//! scripts can tell at a glance. A fail-first script (Spike 1 M3, `expect_fail` in the script) that fails exactly as
//! it says prints XFAIL with its log and doesn't count as a failure; if it passes, that's a FAIL (remove the marker).
//!
//! `--water-model spike0` adds `Debug(Water(Model(Spike0)))` before every script's first step: with it, every script
//! written before Spike 1 M2 must print exactly main's fingerprint (the proof that Spike 0's water is kept whole).
//!
//! `--floating-model spike0` (Spike 1 M3, A5) adds `Debug(Floating(Model(Spike0)))` the same way: with it, every
//! script written before M3 must print exactly M3 A0's fingerprints (Spike 0's floating kept whole).
//!
//! `--first '<step>'` (Spike 1 M1 run 2; repeatable) adds any step, written as in a script, before every script's
//! first step, e.g. `--first 'Debug(Space(SubstepsFrom(FastestAnywhere)))'` or `--first 'Debug(Space(AirDrag(0.0)))'`.
//! WHY: to prove which setting a changed fingerprint comes from, run everything with that setting switched back and
//! compare with the old fingerprints.
//!
//! Report key (G-0026 step 2): `--record` switches the game's recorder on for every script (its first step becomes
//! `Record(true)`) and writes each recording to `target/agent/recordings/<script>/recording.rec`; add
//! `--verify-replay` to replay each one at once and end with a `REPLAYS:` line (how many matched tick for tick).
//! `--replay <folder or .rec file>` replays one recording instead of running scripts (exit code 1 if any tick
//! differed: the line names the first). A bug report's folder works too (run 2: its `inputs.rec`, found by name).
//! `--replay <report folder> --to-script <name> [--expect-fail "<until>"]` (run 2, step 6) turns the report into
//! `scripts/<name>.ron` plus `scripts/fixtures/<name>/`, then runs it once (`to_script.rs`).
//!
//! `--cost` (Spike 1 M3 run 5b) prints, after each script's line, where its server ticks spent their time (tick p50 /
//! p99 / max, then each part of the tick biggest first; `tick_costs.rs`). `--replay` always prints it. For real
//! numbers build with `--profile play` (the default dev build's own crates are barely optimised).
//!
//! `--gravity <g>` and `--gravity-sweep 0.16,1,2.5` (gravity-everywhere plan, slice S0): every script at another
//! gravity, or at each of several with one table at the end (`gravity_flags.rs`). The sweep runs side by side too
//! (`--jobs`), one script's row at a time.
//!
//! `--body-model today` (plan G-0045, one kind of body) runs every script on the old "ships only" rules for rooms,
//! walking aboard and digging (`body_model_flag.rs`).
//!
//! `--cargo-model today` (plan G-0056, room cargo) runs every script with grains bouncing off rooms' openings, as
//! before room cargo (`cargo_model_flag.rs`): every older script must print main's exact fingerprint with it.
//! `--loose-rules today` (I-0161 run 2, plan G-0058) runs every script with bodies meeting grains (and, as later slices
//! land, debris and water) exactly as before run 2 (`loose_rules_flag.rs`).
//!
//! `--wind off` (Spike 1 M4) runs every script with no wind at all (`wind_flag.rs`): scripts start calm, and calm must be
//! exactly the same game, so every script that doesn't ask for wind prints the same line with and without it.
//!
//! `--jobs <n|auto>` (speed-lab, 22 Dec 2026): how many scripts run at the same time when there is more than one
//! (`side_by_side.rs`). Default `auto` = half the PC's processor threads, at most 16; `--jobs 1` is the old
//! one-after-another run. The environment variable `SA_HARNESS_JOBS` sets it too (the flag wins). The printed
//! results stay in name order and the fingerprints are the same either way. Scripts with a check that measures real
//! time (`TIMING_CHECKS` in `lib.rs`: `TickBudget`) run alone before the others, so the `TIMING` lines they print are
//! fair numbers. `--cost` and `--record` always run
//! one after another: `--cost` prints real tick times, which neighbours would slow, and `--record` replays each
//! script after it.
//!
//! `--perf` (fix run 20, `perf.rs`): the run where real-time budgets pass or fail. Everywhere else a `TickBudget` is
//! measured and printed (`TIMING <script>: …`), never failed, because a busy PC can break it.

mod body_model_flag;
mod cargo_model_flag; // plan G-0056: `--cargo-model today`
mod gravity_flags;
// I-0161 run 2 (plan G-0058): `--loose-rules today` puts every run 2 rule back to today (`loose_rules_flag.rs`).
mod loose_rules_flag;
mod perf; // fix run 20: `--perf`, where real-time budgets pass or fail
mod wind_flag; // Spike 1 M4: `--wind off`

use sa_harness::{Report, Step, list, run_headless_with, run_replay};
use sa_net::{DebugCmd, FloatingCmd, FloatingModel, WaterCmd, WaterModel};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod side_by_side;
use side_by_side::Outcome;

/// Where `--record` writes each script's recording (report key): `<this>/<script>/recording.rec`.
const RECORDINGS: &str = "target/agent/recordings";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let scripts = Path::new("scripts");
    let scenarios = Path::new("scenarios");
    // Report key (G-0026 step 2): `--replay <folder or .rec file>` replays a recording instead of running scripts.
    // Run 2 (step 6): with `--to-script <name>` it becomes a script in scripts/ instead (`to_script.rs`).
    if let Some(path) = value_after(&args, "--replay") {
        if let Some(name) = value_after(&args, "--to-script") {
            let until = value_after(&args, "--expect-fail");
            return to_script_main(scripts, scenarios, &path, &name, until.as_deref());
        }
        // Fix run 11: `--save-at <tick>` stops the replay at that server tick and saves the world there, so a script
        // can start close to the moment a long report went wrong instead of replaying all of it every run.
        if let Some(tick) = value_after(&args, "--save-at") {
            return save_at_main(scenarios, &path, &tick);
        }
        return replay_main(scenarios, &path);
    }
    let mut first = match first_steps(&args) {
        Ok(steps) => steps,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    // `--record`: the recorder on from the first tick of every script (before any other step, so before any tick).
    let record = args.iter().any(|a| a == "--record");
    let verify = args.iter().any(|a| a == "--verify-replay");
    if record {
        first.insert(0, Step::Record(true));
    }
    // Gravity everywhere (S0): `--gravity <g>` adds the gravity step after the others; `--gravity-sweep` runs below.
    let (gravity, sweep) = match (
        gravity_flags::gravity_flag(&args),
        gravity_flags::sweep_flag(&args),
    ) {
        (Ok(g), Ok(s)) => (g, s),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    if let Some(g) = gravity {
        first.push(gravity_flags::gravity_step(g));
    }
    let suffix = gravity.map(gravity_flags::line_suffix).unwrap_or_default();
    // Fix run 20: `--perf` judges the real-time checks (alone, or in the scripts named) and nothing else.
    if args.iter().any(|a| a == "--perf") {
        let mut names = script_names(&args);
        if names.is_empty() {
            names = list(scripts);
            names.retain(|name| measures_real_time(scripts, name));
        }
        return perf::perf_main(scripts, scenarios, &names, &first, &suffix);
    }
    let names = if args.iter().any(|a| a == "--all") {
        list(scripts)
    } else {
        script_names(&args)
    };
    if names.is_empty() {
        eprintln!(
            "Usage: cargo run -p sa_harness -- <script name> | --all  [--water-model spike0|spike1] [--floating-model spike0|spike1] [--first '<step>'] [--record [--verify-replay]] [--cost] [--gravity <g> | --gravity-sweep <g>,<g>…] [--jobs <n|auto>]  |  --perf [<script name>]  |  --replay <folder or .rec>   (run in the project folder)"
        );
        return ExitCode::from(2);
    }
    // `--jobs` (or `SA_HARNESS_JOBS`): how many scripts run at once, for `--all` and for the gravity sweep.
    let jobs = match jobs_wanted(&args) {
        Ok(n) => n,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    if let Some(gs) = sweep {
        // Side by side too (`--jobs`); the real-time scripts still run alone first, as in `--all`.
        let alone = |name: &str| measures_real_time(scripts, name);
        let errors =
            gravity_flags::sweep_main(scripts, scenarios, &names, &first, &gs, jobs, alone);
        return if errors > 0 {
            ExitCode::FAILURE
        } else {
            ExitCode::SUCCESS
        };
    }
    let mut failed = 0;
    let mut replays = ReplayTally::default();
    let cost = args.iter().any(|a| a == "--cost"); // run 5b: each script's tick split after its line
    // More than one script and nothing that needs them one after another: run them side by side.
    if jobs > 1 && names.len() > 1 && !cost && !record {
        return run_side_by_side(scripts, scenarios, &names, &first, jobs, &suffix);
    }
    for name in &names {
        match run_headless_with(scripts, scenarios, name, &first) {
            Ok((report, session)) => {
                if !print_report(name, &report, &suffix) {
                    failed += 1;
                }
                if cost {
                    println!("{}", report.cost);
                }
                if record {
                    keep_recording(name, &session, verify.then_some(scenarios), &mut replays);
                }
            }
            Err(e) => {
                failed += 1;
                println!("ERROR {name}: {e}");
            }
        }
    }
    if verify {
        println!("{}", replays.line());
    }
    if failed > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// Print one script's PASS/FAIL line (and its log if it didn't pass) and save its report. Returns whether it came
/// out as it should (PASS, or XFAIL for a fail-first script). `suffix` ends the line (`--gravity`: " | at 0.16 g
/// (Moon)"; empty otherwise, so an ordinary line is exactly as before).
fn print_report(name: &str, report: &Report, suffix: &str) -> bool {
    let (text, ok) = report_text(name, report, suffix);
    println!("{text}");
    ok
}

/// What [`print_report`] prints for one script, as text (so a side-by-side run can hold it until its turn), after
/// saving the report. Also returns whether the script came out as it should.
fn report_text(name: &str, report: &Report, suffix: &str) -> (String, bool) {
    let mut lines = vec![format!("{}{suffix}", report.summary(name))];
    // A fail-first script that failed as expected (XFAIL, Spike 1 M3) still shows what it measured.
    if !report.passed || !report.ok() {
        lines.extend(report.log.iter().map(|line| format!("    {line}")));
    }
    // Fix run 20: what the real-time checks measured. Only `--perf` judges them (there a broken budget is already a
    // FAIL above); here a slow tick may be another build's doing, so it is said, not failed.
    for t in &report.timing {
        let over = if t.ok {
            ""
        } else {
            " | OVER BUDGET: `sa_harness -- --perf` judges it, with nothing else running"
        };
        lines.push(format!("TIMING {name}: {}{over}", t.what));
    }
    lines.push(match report.save(Path::new("target/agent/reports"), name) {
        Ok(p) => format!("    report: {}", p.display()),
        Err(e) => format!("    couldn't save the report: {e}"),
    });
    (lines.join("\n"), report.ok())
}

/// `--jobs <n|auto>` or the variable `SA_HARNESS_JOBS`: how many scripts to run at once (`side_by_side::jobs_from`).
fn jobs_wanted(args: &[String]) -> Result<usize, String> {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let env = std::env::var("SA_HARNESS_JOBS").ok();
    side_by_side::jobs_from(
        value_after(args, "--jobs").as_deref(),
        env.as_deref(),
        cores,
    )
}

/// Run one script and turn what happened into an [`Outcome`] (the text `--all` prints for it, pass or not, seconds).
/// `suffix` ends its PASS/FAIL line, as in [`print_report`].
fn run_one(scripts: &Path, scenarios: &Path, name: &str, first: &[Step], suffix: &str) -> Outcome {
    let started = std::time::Instant::now();
    let (text, ok) = match run_headless_with(scripts, scenarios, name, first) {
        Ok((report, _)) => report_text(name, &report, suffix),
        Err(e) => (format!("ERROR {name}: {e}"), false),
    };
    Outcome {
        text,
        ok,
        seconds: started.elapsed().as_secs_f64(),
    }
}

/// Does this script measure real time (a check in `TIMING_CHECKS`, today `TickBudget`)? Then it must not share the
/// processor with other scripts: they would slow its ticks and spoil its numbers. A script that can't be read
/// says no (its error shows up when it runs). The gravity sweep and `--perf` ask this too.
fn measures_real_time(scripts: &Path, name: &str) -> bool {
    sa_harness::load(scripts, name).is_ok_and(|script| {
        (script.steps.iter())
            .any(|step| matches!(step, Step::Check(check) if sa_harness::is_timing_check(check)))
    })
}

/// `--all` (or several names) with `--jobs` above 1: the scripts that measure real time run first, one by one,
/// while nothing else of ours is running; then the rest run `jobs` at a time. Everything is printed in name order,
/// exactly as a one-after-another run prints it, then the closing `RAN` and `SLOWEST` lines.
fn run_side_by_side(
    scripts: &Path,
    scenarios: &Path,
    names: &[String],
    first: &[Step],
    jobs: usize,
    suffix: &str,
) -> ExitCode {
    let started = std::time::Instant::now();
    let mut failed = 0;
    let mut times = Vec::new();
    let alone_count = side_by_side::run_alone_first(
        names,
        jobs,
        |name| measures_real_time(scripts, name),
        |name| run_one(scripts, scenarios, name, first, suffix),
        side_by_side::panicked,
        |name, outcome| {
            println!("{}", outcome.text);
            failed += usize::from(!outcome.ok);
            times.push((name.to_string(), outcome.seconds));
        },
    );
    let wall = started.elapsed().as_secs_f64();
    println!(
        "{}",
        side_by_side::closing_lines(&times, wall, jobs, alone_count)
    );
    if failed > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// `--replay <report> --to-script <name> [--expect-fail <until>]`: make the script (`to_script.rs`), then run it once
/// and print its line, so you see at once whether it fails (the bug is there) or passes.
fn to_script_main(
    scripts: &Path,
    scenarios: &Path,
    report: &str,
    name: &str,
    until: Option<&str>,
) -> ExitCode {
    // Fix run 5: the project's own publish.json (the harness runs in the project folder) gets the new script in its
    // exclude list, so a recording of real play can't go public by someone forgetting.
    let made = sa_harness::to_script::to_script(
        Path::new(report),
        name,
        scripts,
        Path::new(""),
        until,
        Some(Path::new("publish.json")),
    );
    let (file, publish) = match made {
        Ok(f) => f,
        Err(e) => {
            println!("ERROR --to-script {name}: {e}");
            return ExitCode::FAILURE;
        }
    };
    println!(
        "wrote {} (fixtures in scripts/fixtures/{name}/); {publish}",
        file.display()
    );
    match run_headless_with(scripts, scenarios, name, &[]) {
        Ok((report, _)) => {
            print_report(name, &report, "");
            ExitCode::SUCCESS
        }
        Err(e) => {
            println!("ERROR {name}: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `--replay <path>`: replay a recording headless and print its line (exit code 1 if it didn't replay exactly or a
/// check failed).
fn replay_main(scenarios: &Path, path: &str) -> ExitCode {
    match run_replay(scenarios, path) {
        Ok((report, _)) => {
            let name = format!("replay {path}");
            println!("{}", report.summary(&name));
            for line in &report.log {
                println!("    {line}");
            }
            println!("{}", report.cost); // run 5b: where the ticks' time went (`tick_costs.rs`)
            if report.ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(e) => {
            println!("ERROR replay {path}: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Where `--replay <report> --save-at <tick>` writes its save: `<this>/<tick>/<world>.sav` (fix run 11).
const REPLAY_SAVES: &str = "target/agent/replay-saves";

/// `--replay <path> --save-at <tick>` (fix run 11): replay the recording on today's code until the server reaches
/// `tick` (a server tick number, as reports and flight logs name them), then save the world there. The save is a
/// script's `start_save` for a fail-first script that starts just before a long report's bug instead of replaying
/// tens of thousands of ticks. WHY today's code: run it BEFORE the fix, so the save holds the world as it went wrong.
fn save_at_main(scenarios: &Path, path: &str, tick: &str) -> ExitCode {
    let Ok(tick) = tick.parse::<u64>() else {
        println!("ERROR --save-at needs a server tick number, not {tick:?}");
        return ExitCode::from(2);
    };
    match save_at(scenarios, path, tick) {
        Ok(line) => {
            println!("{line}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            println!("ERROR --save-at {tick}: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Replay `path` up to server tick `tick` and save there (see [`save_at_main`]). Returns the line to print.
fn save_at(scenarios: &Path, path: &str, tick: u64) -> Result<String, String> {
    use sa_client::replay::Replay;
    let rec = Replay::read(Path::new(path))?;
    let (mut replay, mut s) = Replay::start(scenarios.to_path_buf(), rec, None)?;
    if s.tick_count() > tick {
        return Err(format!("the recording starts at tick {}", s.tick_count()));
    }
    while s.tick_count() < tick {
        if !replay.step(&mut s)? {
            return Err(format!("the recording ended at tick {}", s.tick_count()));
        }
    }
    let dir = PathBuf::from(REPLAY_SAVES).join(tick.to_string());
    let opts = sa_client::session::SaveOptions {
        keep_backups: 0,
        game_build: "harness --save-at".into(),
        ..Default::default()
    };
    let report = s.save(&dir, &opts)?;
    Ok(format!(
        "saved tick {} of {path} to {}: {} bytes, {} pieces",
        s.tick_count(),
        sa_save::save_path(&dir, &report.name).display(),
        report.bytes,
        report.pieces
    ))
}

/// How the `--verify-replay` replays came out.
#[derive(Default)]
struct ReplayTally {
    exact: Vec<String>,
    differ: Vec<String>,
    skipped: Vec<String>,
}

impl ReplayTally {
    /// The closing line: how many replayed exactly, which differed, which couldn't replay (guests).
    fn line(&self) -> String {
        format!(
            "REPLAYS: {} exact, {} differ {:?}, {} not replayable {:?}",
            self.exact.len(),
            self.differ.len(),
            self.differ,
            self.skipped.len(),
            self.skipped
        )
    }
}

/// `--record`: write the script's recording to `target/agent/recordings/<name>/recording.rec`. With
/// `--verify-replay` (`scenarios` given), replay it at once and print how it came out.
fn keep_recording(
    name: &str,
    session: &sa_client::session::Session,
    scenarios: Option<&Path>,
    tally: &mut ReplayTally,
) {
    let Some(rec) = session.recording() else {
        println!("    recording: none (the recorder was off at the end)");
        return;
    };
    let dir = PathBuf::from(RECORDINGS).join(name);
    let file = dir.join(sa_client::replay::RECORDING_FILE);
    let bytes = rec.to_bytes();
    let written = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&file, &bytes));
    match written {
        Ok(()) => println!(
            "    recording: {} ({} ticks, {} bytes)",
            file.display(),
            rec.ticks,
            bytes.len()
        ),
        Err(e) => {
            println!("    recording: couldn't write {}: {e}", file.display());
            return;
        }
    }
    let Some(scenarios) = scenarios else {
        return;
    };
    if rec.guests {
        tally.skipped.push(name.to_string());
        return;
    }
    match run_replay(scenarios, &dir.to_string_lossy()) {
        Ok((report, _)) => {
            let line = report.log.iter().rev().find(|l| l.contains("Replay("));
            println!("    replay: {}", line.map_or("(no result)", String::as_str));
            match report.ok() {
                true => tally.exact.push(name.to_string()),
                false => tally.differ.push(name.to_string()),
            }
        }
        Err(e) => {
            println!("    replay: ERROR {e}");
            tally.differ.push(name.to_string());
        }
    }
}

/// The value after `flag` (`--flag value` or `--flag=value`), if the flag is there.
fn value_after(args: &[String], flag: &str) -> Option<String> {
    let prefix = format!("{flag}=");
    args.iter().enumerate().find_map(|(i, a)| {
        if a == flag {
            args.get(i + 1).cloned()
        } else {
            a.strip_prefix(&prefix).map(str::to_string)
        }
    })
}

/// The script names on the command line: every argument that isn't a `--flag` or a flag's value.
fn script_names(args: &[String]) -> Vec<String> {
    let mut names = Vec::new();
    let mut skip_next = false;
    for a in args {
        if skip_next {
            skip_next = false;
        } else if a == "--water-model"
            || a == "--floating-model"
            || a == "--first"
            || a == "--gravity"
            || a == "--gravity-sweep"
            || a == body_model_flag::FLAG
            || a == cargo_model_flag::FLAG
            || a == loose_rules_flag::FLAG
            || a == wind_flag::FLAG
            || a == "--jobs"
        {
            skip_next = true; // its value follows
        } else if !a.starts_with("--") {
            names.push(a.clone());
        }
    }
    names
}

/// The steps the command line puts before every script's own: `--water-model spike0` (or `spike1`, the default),
/// `--floating-model spike0` (or `spike1`, the default; Spike 1 M3) and every `--first '<step>'`, in the order given.
/// The model switches go first, so a `--first` step already sees them.
fn first_steps(args: &[String]) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    for (i, a) in args.iter().enumerate() {
        if a == "--first" {
            let text = args
                .get(i + 1)
                .ok_or("--first needs a step, e.g. 'Wait(1)'")?;
            let step: Step =
                ron::from_str(text).map_err(|e| format!("--first {text:?} isn't a step: {e}"))?;
            steps.push(step);
        }
    }
    if let Some(step) = body_model_flag::body_model_step(args)? {
        steps.insert(0, step); // plan G-0045: the body model goes before any `--first` too
    }
    if let Some(step) = cargo_model_flag::cargo_model_step(args)? {
        steps.insert(0, step); // plan G-0056: the cargo model goes before any `--first` too
    }
    // I-0161 run 2: the loose rules back to today, before any `--first` too (in the order the slices added them).
    for (k, step) in loose_rules_flag::loose_rules_steps(args)?
        .into_iter()
        .enumerate()
    {
        steps.insert(k, step);
    }
    if let Some(step) = wind_flag::wind_step(args)? {
        steps.insert(0, step); // Spike 1 M4: and so does the wind
    }
    if let Some(model) = floating_model(args)? {
        steps.insert(
            0,
            Step::Debug(DebugCmd::Floating(FloatingCmd::Model(model))),
        );
    }
    let Some(i) = args.iter().position(|a| a == "--water-model") else {
        return Ok(steps);
    };
    let model = match args.get(i + 1).map(String::as_str) {
        Some("spike0") => WaterModel::Spike0,
        Some("spike1") => WaterModel::Spike1,
        other => {
            return Err(format!(
                "--water-model needs spike0 or spike1, not {other:?}"
            ));
        }
    };
    steps.insert(0, Step::Debug(DebugCmd::Water(WaterCmd::Model(model))));
    Ok(steps)
}

/// The model `--floating-model <name>` asks for (Spike 1 M3, A5), if the flag is there. The names are
/// `FloatingModel::name`'s (`spike1`, `spike0`).
fn floating_model(args: &[String]) -> Result<Option<FloatingModel>, String> {
    let Some(i) = args.iter().position(|a| a == "--floating-model") else {
        return Ok(None);
    };
    let name = args.get(i + 1).map(String::as_str);
    match name.and_then(FloatingModel::from_name) {
        Some(m) => Ok(Some(m)),
        None => Err(format!(
            "--floating-model needs spike0 or spike1, not {name:?}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(text: &str) -> Vec<String> {
        text.split(' ').map(String::from).collect()
    }

    /// `--floating-model spike0` puts the model switch before every script's first step (ahead of any `--first`),
    /// its value isn't taken for a script name, and a wrong name is refused.
    #[test]
    fn the_floating_model_flag_goes_before_every_script() {
        let a = args("--all --first Wait(1) --floating-model spike0");
        let steps = first_steps(&a).unwrap();
        let switch = Step::Debug(DebugCmd::Floating(FloatingCmd::Model(
            FloatingModel::Spike0,
        )));
        assert_eq!(format!("{:?}", steps[0]), format!("{switch:?}"));
        assert_eq!(steps.len(), 2);
        assert!(script_names(&a).is_empty(), "spike0 isn't a script");
        assert!(first_steps(&args("--floating-model spike9")).is_err());
        assert!(first_steps(&args("--floating-model")).is_err());
        assert_eq!(
            first_steps(&args("dig-hole")).unwrap().len(),
            0,
            "no flag, no steps"
        );
    }
}
