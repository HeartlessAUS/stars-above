//! A play session: the built-in server, the link to it, and this client's copy of the world.
//!
//! **Single-player is multiplayer with one player.** The session runs a real [`Server`] and only talks to it
//! through messages ([`LocalLink`]): each tick it sends the player's input and receives changed chunks and player
//! positions. The client keeps its own copy of the world (`world`), updated only from those messages. That's
//! exactly what a second player over the network will do in M7, so nothing here needs rewriting then.
//!
//! The front end calls [`Session::update`] every frame with the time that passed and what the player is
//! pressing; the session runs as many 60 Hz ticks as are due. Between ticks, [`Session::player_draw_pos`] blends
//! the last two positions so movement looks smooth at any frame rate.
//!
//! **Starting a scenario** (M3): the planet is generated from the seed (and, Spike 1 M2, the scenario's `planet`: a
//! sea at its level, if it asks for one), then the scenario's `structures` are built
//! into it (see [`sa_scenarios::Structure`]): first the ones that stay put (stone floors, air pockets), then the
//! ones that move (sand, water, crumbs), and the sand simulation is woken there so they settle. The materials come
//! from `data/materials.ron` (next to the `scenarios` folder), or the built-in table if that file is missing. The
//! scenario's gravity is held to the F5 panel's range ([`scenario_gravity`]).
//!
//! **Live reload** (idea I-0054): [`Session::watch_data_files`] looks at the materials file's date once a second
//! and reloads it when it changes, so tuning colours, weights and flow is edit-save-look instead of
//! quit-edit-restart. [`Session::reload_materials`] does the same on demand (F5 button). A broken file keeps the old
//! values and says why in [`Session::data_status`]. Both copies change together: ours (for drawing) and the
//! server's (for the rules). The front end only watches while the "Reload data files" setting is on; test scripts
//! never watch, so they stay repeatable.
//!
//! **Saves** (M6, `session/saves.rs`): [`Session::save`], [`Session::load_save`], [`Session::new_world`] and
//! [`Session::start_from_save`]. A loaded save starts from the same untouched world a fresh start does
//! (`base_world`), with the saved changes laid over it. Only a session with a server (Solo or Host) saves or loads:
//! a guest's world is the host's.
//!
//! **Roles** (M7, G-0017): a session is **Solo** (the built-in server, only us), **Host** (the same, plus guests
//! connected through `sa_link`'s [`NetHost`]: each tick it reads their messages, ticks the server, and sends each
//! guest its outbox's messages) or **Guest** (no server at all: it builds the planet from the host's `Welcome` and
//! keeps its copy up to date from the host's messages; see `net_view.rs`). Server-reading accessors give a guest
//! empty or default answers ("host only"): the guest has no server to read. Our own player is `me_id` (0 alone or
//! hosting; 1, 2… as a guest). A fresh start and a loaded save both hand their new server over in
//! `install_server`, which tells it how a guest rebuilds the world (`Recipe`) and welcomes connected guests again.
//! Step C (`net_play.rs`): hosting and joining over real UDP on this PC, stopping, leaving, other players drawn
//! blended between positions, and what the F5 Network tab shows.

use net_view::GuestLink;
pub use net_view::{GuestStatus, INPUTS_PER_MESSAGE, SPAWN_BLOCKS_RIGHT};
use sa_link::{HostEvent, NetHost, NetJoin};

mod net_play;
mod net_view;
pub use net_play::{GuestRow, new_person_key};
use sa_net::{
    ClientMsg, LocalLink, ParticleDot, PiecePose, PlayerId, PlayerInput, PlayerState, ServerMsg,
};
use sa_scenarios::{Scenario, Structure};
use sa_server::{
    PLANET_G_MAX, PLANET_G_MIN, PLAYER_H, PLAYER_W, Recipe, Server, SimStats, Support,
    SupportStats, TICK_DT,
};
use sa_world::{
    BLOCK_PX, BUILT, Behaviour, FIXED, LOOSE, Material, MaterialTable, PlanetRecipe, World,
    WorldSize, generate_with, shortest_dx, wrap_x,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// What this session is (see the file header).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The built-in server and only us.
    Solo,
    /// The built-in server, with guests over the network.
    Host,
    /// Joined someone else's game: no server here.
    Guest,
}

/// A guest has no server, so it has no pieces of its own to lend out (see [`Session::server_pieces`]).
static NO_PIECES: BTreeMap<u32, sa_server::Piece> = BTreeMap::new();

/// How often (seconds) [`Session::watch_data_files`] looks at the data files' dates.
pub const DATA_CHECK_S: f64 = 1.0;

/// How far (pixels) round the player a materials reload wakes the sand simulation: about one screen.
/// WHY not the whole planet: if a change makes something move (dirt set to fall, say), waking everything at once
/// would drop the whole world in one burst. Elsewhere the change shows up as soon as anything nearby moves.
const RELOAD_WAKE_PX: (i64, i64) = (640, 360);

/// A scenario's gravity, held to the range the F5 panel allows (0.05 to 5 g). WHY: a scenario could say 0 g, which
/// the panel can't; then sand and water would never fall or level, and the simulation would never go back to sleep
/// (review V-0007, finding 6). A number that isn't a number (a broken file) means Earth, 1 g.
pub fn scenario_gravity(g: f64) -> f64 {
    if g.is_finite() {
        g.clamp(PLANET_G_MIN, PLANET_G_MAX)
    } else {
        1.0
    }
}

/// The result of the last data reload, for the overlay.
#[derive(Clone, Debug)]
pub struct DataStatus {
    /// true = reloaded; false = the file is broken or missing and the old values are still in use.
    pub ok: bool,
    /// What happened, in a sentence.
    pub text: String,
    /// When it happened (the overlay shows "3 s ago").
    pub at: Instant,
}

/// Our player's id alone or hosting (the host is always 0). A guest's own id is [`Session::me_id`].
pub const ME: PlayerId = 0;

/// The loaded world and everything derived from it.
///
/// Fix run 5 (WHY the three big parts are boxed): a `Session` used to be ~35 KB held in place, and a scenario load or
/// a replay swaps whole sessions, so an optimised build could hold several copies on the stack in one frame. That
/// overflowed Windows' 1 MB main-thread stack during an agent-window replay. With the server (~18 KB) and the two
/// network ends (~10 KB and ~3.5 KB) on the heap, a `Session` is ~4.5 KB wherever it's moved; the 8 MB stack
/// `apps/mq_client/build.rs` asks for stays as a safety margin, not the fix. (`session_stays_small` checks the size.)
pub struct Session {
    /// This client's copy of the world, kept in step by the server's messages.
    pub world: World,
    /// The built-in server (Solo and Host). None for a guest: the game runs on the host's PC.
    server: Option<Box<Server>>,
    link: LocalLink,
    /// M7: the host's end of the link to its guests (Host), or the guest's end and its join state (Guest).
    host: Option<Box<NetHost>>,
    guest: Option<Box<GuestLink>>,
    /// Our own player (0 alone or hosting; given by the host's `Welcome` as a guest).
    me_id: PlayerId,
    /// Every player's latest state, from the server's `Players` messages (ours included).
    players: BTreeMap<PlayerId, PlayerState>,
    /// The other players as drawn, blended between positions (M7 step C, `net_play.rs`).
    others: net_play::Others,
    /// The server's tick in the last `Players` message (a guest's clock).
    last_tick: u64,
    /// A guest's copy of the feel numbers (the defaults until the host sends its own: M7 step C).
    guest_tuning: sa_server::Tuning,
    pub scenario_name: String,
    pub scenario: Scenario,
    /// Goes up each time a new world is loaded, so cameras and pictures know to start over.
    pub generation: u32,
    /// The **backdrop line**: the planet's original ground height in every pixel column, from generation. Air
    /// above it is drawn as sky, air below it as dark underground backdrop. It never changes with digging or
    /// building, so a block placed in the sky doesn't turn the air under it into "cave" (the Terraria approach).
    pub surface: Vec<i64>,
    /// How long the last world took to generate (shown in logs and benchmarks).
    pub generate_time: Duration,
    pub scenario_dir: PathBuf,
    /// Scenario names for the number keys (1 = first).
    pub scenario_names: Vec<String>,
    /// What each material looks like and does (data/materials.ron). The server uses its own copy.
    pub materials: MaterialTable,
    /// Problems reading data/materials.ron (empty when it loaded cleanly). Front ends print them.
    pub material_warnings: Vec<String>,
    /// Goes up each time the materials are reloaded, so pictures know to redraw with the new colours.
    pub materials_version: u32,
    /// The last reload's result (None = no reload yet this session).
    pub data_status: Option<DataStatus>,
    /// Where the materials file is, and its date when it was last read (None = it didn't exist).
    materials_path: PathBuf,
    materials_seen: Option<SystemTime>,
    /// The last reload failed: keep retrying each check (the file may have been read half-saved).
    materials_failed: bool,
    /// The file was broken at the start and hasn't loaded since: we're on the built-in materials (for messages).
    on_builtin: bool,
    /// Seconds until the next look at the data files' dates.
    data_check_in: f64,
    /// The scenario's start corner in world pixels: what structures and `AimStart` are measured from.
    origin: (i64, i64),
    /// Our player's state at the last two ticks (for smooth drawing between ticks).
    prev: PlayerState,
    now: PlayerState,
    /// Time not yet used up by whole ticks.
    left_over: f64,
    /// Chunks whose pictures need redrawing (changed, or a neighbour's edge/sky changed).
    redraw: BTreeSet<(i64, i64)>,
    /// Presses seen since the last tick. Frames are far more frequent than ticks (thousands vs 60 per second),
    /// so a quick click or tap could start and end between two ticks; remembering it here means the next tick
    /// still gets it.
    latched: PlayerInput,
    /// Falling pieces as the server last described them (M4 slice 2), by id. Drawn by the front end on top of the
    /// world; never part of `world` (the server keeps their pixels out of the grid too).
    pub pieces: BTreeMap<u32, ClientPiece>,
    /// Flying pixel particles as the server last listed them (M4 slices 3–4; `ParticleFrame`): one pixel each, drawn
    /// on top of the world. Never part of `world` until they land (then a chunk message brings the pixel).
    pub particles: Vec<ParticleDot>,
    /// Save names this session must not save over, and why (outside review SV-01/SV-03, `session/saves.rs`): a save
    /// the disk wouldn't let us read, or one that loaded with a newer build's part skipped.
    save_blocks: BTreeMap<String, String>,
    /// Spike 1 M2 run 2 (D3): this window's surface springs, run from the server's wave kicks (`waves.rs`).
    pub waves: crate::waves::ClientWaves,
    /// Report key (G-0026 step 1, `session/recording.rs`): what the world was last loaded from (kept on every load,
    /// so the recorder can be switched on right after it), and the recorder itself (None = off, the default).
    start_point: Option<crate::recorder::Start>,
    recorder: Option<crate::recorder::Recorder>,
    /// Report key run 2 (`session/log_notes.rs`): F5 changes, presets, saves, loads and reloads since someone last
    /// took them, for the gameplay log (at most `log_notes::KEEP`, oldest dropped).
    log_notes: Vec<(u64, String)>,
    /// Fix run 10b (E-0061, `session/place_watch.rs`): which tool the place key used, for the log and detector #11.
    place_watch: place_watch::PlaceWatch,
    /// G-0037: the simulation thread, when the window's `sim.own_thread` is on and we play alone (`session/sim_play.rs`;
    /// all empty in plain mode, which the harness always uses).
    sim: sim_play::SimSide,
    /// Spike 1 M4 slice 4: this window's own wind (grass, rain and streaks ask it; `session/wind.rs`).
    own_wind: wind::OwnWind,
    /// Fix run 22: grains fast bodies have just cleared, drawn until the bodies are (`session/swept.rs`).
    swept: swept::Swept,
}

