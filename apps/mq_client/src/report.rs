//! # The report key in the game window: F9, auto-reports, the recorder (report key run 2, plan G-0026 step 4)
//!
//! **What it does.** With reports on (`dev.report_key`, see `sa_client`'s `report/policy.rs`):
//! - the game records from the moment a world loads (`dev.recorder` = since_load), so every report replays;
//! - after EVERY tick the detectors and the gameplay log look at the player (`Session::update_watched`);
//! - **F9** (`keys.report`) takes a picture of the screen as it is, then opens "What happened?" (`report_box.rs`); the
//!   world pauses while you type if you're playing alone (`dev.report_pause`); Enter writes the report folder,
//!   Esc cancels; "Report saved: <folder>" shows for 4 s;
//! - **a suspicious detector event** writes an auto-report by itself (cooldown 120 s, at most 5 a session) and says
//!   "Auto-report saved (<reason>): F9 within 10 s adds your words"; F9 within 10 s adds the sentence to THAT report;
//! - a crash writes a crash report (`report_crash.rs`).
//!
//! Fix run 5 (sturdier reports): a failed write counts toward the auto-report maximum and goes into the gameplay log;
//! the screenshot is kept smaller (`report_shot.rs`, `dev.report_shot_width`); the settings copy leaves out the join
//! address (`sa_client` `report/redact.rs`); a stutter that lasts makes an auto-report ([`ReportKey::frame_second`]).
//!
//! ```text
//!  frame: keys() ──► F9? open next ── typing? Enter/Esc
//!         update() ──► Session::update_watched ──► each tick: facts → log + detectors → maybe a pending auto-report
//!         (the world is drawn)
//!         after_draw() ──► screenshot for F9/auto ──► write the report (sa_client report::gather) ──► box + message
//! ```
//!
//! The writing itself is engine-free (`sa_client::report`), so the harness's `FileReport` step writes the very same
//! folder. In agent mode this file only draws what the script's `ReportBox`/`FileReport` steps ask for.

use crate::report_box::{self, BoxKey, TypedText};
use crate::report_crash::{self, CrashContext};
use crate::report_shot;
use macroquad::prelude::*;
use sa_client::build_info::BuildStamp;
use sa_client::detectors::{Detectors, Suspicion};
use sa_client::flight_log::{self, FlightLog};
use sa_client::frame_pacing::FrameSummary;
use sa_client::report::gather::{self, Request};
use sa_client::report::policy::{self, AutoReports, ReportKeyMode};
use sa_client::report::{ReportSource, append_words, redact};
use sa_client::session::Session;
use sa_net::PlayerInput;
use sa_settings::Settings;
use std::path::{Path, PathBuf};

mod dumby_hooks; // Dumby (bench/dumby): the sandbox folder, Dumby's report button, what its text view reads

/// How long the "Report saved" and "Auto-report saved" lines stay (s).
const SAVED_MESSAGE_S: f64 = 4.0;
const AUTO_MESSAGE_S: f64 = 10.0;

/// The box while it's open: what's typed, the picture taken when F9 was pressed, and the auto-report to add to.
struct Typing {
    text: TypedText,
    shot: Option<Image>,
    append: Option<(PathBuf, f64)>,
}

/// Everything the report key keeps between frames (see the file header).
pub struct ReportKey {
    /// Where reports go; None = reports off (the public build, `dev.report_key` off, or agent mode).
    base: Option<PathBuf>,
    project_root: PathBuf,
    settings_path: PathBuf,
    found_in: String,
    /// The detectors and the gameplay log run (off with `dev.recorder` = off).
    watching: bool,
    detectors: Detectors,
    log: FlightLog,
    auto: AutoReports,
    /// A suspicious event waiting to be written after this frame's draw (and whether the player was swimming).
    pending_auto: Option<(Suspicion, bool)>,
    open_requested: bool,
    save_requested: bool,
    typing: Option<Typing>,
    message: Option<(String, Color, f64)>,
    /// Agent mode: reports are off here (scripts use the harness's `FileReport`); F3 says so.
    agent: bool,
    /// Dumby (bench/dumby): its report button's press and answer (`report/dumby_hooks.rs`).
    dumby: dumby_hooks::DumbyReports,
    /// Fix run 12 (E-0069): built inside an agent's worktree copy: its name and `worktree <name>, branch <branch>`
    /// for the reports' "Where and when" and the "Report saved" line. None = the main checkout.
    worktree: Option<(String, String)>,
}

