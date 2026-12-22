//! # Saving in the game window (M6, plan G-0018)
//!
//! **What Hearty sees:** close the window (or press Esc) and the world saves by itself; start `run.cmd` again and
//! you're back where you were. F5 → **World** has Save now, Load and New world, the save's name, size and age, and the
//! "keep backups" number. A line shows for 3 seconds after each save or load ("Saved world 'default' (41 KB)", or why
//! it failed). If the save on quitting fails, the window stays open and the line says why; Esc again quits without
//! saving (Hearty's choice Q-0023). A save that couldn't be loaded is kept aside as `<world>.unloadable-<date>.sav`
//! (never deleted), and the line saying so stays up for 15 seconds.
//!
//! **How it fits:** the saving itself is the session's (`sa_client/src/session/saves.rs`, which uses the `sa_save`
//! format). This file is only the window's side of it: which world to start with (`--load`, `--new`, "continue your
//! last save"), when to save (quit, leaving for another scenario, every N minutes), the World tab and the status line.
//! Every choice is a setting in the **Saves** category (`sa_settings/src/saves.rs`).
//!
//! Saves go in `saves/` next to `run.cmd` (the game runs in that folder). Agent mode and benchmark runs never save:
//! a test script must not change Hearty's saves.

use crate::debug_panel::Tools;
use macroquad::prelude::*;
use macroquad::ui::{Ui, hash};
use sa_client::build_info::age_text;
use sa_client::session::{
    LoadReport, SaveOptions, Session, StartPlan, last_save, start_plan, world_name,
};
use sa_net::PlayerInput;
use sa_save::SaveFileInfo;
use sa_server::PLACEABLE;
use sa_settings::{Settings, Value};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// How long the status line stays up, in seconds.
const STATUS_S: f32 = 3.0;

/// How long a load problem stays up, in seconds. WHY longer: it's a long sentence (what went wrong and where the save
/// was kept), and 3 seconds isn't enough to read it (outside review SV-01).
const PROBLEM_S: f32 = 15.0;

/// The window's saving state: where saves go, the status line, the autosave clock.
pub struct WorldSaves {
    /// `saves/` next to `run.cmd`.
    dir: PathBuf,
    /// False in agent mode and benchmark runs: then nothing is ever saved (see the file header).
    enabled: bool,
    /// The build saving (the build stamp's commit), written into each save.
    game_build: String,
    /// The line on screen and how many seconds it has left.
    status: Option<(String, Color, f32)>,
    /// Seconds since the last save (for "autosave every N minutes").
    since_save_s: f64,
    /// The block and tools the player had chosen in a save just loaded, for the front end to take over.
    choices: Option<PlayerInput>,
    /// The save on quitting failed and the player was asked to press Esc again to quit without saving (Hearty's
    /// choice Q-0023). A later save that works clears it.
    quit_save_failed: bool,
}

/// What the F5 World tab shows.
pub struct WorldInfo {
    pub name: String,
    pub file: Option<SaveFileInfo>,
    pub keep_backups: i64,
    pub autosave_on_quit: bool,
    pub enabled: bool,
    /// Why saving this world is paused, if it is (outside review SV-01/SV-03: `Session::save_paused`).
    pub paused: Option<String>,
}

/// A button pressed on the F5 World tab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WorldAction {
    SaveNow,
    Load,
    NewWorld,
    /// The "keep backups" number changed.
    KeepBackups(i64),
}

impl WorldSaves {
    /// Saving for this run. `game_build` is the build stamp's commit.
    pub fn new(game_build: &str) -> WorldSaves {
        let args: Vec<String> = std::env::args().collect();
        // WHY off in these modes: agent scripts and benchmarks start a fresh world and quit; saving then would
        // replace Hearty's own save of that world.
        let enabled = !args
            .iter()
            .any(|a| a == "--agent" || a == "--bench-seconds");
        WorldSaves {
            dir: PathBuf::from("saves"),
            enabled,
            game_build: game_build.to_string(),
            status: None,
            since_save_s: 0.0,
            choices: None,
            quit_save_failed: false,
        }
    }