/// Report key run 2: the look after each tick in [`Session::update_watched`] (the session, the tick's time in µs).
type TickWatch<'a> = Option<&'a mut dyn FnMut(&Session, u64)>;

/// A falling piece on the client: its pixels (exactly as they were in the world) and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientPiece {
    pub id: u32,
    /// `w` × `h` pixel bytes, row by row, 0 = empty.
    pub w: i64,
    pub h: i64,
    pub cells: Vec<u8>,
    /// The world pixel the top-left came from (so the shading noise keeps its look as it falls).
    pub origin: (i64, i64),
    /// Where it is now and where it was a tick ago (for smooth drawing between ticks).
    pub pose: PiecePose,
    pub prev: PiecePose,
    /// Goes up when the pixels change (pictures redraw).
    pub version: u32,
}

/// What [`Session::base_world`] hands back: the scenario's world before anything has happened in it.
struct BaseWorld {
    world: World,
    /// The backdrop line (see [`Session::surface`]).
    surface: Vec<i64>,
    /// The scenario's start corner (see [`Session::origin_px`]).
    origin: (i64, i64),
    generate_time: Duration,
    /// Problems with the scenario's structures (an unknown material name).
    problems: Vec<String>,
}

// Saving and loading this session's world (M6): `session/saves.rs`.
mod saves;
// M5: the scenario's ships, and the ship numbers for the harness and the F5 Ship tab (`session/ships.rs`).
mod ships;
// Spike 1 M1: the flown ship's laps and the space numbers for the harness and the F5 Space tab (`session/space.rs`).
mod space;
// Spike 1 bridge: the sky's stored chunks for the harness and F3 (`session/sky.rs`).
mod sky;
// Spike 1 M3 (B4): drawing a player aboard a ship on our own copy of its deck (`session/aboard_view.rs`).
mod aboard_view;
// Report key (G-0026 step 1): the recorder's hooks and playing a recording back (`session/recording.rs`).
mod recording;
// Report key (G-0026 step 3): what the gameplay log reads from the server (`session/flight.rs`).
mod flight;
// Report key run 2: F5 changes, presets, saves and loads noted for the gameplay log; the game's watched update
// (`session/log_notes.rs`).
mod log_notes;
mod place_watch; // fix run 10b (E-0061): the place key's tool in the gameplay log, detector #11
// Spike 1 M3 run 4 (D6): ships' rooms and room water as this window knows them (`session/room_view.rs`).
mod back_view;
mod bodies_view; // plan G-0045 slice 5: the report's "one kind of body" line
mod crumbs_view; // background walls part B (G-0039): the collected tally, F3 and report lines
mod room_view; // background walls (G-0039): F3 and report lines
pub use room_view::{GuestRooms, ShipRoomMap, water_key};
// G-0037 (idea I-0153 step 1): the simulation thread itself (`session/sim_thread.rs`) and how the session uses it
// (`session/sim_play.rs`).
mod sim_play;
mod sim_thread;
mod swept; // fix run 22: grains a fast body has cleared but isn't drawn over yet
mod wind; // Spike 1 M4: the wind at the player (F3, F5, logs), a scenario's starting weather
pub use saves::{
    LoadReport, SaveOptions, SaveReport, StartPlan, last_save, start_plan, world_name,
};
pub use sim_play::{SimThreadOptions, SimThreadStats};
use sim_thread::ServerRead;
pub use wind::skip_words;
pub(crate) use wind::weather_words;

impl Session {
    /// Start with the named scenario. If it can't be loaded, use the built-in default and return the reason.
    pub fn start(scenario_dir: PathBuf, wanted: &str) -> (Session, Option<String>) {
        let (name, scenario, problem) = match sa_scenarios::load(&scenario_dir, wanted) {
            Ok(s) => (wanted.to_string(), s, None),
            Err(e) => (
                "built-in default".to_string(),
                Scenario::default(),
                Some(format!("{e}; using the built-in default")),
            ),
        };
        let materials_file = materials_path(&scenario_dir);
        let materials_seen = modified(&materials_file);
        // A broken or missing file: play with the built-in materials, show the problem (in red, from data_status),
        // and keep watching, so saving a fixed file picks it up.
        let (materials, material_warnings, startup_problem) = match read_materials(&materials_file)
        {
            Ok((table, warnings)) => (table, warnings, None),
            Err(e) => {
                let text = format!("{e}; using the built-in materials");
                (MaterialTable::builtin(), vec![text.clone()], Some(text))
            }
        };
        // (Merge note: M7 builds every session through `Session::empty`, so s34's `particles` field starts there.)
        let mut s = Session::empty(scenario_dir, materials);
        s.material_warnings = material_warnings;
        s.data_status = startup_problem.clone().map(|text| DataStatus {
            ok: false,
            text,
            at: Instant::now(),
        });
        s.materials_path = materials_file;
        s.materials_seen = materials_seen;
        s.materials_failed = startup_problem.is_some();
        s.on_builtin = startup_problem.is_some();
        s.server = Some(Box::new(Server::new(s.world.clone())));
        let structure_problems = s.load(name, scenario);
        let problem = match (problem, structure_problems.is_empty()) {
            (p, true) => p,
            (None, false) => Some(structure_problems.join("; ")),
            (Some(p), false) => Some(format!("{p}; {}", structure_problems.join("; "))),
        };
        (s, problem)
    }

    /// A session with nothing loaded yet: a one-chunk world of air, no server, no link.
    fn empty(scenario_dir: PathBuf, materials: MaterialTable) -> Session {
        let tiny = World::new_filled(
            WorldSize {
                chunks_x: 1,
                chunks_y: 1,
            },
            0,
            Material::Air,
        );
        Session {
            server: None,
            world: tiny,
            link: LocalLink::default(),
            host: None,
            guest: None,
            me_id: ME,
            players: BTreeMap::new(),
            others: net_play::Others::default(),
            last_tick: 0,
            guest_tuning: sa_server::Tuning::default(),
            scenario_name: String::new(),
            scenario: Scenario::default(),
            generation: 0,
            surface: Vec::new(),
            generate_time: Duration::ZERO,
            scenario_names: sa_scenarios::list(&scenario_dir),
            materials_path: materials_path(&scenario_dir),
            scenario_dir,
            materials,
            material_warnings: Vec::new(),
            materials_version: 0,
            data_status: None,
            materials_seen: None,
            materials_failed: false,
            on_builtin: false,
            data_check_in: DATA_CHECK_S,
            origin: (0, 0),
            prev: PlayerState::default(),
            now: PlayerState::default(),
            left_over: 0.0,
            redraw: BTreeSet::new(),
            latched: PlayerInput::default(),
            pieces: BTreeMap::new(),
            particles: Vec::new(),
            save_blocks: BTreeMap::new(),
            waves: Default::default(),
            start_point: None,
            recorder: None,
            log_notes: Vec::new(),
            place_watch: Default::default(),
            sim: Default::default(),
            own_wind: Default::default(),
            swept: Default::default(),
        }
    }

    /// Join someone else's game as a guest (M7) through `join` (in memory for the harness; UDP since step C). There is
    /// no world until the host's `Welcome` arrives (a few ticks); then the planet is built from the host's scenario
    /// and kept up to date from its messages. Until then the world is one render tile of air (512 × 512 px), so a
    /// window can draw it (its pictures are made of whole tiles).
    pub fn guest(scenario_dir: PathBuf, join: NetJoin) -> Session {
        let mut s = Session::empty(scenario_dir, MaterialTable::builtin());
        let tile = (crate::view::TILE_PX / sa_world::CHUNK_PX) as u32;
        let size = WorldSize {
            chunks_x: tile,
            chunks_y: tile,
        };
        s.world = World::new_filled(size, 0, Material::Air);
        s.surface = surface_of(&s.world); // all sky
        s.guest = Some(Box::new(GuestLink::new(join)));
        s.scenario_name = "joining…".into();
        s
    }

    /// What this session is: alone, hosting, or a guest.
    pub fn role(&self) -> Role {
        if self.guest.is_some() {
            Role::Guest
        } else if self.host.is_some() {
            Role::Host
        } else {
            Role::Solo
        }
    }

