//! # The recorder's hooks in a session, and playing a recording back (report key, plan G-0026 steps 1–2)
//!
//! **What it's for.** `recorder.rs` holds the recording itself; this file connects it to the session. Every place
//! where something reaches the built-in server calls one of these small hooks, so `session.rs` stays one line per
//! hook:
//!
//! ```text
//!  Session::load / load_save ──► loaded_scenario / loaded_save ──► start_point (kept on EVERY load; cheap)
//!                                                               └─► the recorder starts again from it (if on)
//!  run_tick: messages ─────────► on_tick ──► Recorder::on_tick       (before the server handles them)
//!  run_tick: after the tick ───► after_tick ──► Recorder::on_check (a hash of players, pieces, totals)
//!  land_all_particles, save_file, reload_materials, post_driftmail_to ──► rec_event / rec_materials
//! ```
//!
//! **Playing back** ([`Session::at_recording_start`], [`Session::replay_tick`], [`Session::replay_event`]): a new
//! session is made at the recording's start exactly as the original was (the same scenario text or save bytes, the
//! same materials, the same inherited network numbers), and then each recorded event and tick goes to its server in
//! the original order. `replay.rs` drives it and compares the check hashes.
//!
//! **Off unless switched on** ([`Session::set_recorder`]): with the recorder off, the hooks only keep the start
//! point (the scenario's text, or the bytes of the save just read) and change nothing the server does, so every
//! harness script prints exactly its old fingerprint.

use super::{RELOAD_WAKE_PX, ServerRead, Session};
use crate::recorder::{
    EndCheck, RecEvent, Recorder, RecorderSettings, Recording, Start, StartPoint, check_hash,
};
use sa_link::NetHost;
use sa_net::{ClientMsg, codec};
use sa_server::Server;
use sa_server::space::DriftmailOut;
use sa_world::MaterialTable;
use std::path::{Path, PathBuf};

impl Session {
    /// Switch the recorder on (`Some`) or off (`None`). It must start right after a load (at the load's tick), so
    /// a replay can begin from the same place; later, it's refused with the reason. A guest can't record (it has no
    /// server). Switching it on again starts a fresh recording.
    pub fn set_recorder(&mut self, settings: Option<RecorderSettings>) -> Result<(), String> {
        let Some(settings) = settings else {
            self.recorder = None;
            return Ok(());
        };
        if !self.has_server() {
            return Err("a guest has no server to record: the host records".into());
        }
        let start = self
            .start_point
            .clone()
            .ok_or("nothing has been loaded yet")?;
        if self.tick_count() != start.tick {
            return Err(format!(
                "the recorder starts right after a load (tick {}); it's tick {} now",
                start.tick,
                self.tick_count()
            ));
        }
        self.recorder = Some(Recorder::new(start, settings));
        Ok(())
    }

    /// Is the recorder on?
    pub fn recorder_on(&self) -> bool {
        self.recorder.is_some()
    }

    /// The recording so far, finished with an end check (the server's tick and full fingerprint now). None while the
    /// recorder is off. Recording carries on.
    pub fn recording(&self) -> Option<Recording> {
        let r = self.recorder.as_ref()?;
        // G-0037: one question for both numbers, so they belong to the same tick (thread mode: the newest one).
        let end = self.read(|s| EndCheck {
            tick: s.tick_count(),
            fingerprint: s.fingerprint(),
        });
        Some(r.finish(end))
    }

    /// Ticks recorded and the bytes they take in memory (for F3 later); None while the recorder is off.
    pub fn recorder_size(&self) -> Option<(u64, usize)> {
        self.recorder.as_ref().map(Recorder::size)
    }

    /// Where this session's world began (the last load): kept on every load, recorder on or off. A report's
    /// `start.sav` / `start.txt` comes from here (report key run 2).
    pub fn start_point(&self) -> Option<&Start> {
        self.start_point.as_ref()
    }

    /// The check hash of the server now (see [`check_hash`]); None for a guest. (Thread mode: the last applied tick's.)
    pub fn check_hash(&self) -> Option<u32> {
        self.srv().map(ServerRead::check_hash)
    }

    /// Hook: the old server's feel numbers as postcard bytes, read just before a new world replaces it (a new world
    /// keeps their network part, `install_server`). Empty when there's no server.
    pub(super) fn prior_tuning(&self) -> Vec<u8> {
        self.srv()
            .map_or_else(Vec::new, |s| codec::to_bytes(s.tuning()))
    }

    /// Hook at the end of [`Session::load`]: a fresh world from `self.scenario` is the new start point.
    pub(super) fn loaded_scenario(&mut self, prior: Vec<u8>) {
        let point = StartPoint::Scenario {
            name: self.scenario_name.clone(),
            scenario_ron: ron::to_string(&self.scenario).unwrap_or_default(),
        };
        self.new_start(point, prior);
    }