    /// Start the game: the world from `--load`, `--new`, `--scenario`, or the last save (plan G-0018's flowchart).
    pub fn start_session(&mut self, scenario_dir: PathBuf, settings: &Settings) -> Session {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let last = if self.enabled {
            last_save(&self.dir)
        } else {
            None
        };
        match start_plan(&args, settings.bool("saves.continue_last"), last) {
            StartPlan::Fresh(name) => {
                let (session, problem) = Session::start(scenario_dir, &name);
                if let Some(p) = problem {
                    eprintln!("{p}");
                }
                session
            }
            StartPlan::Load(name) => {
                let (session, loaded) = Session::start_from_save(scenario_dir, &self.dir, &name);
                self.after_load(&name, loaded);
                session
            }
        }
    }

    /// The save options from the settings.
    fn options(&self, settings: &Settings) -> SaveOptions {
        SaveOptions {
            keep_backups: settings.int("saves.keep_backups").clamp(0, 20) as u32,
            whole_world: settings.bool("saves.whole_world"),
            game_build: self.game_build.clone(),
        }
    }

    /// Save now; the status line says how it went. `what` starts the line ("Saved", "Autosaved"). `&mut`: flying
    /// particles land first (M4 slices 3–4).
    fn save(&mut self, session: &mut Session, settings: &Settings, what: &str) -> bool {
        if !self.enabled {
            self.say("Saving is off in agent mode and benchmarks".into(), YELLOW);
            return false;
        }
        self.since_save_s = 0.0;
        match session.save(&self.dir, &self.options(settings)) {
            Ok(r) => {
                let line = format!("{what} world '{}' ({})", r.name, size_text(r.bytes));
                println!("{line} in {:.0} ms", r.ms);
                self.say(line, WHITE);
                self.quit_save_failed = false;
                true
            }
            Err(e) => {
                let line = format!("Couldn't save world '{}': {e}", session.world_name());
                eprintln!("{line}");
                self.say(line, RED);
                false
            }
        }
    }

    /// Quitting (window closed or Esc): save if "Save when you quit" is on. Returns true when the window may close:
    /// the save worked, there was nothing to save, or the player pressed again after a failed save. A guest has
    /// nothing to save (M7: the world is the host's), so it quietly skips; the F5 Save button still says why.
    ///
    /// **A failed save never closes the game silently** (Hearty's choice Q-0023, outside review SV-02): the first
    /// press returns false and the line at the bottom says why and stays up; pressing Esc (or closing) again quits
    /// without saving.
    pub fn ready_to_quit(&mut self, session: &mut Session, settings: &Settings) -> bool {
        if self.quit_save_failed {
            return true; // the second press: the player chose to quit without saving
        }
        if self.on_quit(session, settings) {
            return true;
        }
        self.quit_save_failed = true;
        let why = self.status.take().map_or_else(String::new, |s| s.0);
        let line =
            format!("{why}. Press Esc again to quit WITHOUT saving, or F5 > World to try again.");
        self.status = Some((line, RED, f32::INFINITY)); // stays until something else is said
        false
    }

    /// Save if "Save when you quit" is on (quitting, or leaving for another scenario). True if it saved, or there was
    /// nothing to save; false if the save failed (the status line says why).
    fn on_quit(&mut self, session: &mut Session, settings: &Settings) -> bool {
        if self.enabled
            && settings.bool("saves.autosave_on_quit")
            && session.guest_status().is_none()
        {
            return self.save(session, settings, "Saved");
        }
        true
    }

    /// Leaving this world for another scenario (number keys): like quitting it, so it's saved first (if "Save when
    /// you quit" is on). WHY: otherwise switching scenarios silently threw the world away.
    pub fn on_leave(&mut self, session: &mut Session, settings: &Settings) {
        self.on_quit(session, settings);
    }