    /// Our own player's id (0 alone or hosting).
    pub fn me_id(&self) -> PlayerId {
        self.me_id
    }

    /// Start hosting (M7): guests may join through the returned link from now on. `build` is this program's build
    /// name; a guest must say the same. Does nothing for a guest; already hosting keeps the old link.
    pub fn start_hosting(&mut self, build: &str) {
        self.bring_server_home(); // G-0037: hosting runs in plain mode (the network ends live on this thread)
        let Some(server) = self.server.as_deref() else {
            return;
        };
        if self.host.is_none() {
            // WHY the top of the F5 range, not today's budget: renet's own allowance is fixed when the link starts,
            // and it must never be the one that throttles, even after F5 raises the budget (our outbox does that).
            let most = (sa_server::NET_BUDGET_MAX_KB * 1000) as u32;
            let host = NetHost::new(build, most, server.tuning.net.max_players);
            self.host = Some(Box::new(host));
        }
    }

    /// Take the server out and let the rest of the session go (None for a guest). For the server load bench
    /// (`sa_loadtest`): it builds each planet exactly as the game does, then ticks many servers without any window.
    pub fn into_server(mut self) -> Option<Server> {
        self.bring_server_home(); // the simulation thread may be holding it (never in the bench)
        self.server.map(|s| *s)
    }

    /// The host's end of the link (None unless hosting): the harness connects in-memory guests through it.
    pub fn net_host_mut(&mut self) -> Option<&mut NetHost> {
        self.host.as_deref_mut()
    }

    /// The guest's end of the link (None unless a guest).
    pub fn net_join_mut(&mut self) -> Option<&mut NetJoin> {
        self.guest.as_deref_mut().map(|g| &mut g.join)
    }

    /// What this session reads from its built-in server (not a guest): the server itself in plain mode, or, while the
    /// simulation thread owns it (G-0037), the copy of its numbers made after the last tick we applied.
    pub(crate) fn srv(&self) -> Option<&dyn ServerRead> {
        if let Some(s) = self.server.as_deref() {
            return Some(s);
        }
        self.sim.view.as_deref().map(|v| v as &dyn ServerRead)
    }

    /// Generate the scenario's planet, build its structures, start a server for it, and put our player at the
    /// scenario's start. Returns any problems with the structures (e.g. an unknown material name).
    pub fn load(&mut self, name: String, scenario: Scenario) -> Vec<String> {
        if self.guest.is_some() {
            return vec!["you joined someone else's game: the host chooses the scenario".into()];
        }
        let (world, problems) = self.build_planet(&scenario);
        let prior = self.prior_tuning(); // report key: the old server's numbers (install_server keeps their net part)
        // The client starts with an identical copy (in-process this is a plain copy; a guest builds the same planet
        // from the host's Welcome: `net_view.rs`).
        self.world = world.clone();
        let mut server = Server::new(world);
        server.set_materials(self.materials.clone());
        // Spike 1 M1 run 2 (C9): the scenario's F5 preset first, so the scenario's own gravity still wins.
        let preset_problem = self.use_scenario_preset(&mut server, &scenario);
        server.tuning.planet_g = scenario_gravity(scenario.gravity); // the planet's own gravity
        server
            .tuning
            .weather
            .start_with(wind::scenario_weather(scenario.weather)); // Spike 1 M4: no line = calm
        for st in &scenario.structures {
            let (x0, y0, x1, y1) = st.rect_px();
            let (ox, oy) = self.origin;
            server.wake_rect(ox + x0, oy + y0, ox + x1, oy + y1); // let it settle
        }
        let mut problems = problems;
        problems.extend(preset_problem);
        problems.extend(ships::add_scenario_ships(
            &mut server,
            &scenario,
            self.origin,
        )); // M5
        problems.extend(sky::add_scenario_rocks(&mut server, &scenario, self.origin)); // bridge L4
        problems.extend(ships::add_scenario_pieces(
            &mut server,
            &scenario,
            self.origin,
        )); // Spike 1 M3 (C0)
        self.link = LocalLink::default();
        self.scenario_name = name;
        self.scenario = scenario;
        let (cx, cy) = self.start_position();
        let spawned = server.add_player(ME, cx - PLAYER_W as f64 / 2.0, cy - PLAYER_H as f64 / 2.0);
        self.install_server(server);
        self.prev = spawned;
        self.now = spawned;
        self.left_over = 0.0;
        self.redraw.clear();
        self.pieces.clear();
        self.particles.clear();
        self.waves.clear(); // Spike 1 M2 D3: a new world has still water
        self.generation += 1;
        self.loaded_scenario(prior); // report key: the recorder's start point (`session/recording.rs`)
        problems
    }

    /// Make `server` this session's server: a fresh start ([`Session::load`]) and a loaded save
    /// ([`Session::load_save`]) both end here. `self.scenario_name`, `self.scenario` and `self.materials` must
    /// already be the new world's. It keeps the network settings (F5 numbers are the player's, not the world's),
    /// tells the server how a guest rebuilds this world (M7 `Recipe`: the scenario as text, the materials), and
    /// welcomes every connected guest again on it.
    ///
    /// WHY shared (merging M6 with M7): a loaded save must be joinable exactly like a fresh world. Its `Recipe` is
    /// the SAVE's scenario, the untouched world a guest rebuilds; the server counts the saved chunks as changed
    /// since the start (`sa_server` `save.rs`), so the guest's catch-up sends them.
    pub(crate) fn install_server(&mut self, mut server: Server) {
        if let Some(old) = self.srv() {
            server.tuning.net = old.tuning().net;
        }
        self.drop_sim(); // G-0037: a simulation thread still running the old world stops (the next update starts one)
        server.set_recipe(Recipe {
            scenario_name: self.scenario_name.clone(),
            scenario: sa_scenarios::to_text(&self.scenario),
            materials: self.materials.to_ron(),
        });
        self.players.clear();
        self.others.clear(); // HS-0: only `PlayerLeft` takes someone out, and this world never says it of the old one's
        // Guests already connected start again on the new world: a fresh Welcome each. A guest the world was saved
        // with comes back where it was; anyone else appears by the host. Saved players with nobody connected for
        // them (a guest who has since left) are taken out, so no empty body stands in the world.
        let start = self.start_position();
        // HS-0: a guest who stays may have another number in this world: theirs in its list, or a new one.
        if let Some(host) = self.host.as_deref_mut() {
            std::mem::swap(&mut host.people, &mut server.people);
            host.renumber();
            std::mem::swap(&mut host.people, &mut server.people);
        }
        let connected: Vec<PlayerId> = self.host.as_deref().map_or(Vec::new(), |h| h.players());
        let stale: Vec<PlayerId> = (server.players().iter().map(|p| p.id))
            .filter(|&id| id != ME && !connected.contains(&id))
            .collect();
        for id in stale {
            server.remove_player(id);
        }
        for id in connected {
            let saved = server.players().into_iter().find(|p| p.id == id);
            let (x, y) =
                saved.map_or_else(|| net_view::guest_spawn(&server, start), |p| (p.x, p.y));
            server.join_player(id, x, y);
        }
        // Spike 1 M2 run 2: build the bodies of water now, inside the load, not as a hitch in the first tick.
        server.prepare_water();
        self.server = Some(Box::new(server));
    }

    /// The scenario's planet with its structures built in, exactly as [`Session::load`] makes it, and sets the
    /// backdrop line, the start corner and the generation time from it. A guest calls this with the host's scenario
    /// and materials, so both have the same start without sending a single chunk (G-0017 "Joining"). The work itself
    /// is [`Session::base_world`], which a loaded save (M6) starts from too.
    pub(crate) fn build_planet(&mut self, scenario: &Scenario) -> (World, Vec<String>) {
        let BaseWorld {
            world,
            surface,
            origin,
            generate_time,
            problems,
        } = self.base_world(scenario);
        self.generate_time = generate_time;
        self.surface = surface;
        self.origin = origin;
        (world, problems)
    }

    /// The scenario's world as generated, before anything has happened in it: the planet from the seed with the
    /// scenario's structures built in, plus the backdrop line and the start corner. A fresh start and a loaded save
    /// (M6, `session/saves.rs`) both begin here; a save holds only what changed since. Changes nothing in `self`.
    fn base_world(&self, scenario: &Scenario) -> BaseWorld {
        let started = Instant::now();
        // Spike 1 M2: the scenario's planet recipe (a sea, if it asks for one; G-0023 A2).
        let recipe = PlanetRecipe {
            sea_level_px: scenario.planet.sea_level(),
        };
        let mut world = generate_with(scenario.seed, WorldSize::SPIKE0, &recipe);
        let generate_time = started.elapsed();
        let generated_surface = surface_of(&world);
        let origin = origin_of(scenario, &generated_surface, world.size().width_px());
        // The backdrop line (sky vs cave behind empty space) follows the generated ground with only the "air"
        // structures cut out of it: cleared sky looks like sky, and a stone shelf or a heap of sand hanging in the
        // sky doesn't turn the air under it into "cave".
        let surface = if scenario.structures.iter().any(|s| s.material == "air") {
            let mut sky = world.clone();
            build(
                &mut sky,
                &self.materials,
                &scenario.structures,
                origin,
                Build::AirOnly,
            );
            surface_of(&sky)
        } else {
            generated_surface
        };
        // Then the real thing: structures that stay put first, then the sand, water and crumbs on top.
        let mut problems = build(
            &mut world,
            &self.materials,
            &scenario.structures,
            origin,
            Build::Still,
        );
        problems.extend(build(
            &mut world,
            &self.materials,
            &scenario.structures,
            origin,
            Build::Moving,
        ));
        BaseWorld {
            world,
            surface,
            origin,
            generate_time,
            problems,
        }
    }

    /// The scenario's start corner in world pixels (x wrapped into the strip): the top-left of the start block on
    /// the ground row. Structures and the harness's `AimStart` and `from: Start` are measured from here.
    pub fn origin_px(&self) -> (i64, i64) {
        self.origin
    }