    /// Hook at the end of [`Session::load_save`]: the save just read (its bytes) is the new start point.
    pub(super) fn loaded_save(&mut self, name: &str, bytes: Vec<u8>, prior: Vec<u8>) {
        let point = StartPoint::Save {
            name: name.to_string(),
            bytes,
        };
        self.new_start(point, prior);
    }

    /// Keep `point` as the start, and start the recorder again from it if it's on (a load begins a new recording: the
    /// plan's "restart from the new load").
    fn new_start(&mut self, point: StartPoint, prior: Vec<u8>) {
        let what = match &point {
            StartPoint::Scenario { name, .. } => format!("loaded scenario {name}"),
            StartPoint::Save { name, bytes } => {
                format!("loaded save {name} ({} bytes)", bytes.len())
            }
        };
        self.log_note(what); // report key run 2: the gameplay log says what was loaded
        let start = Start {
            point,
            materials_ron: self.materials.to_ron(),
            prior_tuning: prior,
            preset: self.scenario_preset_bytes(),
            tick: self.tick_count(),
        };
        if let Some(r) = self.recorder.as_mut() {
            *r = Recorder::new(start.clone(), r.settings());
        }
        self.start_point = Some(start);
    }

    /// The scenario's F5 preset as postcard bytes, read again from `presets/` (None if it names none or can't be read).
    fn scenario_preset_bytes(&self) -> Option<Vec<u8>> {
        let name = self.scenario.preset.as_deref()?;
        let (t, _) =
            crate::presets::load(&crate::presets::presets_dir(&self.scenario_dir), name).ok()?;
        Some(codec::to_bytes(&t))
    }

    /// Hook: something changed the server without a message (see [`RecEvent`]). Nothing happens while the recorder is
    /// off.
    pub(super) fn rec_event(&mut self, e: RecEvent) {
        self.note_event(&e); // report key run 2: into the gameplay log too (`session/log_notes.rs`)
        if let Some(r) = self.recorder.as_mut() {
            r.on_event(e);
        }
    }

    /// Fix run 10c: the window's view changed (`view_events.rs`; the window's `ViewWatch` decides when): into the
    /// gameplay log, and into the recording (if on) so a replay in a window can show the same zoom. Changes nothing
    /// the server does.
    pub fn note_view(&mut self, v: crate::view_events::ViewEvent) {
        self.rec_event(RecEvent::View(v));
    }

    /// Hook in [`Session::reload_materials`]: the new table's text, and the rectangle round the player it wakes when
    /// how things move changed (the same rectangle `reload_materials` wakes).
    pub(super) fn rec_materials(&mut self, ron: &str, wakes: bool) {
        if self.recorder.is_none() {
            return;
        }
        let (x, y) = (self.now.x as i64, self.now.y as i64);
        let (rx, ry) = RELOAD_WAKE_PX;
        let wake = wakes.then_some((x - rx, y - ry, x + rx, y + ry));
        self.rec_event(RecEvent::MaterialsReloaded {
            ron: ron.to_string(),
            wake,
        });
    }

    /// A new session at a recording's start, made exactly as the original was: the same materials, the same inherited
    /// network numbers, then the same scenario text or save bytes. Returns the session and warnings (the scenario's
    /// preset has changed since, a structure problem, a save warning).
    pub fn at_recording_start(
        scenario_dir: PathBuf,
        start: &Start,
    ) -> Result<(Session, Vec<String>), String> {
        let (table, _) = MaterialTable::parse(&start.materials_ron)
            .map_err(|e| format!("the recording's materials couldn't be read: {e}"))?;
        let mut s = Session::empty(scenario_dir, table);
        let mut server = Server::new(s.world.clone()); // as `Session::start` does before its first load
        if let Ok(t) = codec::from_bytes(&start.prior_tuning) {
            server.tuning = t;
        }
        s.server = Some(Box::new(server)); // fix run 5: boxed, so a Session stays small (session.rs)
        let mut warnings = match &start.point {
            StartPoint::Scenario { name, scenario_ron } => {
                let scenario = sa_scenarios::parse(scenario_ron)
                    .map_err(|e| format!("the recording's scenario couldn't be read: {e}"))?;
                s.load(name.clone(), scenario)
            }
            StartPoint::Save { name, bytes } => s.load_save_bytes(name, bytes)?,
        };
        if s.scenario_preset_bytes() != start.preset {
            warnings.push("the scenario's preset has changed since the recording".into());
        }
        if s.tick_count() != start.tick {
            return Err(format!(
                "the start is at tick {}, the recording's at tick {}",
                s.tick_count(),
                start.tick
            ));
        }
        Ok((s, warnings))
    }

