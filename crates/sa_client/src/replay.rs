//! # Playing a recording back, tick for tick (report key, plan G-0026 step 2)
//!
//! **What it's for.** A recording (`recorder.rs`) holds the start, every message and event, and a check hash after
//! every tick. [`Replay`] makes a fresh session at the start ([`Session::at_recording_start`]), feeds it the same
//! events and messages in the same order, and after every tick compares its own check hash with the recorded one.
//! The first tick whose hash differs is named ([`ReplayResult::first_difference`]): that's where something reached
//! the server that the recorder didn't see (a missed hook), or where a different build plays differently.
//!
//! ```text
//!  Recording ──► Session::at_recording_start ──► for each item: event → replay_event · tick → replay_tick
//!                                                                         └─► check hash == recorded? (first miss)
//!  end: the server's full fingerprint == the recording's end check?
//! ```
//!
//! Used by the harness (`sa_harness --replay <folder>`, the `Replay("…")` step) and the agent window
//! (`mq_client --agent --replay <folder>`). Engine-free.

use crate::recorder::{Cursor, EndCheck, Recording, ReplayItem};
use crate::session::Session;
use std::path::{Path, PathBuf};

/// A recording file's name inside a recording folder (`--record`'s `target/agent/recordings/<script>/`).
pub const RECORDING_FILE: &str = "recording.rec";
/// A recording file's name inside a bug report's folder (the issues contract, `report.rs`).
pub const REPORT_RECORDING_FILE: &str = "inputs.rec";

/// A replay in progress (see the file header).
pub struct Replay {
    rec: Recording,
    cursor: Cursor,
    /// Where driftmail goes during the replay (its own folder; None: nowhere, with a warning if it was on).
    outbox: Option<PathBuf>,
    /// Ticks replayed so far, and the server tick after the first one whose hash differed.
    ticks: u64,
    first_difference: Option<u64>,
    /// Things worth knowing (a changed preset, driftmail with no outbox…).
    pub warnings: Vec<String>,
    /// Fix run 10c: the newest recorded view (zoom, free camera) the window hasn't taken yet ([`Replay::take_view`]).
    view: Option<crate::view_events::ViewEvent>,
}

/// What a replay found.
#[derive(Clone, Debug, PartialEq)]
pub struct ReplayResult {
    /// Ticks replayed and ticks in the recording.
    pub ticks: u64,
    pub recorded_ticks: u64,
    /// The server tick after which the check hashes first differed (None: every tick matched).
    pub first_difference: Option<u64>,
    /// The replay's end: the server's tick and full fingerprint; and the recording's own end check.
    pub end: EndCheck,
    pub recorded_end: Option<EndCheck>,
    pub warnings: Vec<String>,
}

impl ReplayResult {
    /// Did the replay give exactly the recorded run: every tick's hash, and the end fingerprint when the recording's
    /// end is at the same tick?
    pub fn exact(&self) -> bool {
        let end_ok = match self.recorded_end {
            Some(e) if e.tick == self.end.tick => e.fingerprint == self.end.fingerprint,
            _ => true,
        };
        self.first_difference.is_none() && self.ticks == self.recorded_ticks && end_ok
    }

    /// One line for logs and the harness's output.
    pub fn line(&self) -> String {
        let diff = match self.first_difference {
            None => "every tick's check hash equal".to_string(),
            Some(t) => format!("FIRST DIFFERENCE after server tick {t}"),
        };
        let end = match self.recorded_end {
            Some(e) if e.tick == self.end.tick => format!(
                "end fingerprint {:016x} {} recorded {:016x}",
                self.end.fingerprint,
                if e.fingerprint == self.end.fingerprint {
                    "="
                } else {
                    "≠"
                },
                e.fingerprint
            ),
            Some(e) => format!(
                "end at tick {} (recorded end at tick {})",
                self.end.tick, e.tick
            ),
            None => format!(
                "end fingerprint {:016x} (none recorded)",
                self.end.fingerprint
            ),
        };
        let warn = if self.warnings.is_empty() {
            String::new()
        } else {
            format!("; warnings: {}", self.warnings.join("; "))
        };
        format!(
            "replayed {} of {} ticks: {diff}; {end}{warn}",
            self.ticks, self.recorded_ticks
        )
    }
}

impl Replay {
    /// A replay of `rec`, and the session it plays in (at the recording's start). `outbox`: the replay's own driftmail
    /// folder. Refused (with the reason) if the recording can't replay: guests were connected, or its start can't be
    /// made again.
    pub fn start(
        scenario_dir: PathBuf,
        rec: Recording,
        outbox: Option<PathBuf>,
    ) -> Result<(Replay, Session), String> {
        if rec.guests {
            return Err(
                "recorded while guests were connected: their part isn't recorded, so it can't replay (G-0026 v1)"
                    .into(),
            );
        }
        let (session, warnings) = Session::at_recording_start(scenario_dir, &rec.start)?;
        let replay = Replay {
            cursor: rec.cursor(),
            rec,
            outbox,
            ticks: 0,
            first_difference: None,
            warnings,
            view: None,
        };
        Ok((replay, session))
    }