    /// Once a frame: the autosave clock and the status line's countdown; Spike 1 M1 run 2: where driftmail goes.
    pub fn tick(&mut self, dt: f64, session: &mut Session, settings: &Settings) {
        // Driftmail (I-0104): what flies off this world is written into `outbox/` next to `saves/`. Only a window
        // that saves posts it. WHY not "nowhere" when saving is off (E-0025, M3 run 6a): in an agent window the
        // script's runner points driftmail at the script's own outbox every tick (as headless runs do), and posting
        // "nowhere" here every frame flipped it on and off each frame (975 "driftmail on" + 974 "off" log events in
        // 36 s, which pushed the real story out of F9 reports). A world starts with driftmail off, so a benchmark
        // window, which posts nothing, keeps pieces past the line frozen there as before.
        if self.enabled {
            session.post_driftmail_to(Some(&self.outbox()));
        }
        if let Some(s) = self.status.as_mut() {
            s.2 -= dt as f32;
            if s.2 <= 0.0 {
                self.status = None;
            }
        }
        let minutes = settings.int("saves.autosave_minutes");
        self.since_save_s += dt;
        // (A guest doesn't autosave: the world is the host's, M7.)
        let guest = session.guest_status().is_some();
        if self.enabled && !guest && minutes > 0 && self.since_save_s >= minutes as f64 * 60.0 {
            self.save(session, settings, "Autosaved");
        }
    }

    /// Driftmail's folder (Spike 1 M1 run 2, I-0104): `outbox/` next to `saves/`.
    fn outbox(&self) -> PathBuf {
        self.dir.with_file_name("outbox")
    }

    /// Load this world's save in place of the world we're in.
    fn load(&mut self, session: &mut Session) {
        let name = session.world_name();
        let loaded = session.load_save(&self.dir, &name);
        self.after_load(&name, loaded);
    }

    /// The status line (and the console) after a load; and the player's choices to take over.
    fn after_load(&mut self, name: &str, loaded: Result<LoadReport, String>) {
        match loaded {
            Ok(r) => {
                let mut line = format!("Loaded world '{name}' ({})", size_text(r.bytes));
                println!("{line} in {:.0} ms", r.ms);
                for w in &r.warnings {
                    eprintln!("load '{name}': {w}");
                }
                let colour = if r.warnings.is_empty() {
                    WHITE
                } else {
                    line.push_str(&format!(" - {}", r.warnings.join("; ")));
                    YELLOW
                };
                self.say(line, colour);
                self.choices = r.choices;
                self.since_save_s = 0.0;
            }
            Err(e) => {
                let line = format!("Couldn't load world '{name}': {e}");
                eprintln!("{line}");
                self.status = Some((line, RED, PROBLEM_S));
            }
        }
    }

    /// F5 "New world": save this one first, then start its scenario fresh.
    fn new_world(&mut self, session: &mut Session, settings: &Settings) {
        if !self.enabled {
            self.say("Saving is off in agent mode and benchmarks".into(), YELLOW);
            return;
        }
        match session.new_world(&self.dir, &self.options(settings)) {
            Ok((r, problems)) => {
                for p in &problems {
                    eprintln!("{p}");
                }
                self.say(
                    format!(
                        "Saved world '{}' ({}), then started it fresh",
                        r.name,
                        size_text(r.bytes)
                    ),
                    WHITE,
                );
                self.since_save_s = 0.0;
            }
            Err(e) => self.say(format!("Couldn't save, so no new world: {e}"), RED),
        }
    }

    /// What the F5 World tab shows.
    pub fn info(&self, session: &Session, settings: &Settings) -> WorldInfo {
        let name = world_name(&session.scenario_name);
        WorldInfo {
            file: sa_save::file_info(&self.dir, &name),
            name,
            keep_backups: settings.int("saves.keep_backups"),
            autosave_on_quit: settings.bool("saves.autosave_on_quit"),
            enabled: self.enabled,
            paused: session.save_paused().map(str::to_string),
        }
    }

    /// Do what was pressed on the F5 World tab.
    pub fn act(
        &mut self,
        action: WorldAction,
        session: &mut Session,
        settings: &mut Settings,
        settings_path: &Path,
    ) {
        match action {
            WorldAction::SaveNow => {
                self.save(session, settings, "Saved");
            }
            WorldAction::Load => self.load(session),
            WorldAction::NewWorld => self.new_world(session, settings),
            WorldAction::KeepBackups(n) => {
                if settings.set("saves.keep_backups", Value::Int(n)).is_ok() {
                    let _ = settings.save(settings_path);
                }
            }
        }
    }