    /// Plan G-0045 slice 3: apply a developer command to a replay's built-in server at once. WHY not [`Session::debug`]:
    /// a replay's ticks ([`Session::replay_tick`]) hand the server only the recorded messages, so a queued command
    /// never arrives. The harness uses this to keep `--body-model today` for report replays. Returns false (nothing
    /// done) without a built-in server here (a guest, or the simulation thread holding it).
    pub fn replay_debug_now(&mut self, cmd: sa_net::DebugCmd) -> bool {
        let Some(server) = self.server.as_mut() else {
            return false;
        };
        server.handle(ClientMsg::Debug(cmd));
        true
    }

    /// Replay one recorded tick: its messages go straight to the server (in the recorded order) and the server ticks,
    /// as in `run_tick`; then our copy takes in the news, as in [`Session::step`].
    pub fn replay_tick(&mut self, msgs: Vec<ClientMsg>) {
        // Fix run 10b (E-0061): a replay's place-key tools go into its gameplay log too (an old report shows detector
        // #11 firing on the recorded bug).
        let tick = self.tick_count();
        (self.place_watch).note(&mut self.log_notes, tick, &msgs);
        if self.sim_running() {
            // G-0037: an agent window replaying with `--realtime` and the thread on (one tick behind; a replay compares
            // `take_applied_checks`). Headless replays never get here.
            self.replay_tick_threaded(msgs);
            return;
        }
        self.others.tick();
        let Some(server) = self.server.as_mut() else {
            return;
        };
        for m in msgs {
            server.handle(m);
        }
        for m in server.tick() {
            self.link.send_to_client(m);
        }
        server.post_mail(); // HS-0: into the replay's own folder
        self.drain_messages();
        self.prev = self.now;
    }

    /// Replay one recorded event (see [`RecEvent`]). Driftmail goes into `outbox` (a replay's own folder; None: the
    /// event can't be followed and a warning says so). Returns a warning, if any. Fix run 10c: a view event changes
    /// nothing here (it's the window's; `replay.rs` hands it over), so it doesn't bring the server home either.
    pub fn replay_event(&mut self, e: &RecEvent, outbox: Option<&Path>) -> Option<String> {
        if let RecEvent::View(v) = e {
            self.log_note(v.words()); // the replay's gameplay log says what the view was, as the original's did
            return None;
        }
        self.bring_server_home(); // G-0037: events change the server between ticks
        match e {
            RecEvent::View(_) => {}
            RecEvent::LandParticles => {
                self.land_all_particles();
            }
            RecEvent::Saved => {
                self.save_file(&super::SaveOptions::default());
            }
            RecEvent::MaterialsReloaded { ron, wake } => return self.replay_materials(ron, *wake),
            RecEvent::Driftmail(on) => {
                let origin = self.world_name();
                let want = on.then_some(outbox).flatten().map(|d| DriftmailOut {
                    dir: d.to_path_buf(),
                    origin,
                });
                let lost = *on && want.is_none();
                if let Some(server) = self.server.as_mut() {
                    server.set_driftmail(want);
                }
                if lost {
                    return Some(
                        "driftmail was on, but this replay has no outbox: pieces stay frozen"
                            .into(),
                    );
                }
            }
        }
        None
    }

    /// Replay a materials reload: the same server calls as [`Session::reload_materials`], from the recorded table.
    fn replay_materials(
        &mut self,
        ron: &str,
        wake: Option<(i64, i64, i64, i64)>,
    ) -> Option<String> {
        let table = match MaterialTable::parse(ron) {
            Ok((t, _)) => t,
            Err(e) => return Some(format!("a recorded materials reload couldn't be read: {e}")),
        };
        let server = self.server.as_mut()?;
        server.set_materials(table.clone());
        server.materials_changed(ron.to_string());
        if let Some((x0, y0, x1, y1)) = wake {
            server.wake_rect(x0, y0, x1, y1);
        }
        self.materials = table;
        self.materials_version += 1;
        None
    }
}

/// Hook in `run_tick`: one tick's messages, just before the server handles them (nothing while the recorder is off).
pub(super) fn on_tick(recorder: &mut Option<Recorder>, msgs: &[ClientMsg]) {
    if let Some(r) = recorder {
        r.on_tick(msgs);
    }
}

/// Hook at the end of `run_tick`: the check hash after the tick, and whether guests are connected (their part isn't
/// recorded, so such a recording can't replay exactly). Nothing while the recorder is off.
pub(super) fn after_tick(
    recorder: &mut Option<Recorder>,
    server: Option<&Server>,
    host: Option<&NetHost>,
) {
    let (Some(r), Some(server)) = (recorder.as_mut(), server) else {
        return;
    };
    if host.is_some_and(|h| !h.players().is_empty()) {
        r.note_guests();
    }
    r.on_check(check_hash(server));
}
