//! # Filling a report from a session (report key, plan G-0026 step 4)
//!
//! **What it's for.** The game (F9, auto-reports), the harness's `FileReport` step and the tests all make a report the
//! same way, through [`write_report`]:
//!
//! ```text
//!  session + gameplay log + detector events + a Request (who asked, their words, the build…)
//!     ──► report_text: report.md's words (where and when, the last 30 events, every suspicious event)
//!     ──► new_folder ──► attachments: start.sav|start.txt, inputs.rec, flight-log.ron, end.sav, settings.ron, tuning.ron
//!     ──► before_md (the window writes shot.png here) ──► report.md last (it lists the files with their sizes)
//! ```
//!
//! **The end save changes the world a little** (⚠ `dev.report_end_save`): saving lands every flying particle at that
//! moment. That's why report.md's numbers are read BEFORE it, and why the recorder notes the save as an event, so a
//! replay of the recording still matches tick for tick.

use super::{EVENTS_LISTED, ReportSource, ReportText, ReportTime};
use crate::detectors::Suspicion;
use crate::flight_log::FlightLog;
use crate::recorder::StartPoint;
use crate::session::{SaveOptions, Session};
use std::path::{Path, PathBuf};

/// What the caller adds to what the session knows.
pub struct Request<'a> {
    pub source: ReportSource,
    /// Hearty's sentence, the detector's message or the panic message.
    pub words: String,
    /// The detector's name (auto) and the area guess; empty for F9.
    pub trigger: String,
    pub area: String,
    /// The build (`found_in:`), also written into the recording.
    pub found_in: String,
    /// Write `end.sav` (⚠ lands flying particles).
    pub end_save: bool,
    /// The window's settings file's text, copied as `settings.ron` (None: no copy, e.g. the headless harness). Fix
    /// run 5: private lines (the join address, paths on this PC) are left out of the copy (`report/redact.rs`).
    pub settings_ron: Option<String>,
    /// `flight-log.ron` the old, long way (`dev.report_log_layout` = pretty: every field on its own line, about twice
    /// the size) instead of one row a line (fix run 5's default).
    pub pretty_log: bool,
    /// Lines the window knows and the session doesn't (zoom, look preset, the build's profile).
    pub extra_where: Vec<String>,
    pub log: &'a FlightLog,
    pub suspicions: &'a [Suspicion],
    /// `YYYY-MM-DD` for `created:`.
    pub created: String,
}

/// Write a whole report into a new folder under `base` and return the folder. `project_root`: report.md names the
/// folder relative to it in its Replay line. `before_md` runs after the attachments and before report.md (the window
/// writes `shot.png` there, so report.md lists it); if it fails, report.md says why instead of losing the report.
///
/// Fix run 5: if anything else fails half-way (a full disk, a locked file), the half-written folder is deleted
/// again ([`super::discard_folder`]) and the error says what failed, so the issues folder never holds a report
/// folder without its `report.md`.
pub fn write_report(
    base: &Path,
    time: &ReportTime,
    s: &mut Session,
    r: &Request,
    project_root: Option<&Path>,
    before_md: &mut dyn FnMut(&Path) -> Result<(), String>,
) -> Result<PathBuf, String> {
    let mut text = report_text(s, r); // before the end save: it lands particles
    let folder = super::new_folder(base, time, r.source)?;
    let (files, notes) = attachments(s, r);
    text.notes.extend(notes);
    let filled = super::write_files(&folder, &files).and_then(|()| {
        if let Err(e) = before_md(&folder) {
            text.notes.push(format!("**No screenshot:** {e}"));
        }
        let shown = shown_path(&folder, project_root);
        super::write_report_md(&folder, &text, &shown)
    });
    match filled {
        Ok(_) => Ok(folder),
        Err(e) => Err(match super::discard_folder(&folder) {
            Ok(()) => format!("{e} (the half-written report folder was removed)"),
            Err(also) => format!("{e}; {also}"),
        }),
    }
}

/// How report.md names the folder: relative to the project folder (where `cargo run` runs) when it's inside it.
fn shown_path(folder: &Path, project_root: Option<&Path>) -> String {
    let rel = project_root.and_then(|root| folder.strip_prefix(root).ok());
    rel.unwrap_or(folder).to_string_lossy().replace('\\', "/")
}

