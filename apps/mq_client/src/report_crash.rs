//! # The PC's clock for report names, and the crash report (report key run 2, plan G-0026 step 4)
//!
//! **Local time.** Report folders are named by the time on Hearty's PC (`2026-12-20-184501-f9`). Rust's standard
//! library only knows UTC, and the project adds no crates, so on Windows we ask Windows itself (`GetLocalTime` in
//! kernel32, which every Windows program already loads). Elsewhere the name is in UTC.
//!
//! **Crash reports.** [`install_crash_hook`] wraps Rust's panic hook: when the game panics, it writes a `crash` report
//! (the panic message, where, a backtrace, the last scenario and tick it knew) into the same report folder, then
//! calls the previous hook (which prints the panic as before). Best effort: no screenshot, no end save, no recording
//! (the session may be half-changed mid-tick).
//!
//! Fix run 5 made it sturdier:
//! - the hook itself can't panic into an abort: the folder is written on a short-lived helper thread (see
//!   [`install_crash_hook`] for why `catch_unwind` can't do this inside a hook);
//! - at most `dev.crash_report_max` (3) crash reports a run, written or failed;
//! - the home folder (`C:\Users\<name>`) becomes `~` in the panic text and the backtrace;
//! - a report that fails half-way is removed again, so no folder without `report.md` is left behind.

use sa_client::report::{ReportSource, ReportText, ReportTime, redact};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// The PC's local time now (UTC where the platform's clock isn't asked).
pub fn local_now() -> ReportTime {
    local_clock().unwrap_or_else(|| ReportTime::from_unix_utc(unix_now()))
}

/// Seconds since 1970 (UTC) now.
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Windows' own local time.
#[cfg(windows)]
fn local_clock() -> Option<ReportTime> {
    /// Windows' SYSTEMTIME: eight 16-bit numbers.
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        millis: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(out: *mut SystemTime);
    }
    let mut st = SystemTime::default();
    // SAFETY: GetLocalTime only fills in the struct we hand it (16 bytes, laid out as Windows' SYSTEMTIME by
    // `repr(C)`); it has no failure case and keeps no pointer.
    unsafe { GetLocalTime(&mut st) };
    (st.year > 0).then_some(ReportTime {
        year: st.year as i32,
        month: st.month as u8,
        day: st.day as u8,
        hour: st.hour as u8,
        minute: st.minute as u8,
        second: st.second as u8,
    })
}

#[cfg(not(windows))]
fn local_clock() -> Option<ReportTime> {
    None
}

/// The PC's offset from UTC in seconds (local now minus UTC now, rounded to 15 minutes), for showing other times
/// (the program file's date) in local time too.
pub fn local_offset_s() -> i64 {
    let local = local_now();
    let utc = unix_now() as i64;
    let diff = unix_from(&local) - utc;
    (diff as f64 / 900.0).round() as i64 * 900
}

/// Seconds since 1970 for a calendar time read as UTC (Hinnant's `days_from_civil`, public domain).
fn unix_from(t: &ReportTime) -> i64 {
    let (m, d) = (t.month as i64, t.day as i64);
    let y = t.year as i64 - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    days * 86_400 + t.hour as i64 * 3600 + t.minute as i64 * 60 + t.second as i64
}

/// What the crash hook knows about the game (updated every frame; cheap).
#[derive(Clone, Debug, Default)]
pub struct CrashContext {
    /// Where reports go (None: reports are off, so no crash report either).
    pub base: Option<PathBuf>,
    pub project_root: PathBuf,
    pub found_in: String,
    pub scenario: String,
    pub tick: u64,
    /// Fix run 5: `dev.crash_report_max`, the most crash reports this run of the game writes.
    pub max: u32,
}

/// The latest context (the hook can't reach the game's variables).
static CRASH: Mutex<Option<CrashContext>> = Mutex::new(None);
/// Crash reports tried this run (written or failed), for `dev.crash_report_max`.
static CRASHES_TRIED: AtomicU32 = AtomicU32::new(0);
/// Set while a crash report is being written: a panic inside the writer itself must not try to write another.
static WRITING: AtomicBool = AtomicBool::new(false);