    /// What the sand simulation did in the last tick (F3 overlay, harness reports). Host only (a guest: zeros).
    pub fn sim_stats(&self) -> SimStats {
        self.srv().map(ServerRead::sim_stats).unwrap_or_default()
    }

    /// The server's support check (M4 slice 1): what holds each block up. None while F5 "crumble" is off (and for a
    /// guest). Read straight from the built-in server, like [`Session::tuning`]; the F6 view works its own answer out
    /// from our copy of the world instead ([`crate::support_view`]), and the harness checks the two agree. G-0037:
    /// also None while the simulation thread owns the server (too big to copy every tick; the harness never uses it).
    pub fn server_support(&self) -> Option<&Support> {
        self.server.as_deref().and_then(Server::support)
    }

    /// The support check's work numbers for the last tick (harness reports, the F5 "Crumble" tab). Host only.
    pub fn support_stats(&self) -> SupportStats {
        self.srv()
            .map(ServerRead::support_stats)
            .unwrap_or_default()
    }

    /// The chunks the sand simulation will look at next tick, as (cx, cy) (drawn by the F3 overlay). Host only.
    pub fn active_chunks(&self) -> Vec<(i64, i64)> {
        self.srv()
            .map(ServerRead::active_chunks)
            .unwrap_or_default()
    }

    /// Send a developer command (debug panel) to the server. It applies on the next tick. A guest's goes to the
    /// host, which ignores it unless F5 "guests can use debug" is on.
    pub fn debug(&mut self, cmd: sa_net::DebugCmd) {
        match self.guest.as_deref_mut() {
            Some(g) => g.join.send(&ClientMsg::Debug(cmd)),
            None => self.link.send_to_server(ClientMsg::Debug(cmd)),
        }
    }

    /// The server's current feel numbers, for the debug panel to show. Read straight from the built-in server; a
    /// guest shows the host's, as last sent (M7 step C: `Tuning` messages; the defaults until the first arrives).
    pub fn tuning(&self) -> &sa_server::Tuning {
        self.srv().map_or(&self.guest_tuning, |s| s.tuning())
    }

    /// Load scenario number `index` (0 = first in the list). Returns an error message if it can't.
    pub fn load_numbered(&mut self, index: usize) -> Result<(), String> {
        let name = self
            .scenario_names
            .get(index)
            .cloned()
            .ok_or("no scenario with that number")?;
        self.load_named(&name)
    }

