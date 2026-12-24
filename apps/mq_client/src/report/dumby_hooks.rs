//! # The report key's Dumby hooks: the sandbox folder, Dumby's report button, what the text view reads
//!
//! **What it's for.** A window started with `--dumby` (the sandboxed tester, `bench/dumby/`) uses the game's real
//! report path (F9's folder: screenshot, `inputs.rec`, gameplay log, saves), with three differences kept here so
//! `report.rs` only gains a few one-line calls:
//! - **where** ([`base`]): always the sandbox, `target/dumby/reports/<date>/` (`crate::dumby::sandbox`), never the
//!   project's `notes/issues/incoming/`; checked again before every write ([`before_write`]) together with the
//!   night's size cap and the "dumby: …" line that says who was driving;
//! - **the button** ([`ReportKey::dumby_press`]): Dumby asks for a report with a sentence; it's written after this
//!   frame's draw (so the picture shows the world, not a box), as F9 + typing + Enter would;
//! - **reading** ([`ReportKey::recent_events`], [`ReportKey::last_suspicion`]): the text view shows the last gameplay
//!   log events and the last detector warning, and the "Dumby stuck" detector feeds in through
//!   [`ReportKey::dumby_suspicion`].
//!
//! A window without `--dumby` never reaches any of this: `crate::dumby::on()` is false and every hook returns at once.

use super::ReportKey;
use crate::dumby::sandbox;
use macroquad::prelude::*;
use sa_client::detectors::Suspicion;
use sa_client::report::ReportSource;
use sa_client::session::Session;
use sa_settings::Settings;
use std::path::{Path, PathBuf};

/// Dumby's report button: a press waiting for the draw, and the answer for the window's reply.
#[derive(Debug, Default)]
pub struct DumbyReports {
    press: Option<String>,
    result: Option<Result<String, String>>,
}

/// Where reports go: the sandbox when this is a Dumby window (`None` with `dev.dumby_reports` = off), else what the
/// normal rules (`normal`) say.
pub fn base(settings: &Settings, normal: impl FnOnce() -> Option<PathBuf>) -> Option<PathBuf> {
    if !crate::dumby::on() {
        return normal();
    }
    let date =
        crate::dumby::night_from_args().unwrap_or_else(|| crate::report_crash::local_now().date());
    let folder = sandbox::night_folder(settings.choice("dev.dumby_reports"), &date)?;
    // The rule's own promise, checked: a Dumby report folder is always inside target/dumby/.
    sandbox::inside_sandbox(&folder).then_some(folder)
}

/// Before any report is written: in a Dumby window, refuse a folder outside the sandbox and a night over the size
/// cap, and add the "dumby: <who drives>" line to the report's "Where and when".
pub fn before_write(
    base: &Path,
    settings: &Settings,
    extra: &mut Vec<String>,
) -> Result<(), String> {
    if !crate::dumby::on() {
        return Ok(());
    }
    if !sandbox::inside_sandbox(base) {
        return Err(format!(
            "a Dumby report must stay in {} (not {})",
            sandbox::SANDBOX_ROOT,
            base.display()
        ));
    }
    let used = sandbox::check_cap(base, settings.int("dev.dumby_report_cap_mb"))?;
    extra.push(format!(
        "dumby: {} (night folder {used:.1} MB)",
        crate::dumby::label()
    ));
    Ok(())
}

impl ReportKey {
    /// Dumby pressed its report button with `words`: written after this frame's draw. The answer comes back
    /// through [`ReportKey::dumby_take_result`].
    pub fn dumby_press(&mut self, words: String) {
        self.dumby.press = Some(words);
    }

    /// The last press's answer once it's written: Ok(folder name) or Err(why not).
    pub fn dumby_take_result(&mut self) -> Option<Result<String, String>> {
        self.dumby.result.take()
    }

    /// The last `n` gameplay-log events, oldest first, as "tick 120: landed at 52 px/s".
    pub fn recent_events(&self, n: usize) -> Vec<String> {
        let events = self.log.events();
        let skip = events.len().saturating_sub(n);
        events
            .iter()
            .skip(skip)
            .map(|e| format!("tick {}: {}", e.tick, e.what))
            .collect()
    }

    /// The newest detector warning, as "tick 120: <text>".
    pub fn last_suspicion(&self) -> Option<String> {
        let e = self.detectors.events.last()?;
        Some(format!("tick {}: {}", e.tick, e.text))
    }

    /// A Dumby window's own detector (Dumby stuck) fired: into the log and the detector list, and an auto-report
    /// after this frame's draw (cooldown and maximum as for every detector).
    pub fn dumby_suspicion(&mut self, e: Suspicion) {
        if !self.watching {
            return;
        }
        self.log.note(e.tick, format!("suspicious: {}", e.text));
        self.detectors.events.push(e.clone());
        if self.pending_auto.is_none() && self.auto.allowed(get_time()) {
            self.pending_auto = Some((e, false));
        }
    }

    /// After the draw: write Dumby's pending press as an F9 report (picture of this frame, no box), and keep the
    /// answer for the reply. Also says so on screen and in the gameplay log.
    pub(super) fn dumby_after_draw(
        &mut self,
        session: &mut Session,
        settings: &Settings,
        extra: &[String],
    ) {
        let Some(words) = self.dumby.press.take() else {
            return;
        };
        let shot = settings.bool("dev.report_screenshot").then(get_screen_data);
        let req = (ReportSource::F9, words, String::new(), String::new());
        let result = self
            .write(session, settings, req, shot, extra.to_vec())
            .map(|folder| super::folder_name(&folder));
        let tick = session.tick_count();
        match &result {
            Ok(name) => {
                self.log.note(tick, format!("dumby report saved: {name}"));
                self.say(format!("Dumby's report saved: {name}"), GREEN, 4.0);
            }
            Err(e) => {
                self.note_failure(tick, "Dumby's report", e);
                self.say(format!("Dumby's report failed: {e}"), RED, 8.0);
            }
        }
        self.dumby.result = Some(result);
    }
}
