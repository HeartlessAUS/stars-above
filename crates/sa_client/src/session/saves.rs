//! # Saving and loading the world (M6, plan G-0018)
//!
//! **What Hearty gets:** close the game and it saves by itself; start `run.cmd` again and you're back where you were,
//! down to every pixel, every falling piece and where you stood. F5 → World has Save, Load and New world.
//!
//! **One save per world** (Hearty's choice, Q-0018): a world is named after the scenario it started from
//! (`default`, `collapse-lab`…, see [`world_name`]) and lives in `saves/<world>.sav`, with a few older copies beside
//! it (`.sav.1`, `.sav.2`…; written safely by `sa_save`). `saves/last.txt` names the world saved last.
//!
//! ```text
//!  save:  server.snapshot() + the scenario (as text) + game build and date ──► sa_save ──► saves/<world>.sav
//!  load:  saves/<world>.sav ──► the scenario from INSIDE the save ──► generate the untouched world (base_world)
//!         ──► Server::restore lays the saved chunks over it ──► our copy of the world, our player, the pieces
//! ```
//! The scenario is read from the save, not from `scenarios/`, so editing a scenario file can't change an old save.
//! A save that can't be loaded (broken, from a newer game) changes nothing in the running world: the error says why,
//! and the file is moved aside to `<world>.unloadable-<date>.sav`, which the game never deletes (outside review
//! SV-01, Hearty's choice Q-0023; `sa_save/src/unloadable.rs`). Saving under a name is paused while a save of that
//! name couldn't be read, or loaded with a newer build's part skipped ([`Session::save_paused`]).

use super::{BaseWorld, ClientPiece, ME, Session};
use sa_net::{LocalLink, PiecePose, PlayerInput};
use sa_save::{SaveFile, SaveInfo};
use sa_scenarios::Scenario;
use sa_server::{PLAYER_H, PLAYER_W, Server};
use sa_world::GENERATOR_VERSION;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// A load worked out before the session changes ([`Session::load_save`]): the save's scenario, what the generated
/// world gave, and the restored server.
struct ReadyLoad {
    scenario: Scenario,
    surface: Vec<i64>,
    origin: (i64, i64),
    generate_time: Duration,
    server: Server,
    warnings: Vec<String>,
}

/// How to save (from the Saves settings).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveOptions {
    /// Older copies kept beside the save (setting "Keep backups", 3). 0 = none: a bad save can't be undone.
    pub keep_backups: u32,
    /// Save every chunk, not just the changed ones (setting "Save the whole world", off): bigger, but survives a
    /// change to world generation.
    pub whole_world: bool,
    /// The game build saving (the build stamp's commit), written into the save.
    pub game_build: String,
    /// The time to write into the save (seconds since 1970). None (the game, always): now. Fix run 20: test scripts
    /// give a fixed time, so the same world always makes the same file, byte for byte.
    pub saved_at: Option<u64>,
}

impl Default for SaveOptions {
    fn default() -> Self {
        SaveOptions {
            keep_backups: 3,
            whole_world: false,
            game_build: "unknown".into(),
            saved_at: None,
        }
    }
}

/// What a save did (for the status line, F5 and the harness).
#[derive(Clone, Debug, PartialEq)]
pub struct SaveReport {
    /// The world's name (the file is `<name>.sav`).
    pub name: String,
    /// The file's size, the chunks and pieces in it, and how long saving took (ms).
    pub bytes: u64,
    pub chunks: usize,
    pub pieces: usize,
    pub ms: f64,
    /// Which chunks were saved, as (cx, cy) (the harness checks a dig saved only the chunks it touched).
    pub chunk_list: Vec<(i64, i64)>,
}

/// What a load did.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadReport {
    pub name: String,
    pub bytes: u64,
    pub chunks: usize,
    pub pieces: usize,
    pub ms: f64,
    /// Things that loaded with a caveat (a section skipped, another generator version…), as sentences.
    pub warnings: Vec<String>,
    /// The block and tools our player had chosen (the front end shows and uses them again).
    pub choices: Option<PlayerInput>,
}

/// The name a world is saved under: its scenario's name, or `default` for the built-in default (or any name that
/// can't be a file name).
pub fn world_name(scenario_name: &str) -> String {
    if sa_save::valid_name(scenario_name) {
        scenario_name.to_string()
    } else {
        "default".to_string()
    }
}