impl ReportKey {
    /// Read the settings, switch the recorder on (right after the load, as it must be) and install the crash hook.
    /// In agent mode reports are off (scripts use the harness's `FileReport` step instead).
    pub fn new(
        settings: &Settings,
        settings_path: &Path,
        project_root: &Path,
        stamp: &BuildStamp,
        session: &mut Session,
        agent: bool,
    ) -> ReportKey {
        let mode = ReportKeyMode::from_choice(settings.choice("dev.report_key"));
        let folder = settings.choice("dev.report_folder");
        // Dumby (bench/dumby): a `--dumby` window always writes into its sandbox under target/dumby/, never notes/.
        let base = dumby_hooks::base(settings, || {
            (!agent)
                .then(|| policy::report_base(mode, folder, project_root, Path::new("reports")))
                .flatten()
        });
        let recorder = settings.choice("dev.recorder");
        if base.is_some() && recorder == "since_load" {
            let rec = crate::dev_settings::recorder(settings);
            if let Err(e) = session.set_recorder(Some(rec)) {
                eprintln!("report key: the recorder couldn't start: {e}");
            }
        }
        let auto = AutoReports::new(
            settings.bool("dev.auto_report"),
            settings.int("dev.auto_report_cooldown_s") as f64,
            settings.int("dev.auto_report_max").max(0) as u32,
        )
        .with_append_s(crate::dev_settings::report_append_s(settings)); // fix run 3 (I-0144)
        if base.is_some() {
            report_crash::install_crash_hook();
        }
        ReportKey {
            watching: base.is_some() && recorder != "off",
            base,
            project_root: project_root.to_path_buf(),
            settings_path: settings_path.to_path_buf(),
            found_in: found_in(stamp),
            detectors: Detectors::new(crate::dev_settings::detectors(settings)),
            log: FlightLog::new(crate::dev_settings::flight_log(settings)),
            auto,
            pending_auto: None,
            open_requested: false,
            save_requested: false,
            typing: None,
            message: None,
            agent,
            dumby: Default::default(),
            worktree: (stamp.worktree.as_ref())
                .map(|(name, _)| name.clone())
                .zip(stamp.worktree_words()),
        }
    }

    /// Add a sentence to the gameplay log (fix run 4, E-0014: the window's "uneven frames" note), so the next report
    /// carries it.
    pub fn note(&mut self, tick: u64, what: String) {
        self.log.note(tick, what);
    }

    /// Is the "What happened?" box open (the game's own keys are off while it is)?
    pub fn typing(&self) -> bool {
        self.typing.is_some()
    }

    /// Should the world stand still now? (Typing, `dev.report_pause` on, and playing alone.)
    pub fn holds_world(&self, settings: &Settings, session: &Session) -> bool {
        self.typing() && settings.bool("dev.report_pause") && session.all_players().len() <= 1
    }

    /// This frame's keys: F9 asks for the box (opened after the draw, so the picture has no box in it); while it's
    /// open, typing, Enter and Esc.
    pub fn keys(&mut self, settings: &Settings) {
        // Gravity everywhere S3 (G-0049): F5 → Movement → "detectors follow gravity" works at once, not after a restart.
        self.detectors.settings.follow_gravity = settings.bool("dev.detectors_follow_gravity");
        let Some(t) = self.typing.as_mut() else {
            report_box::drain_typed();
            if self.base.is_some() && crate::input::pressed(settings, "keys.report") {
                self.open_requested = true;
            }
            return;
        };
        match t.text.frame(get_frame_time()) {
            BoxKey::Save => self.save_requested = true,
            BoxKey::Cancel => {
                self.typing = None;
                self.say("Report cancelled".into(), GRAY, 2.0);
            }
            BoxKey::Nothing => {}
        }
    }

