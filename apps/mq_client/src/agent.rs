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
}

impl AgentRun {
    /// Read `--script <name>`, load it from `scripts/`, and start the session it asks for. With `--join` (M7 step C)
    /// the session joins that game over UDP instead (the script's scenario is the host's choice then, so it's
    /// ignored); `--host` is started by the caller, as in a normal window.
    pub fn start(
        fallback_root: &Path,
        launch: &crate::net_window::Launch,
    ) -> Result<(AgentRun, Session), String> {
        let name = script_from_args().ok_or("agent mode needs --script <name>")?;
        let dir = folder("scripts", fallback_root);
        let script = sa_harness::load(&dir, &name)?;
        let scenarios = folder("scenarios", fallback_root);
        let session = match launch {
            crate::net_window::Launch::Join(addr) => {
                Session::join_udp(scenarios, crate::net_window::build_name(), *addr)?
            }
            _ => sa_harness::start_session(&script, &scenarios)?,
        };
        let mut runner = Runner::new(script);
        runner.set_window_mode(true); // Spike 1 M0: the slow full pixel count only at the end (speed log)
        let run = AgentRun {
            name,
            runner,
            pending_shot: None,
            shots_taken: 0,
            finished: false,
            speed: crate::speed_log::SpeedLog::from_args(),
        };
        Ok((run, session))
    }

    /// Instead of reading the keyboard: move the script on by one tick (or stop for a picture). A guest window (M7
    /// `--join`) then applies whatever the host has sent.
    pub fn advance(&mut self, session: &mut Session) {
        self.speed.tick_starts();
        let started = std::time::Instant::now();
        match self.runner.advance(session) {
            Advance::Ticked => {}
            Advance::Screenshot(label) => self.pending_shot = Some(label),
            Advance::Done => self.finished = true,
        }
        session.net_receive();
        (self.speed).tick_done(get_frame_time(), started.elapsed(), session);
    }

    /// What the script is pressing and pointing at (for drawing the cursor).
    pub fn input(&self, session: &Session) -> PlayerInput {
        self.runner.input_for(session.me())
    }

    /// What the script wants on screen: the F6 support view (`SupportView` steps).
    pub fn view(&self) -> &ViewState {
        &self.runner.view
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
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--script" {
            return args.next();
        }
        if let Some(v) = a.strip_prefix("--script=") {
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