    /// Fix run 10c: the newest recorded view the replay has reached since the last call (the agent window applies it
    /// to its camera; headless replays ignore it). None if no view event came.
    pub fn take_view(&mut self) -> Option<crate::view_events::ViewEvent> {
        self.view.take()
    }

    /// Read a recording from `path`: a `.rec` file, or a folder holding one ([`find_recording`]): a report folder
    /// (also after it was renamed to `E-0042-files/`: the file is found by its name, never by the folder's).
    pub fn read(path: &Path) -> Result<Recording, String> {
        let file = if path.is_dir() {
            find_recording(path)?
        } else {
            path.to_path_buf()
        };
        let bytes =
            std::fs::read(&file).map_err(|e| format!("can't read {}: {e}", file.display()))?;
        Recording::from_bytes(&bytes)
    }

    /// The recording being replayed.
    pub fn recording(&self) -> &Recording {
        &self.rec
    }

    /// Ticks replayed so far.
    pub fn ticks(&self) -> u64 {
        self.ticks
    }

    /// Apply events up to the next tick, run that tick and compare its hash. Returns false once the recording has
    /// ended (any events after its last tick are applied first), an error if its bytes are damaged.
    pub fn step(&mut self, s: &mut Session) -> Result<bool, String> {
        loop {
            match self.cursor.next() {
                None => {
                    s.finish_ticks(); // G-0037: thread mode's last tick(s) land before the verdict reads the end
                    self.compare_applied(s);
                    return Ok(false);
                }
                Some(Err(e)) => return Err(e),
                Some(Ok(ReplayItem::Event(e))) => {
                    if let crate::recorder::RecEvent::View(v) = &e {
                        self.view = Some(*v); // fix run 10c: for the window; the server never sees it
                    }
                    if let Some(w) = s.replay_event(&e, self.outbox.as_deref()) {
                        self.warnings.push(w);
                    }
                    self.compare_applied(s); // an event brings the server home: the ticks before it were applied
                }
                Some(Ok(ReplayItem::Tick(msgs))) => {
                    s.replay_tick(msgs);
                    if s.sim_thread_on() {
                        self.compare_applied(s);
                    } else {
                        self.compare(s);
                    }
                    self.ticks += 1;
                    return Ok(true);
                }
            }
        }
    }

    /// G-0037: with the simulation thread on (an agent window with `--realtime`), the ticks are applied one behind,
    /// so each applied tick's own check hash is compared with the recording's for that tick. Plain mode: nothing.
    fn compare_applied(&mut self, s: &mut Session) {
        let start = self.rec.start.tick;
        for (tick, got) in s.take_applied_checks() {
            let Some(i) = tick.checked_sub(start + 1) else {
                continue;
            };
            if self.rec.check(i).is_some_and(|want| want != got) && self.first_difference.is_none()
            {
                self.first_difference = Some(tick);
            }
        }
    }

    /// Compare the tick just replayed with the recorded hash; remember the first that differs.
    fn compare(&mut self, s: &Session) {
        let (Some(got), Some(want)) = (s.check_hash(), self.rec.check(self.ticks)) else {
            return;
        };
        if got != want && self.first_difference.is_none() {
            self.first_difference = Some(s.tick_count());
        }
    }

    /// Play the rest of the recording and say what it found.
    pub fn run_to_end(&mut self, s: &mut Session) -> Result<ReplayResult, String> {
        while self.step(s)? {}
        Ok(self.result(s))
    }

    /// What the replay has found so far (see [`ReplayResult`]).
    pub fn result(&self, s: &Session) -> ReplayResult {
        ReplayResult {
            ticks: self.ticks,
            recorded_ticks: self.rec.ticks,
            first_difference: self.first_difference,
            end: EndCheck {
                tick: s.tick_count(),
                fingerprint: s.server_full_fingerprint(),
            },
            recorded_end: self.rec.end,
            warnings: self.warnings.clone(),
        }
    }
}

/// The recording inside a folder: a report's [`REPORT_RECORDING_FILE`], else [`RECORDING_FILE`], else the only
/// `.rec` file there. An error says what's missing (a report made with the recorder off has none).
pub fn find_recording(dir: &Path) -> Result<PathBuf, String> {
    for name in [REPORT_RECORDING_FILE, RECORDING_FILE] {
        if dir.join(name).is_file() {
            return Ok(dir.join(name));
        }
    }
    let recs: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("can't read {}: {e}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "rec"))
        .collect();
    match recs.as_slice() {
        [one] => Ok(one.clone()),
        [] => Err(format!(
            "no recording in {}: a report holds {REPORT_RECORDING_FILE} only when the game's recorder was on (dev.recorder)",
            dir.display()
        )),
        _ => Err(format!(
            "{} holds several .rec files; name one",
            dir.display()
        )),
    }
}