    /// Run the frame's ticks (in place of `Session::update`), with the detectors and the log looking at each.
    pub fn update(&mut self, session: &mut Session, dt: f64, input: PlayerInput) {
        if !self.watching {
            session.update(dt, input);
            return;
        }
        let now = get_time();
        let (det, log, auto, pending) = (
            &mut self.detectors,
            &mut self.log,
            &self.auto,
            &mut self.pending_auto,
        );
        session.update_watched(dt, input, &mut |s, us| {
            // The detectors' settings (fix run 3: `dev.deck_sink_px`; 18: `dev.aboard_box_turned`) and the tick before
            // (fix run 22: what the feet came through).
            let f = flight_log::facts_after(s, &det.settings, det.last());
            log.observe(s, &f, Some(us));
            for e in det.observe(&f) {
                log.note(e.tick, format!("suspicious: {}", e.text));
                if pending.is_none() && auto.allowed(now) {
                    let swimming = s.player_view().is_some_and(|v| v.swimming);
                    *pending = Some((e, swimming));
                }
            }
        });
        for (tick, what) in session.take_log_notes() {
            self.log.note(tick, what);
        }
    }

    /// After the world is drawn: take the picture for F9 or an auto-report, write what's due, then draw the box and
    /// the message. `extra_where`: what the window knows (zoom, look). `agent_view`: in agent mode, the box text and
    /// saved folder a script's `ReportBox`/`FileReport` steps ask to show.
    pub fn after_draw(
        &mut self,
        session: &mut Session,
        settings: &Settings,
        extra_where: Vec<String>,
        agent_view: Option<(Option<String>, Option<String>)>,
    ) {
        if self.open_requested {
            self.open_box(settings);
        }
        if self.save_requested {
            self.save_f9(session, settings, extra_where.clone());
        }
        self.dumby_after_draw(session, settings, &extra_where); // Dumby's report button (nothing without --dumby)
        if self.typing.is_none()
            && let Some((e, swimming)) = self.pending_auto.take()
        {
            self.save_auto(session, settings, &e, swimming, extra_where);
        }
        self.draw(agent_view);
        report_crash::set_crash_context(CrashContext {
            base: self.base.clone(),
            project_root: self.project_root.clone(),
            found_in: self.found_in.clone(),
            scenario: session.scenario_name.clone(),
            tick: session.tick_count(),
            max: settings.int("dev.crash_report_max").max(0) as u32, // fix run 5
        });
    }

    /// F3's line: "Report: F9 · recorder 12 min, 1.4 MB · 0 suspicious".
    pub fn f3_line(&self, session: &Session, settings: &Settings) -> String {
        if self.base.is_none() {
            if self.agent {
                return "Report: off in agent mode (scripts use FileReport / ReportBox)".into();
            }
            return "Report: off (dev.report_key; auto = on only beside the project's notes/)"
                .into();
        }
        let rec = match session.recorder_size() {
            Some((ticks, bytes)) => {
                format!(
                    "recorder {} min, {:.1} MB",
                    ticks / 3600,
                    bytes as f64 / 1e6
                )
            }
            None => "recorder off".into(),
        };
        format!(
            "Report: {} · {rec} · {} suspicious",
            crate::input::label(settings, "keys.report"),
            self.detectors.events.len()
        )
    }

    /// Open the box: the picture first (this frame has no box in it yet).
    fn open_box(&mut self, settings: &Settings) {
        self.open_requested = false;
        let shot = settings.bool("dev.report_screenshot").then(get_screen_data);
        report_box::drain_typed();
        self.typing = Some(Typing {
            text: TypedText::default(),
            shot,
            append: self.auto.append_target(get_time()),
        });
    }

    /// Enter: write the F9 report, or add the words to the auto-report from the last 10 s.
    fn save_f9(&mut self, session: &mut Session, settings: &Settings, extra: Vec<String>) {
        self.save_requested = false;
        let Some(t) = self.typing.take() else {
            return;
        };
        let words = t.text.text.trim().to_string();
        if let Some((folder, ago)) = t.append {
            match append_words(&folder, &words, ago) {
                Ok(()) => self.say(
                    format!("Added your words to {}", folder_name(&folder)),
                    GREEN,
                    SAVED_MESSAGE_S,
                ),
                Err(e) => self.say(format!("Couldn't add your words: {e}"), RED, 8.0),
            }
            return;
        }
        let req = (ReportSource::F9, words, String::new(), String::new());
        match self.write(session, settings, req, t.shot, extra) {
            Ok(folder) => self.say(
                // Fix run 12 (E-0069): where it went, and which worktree copy when it isn't main.
                saved_message(
                    &folder,
                    &self.project_root,
                    self.worktree_name(),
                    redact::home_dir().as_deref(),
                ),
                GREEN,
                SAVED_MESSAGE_S,
            ),
            Err(e) => {
                self.note_failure(session.tick_count(), "F9 report", &e); // fix run 5
                self.say(format!("Report failed: {e}"), RED, 8.0);
            }
        }
    }