    /// After a load: the block and tools the player had chosen, once (the front end takes them over).
    fn take_choices(&mut self) -> Option<PlayerInput> {
        self.choices.take()
    }

    /// Show `text` on the status line for [`STATUS_S`] seconds.
    fn say(&mut self, text: String, colour: Color) {
        self.status = Some((text, colour, STATUS_S));
    }

    /// Draw the status line (top centre, on a dark strip so it reads over anything).
    pub fn draw_status(&self) {
        let Some((text, colour, _)) = &self.status else {
            return;
        };
        let w = measure_text(text, None, 24, 1.0).width;
        let x = ((screen_width() - w) / 2.0).max(10.0);
        let y = screen_height() - 60.0;
        draw_rectangle(
            x - 8.0,
            y - 21.0,
            w + 16.0,
            29.0,
            Color::new(0.0, 0.0, 0.0, 0.75),
        );
        draw_text(text, x, y, 24.0, *colour);
    }
}

/// After a load: the block and tools the player had chosen in the save become the window's choices again (they travel
/// with every input, so without this the next tick would switch them back).
pub fn take_choices(saves: &mut WorldSaves, material: &mut usize, tools: &mut Tools) {
    let Some(c) = saves.take_choices() else {
        return;
    };
    if let Some(k) = PLACEABLE.iter().position(|b| *b as u8 == c.place_material) {
        *material = k;
    }
    tools.place = c.place_tool;
    tools.remove = c.remove_tool;
}

/// A file size for people: "812 bytes", "3.6 KB", "41 KB", "1.2 MB".
pub fn size_text(bytes: u64) -> String {
    let kb = bytes as f64 / 1024.0;
    if bytes < 1024 {
        format!("{bytes} bytes")
    } else if kb < 10.0 {
        format!("{kb:.1} KB")
    } else if kb < 1024.0 {
        format!("{kb:.0} KB")
    } else {
        format!("{:.1} MB", kb / 1024.0)
    }
}

/// About how many characters fit on one line of the F5 panel (for wrapping long sentences there).
const PANEL_LINE_CHARS: usize = 60;

/// Split `text` into lines of at most `width` characters, breaking at spaces (a longer word gets a line of its own).
fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if line.chars().count() + 1 + word.chars().count() <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines
}