/// report.md's words from the session now (see [`ReportText`]).
pub fn report_text(s: &Session, r: &Request) -> ReportText {
    let line = |tick: u64, what: &str| format!("tick {tick}: {what}");
    let events = r.log.events();
    let skip = events.len().saturating_sub(EVENTS_LISTED);
    ReportText {
        source: r.source,
        words: r.words.clone(),
        trigger: r.trigger.clone(),
        area: r.area.clone(),
        found_in: r.found_in.clone(),
        scenario: s.scenario_name.clone(),
        tick: s.tick_count(),
        created: r.created.clone(),
        where_lines: where_lines(s, &r.extra_where, r.log),
        events: events
            .iter()
            .skip(skip)
            .map(|e| line(e.tick, &e.what))
            .collect(),
        suspicions: r.suspicions.iter().map(|e| line(e.tick, &e.text)).collect(),
        notes: Vec::new(),
        gravity: gravity_at_player(s).label(), // gravity everywhere (S0): into the summary line
    }
}

/// Gravity everywhere (S0): the gravity at our player, from the one source (`sa_server` `gravity_here.rs`).
fn gravity_at_player(s: &Session) -> sa_server::GravityHere {
    let me = s.me();
    s.tuning().gravity_here(me.x, me.y)
}

/// The "Where and when" gravity line: "gravity: 0.16 g (Moon) at the player (the planet: 0.16 g (Moon))". The two
/// differ only above the hold height, where gravity fades.
fn gravity_line(s: &Session) -> String {
    format!(
        "gravity: {} at the player (the planet: {})",
        gravity_at_player(s).label(),
        s.tuning().gravity_planet().label()
    )
}

/// "Where and when": the scenario, the tick, and what the player was doing; and (run 5b) where the server's ticks
/// spent their time lately, so a stutter report explains itself.
fn where_lines(s: &Session, extra: &[String], log: &FlightLog) -> Vec<String> {
    let me = s.me();
    let view = s.player_view().unwrap_or_default();
    let mut lines = vec![
        format!(
            "scenario: {} ({}), seed {}",
            s.scenario_name, s.scenario.title, s.scenario.seed
        ),
        format!("tick: {}", s.tick_count()),
        format!(
            "player: x {:.1}, y {:.1}, vx {:.1}, vy {:.1} px/s, on the ground: {}, facing {}",
            me.x, me.y, me.vx, me.vy, me.on_ground, me.facing
        ),
        format!(
            "riding: {:?}, aboard (ship, u, v): {:?}",
            me.riding, me.aboard
        ),
        format!(
            "water: {} of 22 rows wet, swimming: {}",
            view.wet_rows, view.swimming
        ),
        s.background_report_line((me.x, me.y)), // background walls (G-0039): back walls near the player
        s.crumbs_report_line(),                 // part B: crumbs dropped and collected, by material
        gravity_line(s),                        // gravity everywhere (S0)
        s.bodies_report_line(), // plan G-0045 slice 5: rooms by shape, aboard a non-ship, dug bodies
        s.cargo_report_line(),  // plan G-0056 slice 1: grains lying in rooms
        s.wind_line(),          // Spike 1 M4: the wind at the player and the weather
    ];
    lines.extend(extra.iter().cloned());
    if let Some(line) = log.tick_cost_line() {
        lines.push(line); // run 5b: "server ticks (last 10 s): p50 … / p99 … ms; the slowest: sim …, water …"
    }
    lines
}

/// The attachments (name, bytes), and notes for report.md about any that couldn't be made.
fn attachments(s: &mut Session, r: &Request) -> (Vec<(String, Vec<u8>)>, Vec<String>) {
    let mut files = Vec::new();
    let mut notes = Vec::new();
    match s.start_point().map(|st| st.point.clone()) {
        Some(StartPoint::Save { bytes, .. }) => files.push(("start.sav".into(), bytes)),
        Some(StartPoint::Scenario { name, .. }) => {
            files.push(("start.txt".into(), start_txt(&name, s).into_bytes()))
        }
        None => notes.push("**No start point:** nothing had been loaded.".into()),
    }
    match s.recording() {
        Some(mut rec) => {
            rec.build = r.found_in.clone();
            files.push(("inputs.rec".into(), rec.to_bytes()));
        }
        None => notes.push(
            "**No recording (inputs.rec):** the recorder was off (`dev.recorder`), so this report can't be replayed; the gameplay log still says what happened.".into(),
        ),
    }
    files.push((
        "flight-log.ron".into(),
        r.log.to_ron_layout(r.pretty_log).into_bytes(),
    ));
    if r.end_save {
        let opts = SaveOptions {
            game_build: r.found_in.clone(),
            ..Default::default()
        };
        match s.save_file(&opts).map(|f| f.to_bytes()) {
            Some(Ok(bytes)) => files.push(("end.sav".into(), bytes)),
            Some(Err(e)) => notes.push(format!("**No end save:** {e}")),
            None => notes.push("**No end save:** a guest has no world of its own to save.".into()),
        }
    }
    if let Some(text) = &r.settings_ron {
        // Fix run 5: never the join address, nor any setting or line that points at a place on this PC.
        let copy = super::redact::settings_copy(text);
        files.push(("settings.ron".into(), copy.into_bytes()));
    }
    let pretty = ron::ser::PrettyConfig::default();
    let tuning = ron::ser::to_string_pretty(s.tuning(), pretty).unwrap_or_default();
    files.push(("tuning.ron".into(), tuning.into_bytes()));
    (files, notes)
}