    /// Load the scenario called `name` (`scenarios/<name>.ron`) in place of this world. The ONE way the window's
    /// number keys and the scenario menu (G-0029) load a scenario, so both behave exactly alike. (The window saves
    /// the world being left first, `world_saves.rs` `on_leave`.) Returns an error message if it can't.
    pub fn load_named(&mut self, name: &str) -> Result<(), String> {
        let s = sa_scenarios::load(&self.scenario_dir, name)?;
        let problems = self.load(name.to_string(), s);
        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems.join("; "))
        }
    }

    /// Where the scenario starts, in world pixels: the camera centre, and where the player spawns.
    pub fn start_position(&self) -> (f64, f64) {
        let width = self.world.size().width_px();
        let x = wrap_x(self.scenario.start_block_x * BLOCK_PX + BLOCK_PX / 2, width);
        let y = match self.scenario.start_block_y {
            Some(by) => by * BLOCK_PX + BLOCK_PX / 2,
            None => self.surface[x as usize] - 24, // a little above the ground
        };
        (x as f64, y as f64)
    }

    /// Run the ticks due after `dt` seconds, sending `input` each tick, and apply what the server sends back.
    /// Returns how many ticks ran.
    pub fn update(&mut self, dt: f64, input: PlayerInput) -> u32 {
        self.update_with(dt, input, None)
    }

    /// [`Session::update`], and with `watch` (report key run 2, [`Session::update_watched`]): after EACH tick, our copy
    /// takes in the news at once and `watch` looks at the session (with the tick's time in µs). Draining after every
    /// tick ends in the same state as draining once at the end (the messages are applied in the same order).
    fn update_with(&mut self, dt: f64, input: PlayerInput, mut watch: TickWatch) -> u32 {
        // Remember presses until a tick uses them; movement and aim simply follow the latest frame.
        self.latched = latch_presses(self.latched, input);
        self.left_over = (self.left_over + dt).min(0.25); // after a long stall, don't try to catch up for ever
        // G-0037: with the simulation thread, the due ticks go to it and the finished ones come back (`sim_play.rs`).
        if self.sim_running() {
            return self.update_threaded(input, &mut watch);
        }
        let mut ticks = 0;
        while self.left_over >= TICK_DT {
            self.left_over -= TICK_DT;
            let this_tick = self.latched;
            self.latched = PlayerInput {
                jump: input.jump,
                dig: input.dig,
                place: input.place,
                ..input
            };
            let started = Instant::now();
            self.run_tick(this_tick);
            ticks += 1;
            if let Some(w) = watch.as_mut() {
                let us = started.elapsed().as_micros() as u64;
                self.drain_messages();
                w(self, us);
            }
        }
        self.drain_messages();
        ticks
    }

    /// Run exactly ONE server tick with `input`, whatever the clock says, and apply the result to our copy.
    /// Test scripts (`sa_harness`) use this so a script gives the same result every time, on any PC and at any
    /// frame rate. Hosting, the guests' messages are read first and their outboxes sent after. A guest only sends
    /// its input here: what the host sends back is applied by [`Session::net_receive`] once it has arrived (the
    /// harness moves the packets in between).
    pub fn step(&mut self, input: PlayerInput) {
        if self.sim_running() {
            // G-0037: an agent window with `--realtime` and the thread on; the harness never gets here.
            self.step_threaded(input);
            return;
        }
        self.run_tick(input);
        if self.guest.is_none() {
            self.drain_messages();
        }
        self.prev = self.now; // no blending between ticks when stepping by hand
    }

    /// Apply every message waiting for us: the in-process link's, or (a guest) the host's.
    fn drain_messages(&mut self) {
        if self.guest.is_some() {
            self.net_receive();
            return;
        }
        for m in self.link.drain_for_client() {
            self.receive(m);
        }
    }

    /// One tick: a guest sends its input to the host; otherwise the guests' messages are handled, the built-in
    /// server ticks, and every guest is sent its outbox.
    fn run_tick(&mut self, input: PlayerInput) {
        self.others.tick(); // the other players' blends move on (M7 step C)
        if self.guest.is_some() {
            self.guest_tick(input);
            return;
        }
        self.host_receive();
        let Some(server) = self.server.as_deref_mut() else {
            return;
        };
        self.link.send_to_server(ClientMsg::Input(ME, input));
        let msgs = self.link.drain_for_server();
        recording::on_tick(&mut self.recorder, &msgs); // report key: off (None) unless switched on
        log_notes::from_msgs(&mut self.log_notes, server.tick_count(), &msgs); // report key run 2: F5 changes
        (self.place_watch).note(&mut self.log_notes, server.tick_count(), &msgs); // fix run 10b (E-0061)
        for m in msgs {
            server.handle(m);
        }
        for m in server.tick() {
            self.link.send_to_client(m);
        }
        server.post_mail(); // HS-0: what left the planet goes into the outbox folder, after the tick
        self.host_send();
        recording::after_tick(
            &mut self.recorder,
            self.server.as_deref(),
            self.host.as_deref(),
        );
    }

    /// Hosting: renet's clock, then everything the guests did: joins (a player and a `Welcome`), leaves, input,
    /// requests for every chunk, and (only with F5 "guests can use debug") debug commands.
    fn host_receive(&mut self) {
        if self.host.is_none() {
            return;
        }
        let start = self.start_position();
        let (Some(host), Some(server)) = (self.host.as_deref_mut(), self.server.as_deref_mut())
        else {
            return;
        };
        host.set_max_players(server.tuning.net.max_players);
        std::mem::swap(&mut host.people, &mut server.people); // HS-0: the world's list of whose number is whose
        host.update(sa_link::TICK);
        std::mem::swap(&mut host.people, &mut server.people);
        while let Some(event) = host.poll() {
            match event {
                HostEvent::Joined(id) => {
                    let (x, y) = net_view::guest_spawn(server, start);
                    server.join_player(id, x, y);
                }
                HostEvent::Left(id) => {
                    server.remove_player(id);
                }
                HostEvent::Message(id, ClientMsg::ResyncAll) => server.resync_all(id),
                HostEvent::Message(_, ClientMsg::Debug(cmd)) => {
                    if server.tuning.net.guests_can_debug {
                        server.handle(ClientMsg::Debug(cmd));
                    }
                }
                // Spike 1 M1 (C9): a preset from a guest counts like an F5 change: only if guests may change F5.
                HostEvent::Message(_, m @ ClientMsg::SetTuning { .. }) => {
                    if server.tuning.net.guests_can_debug {
                        server.handle(m);
                    }
                }
                HostEvent::Message(_, m) => server.handle(m),
            }
        }
    }

    /// Hosting: each guest's messages for this tick, inside its byte budget and the room its link has left, onto its link
    /// (renet disconnects a guest whose reliable channel overflows).
    fn host_send(&mut self) {
        let (Some(host), Some(server)) = (self.host.as_deref_mut(), self.server.as_deref_mut())
        else {
            return;
        };
        for id in host.players() {
            let msgs = server.messages_for(id, host.room(id)); // HS-0: the room left, as two numbers
            for m in &msgs {
                host.send(id, m);
            }
        }
        host.flush(); // over UDP the packets go out now (M7 step C)
    }

    /// Apply one message from the server to our copy.
    fn receive(&mut self, m: ServerMsg) {
        // Chunks (M7): whole and packed, or an XOR delta on top of our copy.
        // Fix run 22 (`session/swept.rs`): beside a fast body, the grains this news takes away are remembered.
        let old = swept::chunk_of(&m).and_then(|c| self.before_chunk(c));
        if let Some((cx, cy)) = sa_server::apply_chunk(&mut self.world, &m) {
            if let Some(old) = old {
                self.after_chunk((cx, cy), &old);
            }
            self.redraw.insert((cx, cy));
            // Edges are shaded by the pixel above/below, so the chunks above and below may look different.
            self.redraw.insert((cx, cy - 1));
            self.redraw.insert((cx, cy + 1));
            self.note_chunk_arrived(); // a guest's "Joining… %" (M7 step C)
            return;
        }
        match m {
            ServerMsg::Players { tick, players } => {
                self.last_tick = tick;
                self.swept.on_tick(tick);
                let params = self.tuning().water.spring_params();
                (self.waves).on_players_tick(&self.world, &self.materials, tick, params); // D3: no frozen ripples
                // HS-0: whoever isn't in here is only not due; `PlayerLeft` says who has gone.
                let width = self.world.size().width_px() as f64;
                let players = self.others.arrived(tick, players, self.me_id, width);
                if let Some(me) = players.iter().find(|p| p.id == self.me_id) {
                    // A guest's first sight of itself since the Welcome (M7 step C): no blending from the spot it
                    // was given before it knew (0, 0), and a new generation so the window puts its camera here.
                    // WHY: otherwise the camera follows from (0, 0), sweeps across the planet and counts a lap.
                    let first = self.guest.is_some() && !self.players.contains_key(&self.me_id);
                    self.prev = if first { *me } else { self.now };
                    self.now = *me;
                    if first {
                        self.generation += 1;
                    }
                }
                self.players.extend(players.into_iter().map(|p| (p.id, p)));
            }
            ServerMsg::PieceAdded {
                id,
                w,
                h,
                cells,
                origin,
                pose,
            } => {
                let version = self.pieces.get(&id).map_or(0, |p| p.version + 1);
                self.pieces.insert(
                    id,
                    ClientPiece {
                        id,
                        w,
                        h,
                        cells,
                        origin,
                        pose,
                        prev: pose,
                        version,
                    },
                );
            }
            ServerMsg::PiecePoses { poses, .. } => {
                for pose in poses {
                    if let Some(p) = self.pieces.get_mut(&pose.id) {
                        p.prev = p.pose;
                        p.pose = pose;
                    }
                }
            }
            ServerMsg::PieceRemoved { id } => {
                self.pieces.remove(&id);
                // Room cargo slice 4: a guest forgets the rooms, water and cargo of a piece that went.
                if let Some(g) = self.guest.as_mut() {
                    g.rooms.retain(|r| r != id);
                }
            }
            ServerMsg::Welcome(w) => self.welcome(*w),
            ServerMsg::PlayerLeft { id, tick } => {
                if self.others.left(id, tick) {
                    self.players.remove(&id);
                }
            }
            ServerMsg::Bye(why) => {
                if let Some(g) = self.guest.as_deref_mut() {
                    g.problem = Some(why);
                }
            }
            // Every flying particle (M4 slices 3–4): the local player gets one each tick from its outbox, a guest one
            // now and then inside its budget (the particles nearest it). Where they land arrives as chunk changes.
            ServerMsg::ParticleFrame { dots, .. } => self.particles = dots,
            // Spike 1 M2 run 2 (D3): wave kicks; this window's springs step on them (`waves.rs`).
            ServerMsg::Waves { tick, kicks, g } => {
                let params = self.tuning().water.spring_params();
                // Gravity everywhere S2: step at the gravity the server's springs stepped at (the message's).
                (self.waves).on_message(&self.world, &self.materials, (tick, g), &kicks, params);
            }
            // The host's feel numbers, materials and F3 numbers (M7 step C; a guest only: `net_view.rs`).
            m @ (ServerMsg::Tuning { .. }
            | ServerMsg::Materials(_)
            | ServerMsg::Stats(_)
            | ServerMsg::Seats(_)
            | ServerMsg::ShipHeat(_)
            | ServerMsg::ShipRooms { .. }
            | ServerMsg::ShipBack { .. } // background walls (G-0039): a ship's mined back wall
            | ServerMsg::Collected(_) // part B: our own collected tally
            | ServerMsg::RoomCargo { .. } // room cargo slice 4: the grains in bodies' rooms
            | ServerMsg::RoomWater { .. }) => self.guest_extra(m),
            // PlayerJoined: the new player shows up in the next `Players`. Chunk messages were applied above.
            _ => {}
        }
    }

    /// Where to draw piece `p`: blended between its last two poses like the player (x the short way round).
    pub fn piece_draw_pose(&self, p: &ClientPiece) -> PiecePose {
        let a = self.blend();
        let width = self.world.size().width_px() as f64;
        let dx = shortest_dx(p.prev.x, p.pose.x, width);
        PiecePose {
            id: p.id,
            x: (p.prev.x + dx * a).rem_euclid(width),
            y: p.prev.y + (p.pose.y - p.prev.y) * a,
            angle: blend_angle(p.prev.angle, p.pose.angle, a),
        }
    }

    /// The server's pieces, read straight from the built-in server (the harness compares them with ours, and its
    /// checks count their pixels). A guest has none of its own: empty.
    pub fn server_pieces(&self) -> &BTreeMap<u32, sa_server::Piece> {
        self.srv().map_or(&NO_PIECES, ServerRead::pieces)
    }

    /// The pieces' work numbers for the last tick (F5 Crumble tab, harness reports). Host only.
    pub fn crumble_stats(&self) -> sa_server::CrumbleStats {
        self.srv()
            .map(ServerRead::crumble_stats)
            .unwrap_or_default()
    }

    /// What the server's water step did last tick (Spike 1 M2: bodies, rescans, levelling, falling). Zeros for a
    /// guest (the host keeps them).
    pub fn water_stats(&self) -> sa_server::WaterStats {
        self.srv().map(ServerRead::water_stats).unwrap_or_default()
    }

    /// Where the server's last tick spent its time, part by part (Spike 1 M3 run 5b). Zeros for a guest.
    pub fn tick_cost(&self) -> sa_server::TickCost {
        self.srv().map(ServerRead::tick_cost).unwrap_or_default()
    }

    /// The server's surface springs (Spike 1 M2 run 2), to compare with this window's copy. None for a guest, and
    /// (G-0037) while the simulation thread owns the server: the harness, which compares them, never uses the thread.
    pub fn server_springs(&self) -> Option<&sa_server::Springs> {
        self.server.as_deref().map(Server::springs)
    }

    /// A player's outbox on the built-in server (M7): bytes per second, peak, total, waiting chunks. None if there's
    /// no such player (or this is a guest).
    pub fn net_stats(&self, player: PlayerId) -> Option<sa_server::ClientNetStats> {
        self.srv().and_then(|s| s.client_stats(player))
    }

    /// Every player with an outbox on the built-in server (0 = ours; guests 1, 2…). Empty for a guest.
    pub fn net_players(&self) -> Vec<PlayerId> {
        self.srv().map(ServerRead::client_ids).unwrap_or_default()
    }

    /// Player `id`'s waiting chunks and how long each has waited so far, in ticks (harness `NearChunksFresh`). Empty
    /// for a guest.
    pub fn net_chunk_waits(&self, id: PlayerId) -> Vec<((i64, i64), u64)> {
        self.read(move |s| s.chunk_waits(id)).unwrap_or_default()
    }

    /// Player `id`'s waiting new pieces and poses: the chunk each piece is in and how long it has waited (harness
    /// `NearPiecesFresh`). Empty for a guest.
    pub fn net_piece_waits(&self, id: PlayerId) -> Vec<((i64, i64), u64)> {
        self.read(move |s| s.piece_waits(id)).unwrap_or_default()
    }

    /// Time the outboxes took in the last tick, all players (µs). Host only.
    pub fn net_us(&self) -> u64 {
        self.srv().map(ServerRead::net_us).unwrap_or(0)
    }

    /// How many player boxes the server's physics world holds (M7 `net-leave`: none left behind). Host only.
    pub fn physics_player_boxes(&self) -> usize {
        self.srv().map_or(0, ServerRead::player_boxes)
    }

    /// The F3 overlay's network lines (M7): what the link to each player costs. Alone it's the local link (bytes
    /// counted as they would be on the wire); hosting, one line per guest with its budget and backlog; a guest, what
    /// it receives.
    pub fn net_lines(&self) -> Vec<String> {
        let kb = |b: u64| b as f64 / 1000.0;
        if let Some(g) = &self.guest {
            return g.lines(self.me_id);
        }
        let Some(server) = self.srv() else {
            return Vec::new();
        };
        // Hosting over UDP (step C): where guests join, and renet's round-trip time per guest.
        let hosting = (self.host.as_deref())
            .and_then(NetHost::addr)
            .map_or(String::new(), |a| format!("hosting {a} | "));
        let rtt = |id| {
            (self.host.as_deref())
                .and_then(|h| h.link_stats(id))
                .map_or(String::new(), |l| {
                    format!(" | rtt {:.0} ms", l.rtt_s * 1000.0)
                })
        };
        let mut lines = Vec::new();
        for id in server.client_ids() {
            let Some(st) = server.client_stats(id) else {
                continue;
            };
            if st.local {
                lines.push(format!(
                    "Net: local link (P{id}) {:.1} KB/s (peak {:.1}) | outbox {} µs per tick",
                    kb(st.bytes_per_s),
                    kb(st.peak_per_s),
                    server.net_us()
                ));
            } else {
                lines.push(format!(
                    "Net: {hosting}P{id} {:.1} KB/s (peak {:.1}, budget {:.0}) | waiting: {} chunks, oldest {:.1} s{}",
                    kb(st.bytes_per_s),
                    kb(st.peak_per_s),
                    kb(server.tuning().net.budget_bytes_per_s as u64),
                    st.waiting_chunks,
                    st.oldest_wait as f64 * TICK_DT,
                    rtt(id)
                ));
            }
        }
        lines
    }

    /// The particles' numbers (F5 Particles tab, harness reports; M4 slices 3–4). Host only (a guest: zeros).
    pub fn particle_stats(&self) -> sa_server::ParticleStats {
        self.srv()
            .map(ServerRead::particle_stats)
            .unwrap_or_default()
    }

    /// How many particles are flying on the server right now (the harness's `Particles` check). A guest has no
    /// server: the particles in the last frame it got.
    pub fn server_particles(&self) -> usize {
        self.srv()
            .map_or(self.particles.len(), |s| s.particle_count())
    }

    /// Land every flying particle at once (what a save does first, M6; the harness's `LandParticles` step). The
    /// chunks they land in reach our copy with the next tick's messages. A guest has no server: nothing to land.
    pub fn land_all_particles(&mut self) -> usize {
        self.bring_server_home(); // G-0037: changes the server between ticks
        self.rec_event(crate::recorder::RecEvent::LandParticles); // report key
        self.server
            .as_deref_mut()
            .map_or(0, Server::land_all_particles)
    }

    /// Every material's pixel count, world AND pieces AND flying particles, on the server (what break-off and
    /// settling must conserve). A guest counts its own copy (world and pieces; its particle dots are only a picture).
    pub fn material_totals(&self) -> [u64; 64] {
        match self.srv() {
            Some(s) => s.material_totals(),
            None => self.copy_material_totals(),
        }
    }

    /// Spike 1 M0 (A3): does every material's total, less what tools made and removed, still equal the start
    /// (`sa_server`'s `conservation.rs`)? None for a guest (no server, no ledger).
    pub fn conservation(&self) -> Option<sa_server::ConservationReport> {
        self.srv().map(ServerRead::conservation)
    }

    /// Spike 1 M0 (A3): do the server world's running material counts equal a full scan of every pixel? (Slow: the
    /// harness asks every 120 ticks, F3's warning every 10 s.) A guest checks its own copy. G-0037: with the
    /// simulation thread on, this waits for the running tick (`Session::read`).
    pub fn counts_match_full_scan(&self) -> bool {
        match self.read(Server::counts_match_full_scan) {
            Some(same) => same,
            None => self.world.material_counts() == self.world.count_materials(),
        }
    }

    /// The server's fingerprint of its world AND pieces (runs repeat exactly when two runs give the same one). A
    /// guest has no server: the fingerprint of its own world. (Thread mode: waits for the running tick.)
    pub fn server_full_fingerprint(&self) -> u64 {
        (self.read(Server::fingerprint)).unwrap_or_else(|| self.world.fingerprint())
    }

    /// The server's world fingerprint. Equal to `self.world.fingerprint()` when our copy is in step with it. (A
    /// guest has no server: its own world's. Thread mode: waits for the running tick.)
    pub fn server_fingerprint(&self) -> u64 {
        (self.read(|s| s.world().fingerprint())).unwrap_or_else(|| self.world.fingerprint())
    }

    /// Every piece's collider rectangles (four corners each, world pixels), for the collider debug drawing. Host only.
    pub fn piece_outlines(&self) -> Vec<[(f64, f64); 4]> {
        self.srv()
            .map(ServerRead::piece_outlines)
            .unwrap_or_default()
    }

    /// Is block (bx, by) solid in the server's physics terrain? (Collider debug drawing; host only. G-0037: with the
    /// simulation thread, asked a region at a time and kept for the tick: `sim_play.rs`.)
    pub fn physics_solid_block(&self, bx: i64, by: i64) -> bool {
        match self.server.as_deref() {
            Some(s) => s.physics_solid_block(bx, by),
            None => self.sim_solid_block(bx, by),
        }
    }

    /// The physics seam window's chunk column (collider debug drawing; host only).
    pub fn physics_seam_col(&self) -> Option<i64> {
        self.srv().and_then(ServerRead::physics_seam_col)
    }

    /// Chunks to redraw since the last call (inside the world only: the planet's rows and, since the bridge (K7), the
    /// sky's rows above them, which get pictures of their own in the front end).
    pub fn take_redraw(&mut self) -> Vec<(i64, i64)> {
        let rows = self.world.size().chunks_y as i64;
        let top = self.world.top_px() / sa_world::CHUNK_PX;
        std::mem::take(&mut self.redraw)
            .into_iter()
            .filter(|(_, cy)| (top..rows).contains(cy))
            .collect()
    }

    /// Our player's latest state.
    pub fn me(&self) -> PlayerState {
        self.now
    }

    /// Where to draw our player's box (top-left, world pixels): blended between the last two ticks. Across the
    /// wrap seam the blend uses the short way round.
    pub fn player_draw_pos(&self) -> (f64, f64) {
        let a = self.blend();
        let width = self.world.size().width_px() as f64;
        let dx = shortest_dx(self.prev.x, self.now.x, width);
        (
            (self.prev.x + dx * a).rem_euclid(width),
            self.prev.y + (self.now.y - self.prev.y) * a,
        )
    }

    /// How far drawing is between the last two ticks (0 = the older, 1 = the newer): the clock's time towards the next
    /// tick. G-0037: held at 1, because with the simulation thread a tick can be due but not yet back (the world fell
    /// behind); then things wait at the newest tick instead of moving past it. Plain mode never goes over 1.
    fn blend(&self) -> f64 {
        (self.left_over / TICK_DT).min(1.0)
    }

    /// The point our player would dig or place at, for an aim (both world pixels): the aim pulled in to reach.
    pub fn action_point(&self, aim: (f64, f64)) -> (f64, f64) {
        let me = self.now;
        let centre = (me.x + PLAYER_W as f64 / 2.0, me.y + PLAYER_H as f64 / 2.0);
        sa_server::aim_point(centre, aim, self.world.size().width_px() as f64)
    }

    /// Server ticks so far (a guest: the host's tick in its last `Players` message).
    pub fn tick_count(&self) -> u64 {
        self.srv().map_or(self.last_tick, ServerRead::tick_count)
    }

    /// Spike 1 M3 run 5b (E-0023): hosting, since which tick chunk `c` has been waiting to go to guest `id` (None =
    /// not waiting, or not hosting). The harness's `GuestsBehind` check.
    pub fn chunk_waiting_since(&self, id: u32, c: (i64, i64)) -> Option<u64> {
        self.read(move |s| s.chunk_waiting_since(id, c)).flatten()
    }

    /// Call every frame (while the "Reload data files" setting is on) with the seconds since the last frame. Once
    /// a second it looks at `data/materials.ron`'s date and reloads it if the file changed (or if the last reload
    /// failed, in case the file was read while half-saved). Returns true when there's something new to report: a
    /// reload, or a new error. Retrying a file that's still broken the same way returns false, so the console isn't
    /// flooded with the same message every second.
    pub fn watch_data_files(&mut self, dt: f64) -> bool {
        self.data_check_in -= dt;
        if self.data_check_in > 0.0 {
            return false;
        }
        self.data_check_in = DATA_CHECK_S;
        if modified(&self.materials_path) == self.materials_seen && !self.materials_failed {
            return false;
        }
        let before = self.data_status.as_ref().map(|s| s.at);
        let _ = self.reload_materials(); // the result is kept in data_status for the overlay
        self.data_status.as_ref().map(|s| s.at) != before
    }

    /// Read `data/materials.ron` again now and use it everywhere: our copy (colours) and the server's (rules).
    /// A broken or missing file changes nothing and returns the reason. (In M7 the host will send the table to
    /// the other players; for now the built-in server is right here.)
    pub fn reload_materials(&mut self) -> Result<(), String> {
        self.materials_seen = modified(&self.materials_path);
        let name = file_name(&self.materials_path);
        if !self.has_server() {
            return Err(format!(
                "{name} not reloaded: joined to a host, whose materials are used"
            ));
        }
        match read_materials(&self.materials_path) {
            Ok((table, warnings)) => {
                self.bring_server_home(); // G-0037: the server's materials change between ticks
                self.materials_failed = false;
                self.on_builtin = false;
                let motion_changed = !table.moves_like(&self.materials);
                if let Some(s) = self.server.as_deref_mut() {
                    s.set_materials(table.clone());
                }
                self.materials = table;
                self.materials_version += 1;
                // M7 step C: guests use the host's table, so every guest is sent it (and later guests' Welcome).
                let text = self.materials.to_ron();
                self.rec_materials(&text, motion_changed); // report key: a reload is replayed at the same place
                if let Some(s) = self.server.as_deref_mut() {
                    s.materials_changed(text);
                }
                let mut text = format!("{name} reloaded");
                if motion_changed {
                    // Wake the sand simulation round the player, so a change in how something moves shows at
                    // once. Only then: waking also drops any loose sand the world generator left hanging over
                    // caves (thousands of pixels in the test bench), which a colour change shouldn't do.
                    let (x, y) = (self.now.x as i64, self.now.y as i64);
                    let (rx, ry) = RELOAD_WAKE_PX;
                    if let Some(s) = self.server.as_deref_mut() {
                        s.wake_rect(x - rx, y - ry, x + rx, y + ry);
                    }
                    text.push_str(" (how things move changed: the area round you woke up)");
                }
                if !warnings.is_empty() {
                    text.push_str(&format!(", with warnings: {}", warnings.join("; ")));
                }
                self.material_warnings = warnings;
                self.set_data_status(true, text);
                Ok(())
            }
            Err(e) => {
                self.materials_failed = true;
                let kept = if self.on_builtin {
                    "using the built-in materials"
                } else {
                    "still using the old values"
                };
                self.set_data_status(false, format!("{e}; {kept}"));
                Err(e)
            }
        }
    }

    /// Record a reload result. Retrying a broken file gives the same error every second; keep its first time so
    /// the overlay's "… s ago" means when it broke.
    fn set_data_status(&mut self, ok: bool, text: String) {
        if let Some(s) = &self.data_status
            && s.ok == ok
            && s.text == text
            && !ok
        {
            return;
        }
        self.data_status = Some(DataStatus {
            ok,
            text,
            at: Instant::now(),
        });
    }
}