/// Update the context the crash hook would use.
pub fn set_crash_context(ctx: CrashContext) {
    // try_lock: never wait here; a frame missed is harmless.
    if let Ok(mut c) = CRASH.try_lock() {
        *c = Some(ctx);
    }
}

/// Wrap the panic hook (see the file header). Call once at start-up.
///
/// Fix run 5, WHY the writing happens on a helper thread: a panic INSIDE a panic hook can't be caught, not even by
/// `catch_unwind` (Rust aborts the whole program at once: "thread panicked while processing panic"), and the
/// original panic's message would be lost. So the hook itself only reads the panic's words and the backtrace, and
/// a short-lived helper thread writes the folder. If the helper panics, only the helper unwinds: the hook sees a
/// failed `join`, says so, and the original panic carries on to the previous hook as before.
pub fn install_crash_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        crash_report_for(info);
        previous(info);
    }));
}

/// The hook's own part: gather the words, then write the report on a helper thread (within the cap).
fn crash_report_for(info: &std::panic::PanicHookInfo) {
    // A panic in the helper thread runs this hook too: it mustn't write a report about the report.
    if WRITING.swap(true, Ordering::SeqCst) {
        return;
    }
    let ctx = CRASH.try_lock().ok().and_then(|c| c.clone());
    if let Some(ctx) = ctx.filter(|c| c.base.is_some()) {
        let msg = info.payload_as_str().unwrap_or("panic").to_string();
        let at = (info.location()).map_or(String::new(), |l| {
            format!(" (at {}:{})", l.file(), l.line())
        });
        let job = CrashJob {
            ctx,
            message: format!("{msg}{at}"),
            panic: info.to_string(),
            backtrace: std::backtrace::Backtrace::force_capture().to_string(),
        };
        let said = match write_on_helper(job, &CRASHES_TRIED) {
            Ok(folder) => format!("crash report saved: {}", folder.display()),
            Err(e) => format!("couldn't save a crash report: {e}"),
        };
        // Not eprintln!: it panics if stderr can't be written (a window with no console), and that would abort.
        let _ = writeln!(std::io::stderr(), "{said}");
    }
    WRITING.store(false, Ordering::SeqCst);
}

/// Everything a crash report needs, gathered on the panicking thread (the backtrace must be ITS stack).
struct CrashJob {
    ctx: CrashContext,
    message: String,
    panic: String,
    backtrace: String,
}

/// Take a slot under the cap (`tried` counts every try, written or failed), then write the report on a helper thread
/// and wait for it. Never panics: a panic in the helper comes back as an `Err`.
fn write_on_helper(job: CrashJob, tried: &AtomicU32) -> Result<PathBuf, String> {
    if tried.fetch_add(1, Ordering::SeqCst) >= job.ctx.max {
        return Err(format!(
            "this run already tried {} crash report(s) (dev.crash_report_max)",
            job.ctx.max
        ));
    }
    let helper = std::thread::Builder::new()
        .name("crash-report".into())
        .spawn(move || write_crash_report(&job));
    match helper.map(|h| h.join()) {
        Ok(Ok(written)) => written,
        Ok(Err(_)) => Err("the crash report writer itself crashed".into()),
        Err(e) => Err(format!("couldn't start the crash report writer: {e}")),
    }
}