/// How the game starts (worked out from the command line, the settings and the saves folder by [`start_plan`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartPlan {
    /// A fresh world from this scenario.
    Fresh(String),
    /// Load this world's save (if that fails, the game starts fresh on the scenario of the same name).
    Load(String),
}

/// How the game starts (plan G-0018's flowchart):
/// - `--load <world>`: that world's save.
/// - `--new`, or `--scenario X`: a fresh world (X, or `default`). Starting a scenario is always fresh.
/// - nothing: the world saved last (`last.txt`), if "Continue your last save" is on and its save exists; otherwise a
///   fresh `default`.
///
/// `args` are the program's arguments (without the program name); `last` is the world named in `last.txt` if its
/// save file exists.
pub fn start_plan(args: &[String], continue_last: bool, last: Option<String>) -> StartPlan {
    let value_after = |flag: &str| {
        let prefix = format!("{flag}=");
        args.iter().enumerate().find_map(|(i, a)| {
            if a == flag {
                args.get(i + 1).cloned()
            } else {
                a.strip_prefix(&prefix).map(str::to_string)
            }
        })
    };
    if let Some(world) = value_after("--load") {
        return StartPlan::Load(world);
    }
    let scenario = value_after("--scenario");
    let new = args.iter().any(|a| a == "--new");
    match (scenario, last) {
        (Some(s), _) => StartPlan::Fresh(s),
        (None, Some(world)) if continue_last && !new => StartPlan::Load(world),
        _ => StartPlan::Fresh("default".into()),
    }
}

/// The world saved last in `dir`, if its save file is there. A newest save stranded in `<name>.sav.tmp` by a crash
/// counts too: it's put back as `<name>.sav` here (outside review SV-02), so the game continues it instead of
/// starting fresh.
pub fn last_save(dir: &Path) -> Option<String> {
    let name = sa_save::read_last(dir)?;
    sa_save::recover_temp(dir, &name);
    sa_save::save_path(dir, &name).exists().then_some(name)
}

/// Seconds since 1970 now (0 if the clock is before that).
fn now_unix_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// What a guest is told when it tries to save or load (M7: a guest has no server; the world is the host's, and only
/// the host saves it).
const GUEST_CANNOT_SAVE: &str =
    "you joined someone else's game: only the host can save or load this world";

impl Session {
    /// This world's save name (see [`world_name`]).
    pub fn world_name(&self) -> String {
        world_name(&self.scenario_name)
    }

    /// Save this world into `dir` (the game uses `saves/` next to `run.cmd`; tests and the harness use a folder under
    /// `target/`): `<world>.sav`, written safely with backups, and `last.txt` updated. A guest can't: the world is
    /// the host's (M7), and the error says so. Flying particles land first (see [`Session::save_file`]). Refused,
    /// with the reason, while saving under this name is paused ([`Session::save_paused`]).
    pub fn save(&mut self, dir: &Path, opts: &SaveOptions) -> Result<SaveReport, String> {
        let started = Instant::now();
        let name = self.world_name();
        if let Some(why) = self.save_blocks.get(&name) {
            return Err(why.clone());
        }
        let file = self.save_file(opts).ok_or(GUEST_CANNOT_SAVE)?;
        let bytes = file.to_bytes().map_err(|e| e.to_string())?;
        sa_save::write_save(dir, &name, &bytes, opts.keep_backups).map_err(|e| e.to_string())?;
        sa_save::write_last(dir, &name).map_err(|e| e.to_string())?;
        // HS-0: the save on disk holds the out-tray, so what's in it may go now (`space/out_tray.rs`).
        if let Some(server) = self.server.as_mut() {
            server.saved_to_disk();
            server.post_mail();
        }
        Ok(SaveReport {
            name,
            bytes: bytes.len() as u64,
            // Spike 1 bridge K3: sky chunks (section `!sky`) count as chunks too.
            chunks: file.chunks.len() + file.sky.chunks.len(),
            pieces: file.pieces.pieces.len(),
            ms: started.elapsed().as_secs_f64() * 1000.0,
            chunk_list: (file.chunks.iter())
                .map(|c| (c.cx as i64, c.cy as i64))
                .chain(file.sky.chunks.iter().map(|c| (c.cx as i64, c.cy as i64)))
                .collect(),
        })
    }

    /// Every player's state on the server (the harness's `SameAsSaved` check compares them). Host only (a guest:
    /// none).
    pub fn server_players(&self) -> Vec<sa_net::PlayerState> {
        self.srv().map_or_else(Vec::new, super::ServerRead::players)
    }