/// Read and check a materials file. Unlike [`MaterialTable::load`], a broken or missing file is an error here, so
/// the caller can keep what it has (a reload) or say so on screen (the start).
fn read_materials(path: &Path) -> Result<(MaterialTable, Vec<String>), String> {
    std::fs::read_to_string(path)
        .map_err(|e| format!("can't read {}: {e}", file_name(path)))
        .and_then(|text| MaterialTable::parse(&text))
}

/// Just the file's name (`materials.ron`), for messages.
fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A file's last-modified date (None if it doesn't exist or Windows won't say).
fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Where the materials file is: `data/materials.ron` next to the scenarios folder.
pub fn materials_path(scenario_dir: &Path) -> PathBuf {
    scenario_dir
        .parent()
        .map(|p| p.join("data"))
        .unwrap_or_else(|| PathBuf::from("data"))
        .join("materials.ron")
}

/// The ground line (first solid pixel from the top) of every pixel column.
fn surface_of(world: &World) -> Vec<i64> {
    (0..world.size().width_px())
        .map(|x| world.surface_y(x))
        .collect()
}

/// The scenario's start corner (see [`Session::origin_px`]), from the generated ground line.
fn origin_of(scenario: &Scenario, surface: &[i64], width: i64) -> (i64, i64) {
    let x = wrap_x(scenario.start_block_x * BLOCK_PX, width);
    let y = match scenario.start_block_y {
        Some(by) => by * BLOCK_PX,
        None => surface[(x + BLOCK_PX / 2) as usize].div_euclid(BLOCK_PX) * BLOCK_PX,
    };
    (x, y)
}