    /// A detector fired: write an auto-report (with a picture of this frame) and say so.
    fn save_auto(
        &mut self,
        session: &mut Session,
        settings: &Settings,
        e: &Suspicion,
        swimming: bool,
        extra: Vec<String>,
    ) {
        let now = get_time();
        if !self.auto.allowed(now) {
            return;
        }
        let shot = settings.bool("dev.report_screenshot").then(get_screen_data);
        let trigger = policy::trigger_name(&e.kind).to_string();
        let area = policy::area_guess(&e.kind, swimming).to_string();
        let req = (ReportSource::Auto, e.text.clone(), trigger, area);
        match self.write(session, settings, req, shot, extra) {
            Ok(folder) => {
                self.auto.note_saved(folder, now);
                let reason = policy::reason_words(&e.kind);
                let key = crate::input::label(settings, "keys.report");
                let within = self.auto.append_s; // fix run 3 (I-0144): `dev.report_append_s`
                let text = format!(
                    "Auto-report saved ({reason}): {key} within {within:.0} s adds your words"
                );
                self.say(text, YELLOW, AUTO_MESSAGE_S);
            }
            Err(err) => {
                // Fix run 5: a failed write counts toward the maximum and waits out the cooldown (no retry every
                // frame), and the gameplay log says so, so the next report that does get written shows it.
                self.auto.note_failed(now);
                self.note_failure(session.tick_count(), "auto-report", &err);
                self.say(format!("Auto-report failed: {err}"), RED, 8.0);
            }
        }
    }

    /// Fix run 5, detector #9: one second of frame numbers from the window. A stutter that lasts
    /// `dev.uneven_frames_report_s` seconds over `dev.uneven_frames_ms` becomes a suspicious event and, like any
    /// detector's, an auto-report after this frame's draw (cooldown and maximum as always). Fix run 10b (E-0048): the
    /// rule is `dev.uneven_frames_rule` (default: missed refreshes, not the frame-start spread).
    pub fn frame_second(&mut self, tick: u64, second: &FrameSummary, settings: &Settings) {
        if !self.watching {
            return;
        }
        let need = settings.int("dev.uneven_frames_report_s").max(0) as u32;
        let rule = crate::frame_pacing_view::uneven_rule(settings);
        let Some(e) = (self.detectors).frame_second_by(tick, second, rule, need) else {
            return;
        };
        self.log.note(e.tick, format!("suspicious: {}", e.text));
        if self.pending_auto.is_none() && self.auto.allowed(get_time()) {
            self.pending_auto = Some((e, false));
        }
    }

    /// Spike 1 M4 slice 4, detector #26: this window had to stand `resets` broken grass shoots up again. The first one
    /// becomes a suspicious event and an auto-report, like any detector's.
    pub fn grass_broke(&mut self, tick: u64, resets: u64) {
        if self.watching {
            let e = self.detectors.grass(tick, resets);
            self.looks_went_wrong(e);
        }
    }

    /// Spike 1 M4 slice 4c, detector #37: this window has drawn `drops` raindrops inside or under a ship or a piece.
    pub fn rain_inside(&mut self, tick: u64, drops: u64) {
        if self.watching {
            let e = self.detectors.rain_inside(tick, drops);
            self.looks_went_wrong(e);
        }
    }

    /// Something only this window can see fired: into the gameplay log, and an auto-report if one is allowed now.
    fn looks_went_wrong(&mut self, e: Option<sa_client::detectors::Suspicion>) {
        let Some(e) = e else {
            return;
        };
        self.log.note(e.tick, format!("suspicious: {}", e.text));
        if self.pending_auto.is_none() && self.auto.allowed(get_time()) {
            self.pending_auto = Some((e, false));
        }
    }