    /// Everything a save of this world holds: the server's snapshot plus the scenario and who saved it when. None for
    /// a guest (M7): it has no server, the world is the host's.
    ///
    /// The snapshot lands every flying particle first (M4 slices 3–4, `Server::snapshot`). WHY the news goes out at
    /// once (`Server::send_news_now`) instead of with the next tick: so our copy equals the saved world at the moment
    /// of saving, as the harness's `SameAsSaved` (and a load straight after) expects.
    pub fn save_file(&mut self, opts: &SaveOptions) -> Option<SaveFile> {
        if !self.has_server() {
            return None; // a guest has no server: nothing to save
        }
        self.bring_server_home(); // G-0037: a save needs the server here, exactly up to date
        self.rec_event(crate::recorder::RecEvent::Saved); // report key: a save lands particles; replayed here
        let server = self.server.as_mut()?;
        let mut file = server.snapshot(opts.whole_world);
        for m in server.send_news_now() {
            self.receive(m);
        }
        file.info = SaveInfo {
            game_build: opts.game_build.clone(),
            saved_unix_s: opts.saved_at.unwrap_or_else(now_unix_s),
        };
        file.world.scenario_name = self.scenario_name.clone();
        file.world.scenario_ron = ron::to_string(&self.scenario).unwrap_or_default();
        file.world.generator_version = GENERATOR_VERSION;
        Some(file)
    }

    /// Load world `name`'s save from `dir` in place of the world we're in. If anything is wrong with it, the world we
    /// are in doesn't change and the error says why in a sentence. A guest can't (M7: the world is the host's).
    /// Hosting, the connected guests are welcomed again on the loaded world (`install_server`), like after a new
    /// scenario.
    ///
    /// **A save that fails to load is never put at risk** (outside review SV-01, Hearty's choice Q-0023): one that
    /// was read but can't be used (a newer build's, or damaged) is moved aside to `<name>.unloadable-<date>.sav`,
    /// which the game never deletes; one the disk wouldn't let us read stays where it is, and saving under its name
    /// is paused for this session ([`Session::save_paused`]), so a fresh world can't replace it.
    pub fn load_save(&mut self, dir: &Path, name: &str) -> Result<LoadReport, String> {
        if self.guest.is_some() {
            return Err(GUEST_CANNOT_SAVE.into());
        }
        let started = Instant::now();
        // A newest save stranded in `.sav.tmp` by a crash is put back first (outside review SV-02).
        let mut warnings: Vec<String> = sa_save::recover_temp(dir, name).into_iter().collect();
        let bytes = match sa_save::read_save(dir, name) {
            Ok(b) => b,
            Err(e) => return Err(self.couldnt_read(name, e)),
        };
        let loaded = match SaveFile::load_bytes(&bytes) {
            Ok(read) => read,
            Err(e) => {
                return Err(self.keep_aside(dir, name, &e.to_string(), e.from_a_newer_game()));
            }
        };
        let (file, skipped) = (loaded.file, loaded.skipped);
        warnings.extend(loaded.warnings);
        let mut ready = match self.prepare_load(&file) {
            Ok(r) => r,
            Err(why) => return Err(self.keep_aside(dir, name, &why, false)),
        };
        warnings.append(&mut ready.warnings);
        // Everything is ready: only now does the session change (a failure above left it untouched).
        self.save_blocks.remove(name);
        if !skipped.is_empty() {
            warnings.push(self.block_partly_read(name, &skipped));
        }
        let prior = self.prior_tuning(); // report key: the old server's numbers (install_server keeps their net part)
        self.use_loaded(name, &file, ready);
        // HS-0: from now on the out-tray waits for saves (a replay's start, `load_save_bytes`, has none to wait for).
        if let Some(server) = self.server.as_mut() {
            server.saved_to_disk();
        }
        let size = bytes.len() as u64;
        self.loaded_save(name, bytes, prior); // report key: the recorder's start point (`session/recording.rs`)
        let choices = file
            .players
            .iter()
            .find(|p| p.id == ME)
            .map(sa_server::saved_choices);
        Ok(LoadReport {
            name: name.to_string(),
            bytes: size,
            chunks: file.chunks.len() + file.sky.chunks.len(), // the sky's too (Spike 1 bridge K3)
            pieces: file.pieces.pieces.len(),
            ms: started.elapsed().as_secs_f64() * 1000.0,
            warnings,
            choices,
        })
    }

