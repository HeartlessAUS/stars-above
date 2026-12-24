//! Agent mode: the game window driven by a test script instead of the keyboard (layer 2 of the agent test
//! harness, idea I-0058).
//!
//! ```text
//! cargo run --profile play --target-dir target/agent -p mq_client -- --agent --script dig-hole
//! ```
//! - The window is titled **"Stars Above (agent)"** so nobody mistakes it for Hearty's game.
//! - It uses its own settings file (`target/agent/settings.ron`), so Hearty's F5/F3 choices are never touched.
//! - `--target-dir target/agent` builds a separate copy of the game. Hearty's running game (in `target/play`)
//!   can't block the agent's build, and the agent's build can't replace the game Hearty is playing.
//! - The script runs exactly one server tick per frame ([`sa_harness::Runner`], the same code as the headless
//!   runner), and the keyboard and mouse are ignored (except Esc to quit).
//! - `SupportView(true)` turns the F6 support view on, so screenshots can show it (M4). The F5 panel can't be shown:
//!   macroquad draws its panels inside `next_frame`, after the screenshot is taken.
//! - `Screenshot("label")` steps save `target/agent/shots/<script>/<NN>-<label>.png`; at the end the report goes to
//!   `target/agent/reports/<script>.window.ron` and the window closes (exit code 1 if a check failed).
//! - Two windows (M7 step C): `--host <port>` makes the script's session host over UDP; a second agent window with
//!   `--join 127.0.0.1:<port> --settings target/agent/settings-guest.ron --script <name>` joins it, and its script
//!   only waits and takes pictures (its scenario is the host's). Screenshots of both show both F3 lines.
//! - Speed check (Spike 0, P-1): every run ends with a `SPEED` line (fps, frame and tick times, the server's split;
//!   `speed_log.rs`), and `--speed-out <file.csv>` also writes one row per frame. Set `display.vsync` false in the
//!   `--settings` file to see the true frame cost.
//! - Report key (G-0026 step 2): `--agent --replay <folder or .rec file>` plays a recording (`sa_client`'s
//!   `replay.rs`) one tick per frame instead of a script, with a picture every 5 seconds of play and one at the end
//!   (`target/agent/shots/replay-<name>/`); the report says whether every tick matched the recording.
//! - Frame pacing (fix run 4, G-0034, E-0014): `--realtime` runs the ticks on the game's own clock instead (60 a
//!   second whatever the screen's rate, through `display.smooth_frames` like the game), so `--speed-out` shows the
//!   frame times, game clock steps and ticks a frame that Hearty's window has. The world plays exactly the same
//!   ticks either way; only how many fall in each frame changes.

use macroquad::prelude::*;
use sa_client::session::Session;
use sa_harness::{Advance, Runner, ViewState};
use sa_net::PlayerInput;
use std::path::{Path, PathBuf};

/// Where agent mode keeps everything it writes (inside the git-ignored `target/` folder).
pub const AGENT_DIR: &str = "target/agent";

/// True when the game was started with `--agent`.
pub fn agent_mode() -> bool {
    std::env::args().any(|a| a == "--agent")
}

/// The settings file: `--settings <file>` if given (M7: the second window has its own), else Hearty's `settings.ron`,
/// or agent mode's own copy.
pub fn settings_path() -> PathBuf {
    if let Some(file) = crate::net_window::settings_file() {
        return file;
    }
    if agent_mode() {
        let _ = std::fs::create_dir_all(AGENT_DIR);
        Path::new(AGENT_DIR).join("settings.ron")
    } else {
        PathBuf::from("settings.ron")
    }
}

/// A script being played in the window.
pub struct AgentRun {
    name: String,
    runner: Runner,
    /// A screenshot to take after this frame is drawn.
    pending_shot: Option<String>,
    shots_taken: usize,
    finished: bool,
    /// Frame and tick times for the speed check (`speed_log.rs`; printed as a `SPEED` line at the end).
    speed: crate::speed_log::SpeedLog,
    /// Fix run 4 (G-0034, E-0014): `--realtime` runs ticks on the game's own clock (60 a second, however fast the
    /// screen is) instead of one a frame, so the speed log shows the frame pacing Hearty's game has. The clock's time
    /// not yet used by a tick (s), like the session's own.
    realtime: Option<f64>,
}