/// The F5 World tab: what's saved, and the buttons. Returns the button pressed (or the backups number changed).
pub fn world_section(ui: &mut Ui, info: &WorldInfo) -> Option<WorldAction> {
    let mut action = None;
    ui.label(None, &format!("World: {}", info.name));
    let saved = match info.file {
        Some(f) => {
            let age = SystemTime::now()
                .duration_since(f.modified)
                .map_or(0, |d| d.as_secs());
            format!(
                "Save: saves/{}.sav, {}, saved {}",
                info.name,
                size_text(f.bytes),
                age_text(age)
            )
        }
        None => "Save: none yet".to_string(),
    };
    ui.label(None, &saved);
    if let Some(why) = &info.paused {
        // Outside review SV-01/SV-03: this world's save on disk must not be replaced, so Save is refused.
        ui.label(None, "! Saving this world is paused:");
        for line in wrap_words(why, PANEL_LINE_CHARS) {
            ui.label(None, &line);
        }
    }
    ui.label(
        None,
        if !info.enabled {
            "Saving is off in agent mode and benchmarks."
        } else if info.autosave_on_quit {
            "Saves by itself when you quit (setting: Saves)."
        } else {
            "Saving on quit is OFF (setting: Saves)."
        },
    );
    // Buttons in one row (same_line only between buttons: other widgets span the panel).
    if ui.button(None, "Save now") {
        action = Some(WorldAction::SaveNow);
    }
    ui.same_line(0.0);
    if ui.button(None, "Load (this world's save)") {
        action = Some(WorldAction::Load);
    }
    ui.same_line(0.0);
    if ui.button(None, "New world") {
        action = Some(WorldAction::NewWorld);
    }
    ui.label(
        None,
        "New world saves this one first, then starts it fresh.",
    );
    ui.separator();
    let mut keep = info.keep_backups as f32;
    crate::debug_panel::slider(ui, hash!(), "keep backups", 0.0..20.0, &mut keep);
    if keep.round() as i64 != info.keep_backups {
        action = Some(WorldAction::KeepBackups(keep.round() as i64));
    }
    ui.label(None, "Older copies: <world>.sav.1 is the newest.");
    if info.keep_backups == 0 {
        ui.label(None, "! At 0 a bad save can't be undone.");
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_naturally() {
        assert_eq!(size_text(812), "812 bytes");
        assert_eq!(size_text(3679), "3.6 KB");
        assert_eq!(size_text(41 * 1024), "41 KB");
        assert_eq!(size_text(1_300_000), "1.2 MB");
    }

    #[test]
    fn long_sentences_wrap_at_spaces() {
        assert_eq!(
            wrap_words("saving is paused for this world", 12),
            ["saving is", "paused for", "this world"]
        );
        assert_eq!(wrap_words("", 10), Vec::<String>::new());
    }

    /// Saving for a test: saves go to `folder` (under `target/`, never `saves/`), and saving is on.
    fn test_saves(folder: PathBuf) -> WorldSaves {
        let mut w = WorldSaves::new("test");
        (w.dir, w.enabled) = (folder, true);
        w
    }

    #[test]
    fn a_failed_quit_save_needs_a_second_press_to_quit() {
        // Hearty's choice Q-0023 (outside review SV-02): if the save on quitting fails, the window stays open and
        // says why; the second press quits without saving. Here the save fails because the saves "folder" is a file.
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/agent/test-saves");
        std::fs::create_dir_all(&root).unwrap();
        let not_a_folder = root.join(format!("quit-gate-{}.txt", std::process::id()));
        std::fs::write(&not_a_folder, "a file where the saves folder should be").unwrap();
        let scenarios = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let (mut session, _) = Session::start(scenarios, "default");
        let settings = Settings::new(sa_settings::spike0_defs());
        let mut saves = test_saves(not_a_folder.clone());
        assert!(
            !saves.ready_to_quit(&mut session, &settings),
            "first press: stays open"
        );
        let (line, _, secs) = saves.status.clone().unwrap();
        assert!(
            line.contains("Couldn't save") && line.contains("Esc again"),
            "{line}"
        );
        assert!(
            secs.is_infinite(),
            "the line stays up until something else is said"
        );
        assert!(
            saves.ready_to_quit(&mut session, &settings),
            "second press: quits"
        );
        let _ = std::fs::remove_file(&not_a_folder);
        // And when saving works, one press saves and quits.
        let folder = root.join(format!("quit-gate-ok-{}", std::process::id()));
        let mut saves = test_saves(folder.clone());
        assert!(saves.ready_to_quit(&mut session, &settings));
        assert!(sa_save::save_path(&folder, "default").exists());
        sa_save::remove_save_files(&folder, "default");
        let _ = std::fs::remove_file(folder.join("last.txt"));
        let _ = std::fs::remove_dir(&folder);
    }

    /// E-0025 (M3 run 6a): a window that doesn't save (an agent script, a benchmark) leaves driftmail to whoever set
    /// it. Before the fix, the script's runner pointing it at its outbox every tick and this posting "nowhere" every
    /// frame logged "driftmail on" and "driftmail off" once a frame each.
    #[test]
    fn a_window_that_doesnt_save_leaves_driftmail_alone() {
        let scenarios = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let (mut session, _) = Session::start(scenarios, "default");
        let settings = Settings::new(sa_settings::spike0_defs());
        let mut saves = WorldSaves::new("test");
        saves.enabled = false; // as with --agent or --bench-seconds
        let outbox =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/agent/test-outbox");
        session.take_log_notes();
        for _ in 0..5 {
            session.post_driftmail_to(Some(&outbox)); // the script's runner, every tick
            saves.tick(1.0 / 60.0, &mut session, &settings); // the window, every frame
        }
        let notes: Vec<String> = session.take_log_notes().into_iter().map(|n| n.1).collect();
        let driftmail = notes.iter().filter(|n| n.starts_with("driftmail")).count();
        assert_eq!(
            driftmail, 1,
            "only the first 'on' is a real change: {notes:?}"
        );
    }
}