    /// Put a save that [`Session::prepare_load`] got ready into the session: its world, its scenario, its server, our
    /// player and pieces. Shared by [`Session::load_save`] and a replay that starts from a save (report key,
    /// `session/recording.rs`), so both load in exactly the same way.
    fn use_loaded(&mut self, name: &str, file: &SaveFile, ready: ReadyLoad) {
        self.generate_time = ready.generate_time;
        self.surface = ready.surface;
        self.origin = ready.origin;
        self.world = ready.server.world().clone();
        self.link = LocalLink::default();
        self.scenario_name = if file.world.scenario_name.is_empty() {
            name.to_string()
        } else {
            file.world.scenario_name.clone()
        };
        self.scenario = ready.scenario;
        // After the scenario and materials are the save's: the Recipe a guest rebuilds from is the save's scenario.
        self.install_server(ready.server);
        self.after_load();
    }

    /// Report key: load a save from its bytes (a recording's start), exactly as [`Session::load_save`] does once it
    /// has read the file, but with nothing on disk to move aside or pause. Returns the load's warnings.
    pub(super) fn load_save_bytes(
        &mut self,
        name: &str,
        bytes: &[u8],
    ) -> Result<Vec<String>, String> {
        let loaded = SaveFile::load_bytes(bytes).map_err(|e| e.to_string())?;
        let mut ready = self.prepare_load(&loaded.file)?;
        let mut warnings = loaded.warnings;
        warnings.append(&mut ready.warnings);
        self.use_loaded(name, &loaded.file, ready);
        Ok(warnings)
    }

    /// Everything a load needs, worked out WITHOUT touching the session: the save's own scenario, the untouched
    /// world generated from it, and the server restored over that. An error says why in a sentence.
    fn prepare_load(&self, file: &SaveFile) -> Result<ReadyLoad, String> {
        let scenario = saved_scenario(file)?;
        let mut warnings = Vec::new();
        if file.world.generator_version != GENERATOR_VERSION {
            warnings.push(format!(
                "this save was made with world generator version {}, this game has version {}: ground you hadn't touched may look different",
                file.world.generator_version, GENERATOR_VERSION
            ));
        }
        let BaseWorld {
            world,
            surface,
            origin,
            generate_time,
            problems,
        } = self.base_world(&scenario);
        warnings.extend(problems);
        // Spike 1 bridge (T3, SV-05): if the save's gravity can't be read, the world gets its scenario's gravity.
        let g = Some(super::scenario_gravity(scenario.gravity));
        let (server, more) = Server::restore_with_gravity(world, self.materials.clone(), file, g)?;
        warnings.extend(more);
        Ok(ReadyLoad {
            scenario,
            surface,
            origin,
            generate_time,
            server,
            warnings,
        })
    }

    /// The save was read but can't be loaded: move it aside so nothing ever saves over it (see [`Session::load_save`])
    /// and return the sentence for the player, saying where it went. `newer`: a newer build made it (and can still
    /// open it). If it can't be moved, saving under its name is paused instead.
    fn keep_aside(&mut self, dir: &Path, name: &str, why: &str, newer: bool) -> String {
        match sa_save::keep_unloadable(dir, name, why) {
            Ok(path) => {
                let file = path.file_name().unwrap_or_default().to_string_lossy();
                let hint = if newer {
                    format!(
                        "; the newer build that made it can still open it (rename it back to {name}.sav there)"
                    )
                } else {
                    String::new()
                };
                format!(
                    "{why}. It is kept safe as {file} in the saves folder and will never be deleted{hint}"
                )
            }
            Err(e) => {
                self.save_blocks.insert(
                    name.to_string(),
                    format!("saving is paused: your saved world '{name}' couldn't be loaded ({why}) or moved aside ({e}), so this game won't save over it"),
                );
                format!("{why}. It couldn't be moved aside ({e}), so this game won't save over it")
            }
        }
    }

    /// The save's bytes couldn't be read at all. Missing: just say so. Anything else (the disk said no, maybe only for
    /// a moment): the file may be fine, so it stays where it is and saving under its name is paused for this session.
    fn couldnt_read(&mut self, name: &str, e: sa_save::SaveError) -> String {
        if !matches!(e, sa_save::SaveError::Io(_)) {
            return e.to_string();
        }
        self.save_blocks.insert(
            name.to_string(),
            format!("saving is paused: your saved world '{name}' couldn't be read when the game tried to load it ({e}), so this game won't save over it. Restart the game to try loading it again"),
        );
        format!("{e}; saving under this name is paused so this world can't replace it")
    }