impl AgentRun {
    /// Read `--script <name>`, load it from `scripts/`, and start the session it asks for. With `--join` (M7 step C)
    /// the session joins that game over UDP instead (the script's scenario is the host's choice then, so it's
    /// ignored); `--host` is started by the caller, as in a normal window.
    pub fn start(
        fallback_root: &Path,
        launch: &crate::net_window::Launch,
        settings: &sa_settings::Settings,
    ) -> Result<(AgentRun, Session), String> {
        let (name, script) = match replay_from_args() {
            // Report key (G-0026 step 2): `--replay <folder or .rec>` plays a recording as a one-step script.
            Some(path) => (replay_name(&path), sa_harness::replay_script(&path)?),
            None => {
                let name = script_from_args()
                    .ok_or("agent mode needs --script <name> or --replay <folder>")?;
                let script = sa_harness::load(&folder("scripts", fallback_root), &name)?;
                // E-0073: a script given as a path (`--script scripts/x.ron`) is named by its file alone, so its
                // shots folder and report land straight in target/agent/shots/ and reports/.
                (sa_harness::report_name(&name), script)
            }
        };
        let scenarios = folder("scenarios", fallback_root);
        let session = match launch {
            crate::net_window::Launch::Join(addr) => {
                let me = crate::net_window::person_key();
                Session::join_udp(scenarios, crate::net_window::build_name(), me, *addr)?
            }
            _ => sa_harness::start_session(&script, &scenarios)?,
        };
        let mut runner = Runner::new(script);
        // Report key (G-0026): the Developer settings (this window's own settings file) for the detectors, the log
        // and `Record(true)`.
        let (detectors, log) = (
            crate::dev_settings::detectors(settings),
            crate::dev_settings::flight_log(settings),
        );
        runner.set_watch_settings(detectors, log);
        runner.set_recorder_settings(crate::dev_settings::recorder(settings));
        runner.set_window_mode(true); // Spike 1 M0: the slow full pixel count only at the end (speed log)
        let run = AgentRun {
            name,
            runner,
            pending_shot: None,
            shots_taken: 0,
            finished: false,
            speed: crate::speed_log::SpeedLog::from_args(),
            realtime: std::env::args().any(|a| a == "--realtime").then_some(0.0),
        };
        Ok((run, session))
    }

    /// Instead of reading the keyboard: move the script on by one tick (or stop for a picture), or with `--realtime`
    /// by the ticks `game_dt` (the game clock's step, s) makes due. A guest window (M7 `--join`) then applies
    /// whatever the host has sent. Returns the world ticks run.
    pub fn advance(&mut self, session: &mut Session, game_dt: f64) -> u32 {
        self.speed.frame_starts(get_frame_time(), game_dt);
        let due = match self.realtime.as_mut() {
            None => 1,
            Some(left) => {
                // The session's own accumulator rule (`Session::update`), so the ticks a frame match the game's.
                *left = (*left + game_dt).min(0.25);
                let n = (*left / sa_server::TICK_DT).floor();
                *left -= n * sa_server::TICK_DT;
                n as u32
            }
        };
        let mut ticked = 0;
        for _ in 0..due {
            if self.finished {
                break;
            }
            ticked += self.step(session) as u32;
        }
        session.sim_catch_up(); // G-0037 (`--realtime` with the world's own thread): show ticks that finished since
        self.speed.mark(crate::speed_log::Mark::Ticked);
        ticked
    }

    /// One step of the script (see [`AgentRun::advance`]). True if a world tick ran.
    fn step(&mut self, session: &mut Session) -> bool {
        let started = std::time::Instant::now();
        let ticked = match self.runner.advance(session) {
            Advance::Ticked => {
                // Report key: a replay has no Screenshot steps of its own, so it gets a picture every few seconds.
                // Not with `--realtime` (fix run 4): saving a picture stalls a frame, which would spoil the timing.
                if self.realtime.is_none()
                    && self.runner.replaying()
                    && self.runner.ticks.is_multiple_of(REPLAY_SHOT_EVERY)
                {
                    self.pending_shot = Some(format!("replay tick {}", session.tick_count()));
                }
                true
            }
            Advance::Screenshot(label) => {
                self.pending_shot = Some(label);
                false
            }
            Advance::Done => {
                self.finished = true;
                session.finish_ticks(); // G-0037: the world thread's last ticks land before the report reads the end
                false
            }
        };
        session.net_receive();
        (self.speed).tick_done(started.elapsed(), session, ticked);
        ticked
    }

    /// What the script is pressing and pointing at (for drawing the cursor).
    pub fn input(&self, session: &Session) -> PlayerInput {
        self.runner.input_for(session.me())
    }

    /// Fix run 7 (E-0039): the window's picture sync and world drawing times this frame, for the speed CSV.
    pub fn window_parts(&mut self, sync: std::time::Duration, draw: std::time::Duration) {
        self.speed.window_parts(sync, draw);
        self.speed.mark(crate::speed_log::Mark::WorldDrawn);
    }

    /// Fix run 7 (E-0039): this frame reached milestone `m` (for the speed CSV's `mark_*` columns).
    pub fn mark(&mut self, m: crate::speed_log::Mark) {
        self.speed.mark(m);
    }

    /// What the script wants on screen: the F6 support view (`SupportView` steps).
    pub fn view(&self) -> &ViewState {
        &self.runner.view
    }

    /// Flight track (G-0027 B): the wheel notches the script turned since the last frame (`Zoom(n)` steps), used once.
    pub fn take_zoom(&mut self) -> i32 {
        std::mem::take(&mut self.runner.view.zoom_notches)
    }

    /// Fix run 10c: the newest view (zoom, free camera) a replay reached since the last frame, used once.
    pub fn take_replay_view(&mut self) -> Option<sa_client::view_events::ViewEvent> {
        self.runner.view.replay_view.take()
    }