/// Which structures a [`build`] pass builds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Build {
    /// The ones that stay put: air, dirt, stone, fixed sand…
    Still,
    /// The ones that move by themselves: sand, gravel, water, crumbs.
    Moving,
    /// Only "air" (for working out the backdrop line).
    AirOnly,
}

/// Build one group of the structures ([`Build`]), in file order, measured from `origin`. Returns problems
/// (unknown material names; reported by the `Still` pass only, so each is reported once).
fn build(
    world: &mut World,
    table: &MaterialTable,
    structures: &[Structure],
    origin: (i64, i64),
    which: Build,
) -> Vec<String> {
    let mut problems = Vec::new();
    for st in structures {
        let Some(m) = Material::from_name(&st.material) else {
            if which == Build::Still {
                problems.push(format!("structure: '{}' isn't a material", st.material));
            }
            continue;
        };
        let cell = m as u8 | if st.loose { LOOSE } else { 0 } | if st.fixed { FIXED } else { 0 };
        // Background walls (G-0039): `background: true` builds a BUILT back wall (air = no back wall), in the
        // `Still` pass; the world in front is left as it is.
        if st.background {
            if which == Build::Still {
                let back = if m == Material::Air {
                    0
                } else {
                    m as u8 | BUILT
                };
                let (x0, y0, x1, y1) = st.rect_px();
                for y in y0..y1 {
                    for x in x0..x1 {
                        world.swap_back_cell(origin.0 + x, origin.1 + y, back);
                    }
                }
            }
            continue;
        }
        let moves = table.kind(cell) != Behaviour::Static;
        let wanted = match which {
            Build::Still => !moves,
            Build::Moving => moves,
            Build::AirOnly => m == Material::Air,
        };
        if !wanted {
            continue;
        }
        let (x0, y0, x1, y1) = st.rect_px();
        for y in y0..y1 {
            for x in x0..x1 {
                world.set_cell(origin.0 + x, origin.1 + y, cell);
            }
        }
    }
    problems
}

/// The scenarios folder: `scenarios/` where the game was started (run.cmd starts it in the project folder),
/// otherwise `fallback` (the front end passes its source-tree path).
pub fn scenario_dir(fallback: &Path) -> PathBuf {
    let here = PathBuf::from("scenarios");
    if here.is_dir() {
        here
    } else {
        fallback.to_path_buf()
    }
}

/// `--scenario name` or `--scenario=name` from the command line.
pub fn scenario_from_args() -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--scenario" {
            return args.next();
        }
        if let Some(v) = a.strip_prefix("--scenario=") {
            return Some(v.to_string());
        }
    }
    None
}

/// Fix run 10b (E-0061): this frame's `input` merged into the presses still `waiting` for a tick. Presses (jump, dig,
/// place, interact) are kept until a tick uses them; movement, aim and the chosen block follow the latest frame.
///
/// WHY the place TOOL stays with the press: the window picks the tool from the key's role while it is held (right
/// click = mine the back wall) and goes back to the selected block tool once it's released. A click shorter than one
/// tick (a 144 Hz screen draws 2-3 frames a tick) then reached the tick as "place, with the block tool": every quick
/// right click placed the selected block (water in the sky, Hearty's E-0061). The press now keeps the tool it was
/// pressed with until the tick has used it.
pub fn latch_presses(waiting: PlayerInput, input: PlayerInput) -> PlayerInput {
    let place_tool = if waiting.place && !input.place {
        waiting.place_tool // released before the tick: the press's own tool
    } else {
        input.place_tool
    };
    PlayerInput {
        jump: waiting.jump || input.jump,
        dig: waiting.dig || input.dig,
        place: waiting.place || input.place,
        interact: waiting.interact || input.interact, // M5: E, get in / out
        place_tool,
        ..input
    }
}

/// Blend a piece's angle from `prev` to `now` (radians) by `a` (0 = prev, 1 = now), turning the SHORT way round.
/// WHY (review V-0010, L3): angles jump from +180° to −180° as a piece turns past upside down; blending the plain
/// difference swung the drawing almost a whole turn the other way for one frame.
fn blend_angle(prev: f64, now: f64, a: f64) -> f64 {
    use std::f64::consts::{PI, TAU};
    let d = (now - prev + PI).rem_euclid(TAU) - PI;
    prev + d * a
}

#[cfg(test)]
mod tests {
    use super::*;

    /// V-0010 L3: half-way from 179° to −179° is upside down (±180°), not 0° (the long way round).
    #[test]
    fn a_piece_angle_blends_the_short_way_round() {
        let (prev, now) = (179f64.to_radians(), (-179f64).to_radians());
        let half = blend_angle(prev, now, 0.5);
        assert!(half.cos() < -0.999, "half-way: {}°", half.to_degrees());
        let small = blend_angle(10f64.to_radians(), 20f64.to_radians(), 0.5);
        assert!((small.to_degrees() - 15.0).abs() < 1e-9);
    }

    /// Fix run 10b (E-0061): a right click released before the tick still reaches it as a back-wall mine, never as
    /// a place with the selected block's tool.
    #[test]
    fn a_quick_click_keeps_the_tool_it_was_pressed_with() {
        let press = PlayerInput {
            place: true,
            place_tool: sa_net::PlaceTool::MineBack,
            ..Default::default()
        };
        let release = PlayerInput::default(); // the block tool again, nothing held
        let tick = latch_presses(latch_presses(PlayerInput::default(), press), release);
        assert!(tick.place);
        assert_eq!(tick.place_tool, sa_net::PlaceTool::MineBack);
        // Held on: the latest frame's tool (a key's role can change while held, e.g. a setting switched).
        let held = latch_presses(
            press,
            PlayerInput {
                place: true,
                ..release
            },
        );
        assert_eq!(held.place_tool, sa_net::PlaceTool::Block);
    }

    fn session() -> Session {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        Session::start(dir, "default").0
    }

    /// Fix run 5 (stack overflow during an agent-window replay): a `Session` keeps its big parts on the heap, so moving
    /// or swapping one never puts tens of KB on the stack. It was 35,488 bytes before; ~4.5 KB after.
    #[test]
    fn session_stays_small() {
        let size = std::mem::size_of::<Session>();
        assert!(
            size <= SESSION_MAX_BYTES,
            "Session is {size} bytes: box the field that grew (see the comment on `struct Session`)"
        );
    }

    /// The most a `Session` may take in place (bytes): room to grow from ~4.5 KB, far under the 35 KB that overflowed.
    const SESSION_MAX_BYTES: usize = 8 * 1024;

    #[test]
    fn the_player_lands_and_the_copy_follows_digging() {
        let mut s = session();
        for _ in 0..120 {
            s.update(1.0 / 60.0, PlayerInput::default());
        }
        assert!(s.me().on_ground, "{:?}", s.me());
        let me = s.me();
        let below = (me.x + 5.0, me.y + PLAYER_H as f64 + 3.0);
        let before = s.world.fingerprint();
        let dig = PlayerInput {
            dig: true,
            aim_x: below.0,
            aim_y: below.1,
            ..Default::default()
        };
        for _ in 0..20 {
            s.update(1.0 / 60.0, dig);
        }
        assert_ne!(
            s.world.fingerprint(),
            before,
            "our copy should show the hole"
        );
        assert_eq!(
            s.world.fingerprint(),
            s.server.as_deref().unwrap().world().fingerprint(),
            "and match the server exactly"
        );
        assert!(!s.take_redraw().is_empty());
    }

    #[test]
    fn a_click_between_two_ticks_still_digs() {
        let mut s = session();
        for _ in 0..120 {
            s.update(1.0 / 60.0, PlayerInput::default());
        }
        let me = s.me();
        let aim = (me.x + 5.0, me.y + PLAYER_H as f64 + 3.0);
        let before = s.world.fingerprint();
        // A click lasting one 1 ms frame, then 20 ms of frames without it: the tick that follows must dig.
        s.update(
            0.001,
            PlayerInput {
                dig: true,
                aim_x: aim.0,
                aim_y: aim.1,
                ..Default::default()
            },
        );
        for _ in 0..20 {
            s.update(
                0.001,
                PlayerInput {
                    aim_x: aim.0,
                    aim_y: aim.1,
                    ..Default::default()
                },
            );
        }
        assert_ne!(s.world.fingerprint(), before, "the quick click was lost");
    }