    /// The save loaded, but this game had to skip some of its parts (a newer build wrote them): saving here would write
    /// the world WITHOUT them, so saving over `name` is paused (outside review SV-03). Returns the warning sentence.
    fn block_partly_read(&mut self, name: &str, skipped: &[String]) -> String {
        let parts = skipped
            .iter()
            .map(|t| format!("'{t}'"))
            .collect::<Vec<_>>()
            .join(", ");
        let why = format!(
            "saving is paused: world '{name}' was saved by a newer build, and this build had to leave out its {parts} part(s); saving here would erase them. Play on if you like, but open it in the newer build to keep it"
        );
        self.save_blocks.insert(name.to_string(), why.clone());
        why
    }

    /// Why saving this world is paused (a save of the same name that this session couldn't read, or that loaded with
    /// a newer build's part skipped), or None if it can be saved. The F5 World tab shows it.
    pub fn save_paused(&self) -> Option<&str> {
        self.save_blocks.get(&self.world_name()).map(String::as_str)
    }

    /// After a save has been loaded into the server: our player, our pieces, and a fresh start for drawing.
    fn after_load(&mut self) {
        let (cx, cy) = self.start_position();
        let Some(server) = self.server.as_mut() else {
            return; // can't happen: only a session with a server loads
        };
        let me = server.players().into_iter().find(|p| p.id == ME);
        let me = me.unwrap_or_else(|| {
            // A save without our player (it shouldn't happen, but a damaged one might): put us at the start.
            server.add_player(ME, cx - PLAYER_W as f64 / 2.0, cy - PLAYER_H as f64 / 2.0)
        });
        self.prev = me;
        self.now = me;
        self.left_over = 0.0;
        self.latched = PlayerInput::default();
        self.redraw.clear();
        self.pieces = self.pieces_from_server();
        self.particles.clear(); // a save holds none in flight (they land first, `Server::snapshot`)
        self.waves.clear(); // Spike 1 M2 D3: the loaded water starts still (F3 puts the server's springs back)
        self.generation += 1;
    }

    /// Our copy of the server's pieces (as if each had just arrived). Each picture's version moves on from any piece
    /// that had the same id before, so the front end redraws it.
    fn pieces_from_server(&self) -> BTreeMap<u32, ClientPiece> {
        let Some(server) = self.srv() else {
            return BTreeMap::new();
        };
        server
            .pieces()
            .values()
            .map(|p| {
                let pose = PiecePose {
                    id: p.id,
                    x: p.pose.x,
                    y: p.pose.y,
                    angle: p.pose.angle,
                };
                let version = self.pieces.get(&p.id).map_or(0, |old| old.version + 1);
                let piece = ClientPiece {
                    id: p.id,
                    w: p.bitmap.w,
                    h: p.bitmap.h,
                    cells: p.bitmap.cells.clone(),
                    origin: p.origin,
                    pose,
                    prev: pose,
                    version,
                };
                (p.id, piece)
            })
            .collect()
    }

    /// F5 "New world": save this world first (so nothing is lost; it becomes the save's first backup at the next
    /// save), then start its scenario fresh. Returns the save's report and any problems with the scenario. If the
    /// save fails, the world is kept and nothing starts.
    pub fn new_world(
        &mut self,
        dir: &Path,
        opts: &SaveOptions,
    ) -> Result<(SaveReport, Vec<String>), String> {
        let report = self.save(dir, opts)?;
        let name = self.scenario_name.clone();
        // The scenario file as it is now (edits to it apply to new worlds); the one we were playing if it's gone.
        let scenario =
            sa_scenarios::load(&self.scenario_dir, &name).unwrap_or_else(|_| self.scenario.clone());
        let problems = self.load(name, scenario);
        Ok((report, problems))
    }

    /// Start the game on world `name`'s save in `saves_dir` (what `run.cmd` does when "continue last save" is on).
    /// If the save can't be loaded, the game starts fresh on the scenario of that name and the error says why (and
    /// where the save was kept: [`Session::load_save`]).
    pub fn start_from_save(
        scenario_dir: PathBuf,
        saves_dir: &Path,
        name: &str,
    ) -> (Session, Result<LoadReport, String>) {
        // WHY start a fresh world first: a session always has a world, and a broken save must leave a playable one.
        // It costs one extra world generation at start-up (measured in the M6 report).
        let (mut s, problem) = Session::start(scenario_dir, name);
        let loaded = s.load_save(saves_dir, name).map_err(|e| match problem {
            Some(p) => format!("{e}; a fresh world started instead; {p}"),
            None => format!("{e}; a fresh world started instead"),
        });
        (s, loaded)
    }
}