/// Write a crash report: report.md only, with the panic (the panic's own words and where) and a backtrace, the home
/// folder taken out of both (fix run 5). A report that fails half-way is removed again.
fn write_crash_report(job: &CrashJob) -> Result<PathBuf, String> {
    let ctx = &job.ctx;
    let base = ctx.base.as_ref().ok_or("reports are off")?;
    let home = redact::home_dir();
    let private = |text: &str| redact::strip_home(text, home.as_deref());
    let time = local_now();
    let folder = sa_client::report::new_folder(base, &time, ReportSource::Crash)?;
    let text = ReportText {
        source: ReportSource::Crash,
        words: private(&job.message),
        trigger: String::new(),
        area: String::new(),
        found_in: ctx.found_in.clone(),
        scenario: ctx.scenario.clone(),
        tick: ctx.tick,
        created: time.date(),
        where_lines: vec![
            format!("scenario: {}", ctx.scenario),
            format!("tick: {} (the last frame before the crash)", ctx.tick),
        ],
        events: Vec::new(),
        suspicions: Vec::new(),
        notes: vec![
            format!("## Panic\n```text\n{}\n```", private(&job.panic)),
            format!("## Backtrace\n```text\n{}\n```", private(&job.backtrace)),
            "No screenshot, end save or recording: a crash report is best effort (the world may be half-changed). The home folder is shown as ~.".into(),
        ],
        gravity: String::new(), // gravity everywhere (S0): not in the crash context (best effort)
    };
    let shown = folder.strip_prefix(&ctx.project_root).unwrap_or(&folder);
    let shown = private(&shown.to_string_lossy().replace('\\', "/"));
    match sa_client::report::write_report_md(&folder, &text, &shown) {
        Ok(_) => Ok(folder),
        Err(e) => {
            let _ = sa_client::report::discard_folder(&folder);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The calendar maths round-trips, and the local clock is within a day of UTC.
    #[test]
    fn local_time_is_sane() {
        let t = ReportTime::from_unix_utc(1_797_763_501);
        assert_eq!(unix_from(&t), 1_797_763_501);
        assert!(local_offset_s().abs() <= 14 * 3600);
        assert!(local_now().year >= 2024);
    }

    /// A temp folder of this test run's own under target/ (never notes/).
    fn temp(name: &str) -> PathBuf {
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/agent/tmp/crash")
            .join(format!("{name}-{}-{run}", std::process::id()))
    }

    fn job(base: PathBuf, max: u32, message: &str) -> CrashJob {
        CrashJob {
            ctx: CrashContext {
                base: Some(base),
                project_root: PathBuf::new(),
                found_in: "abc".into(),
                scenario: "default".into(),
                tick: 42,
                max,
            },
            message: message.into(),
            panic: "panicked at src/x.rs:1:2:\nboom".into(),
            backtrace: "0: main\n   at C:\\Users\\example\\x.rs:1".into(),
        }
    }

    /// A crash report lands in a temp folder with the panic in it.
    #[test]
    fn a_crash_report_is_written() {
        let folder = write_crash_report(&job(temp("one"), 3, "boom (at src/x.rs:1)")).unwrap();
        let md = std::fs::read_to_string(folder.join("report.md")).unwrap();
        assert!(md.contains("source: crash") && md.contains("## Backtrace"));
        assert!(
            md.contains("title: \"Crash: boom (at src/x.rs:1)\""),
            "{md}"
        );
    }

    /// Fix run 5: at most `max` crash reports, however many panics; a report folder that can't be made (the base is
    /// a file) is an error, not a panic, and still uses up its slot.
    #[test]
    fn crash_reports_keep_their_cap_and_never_panic() {
        let base = temp("cap");
        let tried = AtomicU32::new(0);
        for _ in 0..3 {
            let _ = write_on_helper(job(base.clone(), 2, "boom"), &tried);
        }
        let made = std::fs::read_dir(&base).unwrap().count();
        assert_eq!(made, 2, "the third panic writes nothing");
        let file = temp("a-file");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"x").unwrap();
        let tried = AtomicU32::new(0);
        let e = write_on_helper(job(file, 2, "boom"), &tried).unwrap_err();
        assert!(e.contains("can't make the report folder"), "{e}");
        assert_eq!(tried.load(Ordering::SeqCst), 1, "a failed write counts too");
    }

    /// Fix run 5: a writer that panics comes back as an error on the caller's thread (no abort, no unwinding here).
    #[test]
    fn a_panicking_writer_is_caught() {
        let helper = std::thread::Builder::new().spawn(|| -> Result<PathBuf, String> {
            panic!("the writer broke");
        });
        assert!(helper.unwrap().join().is_err());
    }

    /// Fix run 5: the home folder never reaches a crash report.
    #[test]
    fn the_home_folder_stays_out() {
        let home = redact::home_dir().unwrap_or_else(|| PathBuf::from("C:\\Users\\example"));
        let mut j = job(temp("home"), 3, "boom");
        j.backtrace = format!("0: main\n   at {}\\x.rs:1", home.display());
        let folder = write_crash_report(&j).unwrap();
        let md = std::fs::read_to_string(folder.join("report.md")).unwrap();
        assert!(!md.contains(&home.display().to_string()), "{md}");
        assert!(md.contains("~\\x.rs:1") || md.contains("~/x.rs:1"), "{md}");
    }
}