    #[test]
    fn debug_gravity_reaches_the_server() {
        let mut s = session();
        assert_eq!(s.tuning().planet_g, 1.0);
        s.debug(sa_net::DebugCmd::Gravity(0.38));
        s.update(1.0 / 60.0, PlayerInput::default());
        assert_eq!(s.tuning().planet_g, 0.38);
    }

    #[test]
    fn a_scenario_gravity_outside_the_f5_range_is_held_to_it() {
        // V-0007 finding 6: a scenario with 0 g left water awake for ever.
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let mut s = Session::start(dir, "default").0;
        for (asked, got) in [
            (0.0, 0.05),
            (-3.0, 0.05),
            (99.0, 5.0),
            (0.16, 0.16),
            (f64::NAN, 1.0),
        ] {
            let mut scenario = sa_scenarios::parse("(seed: 1, start_block_x: 512)").unwrap();
            scenario.gravity = asked;
            s.load("test".into(), scenario);
            assert_eq!(s.tuning().planet_g, got, "asked for {asked} g");
        }
    }

    #[test]
    fn scenario_structures_are_built_from_the_start_and_sand_settles() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let mut s = Session::start(dir, "default").0;
        let scenario = sa_scenarios::parse(
            r#"(seed: 1, start_block_x: 512, structures: [
                (material: "air", x: -6, y: -12, w: 12, h: 12),
                (material: "stone", x: -6, y: 0, w: 12, h: 2),
                (material: "sand", x: 2, y: -10, w: 1, h: 1),
            ])"#,
        )
        .unwrap();
        assert!(s.load("test".into(), scenario).is_empty());
        let (ox, oy) = s.origin_px();
        assert_eq!((ox, oy % 8), (512 * 8, 0));
        assert_eq!(
            s.world.get(ox, oy),
            Material::Stone,
            "the floor starts at the origin"
        );
        assert_eq!(
            s.world.get(ox + 16, oy - 80),
            Material::Sand,
            "sand hangs 10 blocks up"
        );
        assert!(
            s.surface[(ox + 16) as usize] >= oy,
            "the backdrop ignores the sand hanging in the sky (and the cleared air above the floor)"
        );
        for _ in 0..120 {
            s.step(PlayerInput::default());
        }
        assert_eq!(
            s.world.get(ox + 16, oy - 80),
            Material::Air,
            "the sand fell"
        );
        let landed = (ox + 8..ox + 32)
            .flat_map(|x| (oy - 16..oy).map(move |y| (x, y)))
            .filter(|&(x, y)| s.world.get(x, y) == Material::Sand)
            .count();
        assert_eq!(landed, 64, "all of it, onto the floor");
        assert_eq!(s.world.fingerprint(), s.server_fingerprint());
    }

    #[test]
    fn an_unknown_structure_material_is_reported() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let mut s = Session::start(dir, "default").0;
        let scenario =
            sa_scenarios::parse(r#"(structures: [(material: "cheese", x: 0, y: 0, w: 1, h: 1)])"#)
                .unwrap();
        assert_eq!(s.load("test".into(), scenario).len(), 1);
    }

    #[test]
    fn the_shipped_materials_file_is_found_and_clean() {
        let s = session();
        assert!(s.material_warnings.is_empty(), "{:?}", s.material_warnings);
    }

    /// A session in a throwaway project folder of its own (`<tmp>/scenarios` empty, `<tmp>/data/materials.ron`
    /// = the built-in table), so tests can edit the materials file freely.
    fn session_with_own_materials(name: &str) -> (Session, PathBuf) {
        let root = std::env::temp_dir().join(format!("sa-reload-{name}-{}", std::process::id()));
        std::fs::create_dir_all(root.join("scenarios")).unwrap();
        std::fs::create_dir_all(root.join("data")).unwrap();
        let file = root.join("data/materials.ron");
        std::fs::write(&file, MaterialTable::builtin().to_ron()).unwrap();
        let (s, _) = Session::start(root.join("scenarios"), "default"); // no scenario files: built-in default
        assert!(s.material_warnings.is_empty(), "{:?}", s.material_warnings);
        (s, file)
    }

    /// Write `text` to `file` and move its date forward, so the change is seen even on a coarse file clock.
    fn save_later(file: &Path, text: &str, seconds: u64) {
        std::fs::write(file, text).unwrap();
        let f = std::fs::File::options().write(true).open(file).unwrap();
        f.set_modified(SystemTime::now() + Duration::from_secs(seconds))
            .unwrap();
    }

    /// The materials file with sand recoloured.
    fn sand_coloured(rgb: (u8, u8, u8)) -> String {
        let builtin = MaterialTable::builtin();
        let old = builtin.get(Material::Sand).colour;
        builtin.to_ron().replacen(
            &format!("colour: ({}, {}, {})", old.0, old.1, old.2),
            &format!("colour: ({}, {}, {})", rgb.0, rgb.1, rgb.2),
            1,
        )
    }

    #[test]
    fn reloading_materials_changes_both_copies_and_asks_for_a_redraw() {
        let (mut s, file) = session_with_own_materials("apply");
        // Sand is listed after air, grass, dirt and stone; make sure we recolour sand, not another material.
        let text = sand_coloured((1, 2, 3));
        assert_ne!(text, MaterialTable::builtin().to_ron());
        std::fs::write(&file, text).unwrap();
        assert_eq!(s.reload_materials(), Ok(()));
        assert_eq!(s.materials.colour(Material::Sand), [1, 2, 3], "our copy");
        assert_eq!(
            s.server
                .as_deref()
                .unwrap()
                .materials()
                .colour(Material::Sand),
            [1, 2, 3],
            "the server's copy"
        );
        assert_eq!(s.materials_version, 1, "pictures get redrawn");
        assert!(s.data_status.as_ref().unwrap().ok);
        assert_eq!(
            s.server.as_deref().unwrap().active_chunk_count(),
            0,
            "a colour change wakes nothing"
        );
        // Making sand heavier changes how it moves: the area round the player wakes.
        let heavier = sand_coloured((1, 2, 3)).replacen("density: 1.6", "density: 2.5", 1);
        std::fs::write(&file, heavier).unwrap();
        assert_eq!(s.reload_materials(), Ok(()));
        assert!(
            s.server.as_deref().unwrap().active_chunk_count() > 0,
            "the area woke"
        );
        assert!(s.data_status.unwrap().text.contains("woke"));
    }

    #[test]
    fn a_broken_materials_file_keeps_the_old_values_until_it_is_fixed() {
        let (mut s, file) = session_with_own_materials("broken");
        let before = s.materials.clone();
        std::fs::write(&file, "(materials: { \"sand\": (density: ").unwrap(); // half a file
        assert!(s.reload_materials().is_err());
        assert_eq!(s.materials, before, "nothing changed");
        assert_eq!(s.materials_version, 0);
        let status = s.data_status.clone().unwrap();
        assert!(
            !status.ok && status.text.contains("old values"),
            "{status:?}"
        );
        // The watcher keeps retrying a broken file quietly (nothing new to report), and picks up the fix.
        assert!(!s.watch_data_files(1.0), "same error again: nothing new");
        assert_eq!(
            s.data_status.as_ref().unwrap().at,
            status.at,
            "keeps when it broke"
        );
        save_later(&file, &sand_coloured((9, 9, 9)), 5);
        assert!(s.watch_data_files(1.0));
        assert_eq!(s.materials.colour(Material::Sand), [9, 9, 9]);
        assert!(s.data_status.unwrap().ok);
    }

    #[test]
    fn a_broken_file_at_the_start_is_shown_and_saving_a_fix_picks_it_up() {
        let root = std::env::temp_dir().join(format!("sa-reload-start-{}", std::process::id()));
        std::fs::create_dir_all(root.join("scenarios")).unwrap();
        std::fs::create_dir_all(root.join("data")).unwrap();
        let file = root.join("data/materials.ron");
        std::fs::write(&file, "(materials: { \"sand\": (density: ").unwrap();
        let (mut s, _) = Session::start(root.join("scenarios"), "default");
        assert_eq!(
            s.materials,
            MaterialTable::builtin(),
            "plays with the built-in materials"
        );
        let status = s.data_status.clone().expect("the problem is shown");
        assert!(!status.ok && status.text.contains("built-in"), "{status:?}");
        assert!(
            !s.watch_data_files(1.0),
            "retrying the same broken file: nothing new"
        );
        assert_eq!(
            s.data_status.as_ref().unwrap().text,
            status.text,
            "same message"
        );
        save_later(&file, &sand_coloured((7, 7, 7)), 5);
        assert!(s.watch_data_files(1.0));
        assert_eq!(s.materials.colour(Material::Sand), [7, 7, 7]);
        assert!(s.data_status.unwrap().ok);
    }

    #[test]
    fn the_watcher_reloads_only_when_the_file_changes_and_only_once_a_second() {
        let (mut s, file) = session_with_own_materials("watch");
        for _ in 0..180 {
            assert!(!s.watch_data_files(1.0 / 60.0), "unchanged file: no reload");
        }
        save_later(&file, &sand_coloured((4, 5, 6)), 5);
        let frames = (1..=120)
            .find(|_| s.watch_data_files(1.0 / 60.0))
            .expect("reloads within two seconds");
        assert!(frames <= 61, "within about a second, took {frames} frames");
        assert_eq!(s.materials.colour(Material::Sand), [4, 5, 6]);
        for _ in 0..120 {
            assert!(!s.watch_data_files(1.0 / 60.0), "and only once");
        }
    }

    #[test]
    fn ticks_follow_real_time() {
        let mut s = session();
        let one_second: u32 = (0..60)
            .map(|_| s.update(1.0 / 60.0, PlayerInput::default()))
            .sum();
        assert!(
            (59..=60).contains(&one_second),
            "{one_second} ticks in a second of frames"
        );
        assert!(s.update(0.001, PlayerInput::default()) <= 1);
        let after_stall = s.update(5.0, PlayerInput::default());
        assert!(
            (14..=16).contains(&after_stall),
            "a long stall catches up at most 0.25 s, ran {after_stall}"
        );
    }
}