    /// Fix run 5: a report that couldn't be written goes into the gameplay log (home folder taken out), so the
    /// next report that IS written shows the failure.
    fn note_failure(&mut self, tick: u64, what: &str, err: &str) {
        let err = redact::strip_home(err, redact::home_dir().as_deref());
        self.log.note(tick, format!("{what} failed: {err}"));
    }

    /// Write one report folder (source, words, trigger, area) through `sa_client::report::gather`.
    fn write(
        &mut self,
        session: &mut Session,
        settings: &Settings,
        (source, words, trigger, area): (ReportSource, String, String, String),
        shot: Option<Image>,
        mut extra_where: Vec<String>,
    ) -> Result<PathBuf, String> {
        let base = self.base.clone().ok_or("reports are off")?;
        dumby_hooks::before_write(&base, settings, &mut extra_where)?; // Dumby: sandbox + night cap (else nothing)
        if let Some((_, words)) = &self.worktree {
            // Fix run 12 (E-0069): a report from an agent's worktree copy says so in "Where and when".
            extra_where.push(format!(
                "build: {words} (an agent's working copy, not main; this report was saved in that copy)"
            ));
        }
        let time = report_crash::local_now();
        let r = Request {
            source,
            words,
            trigger,
            area,
            found_in: self.found_in.clone(),
            end_save: settings.bool("dev.report_end_save"),
            // Fix run 5: `gather` leaves the join address and paths on this PC out of the copy (`report/redact.rs`).
            settings_ron: std::fs::read_to_string(&self.settings_path).ok(),
            pretty_log: settings.choice("dev.report_log_layout") == "pretty",
            extra_where,
            log: &self.log,
            suspicions: &self.detectors.events,
            created: time.date(),
        };
        // Fix run 5: the picture at most `dev.report_shot_width` wide, and an error (noted in report.md) instead of
        // macroquad's panic when it can't be written.
        let width = settings.int("dev.report_shot_width").max(0) as u32;
        let mut write_shot = |folder: &Path| match &shot {
            Some(img) => report_shot::write_shot(img, &folder.join("shot.png"), width),
            None => Ok(()),
        };
        let root = Some(self.project_root.as_path());
        let folder = gather::write_report(&base, &time, session, &r, root, &mut write_shot)?;
        println!("report saved: {}", folder.display());
        Ok(folder)
    }

    /// Show a message for `secs` seconds.
    fn say(&mut self, text: String, colour: Color, secs: f64) {
        self.message = Some((text, colour, get_time() + secs));
    }

    /// Fix run 12 (E-0069): the worktree copy's name, when this build came from one.
    fn worktree_name(&self) -> Option<&str> {
        self.worktree.as_ref().map(|(name, _)| name.as_str())
    }

    /// The box (or the agent script's box) and the message.
    fn draw(&self, agent_view: Option<(Option<String>, Option<String>)>) {
        let hint = "Enter saves the report · Esc cancels · an empty sentence is fine";
        if let Some(t) = &self.typing {
            let hint = match &t.append {
                Some((f, _)) => format!(
                    "Enter adds this to the auto-report {} · Esc cancels",
                    folder_name(f)
                ),
                None => hint.to_string(),
            };
            report_box::draw_box(&t.text.text, &hint);
        }
        if let Some((text, colour, until)) = &self.message
            && get_time() < *until
        {
            report_box::draw_message(text, *colour);
        }
        let Some((typed, saved)) = agent_view else {
            return;
        };
        if let Some(text) = typed {
            report_box::draw_box(&text, hint);
        }
        if let Some(folder) = saved {
            report_box::draw_message(&format!("Report saved: {folder}"), GREEN);
        }
    }
}