    /// Flight track (G-0027 B): tell the script what zoom this frame drew (its `DrawnZoom` checks read it).
    pub fn set_drawn_zoom(&mut self, zoom: f64) {
        self.runner.view.drawn_zoom = Some(zoom);
    }

    /// What the script's report steps want on screen (report key run 2): the "What happened?" box's words and the
    /// last saved report's folder name.
    pub fn report_view(&self) -> (Option<String>, Option<String>) {
        let v = &self.runner.view;
        (v.report_box.clone(), v.report_saved.clone())
    }

    /// Scenario menu (G-0029): the script's `Menu(...)` commands since the last frame, used once.
    pub fn take_menu_commands(&mut self) -> Vec<String> {
        std::mem::take(&mut self.runner.view.menu)
    }

    /// Scenario menu (G-0029): the menu loaded another scenario under the script; its checks start again from it.
    pub fn world_replaced(&mut self) {
        self.runner.world_replaced();
    }

    /// A screenshot will be taken after this frame is drawn (so anything that only updates now and then, like the F6
    /// view, should update now).
    pub fn shot_pending(&self) -> bool {
        self.pending_shot.is_some()
    }

    /// Call after the frame is drawn: saves a pending screenshot, and when the script has ended, saves the report
    /// and returns the exit code (0 = all checks passed). `pictures` = this frame's picture rebuilds (Spike 1 M0, D1).
    pub fn after_draw(
        &mut self,
        session: &Session,
        pictures: sa_client::picture_queue::PictureStats,
    ) -> Option<i32> {
        self.speed.frame_built(pictures); // before the screenshot, which is slow and not part of the game
        if let Some(label) = self.pending_shot.take() {
            self.save_screenshot(&label);
        }
        if !self.finished {
            return None;
        }
        let report = self.runner.report(session);
        self.runner.delete_saves(); // M6: the script's saves (under target/); process::exit skips the clean-up
        println!("{}", report.summary(&self.name));
        println!("{}", self.speed.finish(&self.name)); // the speed check's numbers (`speed_log.rs`)
        for f in &report.failures {
            println!("    FAIL  {f}");
        }
        let dir = Path::new(AGENT_DIR).join("reports");
        match report.save(&dir, &format!("{}.window", self.name)) {
            Ok(p) => println!("    report: {}", p.display()),
            Err(e) => eprintln!("    couldn't save the report: {e}"),
        }
        Some(if report.passed { 0 } else { 1 })
    }

    /// Save what's on screen right now as a PNG.
    fn save_screenshot(&mut self, label: &str) {
        self.shots_taken += 1;
        let dir = Path::new(AGENT_DIR).join("shots").join(&self.name);
        let _ = std::fs::create_dir_all(&dir);
        // Characters Windows doesn't allow in file names become '-'. (A ':' in a label once made an empty file plus a
        // hidden "alternate data stream" instead of a picture.)
        let safe: String = label
            .chars()
            .map(|c| if "<>:\"/\\|?*".contains(c) { '-' } else { c })
            .collect();
        let path = dir.join(format!("{:02}-{safe}.png", self.shots_taken));
        // macroquad's export_png already writes the rows in the right order (checked 2026-12-11: flipping them
        // made the picture upside down).
        get_screen_data().export_png(&path.to_string_lossy());
        println!("    screenshot: {}", path.display());
    }
}

/// `--script name` or `--script=name`.
fn script_from_args() -> Option<String> {
    value_from_args("--script")
}

/// Report key: `--replay <folder or .rec file>` (a recording to play in the window), if given.
fn replay_from_args() -> Option<String> {
    value_from_args("--replay")
}

/// Fix run 4: `--zoom <z>` (agent mode only): the camera's zoom on every new world instead of the scenario's, so a
/// replayed report can be looked at as closely as Hearty did (a report's "zoom: 8.00"; the wheel isn't recorded).
pub fn zoom_from_args() -> Option<f64> {
    if !agent_mode() {
        return None;
    }
    value_from_args("--zoom").and_then(|z| z.parse().ok())
}

/// How often (ticks) a replay in the window takes a picture: every 5 seconds of play.
const REPLAY_SHOT_EVERY: u64 = 300;

/// The shots folder's name for a replay: `replay-<the folder's or file's name>`.
fn replay_name(path: &str) -> String {
    let stem = Path::new(path)
        .file_stem()
        .map_or("recording".into(), |s| s.to_string_lossy().into_owned());
    format!("replay-{stem}")
}

/// `--flag value` or `--flag=value` from the command line.
fn value_from_args(flag: &str) -> Option<String> {
    let prefix = format!("{flag}=");
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == flag {
            return args.next();
        }
        if let Some(v) = a.strip_prefix(&prefix) {
            return Some(v.to_string());
        }
    }
    None
}

/// `name/` in the current folder (cargo run starts in the project folder), else next to the source tree.
fn folder(name: &str, fallback_root: &Path) -> PathBuf {
    let here = PathBuf::from(name);
    if here.is_dir() {
        here
    } else {
        fallback_root.join(name)
    }
}