/// The scenario written inside a save (never the file in `scenarios/`, which may have changed since).
fn saved_scenario(file: &SaveFile) -> Result<Scenario, String> {
    let scenario = sa_scenarios::parse(&file.world.scenario_ron)
        .map_err(|e| format!("the save's scenario couldn't be read ({e})"))?;
    if scenario.seed != file.world.seed {
        return Err(format!(
            "the save is damaged (its scenario says seed {}, its world says seed {})",
            scenario.seed, file.world.seed
        ));
    }
    Ok(scenario)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_world::Material;

    fn scenarios() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios")
    }

    /// A fresh, empty saves folder for one test, under the workspace's `target/` (never `saves/`).
    fn saves_dir(test: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/agent/test-saves")
            .join(format!("session-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in std::fs::read_dir(&dir).unwrap().flatten() {
            let _ = std::fs::remove_file(f.path());
        }
        dir
    }

    fn tidy(dir: &Path) {
        for f in std::fs::read_dir(dir).unwrap().flatten() {
            let _ = std::fs::remove_file(f.path());
        }
        let _ = std::fs::remove_dir(dir);
    }

    /// Dig under the player for `ticks` ticks.
    fn dig(s: &mut Session, ticks: u32) {
        let me = s.me();
        let input = PlayerInput {
            dig: true,
            aim_x: me.x + 5.0,
            aim_y: me.y + PLAYER_H as f64 + 3.0,
            ..Default::default()
        };
        for _ in 0..ticks {
            s.step(input);
        }
    }

    #[test]
    fn save_then_load_gives_back_the_same_world_after_more_play() {
        let dir = saves_dir("dig");
        let (mut s, _) = Session::start(scenarios(), "default");
        // Like the harness: rock the planet was made with floating stays put, so only the dig changes chunks.
        s.debug(sa_net::DebugCmd::BreakOffAtLoad(false));
        for _ in 0..60 {
            s.step(PlayerInput::default());
        }
        dig(&mut s, 40);
        let saved = (s.server_full_fingerprint(), s.me(), s.tick_count());
        let report = s.save(&dir, &SaveOptions::default()).unwrap();
        assert_eq!(report.name, "default");
        assert!(report.chunks >= 1 && report.chunks <= 4, "{report:?}");
        assert_eq!(sa_save::read_last(&dir).as_deref(), Some("default"));
        dig(&mut s, 60); // play on: the world moves away from the save
        assert_ne!(s.server_full_fingerprint(), saved.0);
        let generation = s.generation;
        let loaded = s.load_save(&dir, "default").unwrap();
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!((s.server_full_fingerprint(), s.me(), s.tick_count()), saved);
        assert_eq!(
            s.world.fingerprint(),
            s.server_fingerprint(),
            "our copy too"
        );
        assert_eq!(s.generation, generation + 1, "pictures start over");
        tidy(&dir);
    }

    #[test]
    fn a_broken_or_missing_save_changes_nothing_and_says_why() {
        let dir = saves_dir("broken");
        let (mut s, _) = Session::start(scenarios(), "default");
        s.step(PlayerInput::default());
        let before = (s.server_full_fingerprint(), s.generation);
        let e = s.load_save(&dir, "default").unwrap_err();
        assert!(e.contains("no save"), "{e}");
        std::fs::write(
            sa_save::save_path(&dir, "default"),
            b"SA-SAVE\0\x01\0\0\0junk",
        )
        .unwrap();
        let e = s.load_save(&dir, "default").unwrap_err();
        assert!(e.contains("damaged"), "{e}");
        assert_eq!((s.server_full_fingerprint(), s.generation), before);
        // The bad file is never deleted: since the outside review's SV-01 (Hearty's choice Q-0023) it is moved
        // aside, byte for byte, so no later save can rotate it away. (Before: "left where it is".)
        assert!(e.contains("unloadable"), "says where it went: {e}");
        let kept: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|f| {
                std::fs::read(f.path()).ok().as_deref() == Some(&b"SA-SAVE\0\x01\0\0\0junk"[..])
            })
            .map(|f| f.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            kept.len() == 1 && kept[0].starts_with("default.unloadable-"),
            "the bad file is kept aside: {kept:?}"
        );
        tidy(&dir);
    }

    #[test]
    fn the_scenario_comes_from_inside_the_save() {
        // A scenario built in code (no file): its structures must come back from the save alone.
        let dir = saves_dir("scenario");
        let (mut s, _) = Session::start(scenarios(), "default");
        let scenario = sa_scenarios::parse(
            r#"(seed: 3, start_block_x: 100, gravity: 0.5, structures: [(material: "stone", x: 2, y: -3, w: 2, h: 2)])"#,
        )
        .unwrap();
        s.load("my-world".into(), scenario.clone());
        s.step(PlayerInput::default());
        let (ox, oy) = s.origin_px();
        assert_eq!(s.world.get(ox + 16, oy - 24), Material::Stone);
        s.save(&dir, &SaveOptions::default()).unwrap();
        let (mut fresh, _) = Session::start(scenarios(), "default");
        fresh.load_save(&dir, "my-world").unwrap();
        assert_eq!(fresh.scenario, scenario);
        assert_eq!(fresh.scenario_name, "my-world");
        assert_eq!(fresh.server_full_fingerprint(), s.server_full_fingerprint());
        assert_eq!(fresh.tuning().planet_g, 0.5);
        assert_eq!(fresh.origin_px(), s.origin_px());
        tidy(&dir);
    }

    #[test]
    fn new_world_saves_first_then_starts_fresh() {
        let dir = saves_dir("new");
        let (mut s, _) = Session::start(scenarios(), "default");
        let fresh = s.server_full_fingerprint();
        for _ in 0..30 {
            s.step(PlayerInput::default());
        }
        dig(&mut s, 40);
        // WHY wait for flying particles (Spike 1 M1 run 2): a save lands them first (M4 slices 3–4), so the moment
        // saved is "after they landed". With PH-04's substeps a chip from the dig is still in the air at this tick,
        // and comparing with the moment before it landed failed although the save was exact. Same check, made explicit.
        for _ in 0..600 {
            if s.particle_stats().flying == 0 {
                break;
            }
            s.step(PlayerInput::default());
        }
        let dug = s.server_full_fingerprint();
        let (report, problems) = s.new_world(&dir, &SaveOptions::default()).unwrap();
        assert!(problems.is_empty() && report.chunks > 0);
        assert_eq!(s.server_full_fingerprint(), fresh, "a fresh world");
        assert_eq!(s.tick_count(), 0);
        s.load_save(&dir, "default").unwrap();
        assert_eq!(s.server_full_fingerprint(), dug, "the old one was saved");
        tidy(&dir);
    }

    #[test]
    fn starting_from_a_save_continues_it_and_a_bad_one_starts_fresh() {
        let dir = saves_dir("start");
        let (mut s, _) = Session::start(scenarios(), "default");
        for _ in 0..30 {
            s.step(PlayerInput::default());
        }
        dig(&mut s, 40);
        s.save(&dir, &SaveOptions::default()).unwrap();
        let (c, loaded) = Session::start_from_save(scenarios(), &dir, "default");
        assert!(loaded.is_ok(), "{loaded:?}");
        assert_eq!(c.server_full_fingerprint(), s.server_full_fingerprint());
        let (c, loaded) = Session::start_from_save(scenarios(), &dir, "never-saved");
        assert!(loaded.is_err());
        assert_eq!(c.tick_count(), 0, "a fresh world to play in");
        tidy(&dir);
    }

    #[test]
    fn world_names_are_safe_file_names() {
        assert_eq!(world_name("collapse-lab"), "collapse-lab");
        assert_eq!(world_name("built-in default"), "default");
        assert_eq!(world_name("../x"), "default");
    }

    #[test]
    fn the_start_follows_the_flowchart() {
        let args = |s: &str| -> Vec<String> { s.split_whitespace().map(String::from).collect() };
        let last = || Some("collapse-lab".to_string());
        let fresh = |s: &str| StartPlan::Fresh(s.into());
        // run.cmd with nothing: continue the last save, if the setting is on and there is one.
        assert_eq!(
            start_plan(&[], true, last()),
            StartPlan::Load("collapse-lab".into())
        );
        assert_eq!(start_plan(&[], false, last()), fresh("default"));
        assert_eq!(start_plan(&[], true, None), fresh("default"));
        // A scenario, or --new, is always fresh.
        assert_eq!(
            start_plan(&args("--scenario seam-tower"), true, last()),
            fresh("seam-tower")
        );
        assert_eq!(
            start_plan(&args("--scenario=seam-tower"), true, last()),
            fresh("seam-tower")
        );
        assert_eq!(start_plan(&args("--new"), true, last()), fresh("default"));
        assert_eq!(
            start_plan(&args("--new --scenario drop-lab"), true, last()),
            fresh("drop-lab")
        );
        // --load picks a save.
        assert_eq!(
            start_plan(&args("--load water-pool"), false, None),
            StartPlan::Load("water-pool".into())
        );
        assert_eq!(
            start_plan(&args("--load=water-pool"), true, last()),
            StartPlan::Load("water-pool".into())
        );
    }

    /// Where the committed old saves live: `crates/sa_save/tests/fixtures/`.
    fn fixtures() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../sa_save/tests/fixtures")
    }

    /// The format-1 fixture: the drop lab 20 ticks in, its slab falling.
    const V1_FIXTURE: &str = "v1-drop-lab";

    #[test]
    fn the_committed_v1_save_still_loads_and_plays_on() {
        // "Old saves keep loading" (G-0018): a save written by the first save format, committed to the repository,
        // must load in every later game. If this fails after a format change, the change broke old saves: keep
        // reading version 1 (see sa_save/src/format.rs), never rewrite the fixture.
        // WHY from a copy: a save that fails to load is moved aside (outside review SV-01), and that must never
        // happen to the committed fixture itself.
        let copy = saves_dir("v1-fixture");
        std::fs::copy(
            sa_save::save_path(&fixtures(), V1_FIXTURE),
            sa_save::save_path(&copy, V1_FIXTURE),
        )
        .unwrap();
        let (mut s, _) = Session::start(scenarios(), "default");
        let loaded = s.load_save(&copy, V1_FIXTURE).unwrap();
        tidy(&copy);
        // The only warning allowed is a newer world generator (untouched ground may then differ).
        assert!(
            loaded.warnings.iter().all(|w| w.contains("generator")),
            "{:?}",
            loaded.warnings
        );
        let bytes = std::fs::read(sa_save::save_path(&fixtures(), V1_FIXTURE)).unwrap();
        let (file, _) = SaveFile::from_bytes(&bytes).unwrap();
        assert_eq!(
            (file.world.scenario_name.as_str(), file.sim.tick),
            ("drop-lab", 20)
        );
        for c in &file.chunks {
            assert_eq!(
                s.world.chunk_cells(c.cx as i64, c.cy as i64),
                &c.cells[..],
                "saved chunk ({}, {}) is in the world exactly",
                c.cx,
                c.cy
            );
        }
        let me = &file.players[0];
        assert_eq!((s.me().x, s.me().y, s.me().vy), (me.x, me.y, me.vy));
        assert_eq!(s.server_pieces().len(), 1, "the falling slab");
        assert_eq!(s.tick_count(), 20);
        // And it plays on: the slab lands (and, since M4 slices 3–4, settles back into pixels), nothing made or lost.
        // Merge note: every material but air (index 0). A settling piece writes its pixels into air cells, so the
        // air count drops by the piece's size; every real material's total stays exactly as it was.
        let totals = s.material_totals();
        for _ in 0..400 {
            s.step(PlayerInput::default());
        }
        assert_eq!(s.material_totals()[1..], totals[1..]);
        assert!(s.server_pieces().values().all(|p| p.asleep), "landed");
    }

    /// Not a check: writes the format-1 fixture (once, when format 1 was made). It refuses to overwrite it: a fixture
    /// rewritten by a newer game proves nothing. Run with
    /// `cargo test -p sa_client -- --ignored write_the_v1_fixture`.
    #[test]
    #[ignore]
    fn write_the_v1_fixture() {
        let path = sa_save::save_path(&fixtures(), V1_FIXTURE);
        assert!(
            !path.exists(),
            "{} exists: never rewrite a fixture",
            path.display()
        );
        let (mut s, _) = Session::start(scenarios(), "drop-lab");
        s.debug(sa_net::DebugCmd::BreakOffAtLoad(false)); // like the harness: only the slab falls
        for _ in 0..20 {
            s.step(PlayerInput::default());
        }
        assert_eq!(s.server_pieces().len(), 1, "the slab is falling");
        let opts = SaveOptions {
            game_build: "fixture".into(),
            ..SaveOptions::default()
        };
        let bytes = s.save_file(&opts).unwrap().to_bytes().unwrap();
        std::fs::create_dir_all(fixtures()).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        println!("wrote {} ({} bytes)", path.display(), bytes.len());
    }
}