/// The folder's own name (what the messages show).
fn folder_name(folder: &Path) -> String {
    folder
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// Fix run 12 (E-0069): the "Report saved" line: the report folder's name and the folder it is in, relative to the
/// project folder when it's inside it (`notes/issues/incoming`), else as written (home folder shown as `~`). A build
/// from an agent's worktree copy (`worktree`: its name) says so, and that the gateway won't see it there: Hearty's
/// reports from such a build once sat unseen in the copy for an hour. `home`: the home folder to show as `~`.
fn saved_message(
    folder: &Path,
    project_root: &Path,
    worktree: Option<&str>,
    home: Option<&Path>,
) -> String {
    let parent = folder.parent().unwrap_or(Path::new(""));
    let place = match parent.strip_prefix(project_root) {
        Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
        Err(_) => redact::strip_home(&parent.to_string_lossy(), home),
    };
    let name = folder_name(folder);
    match worktree {
        None => format!("Report saved: {name} in {place}"),
        Some(wt) => format!(
            "Report saved: {name} in worktree {wt}'s {place} (an agent's copy: main's gateway won't see it)"
        ),
    }
}

/// `found_in:`: the commit, plus the program file's date in local time (`7675bef (exe 2026-12-20 18:02)`) and the
/// build profile (a play build and a dev build can differ). Fix run 9 (E-0054): a stale stamp says so, with the
/// commit HEAD moved to before the build (`d32cd5f (exe 2026-12-21 22:26, play, STALE STAMP: built after 235a55f)`).
/// Fix run 12 (E-0069): a build from an agent's worktree copy says which (`…, play, worktree dumby, branch fix-run-12)`).
fn found_in(stamp: &BuildStamp) -> String {
    let profile = if cfg!(debug_assertions) {
        "dev"
    } else {
        "play"
    };
    let mut profile = match &stamp.stale {
        Some(newer) => format!("{profile}, STALE STAMP: built after {newer}"),
        None => profile.to_string(),
    };
    if let Some(words) = stamp.worktree_words() {
        profile = format!("{profile}, {words}");
    }
    let exe = stamp
        .built
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    match exe {
        Some(d) => {
            let local = d.as_secs() as i64 + report_crash::local_offset_s();
            let t = sa_client::report::ReportTime::from_unix_utc(local.max(0) as u64);
            format!(
                "{} (exe {} {:02}:{:02}, {profile})",
                stamp.commit,
                t.date(),
                t.hour,
                t.minute
            )
        }
        None => format!("{} ({profile})", stamp.commit),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fix run 12 (E-0069): the "Report saved" line names the folder the report went into, and, for a build from an
    /// agent's worktree copy, which copy and that the gateway won't see it there.
    #[test]
    fn the_saved_line_names_the_folder_and_the_worktree() {
        // Forward slashes: they split paths on Windows AND Linux (GitHub's Linux check failed on backslashes).
        let home = Path::new("C:/Users/example");
        let main = Path::new("C:/Users/example/AGENTS/projects/stars-above");
        let folder = main.join("notes/issues/incoming/2026-12-22-145915-f9");
        assert_eq!(
            saved_message(&folder, main, None, Some(home)),
            "Report saved: 2026-12-22-145915-f9 in notes/issues/incoming"
        );
        let wt = Path::new("C:/Users/example/AGENTS/.worktrees/dumby/projects/stars-above");
        let folder = wt.join("notes/issues/incoming/2026-12-22-145915-f9");
        assert_eq!(
            saved_message(&folder, wt, Some("dumby"), Some(home)),
            "Report saved: 2026-12-22-145915-f9 in worktree dumby's notes/issues/incoming (an agent's copy: main's gateway won't see it)"
        );
        // Outside the project (the reports folder setting): the folder as written, home shown as `~`.
        let elsewhere = Path::new("C:/Users/example/Desktop/reports/2026-12-22-145915-f9");
        let line = saved_message(elsewhere, main, None, Some(home));
        assert!(line.contains("~/Desktop/reports"), "{line}");
        assert!(!line.contains("example"), "{line}");
    }

    /// Fix run 12 (E-0069): `found_in:` names the worktree and branch after the build profile; main's is unchanged.
    #[test]
    fn found_in_names_a_worktree_build() {
        let stamp = BuildStamp::new(
            "0123456789abcdef0123456789abcdef01234567",
            None,
            Path::new("/no/such/folder"),
        );
        let profile = if cfg!(debug_assertions) {
            "dev"
        } else {
            "play"
        };
        assert_eq!(found_in(&stamp), format!("0123456 ({profile})"));
        let stamp = stamp.with_worktree("dumby", "fix-run-12");
        assert_eq!(
            found_in(&stamp),
            format!("0123456 ({profile}, worktree dumby, branch fix-run-12)")
        );
    }
}