/// `start.txt`: the session began from a scenario, not a save (inputs.rec holds the scenario's whole text too).
fn start_txt(name: &str, s: &Session) -> String {
    format!(
        "scenario: {name}\nseed: {}\n\nThis session started from the scenario (a fresh world), not from a save.\n\
         inputs.rec holds the scenario's whole text as it was, so a replay doesn't depend on scenarios/ today.\n",
        s.scenario.seed
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flight_log::{FlightLogSettings, facts};
    use crate::recorder::RecorderSettings;
    use sa_net::PlayerInput;

    /// A session on `scenario` with the recorder on, played for `ticks` with the log watching.
    fn played(scenario: &str, ticks: u64) -> (Session, FlightLog) {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let (mut s, _) = Session::start(dir, scenario);
        s.set_recorder(Some(RecorderSettings::default())).unwrap();
        let mut log = FlightLog::new(FlightLogSettings::default());
        for t in 0..ticks {
            s.step(PlayerInput {
                move_x: (t < 30) as i8,
                ..Default::default()
            });
            log.observe(&s, &facts(&s), None);
        }
        (s, log)
    }

    /// The writer into a temp folder: frontmatter parses with exactly the contract's keys, every listed file exists,
    /// links are relative, and the recording in it reads back.
    #[test]
    fn a_report_folder_follows_the_issues_contract() {
        let (mut s, log) = played("default", 90);
        let base =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/agent/tmp/report-gather");
        // A folder of its own per run: the test renames its report, and an old run's rename must not collide.
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let base = base.join(format!("{}-{run}", std::process::id()));
        let time = ReportTime {
            year: 2026,
            month: 12,
            day: 20,
            hour: 18,
            minute: 45,
            second: 1,
        };
        let r = Request {
            source: ReportSource::F9,
            words: "The \"floor\" let me fall right through, near the boat".into(),
            trigger: String::new(),
            area: String::new(),
            found_in: "abc1234 (exe 2026-12-20 18:02)".into(),
            end_save: true,
            settings_ron: Some(
                "{\n    \"net.address\": Choice(\"192.168.1.20\"),\n    \"look.snap\": Choice(\"all\"),\n}\n".into(),
            ),
            pretty_log: false,
            extra_where: vec!["zoom: 3.00".into()],
            log: &log,
            suspicions: &[],
            created: time.date(),
        };
        let mut wrote_shot = false;
        let folder = write_report(&base, &time, &mut s, &r, None, &mut |f| {
            wrote_shot = std::fs::write(f.join("shot.png"), b"png").is_ok();
            Ok(())
        })
        .unwrap();
        assert!(wrote_shot);
        // Fix run 5: the join address never reaches the copy; the other settings do.
        let settings = std::fs::read_to_string(folder.join("settings.ron")).unwrap();
        assert!(!settings.contains("192.168"), "{settings}");
        assert!(settings.contains("look.snap"), "{settings}");
        // Fix run 5: the gameplay log is one row a line and still reads back as RON.
        let log_text = std::fs::read_to_string(folder.join("flight-log.ron")).unwrap();
        assert!(log_text.lines().count() > 90, "a line per tick at least");
        assert!(ron::from_str::<ron::Value>(&log_text).is_ok());
        let name = folder.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("2026-12-20-184501-f9"), "{name}");
        let md = std::fs::read_to_string(folder.join("report.md")).unwrap();
        let keys: Vec<&str> = md
            .lines()
            .skip(1)
            .take_while(|l| *l != "---")
            .map(|l| l.split(':').next().unwrap())
            .collect();
        assert_eq!(
            keys,
            [
                "type", "title", "status", "summary", "project", "source", "trigger", "severity",
                "area", "found_in", "scenario", "tick", "created"
            ]
        );
        assert!(
            md.contains("title: \"The \\\"floor\\\" let me fall right through, near the boat\""),
            "{md}"
        );
        assert!(
            md.contains("summary: \"F9 report from default at tick 90, gravity 1 g (Earth): The"),
            "{md}"
        );
        // Gravity everywhere (S0): "Where and when" says the gravity at the player and the planet's.
        assert!(
            md.contains("- gravity: 1 g (Earth) at the player (the planet: 1 g (Earth))"),
            "{md}"
        );
        // Plan G-0045 slice 5: and the "one kind of body" line (the default scenario: no bodies with rooms).
        assert!(
            md.contains(
                "- bodies (rules by shape): 0 with rooms (0 ships, 0 by shape), 0 px room water"
            ),
            "{md}"
        );
        assert!(
            md.contains("aboard: nothing; room finder since the start:"),
            "{md}"
        );
        for f in [
            "start.txt",
            "inputs.rec",
            "flight-log.ron",
            "end.sav",
            "shot.png",
            "settings.ron",
            "tuning.ron",
        ] {
            assert!(folder.join(f).is_file(), "{f} missing");
            assert!(
                md.contains(&format!("[{f}]({f})")),
                "{f} not linked relatively"
            );
        }
        let rec = crate::recorder::Recording::from_bytes(
            &std::fs::read(folder.join("inputs.rec")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            (rec.ticks, rec.build.as_str()),
            (90, "abc1234 (exe 2026-12-20 18:02)")
        );
        let line = super::super::check::check_folder(&folder).unwrap();
        assert!(line.contains("shot.png"), "{line}");
        // Renamed as the adopter does: replay still finds the recording by its name.
        let renamed = base.join(format!("E-0042-files-{}", name));
        std::fs::rename(&folder, &renamed).unwrap();
        assert_eq!(crate::replay::Replay::read(&renamed).unwrap().ticks, 90);
    }

    /// Fix run 5: a write that fails half-way leaves no folder behind and says why; a failed screenshot alone only
    /// costs the screenshot (report.md says so).
    #[test]
    fn a_failed_write_leaves_no_half_folder() {
        let (mut s, log) = played("default", 10);
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/agent/tmp/report-fails")
            .join(format!("{}-{run}", std::process::id()));
        let time = ReportTime::from_unix_utc(1_797_763_501);
        let r = Request {
            source: ReportSource::Auto,
            words: "x".into(),
            trigger: String::new(),
            area: String::new(),
            found_in: "abc".into(),
            end_save: false,
            settings_ron: None,
            pretty_log: false,
            extra_where: Vec::new(),
            log: &log,
            suspicions: &[],
            created: time.date(),
        };
        // A folder named report.md in the way: report.md can't be written, so the whole report fails.
        let e = write_report(&base, &time, &mut s, &r, None, &mut |f| {
            std::fs::create_dir(f.join("report.md")).map_err(|e| e.to_string())
        })
        .unwrap_err();
        assert!(e.contains("can't write report.md"), "{e}");
        assert!(e.contains("removed"), "{e}");
        let left: Vec<_> = std::fs::read_dir(&base).unwrap().flatten().collect();
        assert!(left.is_empty(), "no half-made folder: {left:?}");
        // A screenshot that fails is noted, and the report is kept.
        let folder = write_report(&base, &time, &mut s, &r, None, &mut |_| {
            Err("disk full".into())
        })
        .unwrap();
        let md = std::fs::read_to_string(folder.join("report.md")).unwrap();
        assert!(md.contains("**No screenshot:** disk full"), "{md}");
    }

    /// Measures fix run 5's gameplay-log layouts on 60 s of play (run by hand with --ignored): the old pretty layout
    /// against one row a line. Prints both sizes.
    #[test]
    #[ignore]
    fn measure_log_layouts() {
        let (_, log) = played("float-boat", 3600);
        let (pretty, rows) = (log.to_ron_layout(true), log.to_ron_layout(false));
        println!(
            "flight-log.ron for 60 s of float-boat: pretty {} B ({} lines), rows {} B ({} lines)",
            pretty.len(),
            pretty.lines().count(),
            rows.len(),
            rows.lines().count()
        );
        assert!(rows.len() < pretty.len());
    }
}
