//! # The flight log: a rolling record of what the player was doing (report key, plan G-0026 step 3)
//!
//! **What it's for.** Hearty asked for reports agents can dig into deeply: "location, what the player is doing,
//! velocity, other things" (I-0052). The recorder (`recorder.rs`) can play a session again; this log says, in plain
//! numbers, what happened in it, so an agent can read the moment around a bug without replaying anything. It keeps:
//!
//! | Ring | How often | Holds (per entry) | Length |
//! |---|---|---|---|
//! | ticks | every tick | position, speed, on the ground, facing, riding, aboard (ship, u, v), outside push, wet rows, swimming, the pixel under the feet, inside solid / inside a piece (fix run 3: and how deep the piece reaches) | `dev.flight_log_seconds` (60 s) |
//! | world | 10× a second | pieces within 256 px (at most 16, nearest first: id, pose, speed, spin, asleep, kind), the flown ship's submerged %, flying particles, awake chunks, the gravity at the player (`g`, × 1 g) | the same seconds |
//! | events | when they happen | get in / out of a ship (and, fix run 1, where getting out put you: aboard at (u, v) or on the planet), exits refused, walking-aboard handovers and their jump, crates put back, players pushed out of pieces, crushing, pieces broken off / settled / lost, chips and splashes, landings (with the speed), into / out of water, a new world, slow ticks, every suspicious event, the planet's gravity changing (from → to) | `dev.flight_log_events` (2,000); at most `dev.flight_log_kind_cap` (30) of one kind in `dev.flight_log_kind_window_s` (10 s), the rest counted in one line (M3 run 6a, `flight_log/kind_cap.rs`) |
//!
//! Events are found by watching the server's own running counters (`ShipStats`, `AboardStats`, `CrumbleStats`), so
//! they cost nothing to detect. [`facts`] also builds the detectors' view of the tick (`detectors.rs`), so the log and
//! the detectors read the same numbers. Written as RON (`flight.log.ron`), readable by people and agents.
//!
//! Not in run 1: F5 changes, presets, materials reloads, saves and loads as log events. Run 2 adds them: the session
//! notes them (`session/log_notes.rs`) and whoever keeps the log takes them each tick (the game's `report.rs`, the
//! harness). Still missing: the water-pushed count, and whether a piece is frozen.

use crate::detectors::{AboardAt, ShipFacts, TickFacts};
use crate::session::Session;
use sa_server::{PLAYER_H, PLAYER_W, TickCost, to_local};
use sa_world::shortest_dx;
use serde::Serialize;
use std::collections::VecDeque;

mod cargo_log; // plan G-0056 slice 1: grains falling into rooms, as events
mod far_flooding; // fix run 18 (E-0100): far flooding bodies kept at full speed, as events
pub mod kind_cap; // M3 run 6a (E-0025): a cap per kind of event
mod room_down_log; // ship tests S4: the pull inside ships and spills, as events
mod room_finder; // plan G-0045 slice 2: rooms found by shape, as events
// I-0161 run 2 S1: ploughing episodes as events, the F3/F5 plough line, detector #21/#22 facts (`flight_log/plough.rs`).
pub mod plough;
// I-0161 run 2 S2: settled debris knocked loose, as events; the F3/F5 knock line; detector #33/#34 facts.
pub mod knock;
// HS-0: whose body broke off, as events; the F3 line; detector #40's facts.
pub mod authors;
// I-0161 run 2 S3: dives into water as events, the F3/F5 water line, detector #30's facts (`flight_log/water_meet.rs`).
pub mod water_meet;
mod wind_log; // Spike 1 M4: the wind at the player each tick, changes of weather as events
pub use wind_log::WindRow;

/// How far (px) from the player a piece is logged, and how many at most.
const NEAR_PX: f64 = 256.0;
const NEAR_MAX: usize = 16;
/// The world ring is written every this many ticks (10× a second).
const WORLD_EVERY: u64 = 6;
/// A tick slower than this (µs) is logged as an event (one 60 Hz frame).
const SLOW_TICK_US: u64 = 16_667;
/// Run 5b: how many ticks of the server's split the log keeps for the report's line (10 s).
const COST_TICKS: usize = 600;
/// Fix run 5: how deep the report's one-row-a-line layout stays 'pretty' (1 = the log's three lists, 2 = each row of
/// them; everything inside a row goes on that row's line).
const ROW_DEPTH: usize = 2;

/// How long the log is (the Developer settings, plan G-0026).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlightLogSettings {
    /// `dev.flight_log_seconds`: how many seconds of per-tick history it keeps (default 60).
    pub seconds: u32,
    /// `dev.flight_log_events`: how many events it keeps, oldest dropped first (default 2,000).
    pub events: usize,
    /// M3 run 6a (E-0025): `dev.flight_log_kind_cap`, the most events of one kind kept per window (default 30; 0 = no
    /// cap), so one chatty event can't push everything else out ([`kind_cap`]).
    pub kind_cap: usize,
    /// M3 run 6a: `dev.flight_log_kind_window_s` as ticks, the window that cap counts over (default 600 = 10 s).
    pub kind_window_ticks: u64,
    /// Fix run 9: `dev.water_tower_px`, how high (px) water must stand above the sea beside a floating body for the
    /// log to note it (default 24).
    pub water_tower_px: u64,
    /// Fix run 10a (E-0058): `dev.float_spin_turns`, how many whole turns one way lately a floating piece must make
    /// for the log to note it spinning (default 1; the same line as detector #12).
    pub spin_turns: f64,
    /// M3 run 6b: `dev.ship_hang_s` as ticks and `dev.ship_hang_pct`: a ship at least this far under water for this
    /// long without counting as sunk gets one note (a holed boat that hangs nose-down instead of going down).
    pub ship_hang_ticks: u64,
    pub ship_hang_pct: f64,
    /// Fix run 11 (D): `dev.ship_log_hold_ticks`: a ship's "sunk" / "back up" and the decks' "dry again" are told only
    /// once the new state has held this many ticks (default 30, half a second; 0 = every change, as before). A boat
    /// rocking at the waterline otherwise flipped them every 2-5 ticks (E-0072's log).
    pub ship_log_hold_ticks: u64,
    /// Fix run 11 (G): `dev.ship_awash_pct` and `dev.ship_awash_flooded_pct`: a ship at least this far under water
    /// with its rooms at least this full counts as sunk in the log ("sunk (hanging awash)"), even with a dry sealed
    /// hold keeping its highest pixel out of the water (Hearty's call, 22 Dec).
    pub ship_awash_pct: f64,
    pub ship_awash_flooded_pct: f64,
    /// Gravity everywhere S1: `dev.float_depth_pts`, how many percentage points a still floating body must float off
    /// the depth its weight says for the log to note it (default 25; the same line as detector #15).
    pub depth_pts: f64,
}

impl Default for FlightLogSettings {
    fn default() -> Self {
        FlightLogSettings {
            seconds: 60,
            events: 2000,
            kind_cap: 30,
            kind_window_ticks: 600,
            water_tower_px: 24,
            spin_turns: 1.0,
            ship_hang_ticks: 600,
            ship_hang_pct: 95.0,
            ship_log_hold_ticks: 30,
            ship_awash_pct: 99.0,
            ship_awash_flooded_pct: 50.0,
            depth_pts: 25.0,
        }
    }
}

/// One tick of the player (see the file header).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TickRow {
    pub tick: u64,
    /// Fix run 1: which world this row is from (the session's generation; it goes up at every load). The ring keeps
    /// rows from before a load (a scenario picked in the F1 menu starts again at tick 0), so without it E-0005's log
    /// had two rows for each of ticks 0–362, one from `visual-bench` and one from `float-boat`.
    pub generation: u32,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub on_ground: bool,
    pub facing: i8,
    pub riding: Option<u32>,
    pub aboard: Option<(u32, f32, f32)>,
    pub extra_accel: (f64, f64),
    pub wet_rows: u8,
    pub swimming: bool,
    /// The cell byte right under the middle of the feet (material and flags, `sa_world`: loose = falling crumbs).
    pub under_feet: u8,
    pub inside_solid: bool,
    pub inside_piece: bool,
    /// Fix run 3 (E-0010): how deep (px) a piece reaches into the box (`detectors::TickFacts::piece_depth_px`): 1 is
    /// resting contact, more is a piece really inside.
    pub piece_depth_px: u8,
    /// Fix run 2 (E-0007): falling water touching the box: rows beside it with falling water (left and right) plus
    /// columns with drops falling onto the head (0 = none). It carries the player down (`water.fall_push`).
    pub falling_water: u8,
    /// Fix run 2 (I-0135): water pixels the body pushed aside or splashed out this tick.
    pub water_pushed: u16,
    /// Fix run 3 (E-0013): how heavy (kg) the player is on the deck of the ship they stand on (0 = not standing
    /// aboard). In space it is `floating.aboard.player_weight_space` of their weight: what can still turn the ship.
    pub weight_on_ship_kg: f32,
    /// Run 4 (D4): water flooding moved this tick over every ship: into rooms from the world, out of rooms into the
    /// world, and between rooms (pixels; all 0 on a guest's window), and the water balance (`water_balance`: 0 =
    /// nothing made or lost).
    pub flood_px: (u32, u32, u32),
    pub water_balance: i64,
    /// Fix run 8 (E-0041, E-0034): water pixels standing on floating ships' decks and roofs, above the sea beside them
    /// (`sa_server` `floating/deck_water.rs`; 0 on a guest's window). A resting boat keeps this at 0.
    pub deck_water_px: u64,
    /// Fix run 9 (E-0047/E-0051/E-0057/E-0058): the tallest water standing above the sea right beside any floating
    /// body (px; `sa_server` `floating/beside_ceiling.rs`; 0 on a guest's window). Towers and plateaus show here.
    pub water_above_sea_px: u64,
    /// Fix run 10a (E-0058): the most whole turns any floating piece has made one way lately (`FloatingStats::
    /// spin_turns`; a rocking boat ~0, a windmill past 1; 0 on a guest's window).
    pub float_spin_turns: f64,
    /// Spike 1 M4: the wind at the player (`flight_log/wind_log.rs`).
    pub wind: WindRow,
}

/// Run 4 (D4): one room of a ship near the player, 10× a second: its water and size (px), what came in and went out
/// on that tick (px, the world and other rooms), its openings (pixels beside the outside, a doorway or another room)
/// and whether one leads outside.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RoomRow {
    pub ship: u32,
    pub room: u16,
    pub water: u32,
    pub size: u32,
    pub in_px: u32,
    pub out_px: u32,
    pub openings: u32,
    pub breached: bool,
}

/// One piece near the player.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PieceRow {
    pub id: u32,
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    pub vx: f64,
    pub vy: f64,
    pub spin: f64,
    pub asleep: bool,
    /// "ship", "crate", "loose" (a scenario's floating piece) or "debris".
    pub kind: &'static str,
}

/// The world round the player, 10× a second.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WorldRow {
    pub tick: u64,
    pub pieces: Vec<PieceRow>,
    /// The flown ship's share under water (percent), if it touches water.
    pub flown_submerged_pct: Option<f64>,
    pub flying_particles: usize,
    pub awake_chunks: usize,
    /// Run 5b (E-0016): the slowest server tick since the last row (about 6 ticks), and where its time went, e.g.
    /// "7.1 ms: sim 3.8 ms, water 1.4 ms, news 0.3 ms" ("" on a guest's window, whose server is the host's).
    pub tick_cost: String,
    /// Run 4 (D4): every room of the ships among `pieces` (empty when none has rooms).
    pub rooms: Vec<RoomRow>,
    /// Gravity everywhere (S0): the gravity at the player, × Earth's (1.0 = 1 g; `sa_server` `gravity_here.rs`).
    pub g: f64,
    /// Spike 1 M4: the weather, e.g. "calm to storm 40% (held)".
    pub weather: String,
}

/// Something that happened, in a sentence.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LogEvent {
    pub tick: u64,
    pub what: String,
}

/// The server's running counters, last tick (events are their changes).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Counters {
    generation: u32,
    on_ground: bool,
    vy: f64,
    swimming: bool,
    ship: [u64; 6], // fix run 17: + crates let go, falling columns read dry
    aboard: [u64; 9],
    handover_jump: f64,
    crumble: [u64; 7],
    /// Fix run 2 (E-0007): falling water is touching the player (it carries them down).
    under_falling: bool,
    /// Fix run 7 (E-0033): pieces sent off as driftmail past the lost-above line, and their pixels.
    driftmail: [u64; 2],
    /// HS-0: the disk said no to the out-tray's parcels.
    mail_stuck: bool,
}

/// The rolling gameplay log (see the file header).
#[derive(Clone, Debug, Default)]
pub struct FlightLog {
    pub settings: FlightLogSettings,
    ticks: VecDeque<TickRow>,
    world: VecDeque<WorldRow>,
    events: VecDeque<LogEvent>,
    last: Option<Counters>,
    /// Run 4 (D4): each ship room's openings and breach last tick, (ship, room) → (openings, breached), so a hole
    /// appearing (or mending) is an event.
    openings: std::collections::BTreeMap<(u32, u16), (u32, bool)>,
    /// Run 5b (E-0016): the last 10 s of the server's tick split (for the report's "server ticks" line), and the
    /// slowest tick since the last world row.
    costs: VecDeque<TickCost>,
    worst_cost: TickCost,
    /// Run 5a (E0/E2): digging into ships and sinking, for their events ([`ShipWatch`]).
    ships: ShipWatch,
    /// M3 run 6a (E-0025): how many events of each kind came in this window ([`kind_cap`]).
    kinds: kind_cap::KindCap,
    /// Background walls (G-0039): mining and building back walls, for their events ([`BackWatch`]).
    backs: BackWatch,
    /// Background walls part B (G-0039): mining crumbs dropped and collected, for their events ([`CrumbWatch`]).
    crumbs: CrumbWatch,
    /// Gravity everywhere (S0): the planet's gravity last tick (None before the first), so a change is an event.
    planet_g: Option<f64>,
    /// Fix run 10c (E-0062): the world (generation) and support's sky band height (block rows) last tick, so the band
    /// being built again (a whole-support rebuild, ~20 ms) is an event with its reason and time.
    band: Option<(u32, i64)>,
    /// Gravity everywhere S1 (G-0049): how floating feels gravity last tick (`floating.gravity_model`; None before the
    /// first), so switching real ↔ arcade is an event; and since which tick a still floating body has rested at the
    /// wrong depth (detector #15's line), with the most points off so far.
    float_model: Option<sa_net::FloatGravityModel>,
    depth_since: Option<u64>,
    depth_top: f64,
    /// Plan G-0045 slice 2: the room finder's numbers last tick, so rooms found by shape, refused pockets, water taken
    /// in and wet bodies settling are events (`flight_log/room_finder.rs`).
    room_finder: sa_server::RoomFinderStats,
    /// Fix run 18 (E-0100): far flooding bodies the zone took in last tick, and the tick that spell began
    /// (`flight_log/far_flooding.rs`).
    far_flooding: (u32, u64),
    /// Plan G-0056 slice 1: room cargo's numbers last tick and the current burst of grains falling in
    /// (`flight_log/cargo_log.rs`).
    cargo: cargo_log::CargoWatch,
    /// I-0161 run 2 S1: the ploughing episode being added up (`flight_log/plough.rs`).
    plough: plough::Episode,
    /// I-0161 run 2 S1 finish: the spell of fast pieces stepping apart being added up (same file).
    apart: plough::StepApart,
    /// I-0161 run 2 S2: settled debris knocked loose (`flight_log/knock.rs`).
    knock: knock::KnockWatch,
    /// I-0161 run 2 S3: the dive into water being added up (`flight_log/water_meet.rs`).
    dive: water_meet::Dive,
    /// Spike 1 M4: the weather last tick (`flight_log/wind_log.rs`).
    wind: wind_log::WindWatch,
    /// Ship tests S4: the pull inside ships and the current spill (`flight_log/room_down_log.rs`).
    room_down: room_down_log::RoomDownWatch,
}

/// Background walls part B (G-0039): what the log remembers about mining crumbs between ticks: our tally last tick,
/// the crumbs dropped per material last tick and when the current dig began (None: none dropping), and the tick the
/// last crumb dropped.
#[derive(Clone, Debug, Default)]
struct CrumbWatch {
    tally: sa_net::Tally,
    dropped: Vec<u64>,
    began: Option<Vec<u64>>,
    last_drop: u64,
    /// I-0162 (crumbs rumble): the server's "crumbs moved by the rumble" count last tick, when the current burst of
    /// rumbling began (tick, count then; None: not rumbling) and the last tick it moved a crumb.
    rumbled: u64,
    rumble_began: Option<(u64, u64)>,
    last_rumble: u64,
}

/// "412 (dirt 380, stone 32)": the crumbs dropped between `from` and `now` (per material id). Saturating: the numbers
/// start again from 0 when a world is loaded.
fn dropped_words(from: &[u64], now: &[u64]) -> String {
    let parts: Vec<String> = (now.iter().zip(from).enumerate())
        .filter(|(_, (n, f))| n > f)
        .map(|(m, (n, f))| format!("{} {}", sa_world::Material::from_u8(m as u8).name(), n - f))
        .collect();
    let total: u64 = now
        .iter()
        .zip(from)
        .map(|(n, f)| n.saturating_sub(*f))
        .sum();
    format!("{total} ({})", parts.join(", "))
}

/// Background walls (G-0039): what the log remembers about back walls between ticks, so mining one (start and stop,
/// with how many pixels) and building one are events: last tick's totals (world mined, world built, ship mined), the
/// totals when the current mining began (None: nobody mining), and the tick anything was last mined.
#[derive(Clone, Debug, Default)]
struct BackWatch {
    last: (u64, u64, u64),
    began: Option<(u64, u64)>,
    last_mined: u64,
}

/// Run 5a (E0/E2): what the log remembers about ships between ticks so digging into one and one sinking are events:
/// the ship-dig numbers last tick, the pixels when the current dig began (None: nobody digging a ship) and the
/// tick of the last cut, and each ship's deepest tenth under water logged so far and whether it was sunk.
#[derive(Clone, Debug, Default)]
struct ShipWatch {
    dug_last: sa_server::ShipDigStats,
    dig_began: Option<u64>,
    last_cut: u64,
    under: std::collections::BTreeMap<u32, (u8, bool)>,
    /// Fix run 8 (E-0041): since which tick water has stood on a floating ship's deck (None: the decks are dry).
    deck_wet_since: Option<u64>,
    /// Fix run 9: since which tick water has stood high above the sea beside a floating body, and the tallest so far.
    tower_since: Option<u64>,
    tower_top: u64,
    /// Fix run 10a (E-0058): since which tick a floating piece has been turning round and round, and the most turns.
    spin_since: Option<u64>,
    spin_top: f64,
    /// M3 run 6b: per ship, since which tick it has been at least `ship_hang_pct` under water without being sunk, and
    /// whether that was noted already ([`hang_step`]).
    hang: std::collections::BTreeMap<u32, (u64, bool)>,
    /// Fix run 11 (D): per ship, the sunk state the log last told and a change waiting to have held long enough.
    sunk: std::collections::BTreeMap<u32, SunkLog>,
    /// Fix run 11 (D): since which tick the decks have been dry while a wet spell is still open (None: wet, or no
    /// spell): "dry again" waits until they've stayed dry `dev.ship_log_hold_ticks`.
    deck_dry_since: Option<u64>,
}

/// What [`FlightLog::to_ron`] writes.
#[derive(Serialize)]
struct Written<'a> {
    ticks: &'a VecDeque<TickRow>,
    world: &'a VecDeque<WorldRow>,
    events: &'a VecDeque<LogEvent>,
}

impl FlightLog {
    /// An empty log of this length.
    pub fn new(settings: FlightLogSettings) -> FlightLog {
        FlightLog {
            settings,
            ..Default::default()
        }
    }

    /// Log the tick that just ran. `facts` is this tick's [`facts`]; `tick_us` how long it took, if measured.
    pub fn observe(&mut self, s: &Session, facts: &TickFacts, tick_us: Option<u64>) {
        // M3 run 6a (E-0025): kinds whose window ended say how many of them were left out.
        for line in self
            .kinds
            .flush(facts.tick, self.settings.kind_window_ticks)
        {
            self.push_event(facts.tick, line);
        }
        let row = tick_row(s, facts);
        let now = counters(s, &row);
        self.counter_events(facts.tick, &now);
        // Fix run 1 (E-0001): where a player who got out of a ship landed, so a report shows a bad exit at once.
        if self.last.is_some_and(|was| now.ship[1] > was.ship[1]) {
            let place = match row.aboard {
                Some((id, u, v)) => {
                    format!("aboard ship {id} at (u {u:.1}, v {v:.1}) in its frame")
                }
                None => format!("on the planet at ({:.1}, {:.1})", row.x, row.y),
            };
            self.note(facts.tick, format!("got out: now {place}"));
        }
        if let Some(us) = tick_us.filter(|&us| us > SLOW_TICK_US) {
            // Run 5b: with where the server's part of it went, so the event explains itself.
            self.note(
                facts.tick,
                format!(
                    "slow tick: {:.1} ms (server: {})",
                    us as f64 / 1000.0,
                    s.tick_cost().top_text(3)
                ),
            );
        }
        self.note_cost(s.tick_cost());
        self.last = Some(now);
        self.room_events(s, facts.tick);
        self.dig_events(s, facts.tick);
        self.back_events(s, facts.tick); // background walls (G-0039)
        self.crumb_events(s, facts.tick); // part B: mining crumbs
        self.rumble_events(s, facts.tick); // I-0162: crumbs rumbling while mining
        self.sinking_events(s, facts.tick);
        self.room_finder_events(s.floating_stats().rooms, facts.tick); // plan G-0045 slice 2
        self.far_flooding_events(s.flood_stats().kept_near, facts.tick); // fix run 18 (E-0100)
        self.cargo_events(s, facts.tick); // plan G-0056 slice 1: grains falling into rooms
        self.plough_events(&s.crumble_stats(), facts.tick); // I-0161 run 2 S1: a ploughing episode, once it ends
        self.water_events(&s.crumble_stats(), facts.tick); // I-0161 run 2 S3: a dive into water, once it ends
        self.apart_events(&s.crumble_stats(), facts.tick); // S1 finish: fast pieces with substeps of their own
        self.knock_events(&s.crumble_stats(), facts.tick); // I-0161 run 2 S2: settled debris knocked loose
        self.authors_events(s, facts.tick); // HS-0: whose body broke off, and who dug it free
        self.deck_water_events(row.deck_water_px, facts.tick);
        self.water_tower_events(row.water_above_sea_px, facts.tick); // fix run 9
        self.spin_events(row.float_spin_turns, facts.tick); // fix run 10a (E-0058)
        self.gravity_events(s, facts.tick); // gravity everywhere (S0)
        self.float_gravity_events(s, facts.tick); // gravity everywhere S1: real ↔ arcade
        self.depth_events(facts.float_depth, facts.tick); // gravity everywhere S1 (detector #15's line)
        self.band_events(s, facts.tick, row.generation); // fix run 10c (E-0062)
        self.wind_events(s, facts.tick, row.generation); // Spike 1 M4: changes of weather
        self.room_down_events(&s.flood_stats(), facts.tick); // ship tests S4: the pull inside ships
        let keep = (self.settings.seconds as usize * 60).max(1);
        push_capped(&mut self.ticks, row, keep);
        if facts.tick.is_multiple_of(WORLD_EVERY) {
            let mut world = world_row(s, facts);
            world.tick_cost = cost_text(&std::mem::take(&mut self.worst_cost));
            push_capped(&mut self.world, world, keep / WORLD_EVERY as usize + 1);
        }
    }

    /// Run 5b (E-0016): keep this tick's split (10 s of them) and the slowest since the last world row.
    fn note_cost(&mut self, cost: TickCost) {
        if cost.total_us >= self.worst_cost.total_us {
            self.worst_cost = cost;
        }
        push_capped(&mut self.costs, cost, COST_TICKS);
    }

    /// Run 5b (E-0016): the bug report's line on the server's last 10 s of ticks, e.g. "server ticks (last 10 s):
    /// p50 3.1 ms / p99 5.7 ms / worst 7.1 ms; the worst: sim 3.8 ms, water 1.4 ms, news 0.3 ms". None before any
    /// tick was timed (a guest's window: its server is the host's).
    pub fn tick_cost_line(&self) -> Option<String> {
        let mut total: Vec<u32> = self.costs.iter().map(|c| c.total_us).collect();
        if total.iter().all(|&t| t == 0) {
            return None;
        }
        total.sort_unstable();
        let at =
            |p: f64| total[((p * total.len() as f64).ceil() as usize).clamp(1, total.len()) - 1];
        let worst = self.costs.iter().max_by_key(|c| c.total_us)?;
        Some(format!(
            "server ticks (last {} s): p50 {:.1} ms / p99 {:.1} ms / worst {:.1} ms; the worst: {}",
            self.costs.len().div_ceil(60),
            at(0.5) as f64 / 1000.0,
            at(0.99) as f64 / 1000.0,
            worst.total_us as f64 / 1000.0,
            worst.top_text(4)
        ))
    }

    /// Run 4 (D4): an event when a ship room's openings change (a hole cut, a doorway) — with its water then.
    fn room_events(&mut self, s: &Session, tick: u64) {
        let ids = s.bodies_with_rooms(); // plan G-0045: every body with rooms (slice 1: the ships)
        for id in ids {
            for r in s.room_flows(id) {
                let now = (r.openings, r.breached);
                let was = self.openings.insert((id, r.room), now);
                if was.is_some_and(|w| w != now) {
                    let open = if r.breached {
                        "open to the outside"
                    } else {
                        "sealed from the outside"
                    };
                    let what = format!(
                        "ship {id} room {}: {} opening px, {open} (water {} of {} px)",
                        r.room, r.openings, r.count, r.size
                    );
                    self.note(tick, what);
                }
            }
        }
    }

    /// Run 5a (E0): an event when someone starts digging into a ship (which ship, which block) and when they stop
    /// (how many pixels came out). WHY not one per cut: a cut is every few ticks while the key is held.
    fn dig_events(&mut self, s: &Session, tick: u64) {
        let now = s.ship_dig_stats();
        let was = std::mem::replace(&mut self.ships.dug_last, now);
        self.body_dig_events(&now, &was, tick); // plan G-0045 slice 4: digging any body
        if now.rooms_gone > was.rooms_gone {
            // Fix run 10a (E-0059): a dig left a room with no walls; it stopped being a room (no dark room drawn).
            let n = now.rooms_gone - was.rooms_gone;
            self.note(
                tick,
                format!("{n} ship room(s) with no walls left stopped being rooms"),
            );
        }
        if now.cuts > was.cuts {
            self.ships.last_cut = tick;
            if self.ships.dig_began.is_none() {
                self.ships.dig_began = Some(was.px);
                if let Some((id, bx, by)) = now.last {
                    let what =
                        format!("digging into ship {id}: block at ({bx}, {by}) in its frame");
                    self.note(tick, what);
                }
            }
        } else if let Some(from) = self.ships.dig_began {
            // No cut for longer than the slowest cut interval (30 ticks): the dig has stopped.
            if tick > self.ships.last_cut + 31 {
                self.ships.dig_began = None;
                // M3 run 6b: saturating, because a `Load` can put the counters back below where the dig began.
                let what = format!(
                    "stopped digging a ship: {} px dug out",
                    now.px.saturating_sub(from)
                );
                self.note(tick, what);
            }
        }
    }

    /// Plan G-0045 slice 4 (dig any body): events when a dig cuts into a body that isn't a ship, when a body is dug
    /// down to nothing, when a cut leaves a body in separate parts (it stays one body), and when dug pixels found no
    /// free cell for their crumb. Bug reports then say what happened to the body you were digging (N-0036).
    fn body_dig_events(
        &mut self,
        now: &sa_server::ShipDigStats,
        was: &sa_server::ShipDigStats,
        tick: u64,
    ) {
        if now.body_cuts > was.body_cuts && self.ships.dig_began.is_none() {
            let id = now.last.map_or(0, |(id, _, _)| id);
            self.note(
                tick,
                format!("dug into a body that isn't a ship (body {id})"),
            );
        }
        if now.dug_away > was.dug_away {
            let what = format!(
                "a body was dug down to nothing and removed (room water: {} px poured out, {} px with nowhere to go)",
                now.water_poured - was.water_poured,
                now.water_no_room - was.water_no_room
            );
            self.note(tick, what);
        }
        if now.split_cuts > was.split_cuts {
            let what = format!(
                "a dig cut a body into separate parts (most so far: {}); it stays one body",
                now.parts_max
            );
            self.note(tick, what);
        }
        if now.crumbs_no_room > was.crumbs_no_room {
            let n = now.crumbs_no_room - was.crumbs_no_room;
            self.note(
                tick,
                format!("{n} dug body pixel(s) found no free cell for a crumb (gone)"),
            );
        }
    }

    /// Background walls (G-0039): an event when someone starts mining a back wall (the world's or a ship's), when they
    /// stop (how many pixels: the world's and ships'), and each block of back wall built. WHY not one per pixel:
    /// mining takes many ticks while the key is held.
    fn back_events(&mut self, s: &Session, tick: u64) {
        let now = s.background_totals();
        let was = std::mem::replace(&mut self.backs.last, now);
        if now.0 > was.0 || now.2 > was.2 {
            self.backs.last_mined = tick;
            if self.backs.began.is_none() {
                self.backs.began = Some((was.0, was.2));
                let what = if now.2 > was.2 {
                    "mining a ship's back wall".to_string()
                } else {
                    "mining the back wall".to_string()
                };
                self.note(tick, what);
            }
        } else if let Some((world, ship)) = self.backs.began
            && tick > self.backs.last_mined + 31
        {
            self.backs.began = None;
            let what = format!(
                "stopped mining back walls: {} px of the world's, {} px of ships'",
                now.0 - world,
                now.2 - ship
            );
            self.note(tick, what);
        }
        if now.1 > was.1 {
            self.note(tick, format!("built a back wall: {} px", now.1 - was.1));
        }
    }

    /// Background walls part B (G-0039): an event each time we collect a block's worth of crumbs (which block, and the
    /// tally after), and when a dig's crumbs stop dropping (how many, by material). WHY per dig, not per crumb: a
    /// block is 64 crumbs.
    fn crumb_events(&mut self, s: &Session, tick: u64) {
        let tally = s.collected();
        let was = std::mem::replace(&mut self.crumbs.tally, tally.clone());
        for row in &tally.rows {
            let more = row.blocks.saturating_sub(was.blocks_of(row.material));
            if more > 0 {
                let name = |m: u8| sa_world::Material::from_u8(m).name().to_string();
                let what = format!(
                    "collected {more} {} block{} of crumbs; tally: {}",
                    name(row.material),
                    if more == 1 { "" } else { "s" },
                    tally.words(name)
                );
                self.note(tick, what);
            }
        }
        let now = s.crumb_stats().dropped.to_vec();
        let was = std::mem::replace(&mut self.crumbs.dropped, now.clone());
        let was = if was.len() == now.len() {
            was
        } else {
            vec![0; now.len()]
        };
        if now.iter().sum::<u64>() > was.iter().sum::<u64>() {
            self.crumbs.last_drop = tick;
            self.crumbs.began.get_or_insert(was);
        } else if let Some(from) = self.crumbs.began.as_ref()
            && tick > self.crumbs.last_drop + 31
        {
            let what = format!("mining dropped crumbs: {}", dropped_words(from, &now));
            self.crumbs.began = None;
            self.note(tick, what);
        }
    }

    /// I-0162 (crumbs rumble): one event per burst of rumbling, once it has moved nothing for a second: how many
    /// crumb moves, over how long, and how many chunks are still awake then. WHY the awake count: the rumble's obvious
    /// failure is crumbs that keep jiggling so chunks never sleep; a burst that ends with chunks still awake says so.
    fn rumble_events(&mut self, s: &Session, tick: u64) {
        let now = s.crumb_stats().rumbled;
        let w = &mut self.crumbs;
        if now < w.rumbled {
            w.rumble_began = None; // a world was loaded: the server's counts started again
        }
        let was = std::mem::replace(&mut w.rumbled, now);
        if now > was {
            w.last_rumble = tick;
            w.rumble_began.get_or_insert((tick, was));
        } else if let Some((from_tick, from)) = w.rumble_began
            && tick > w.last_rumble + 60
        {
            w.rumble_began = None;
            let what = format!(
                "crumbs rumbled while mining: {} moves over {:.1} s; {} chunks still awake 1 s after",
                now.saturating_sub(from),
                w.last_rumble.saturating_sub(from_tick) as f64 / 60.0,
                s.sim_stats().active_chunks
            );
            self.note(tick, what);
        }
    }

    /// Run 5a (E2): an event when a ship goes deeper under water than it has been (by tenths, from 70%), and when it is
    /// sunk or comes back up. WHY only deeper, from 70%: an ordinary boat floats 40-70% under and bobs across a tenth
    /// many times a second; the story worth logging is a ship going down. Back under half, it can be logged again.
    fn sinking_events(&mut self, s: &Session, tick: u64) {
        let ids = s.bodies_with_rooms(); // plan G-0045: bodies with rooms can sink (slice 1: the ships)
        self.ships.under.retain(|id, _| ids.contains(id));
        self.ships.hang.retain(|id, _| ids.contains(id));
        for id in ids {
            let Some(info) = s.float_info(id) else {
                continue;
            };
            let pct = info.submerged_pct();
            let tenth = (pct / 10.0).floor().clamp(0.0, 10.0) as u8;
            // Fix run 11 (G, Hearty's call 22 Dec: "a is fine"): a holed boat hanging awash (almost all under, its
            // rooms flooded, held up by air in a sealed hold) counts as sunk too (`awash`).
            let awash = self.awash(s, id, pct);
            let sunk = s.ship_sunk(id).unwrap_or(false) || awash;
            // M3 run 6b: a ship hanging almost under without sinking (see `hang_step`).
            let (state, line) = hang_step(
                self.ships.hang.get(&id).copied(),
                pct,
                sunk,
                tick,
                &self.settings,
            );
            match state {
                Some(st) => self.ships.hang.insert(id, st),
                None => self.ships.hang.remove(&id),
            };
            if let Some(line) = line {
                self.note(tick, format!("ship {id}: {line}"));
            }
            let (deepest, _) = self.ships.under.get(&id).copied().unwrap_or((6, sunk));
            let deepest = if tenth < 5 { 6 } else { deepest };
            if tenth > deepest {
                self.note(tick, format!("ship {id}: {pct:.0}% under water"));
            }
            self.ships.under.insert(id, (deepest.max(tenth), sunk));
            // Fix run 11 (D): "sunk" / "back up" only once the new state has held `dev.ship_log_hold_ticks`.
            let hold = self.settings.ship_log_hold_ticks;
            let (st, changed) = sunk_step(self.ships.sunk.get(&id).copied(), sunk, tick, hold);
            self.ships.sunk.insert(id, st);
            if let Some(now_sunk) = changed {
                let what = match (now_sunk, awash) {
                    (true, true) => "sunk (hanging awash)",
                    (true, false) => "sunk",
                    (false, _) => "back up: no longer sunk",
                };
                self.note(tick, format!("ship {id} {what} ({pct:.0}% under)"));
            }
        }
    }

    /// Fix run 11 (G): is ship `id` hanging awash: at least `dev.ship_awash_pct` under water with its rooms at least
    /// `dev.ship_awash_flooded_pct` full (all rooms added up)? Hearty's call: such a boat has gone down.
    fn awash(&self, s: &Session, id: u32, pct: f64) -> bool {
        if pct < self.settings.ship_awash_pct {
            return false;
        }
        let flows = s.room_flows(id);
        let (water, size) = (flows.iter()).fold((0u64, 0u64), |(w, z), r| {
            (w + r.count as u64, z + r.size as u64)
        });
        size > 0 && 100.0 * water as f64 / size as f64 >= self.settings.ship_awash_flooded_pct
    }

    /// Fix run 9 (E-0047, E-0051, E-0057, E-0058): an event when water first stands `dev.water_tower_px` or more above
    /// the sea right beside a floating body (a tower or plateau of pushed-aside water, or a hull pouring out), with
    /// the tallest it reached, when it's gone again. Bug reporting is a living feature: this keeps the fixed bug
    /// visible.
    fn water_tower_events(&mut self, px: u64, tick: u64) {
        let high = px >= self.settings.water_tower_px;
        match (high, self.ships.tower_since) {
            (true, None) => {
                self.ships.tower_since = Some(tick);
                self.ships.tower_top = px;
                self.note(
                    tick,
                    format!("water {px} px above the sea beside a floating body"),
                );
            }
            (true, Some(_)) => self.ships.tower_top = self.ships.tower_top.max(px),
            (false, Some(since)) => {
                self.ships.tower_since = None;
                let s = tick.saturating_sub(since) as f64 / 60.0; // a Load can wind the tick back (run 6b)
                let top = self.ships.tower_top;
                self.note(tick, format!("no water above the sea beside floating bodies again (up to {top} px for {s:.1} s)"));
            }
            (false, None) => {}
        }
    }

    /// Fix run 10a (E-0058, the windmill): an event when a floating piece has turned `dev.float_spin_turns` whole
    /// turns one way lately (`FloatingStats::spin_turns`), and when it has stopped, with the most it reached. A boat
    /// rocking on waves never reaches it; a report showing these means something spins a floating body again.
    fn spin_events(&mut self, turns: f64, tick: u64) {
        let spinning = turns >= self.settings.spin_turns;
        match (spinning, self.ships.spin_since) {
            (true, None) => {
                (self.ships.spin_since, self.ships.spin_top) = (Some(tick), turns);
                self.note(
                    tick,
                    format!("a floating piece keeps turning ({turns:.1} turns one way lately)"),
                );
            }
            (true, Some(_)) => self.ships.spin_top = self.ships.spin_top.max(turns),
            (false, Some(since)) if turns < self.settings.spin_turns / 2.0 => {
                self.ships.spin_since = None;
                let (s, top) = (
                    tick.saturating_sub(since) as f64 / 60.0,
                    self.ships.spin_top,
                );
                self.note(
                    tick,
                    format!("floating pieces turning no more (up to {top:.1} turns, for {s:.1} s)"),
                );
            }
            _ => {}
        }
    }

    /// Fix run 10c (E-0062): support's sky band was built again this tick (its height changed: something stored a sky
    /// chunk above it, or the edge of space moved), with the reason and support's time this tick. Each such rebuild
    /// counts and sweeps the whole support grid (~20 ms in Hearty's build); `sky.band_headroom_rows` makes a rising
    /// body cause one only every few chunk rows. A new world starts again quietly.
    fn band_events(&mut self, s: &Session, tick: u64, generation: u32) {
        let rows = s.support_band_rows();
        let before = self.band.replace((generation, rows));
        let Some((_, was)) = before.filter(|&(g, r)| g == generation && r != rows) else {
            return;
        };
        let why = match (was, rows) {
            (0, _) => "the band appeared (a block stored in the sky below the edge of space)",
            (_, 0) => "the band went (no sky blocks below the edge of space)",
            (w, r) if r > w => {
                "the band grew (a sky chunk stored above it, or the edge of space moved up)"
            }
            _ => "the band shrank (the edge of space moved down, or the headroom setting changed)",
        };
        let ms = s.tick_cost().of(sa_server::TickPart::Support) as f64 / 1000.0;
        self.note(
            tick,
            format!("support rebuilt: band {rows} block rows (was {was}), {why}; support {ms:.1} ms this tick"),
        );
    }

    /// Fix run 8 (E-0041, E-0034): an event when water starts standing on a floating ship's deck or roof (above the
    /// sea beside it), and when the decks are dry again and for how long they were wet. A resting boat's deck should
    /// stay dry since fix run 8; a report showing these at rest means water climbs aboard again (bug reporting is a
    /// living feature: this keeps the fixed bug visible).
    fn deck_water_events(&mut self, px: u64, tick: u64) {
        let hold = self.settings.ship_log_hold_ticks;
        let Some(since) = self.ships.deck_wet_since else {
            if px > 0 {
                self.ships.deck_wet_since = Some(tick);
                self.note(tick, format!("water on a floating ship's deck: {px} px"));
            }
            return;
        };
        if px > 0 {
            self.ships.deck_dry_since = None; // still (or wet again within the hold): the same wet spell
            return;
        }
        // Fix run 11 (D): dry; tell it only once the decks have stayed dry `hold` ticks (a `Load` winding the tick
        // back below either mark ends the spell at once).
        let dry = match self.ships.deck_dry_since {
            Some(d) if d <= tick && since <= tick => d,
            _ if since > tick => tick.saturating_sub(hold),
            _ => tick,
        };
        self.ships.deck_dry_since = Some(dry);
        if tick - dry >= hold {
            self.ships.deck_wet_since = None;
            self.ships.deck_dry_since = None;
            // M3 run 6b: saturating, because a `Load` winds the tick back to the save's (save-load-harbour
            // panicked here in a debug build: the deck got wet after the save, then dried after the load).
            let s = dry.saturating_sub(since) as f64 / 60.0;
            self.note(tick, format!("ships' decks dry again (wet for {s:.1} s)"));
        }
    }

    /// Gravity everywhere (S0): "gravity changed: 1 g (Earth) → 0.16 g (Moon)" when the planet's gravity changes (the
    /// F5 row or a preset, a scenario or save with another gravity). The first tick only remembers it.
    fn gravity_events(&mut self, s: &Session, tick: u64) {
        let now = s.tuning().gravity_planet().g;
        match self.planet_g.replace(now) {
            Some(was) if was.to_bits() != now.to_bits() => self.note(
                tick,
                format!(
                    "gravity changed: {} → {}",
                    sa_server::gravity_label(was),
                    sa_server::gravity_label(now)
                ),
            ),
            _ => {}
        }
    }

    /// Gravity everywhere S1 (G-0049): "floating and gravity: real → arcade (!)" when `floating.gravity_model`
    /// changes, so a report shows why boats sank on a heavy planet. The first tick only remembers it.
    fn float_gravity_events(&mut self, s: &Session, tick: u64) {
        let now = s.tuning().floating.gravity_model;
        match self.float_model.replace(now) {
            Some(was) if was != now => self.note(
                tick,
                format!("floating and gravity: {} → {}", was.name(), now.name()),
            ),
            _ => {}
        }
    }

    /// Gravity everywhere S1 (detector #15's line): an event when a still floating body starts resting at the wrong
    /// depth for its weight (`dev.float_depth_pts` points or more off: buoyancy reading a stale gravity, or something
    /// holding it), and when every still body is back within half that, with the most it was off.
    fn depth_events(&mut self, d: crate::detectors::FloatDepth, tick: u64) {
        let (off, line) = (d.off_pts(), self.settings.depth_pts.max(1.0));
        match self.depth_since {
            None if off >= line => {
                (self.depth_since, self.depth_top) = (Some(tick), off);
                self.note(
                    tick,
                    format!(
                        "floats at the wrong depth: piece {} {:.1}% under water, its weight says {:.1}%",
                        d.id, d.under_pct, d.expected_pct
                    ),
                );
            }
            Some(since) if d.id != 0 && off < line / 2.0 => {
                self.depth_since = None;
                let s = tick.saturating_sub(since) as f64 / 60.0;
                let top = self.depth_top;
                self.note(
                    tick,
                    format!("floating bodies back at their depth (up to {top:.1} points off, for {s:.1} s)"),
                );
            }
            // Still off, or no still body to look at (it bobs): the spell goes on.
            Some(_) => self.depth_top = self.depth_top.max(off),
            None => {}
        }
    }

    /// Add an event (the detectors' suspicious events, and anything the caller knows about). M3 run 6a (E-0025): at
    /// most `kind_cap` of one kind per window go in ([`kind_cap`]); the rest are counted and summed up in one line.
    pub fn note(&mut self, tick: u64, what: String) {
        let (cap, window) = (self.settings.kind_cap, self.settings.kind_window_ticks);
        for line in self.kinds.admit(tick, what, cap, window) {
            self.push_event(tick, line);
        }
    }

    /// Put one line into the events ring (oldest dropped past `dev.flight_log_events`).
    fn push_event(&mut self, tick: u64, what: String) {
        push_capped(
            &mut self.events,
            LogEvent { tick, what },
            self.settings.events.max(1),
        );
    }

    /// The per-tick rows kept, oldest first.
    pub fn ticks(&self) -> &VecDeque<TickRow> {
        &self.ticks
    }

    /// The events kept, oldest first.
    pub fn events(&self) -> &VecDeque<LogEvent> {
        &self.events
    }

    /// The whole log as RON text (`flight.log.ron`), every field on its own line (the old, long layout).
    pub fn to_ron(&self) -> String {
        self.to_ron_layout(true)
    }

    /// The whole log as RON text. `pretty` = every field on its own line (as before fix run 5); otherwise one row a
    /// line (fix run 5's default for reports: about half the size, and still one tick a line to read or grep).
    /// WHY a depth limit: RON writes everything deeper than it on one line, and depth 2 is 'a row of a list'.
    pub fn to_ron_layout(&self, pretty: bool) -> String {
        let w = Written {
            ticks: &self.ticks,
            world: &self.world,
            events: &self.events,
        };
        let config = match pretty {
            true => ron::ser::PrettyConfig::default(),
            false => ron::ser::PrettyConfig::default().depth_limit(ROW_DEPTH),
        };
        ron::ser::to_string_pretty(&w, config).unwrap_or_default()
    }

    /// Events from the counters' changes since the tick before.
    fn counter_events(&mut self, tick: u64, now: &Counters) {
        let Some(was) = self.last else {
            return;
        };
        for text in counter_changes(&was, now) {
            self.note(tick, text);
        }
    }
}

/// M3 run 6b: one tick of watching a ship for "hangs almost under but never sinks". `state` = since which tick it has
/// been at least `ship_hang_pct` under water while not sunk, and whether that was noted; returns the new state (None:
/// not hanging) and the note to log, once, when it has hung for `ship_hang_ticks`.
///
/// WHY a note and not a detector warning: a boat resting on a shallow bottom can hang like this legitimately; but a
/// holed boat that should have gone down (measured 22 Dec: dug ~1 s, it sometimes stays nose-down at 99.5% under for
/// ever) is otherwise invisible in a report, whose log stops at "90% under water".
fn hang_step(
    state: Option<(u64, bool)>,
    pct: f64,
    sunk: bool,
    tick: u64,
    settings: &FlightLogSettings,
) -> (Option<(u64, bool)>, Option<String>) {
    if sunk || pct < settings.ship_hang_pct {
        return (None, None);
    }
    // A `Load` can wind the tick back below `since`: start counting again from now.
    let (since, noted) = match state {
        Some((since, noted)) if since <= tick => (since, noted),
        _ => (tick, false),
    };
    let secs = (tick - since) as f64 / 60.0;
    if !noted && tick - since >= settings.ship_hang_ticks {
        let line = format!(
            "{pct:.1}% under water for {secs:.0} s but not sunk (hanging nose-down, or resting on the bottom?)"
        );
        return (Some((since, true)), Some(line));
    }
    (Some((since, noted)), None)
}

/// Fix run 11 (D): what the log remembers about one ship's sunk state: what it last told, and since which tick the
/// other state has held (None: nothing waiting).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct SunkLog {
    told: bool,
    other_since: Option<u64>,
}

/// Fix run 11 (D): one tick of a ship's "sunk" / "back up" line. Returns the new state and, when the line should be
/// written, the state to tell. A change is told only once it has held `hold` ticks (0 = at once, as before fix run
/// 11), so a boat rocking across the line every 2-5 ticks (E-0072's log: "sunk (93%)", "back up (88%)", ...) is one
/// line. The first look at a ship tells nothing (as before). A `Load` winding the tick back starts the wait again.
fn sunk_step(prev: Option<SunkLog>, sunk: bool, tick: u64, hold: u64) -> (SunkLog, Option<bool>) {
    let Some(prev) = prev else {
        return (
            SunkLog {
                told: sunk,
                other_since: None,
            },
            None,
        );
    };
    if sunk == prev.told {
        return (
            SunkLog {
                told: sunk,
                other_since: None,
            },
            None,
        );
    }
    let since = prev.other_since.filter(|&s| s <= tick).unwrap_or(tick);
    if tick - since >= hold {
        return (
            SunkLog {
                told: sunk,
                other_since: None,
            },
            Some(sunk),
        );
    }
    (
        SunkLog {
            told: prev.told,
            other_since: Some(since),
        },
        None,
    )
}

/// Push onto a ring, dropping the oldest past `keep`.
fn push_capped<T>(ring: &mut VecDeque<T>, item: T, keep: usize) {
    if ring.len() >= keep {
        ring.pop_front();
    }
    ring.push_back(item);
}

/// The sentences for what changed between two ticks' counters.
fn counter_changes(was: &Counters, now: &Counters) -> Vec<String> {
    const SHIP: [&str; 6] = [
        "got into a ship",
        "got out of a ship",
        "E refused: no room to get out near the seat (stayed seated)", // fix run 7 (E-0030): the search is wider
        "a crate was put back in its hold",
        "a crate fell out of its ship through an opening (let go)", // fix run 17 (E-0095)
        "falling water beside a body read as dry (columns)", // fix run 17 (E-0097): it holds nothing up
    ];
    const ABOARD: [&str; 9] = [
        "walked aboard a ship",
        "walked off a ship",
        "had to stay aboard (no free spot)",
        "came aboard through an opening (a hole or doorway)", // fix run 7 (E-0032): one of the walk-aboards
        // Fix run 11 (E-0072): two of the walk-offs, when the spot in the world was blocked.
        "stepped off a ship onto the nearest free spot (its own was blocked)",
        "lost aboard: put back on the planet far from the ship (the ground pushes you out)",
        // Plan G-0045 slice 3 (N-0036: bug reporting covers bodies that aren't ships). Of the walk-aboards: a raft or
        // chunk; of the walk-offs: a body turned past `bodies.aboard_max_tilt_deg`; and the body you stood on settled
        // into blocks (or went) under you, handing you back to the planet where you stood.
        "of those, aboard a body that isn't a ship (a raft or chunk)",
        "thrown off a tumbling body (it turned past the fall-off tilt)",
        "the body you were aboard settled into blocks: back on the planet",
    ];
    const CRUMBLE: [&str; 7] = [
        "pushed out of a piece",
        "crushed (px)",
        "pieces lost",
        "pieces broke off",
        "pieces settled",
        "px chipped off",
        "px splashed",
    ];
    let mut out = Vec::new();
    if now.generation != was.generation {
        out.push("a new world was loaded".to_string());
    }
    let counted = |names: &[&str], a: &[u64], b: &[u64], out: &mut Vec<String>| {
        for ((name, &x), &y) in names.iter().zip(a).zip(b) {
            if y > x {
                out.push(format!("{name} ({})", y - x));
            }
        }
    };
    counted(&SHIP, &was.ship, &now.ship, &mut out);
    counted(&ABOARD, &was.aboard, &now.aboard, &mut out);
    counted(&CRUMBLE, &was.crumble, &now.crumble, &mut out);
    if now.handover_jump > was.handover_jump {
        out.push(format!(
            "the biggest handover jump is now {:.2} px",
            now.handover_jump
        ));
    }
    if now.on_ground && !was.on_ground {
        out.push(format!("landed at {:.0} px/s", was.vy));
    }
    if now.swimming != was.swimming {
        out.push(
            if now.swimming {
                "into the water (swimming)"
            } else {
                "out of the water"
            }
            .to_string(),
        );
    }
    if now.under_falling != was.under_falling {
        out.push(
            if now.under_falling {
                "under falling water (it carries you down)"
            } else {
                "out from under falling water"
            }
            .to_string(),
        );
    }
    // Fix run 7 (E-0033): a piece gone past the lost-above line as driftmail (by design), said in the log.
    if now.driftmail[0] > was.driftmail[0] {
        out.push(format!(
            "{} piece(s) ({} px) flew past the lost-above line and left as driftmail",
            now.driftmail[0] - was.driftmail[0],
            now.driftmail[1].saturating_sub(was.driftmail[1])
        ));
    }
    // HS-0: the out-tray (`space/out_tray.rs`): the disk said no, or it is well again.
    if now.mail_stuck != was.mail_stuck {
        out.push(if now.mail_stuck {
            "driftmail couldn't be written: it waits in the out-tray, tried again every 10 s".into()
        } else {
            "the driftmail that couldn't be written has gone".into()
        });
    }
    out
}

/// The counters a tick's events come from.
fn counters(s: &Session, row: &TickRow) -> Counters {
    let (sh, ab, cr) = (s.ship_stats(), s.aboard_stats(), s.crumble_stats());
    Counters {
        generation: s.generation,
        on_ground: row.on_ground,
        vy: row.vy,
        swimming: row.swimming,
        ship: [
            sh.boarded,
            sh.left,
            sh.exits_refused,
            sh.crates_put_back,
            sh.crates_let_go,                       // fix run 17 (E-0095)
            s.floating_stats().falling_dry_columns, // fix run 17 (E-0097)
        ],
        aboard: [
            ab.boarded,
            ab.left,
            ab.refused,
            ab.through_opening,
            ab.stepped_to_free, // fix run 11 (E-0072)
            ab.lost_put_back,
            ab.boarded_bodies, // plan G-0045 slice 3
            ab.tipped_off,
            ab.body_gone,
        ],
        handover_jump: ab.handover_jump_max_px,
        crumble: [
            cr.players_moved,
            cr.crushed_px,
            cr.lost_pieces,
            cr.broken_off,
            cr.settled,
            cr.chipped_px,
            cr.splashed_px,
        ],
        under_falling: row.falling_water > 0,
        driftmail: {
            let sp = s.space_stats();
            [sp.exported, sp.exported_px]
        },
        mail_stuck: s.space_stats().mail_stuck,
    }
}

/// This tick's player row.
fn tick_row(s: &Session, f: &TickFacts) -> TickRow {
    let me = s.me();
    let view = s.player_view().unwrap_or_default();
    let feet = (
        (me.x + PLAYER_W as f64 / 2.0).floor() as i64,
        (me.y + PLAYER_H as f64).floor() as i64,
    );
    TickRow {
        tick: f.tick,
        generation: f.generation,
        x: me.x,
        y: me.y,
        vx: me.vx,
        vy: me.vy,
        on_ground: me.on_ground,
        facing: me.facing,
        riding: me.riding,
        aboard: me.aboard,
        extra_accel: view.extra_accel,
        wet_rows: view.wet_rows,
        swimming: view.swimming,
        under_feet: s.world.get_cell(feet.0, feet.1),
        inside_solid: f.inside_solid,
        inside_piece: f.inside_piece,
        piece_depth_px: f.piece_depth_px,
        falling_water: view.falling_water,
        water_pushed: view.water_pushed,
        weight_on_ship_kg: view.weight_on_ship_kg,
        flood_px: {
            let st = s.flood_stats();
            (st.in_px, st.out_px, st.between_px)
        },
        water_balance: f.water_balance,
        deck_water_px: s.floating_stats().deck_water_px, // fix run 8 (E-0041)
        water_above_sea_px: s.floating_stats().water_above_sea_px, // fix run 9
        float_spin_turns: s.floating_stats().spin_turns, // fix run 10a (E-0058)
        wind: WindRow::of(&s.wind_seen()),               // Spike 1 M4
    }
}

/// The world row: the pieces nearest the player, the flown ship's float, particles and awake chunks.
fn world_row(s: &Session, f: &TickFacts) -> WorldRow {
    let centre = (f.x + PLAYER_W as f64 / 2.0, f.y + PLAYER_H as f64 / 2.0);
    let ships: Vec<u32> = s.server_ships().iter().map(|sh| sh.id).collect();
    let (crates, loose) = (s.server_crates(), s.loose_pieces());
    let mut near: Vec<(f64, PieceRow)> = (s.server_pieces().values())
        .filter_map(|p| {
            let d = shortest_dx(centre.0, p.pose.x, f.width).hypot(p.pose.y - centre.1);
            (d <= NEAR_PX).then(|| {
                let (vx, vy, spin) = p.velocity();
                let kind = if ships.contains(&p.id) {
                    "ship"
                } else if crates.contains(&p.id) {
                    "crate"
                } else if loose.contains(&p.id) {
                    "loose"
                } else {
                    "debris"
                };
                let row = PieceRow {
                    id: p.id,
                    x: p.pose.x,
                    y: p.pose.y,
                    angle: p.pose.angle,
                    vx,
                    vy,
                    spin,
                    asleep: p.asleep,
                    kind,
                };
                (d, row)
            })
        })
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let pieces: Vec<PieceRow> = near.into_iter().take(NEAR_MAX).map(|(_, r)| r).collect();
    let rooms = (pieces.iter())
        .filter(|p| p.kind == "ship")
        .flat_map(|p| room_rows(s, p.id))
        .collect();
    WorldRow {
        tick: f.tick,
        pieces,
        flown_submerged_pct: s
            .flown_ship()
            .and_then(|id| s.float_info(id))
            .map(|i| i.submerged_pct()),
        flying_particles: s.server_particles(),
        awake_chunks: s.sim_stats().active_chunks,
        tick_cost: String::new(), // filled by `observe` (the slowest tick since the last row)
        rooms,
        g: s.tuning().gravity_here(f.x, f.y).g, // gravity everywhere (S0)
        weather: crate::session::weather_words(&s.wind_seen(), s.tuning().weather.force), // Spike 1 M4
    }
}

/// Run 5b (E-0016): "7.1 ms: sim 3.8 ms, water 1.4 ms, news 0.3 ms", or "" for a tick that wasn't timed (a guest).
fn cost_text(c: &TickCost) -> String {
    if c.total_us == 0 {
        return String::new();
    }
    format!("{:.1} ms: {}", c.total_us as f64 / 1000.0, c.top_text(3))
}

/// Run 4 (D4): ship `id`'s rooms this tick, as the flight log keeps them ([`RoomRow`]).
fn room_rows(s: &Session, id: u32) -> Vec<RoomRow> {
    (s.room_flows(id).into_iter())
        .map(|r| RoomRow {
            ship: id,
            room: r.room,
            water: r.count,
            size: r.size,
            in_px: r.in_px,
            out_px: r.out_px,
            openings: r.openings,
            breached: r.breached,
        })
        .collect()
}

/// The detectors' view of the tick that just ran (`detectors.rs`): our player, what their box overlaps, the
/// running counters, and every ship within reach in its own frame. With the default detector settings.
pub fn facts(s: &Session) -> TickFacts {
    facts_for(s, &crate::detectors::DetectorSettings::default())
}

/// [`facts`] with the feet counting as inside a hull `sink_px` deep (fix run 3, I-0144: `dev.deck_sink_px`), the
/// other detector settings at their defaults.
pub fn facts_with(s: &Session, sink_px: f64) -> TickFacts {
    let settings = crate::detectors::DetectorSettings {
        deck_sink_px: sink_px,
        ..Default::default()
    };
    facts_for(s, &settings)
}

/// [`facts`] with the detectors' own settings: `deck_sink_px` (fix run 3) and `aboard_box_turned` (fix run 18).
pub fn facts_for(s: &Session, settings: &crate::detectors::DetectorSettings) -> TickFacts {
    facts_after(s, settings, None)
}

/// [`facts_for`] with the tick before it (`last`, `Detectors::last`), which says what the feet came through on the way
/// (`ShipFacts::through_hull`, fix run 22).
pub fn facts_after(
    s: &Session,
    settings: &crate::detectors::DetectorSettings,
    last: Option<&TickFacts>,
) -> TickFacts {
    let sink_px = settings.deck_sink_px;
    let me = s.me();
    let width = s.world.size().width_px() as f64;
    let (x0, y0) = (me.x.floor() as i64, me.y.floor() as i64);
    let walking = me.riding.is_none();
    let (cr, sh, ab) = (s.crumble_stats(), s.ship_stats(), s.aboard_stats());
    // Fix run 18 (E-0098): aboard, the box is measured where it really is, turned with the deck (see
    // `piece_depth_aboard`); the upright box (`dev.aboard_box_turned` off) is the old measure.
    let turned = me
        .aboard
        .filter(|_| settings.aboard_box_turned)
        .and_then(|(id, u, v)| Some((s.server_pieces().get(&id)?, (u as f64, v as f64))));
    let depth = match (walking, turned) {
        (false, _) => 0,
        (true, Some((ship, feet))) => piece_depth_aboard(s, ship, feet),
        (true, None) => piece_depth(s, (x0, y0), me.aboard.map(|a| a.0)),
    };
    TickFacts {
        tick: s.tick_count(),
        generation: s.generation,
        x: me.x,
        y: me.y,
        vx: me.vx,
        vy: me.vy,
        on_ground: me.on_ground,
        riding: me.riding,
        aboard: me.aboard.map(|a| a.0),
        aboard_at: me.aboard.and_then(|(id, u, v)| {
            let p = s.server_pieces().get(&id)?;
            Some(AboardAt {
                feet: (u as f64, v as f64),
                half: (p.bitmap.w as f64 / 2.0, p.bitmap.h as f64 / 2.0),
            })
        }),
        inside_solid: walking && s.world.any_solid(x0, y0, x0 + PLAYER_W, y0 + PLAYER_H),
        // WHY not the ship you walk aboard: aboard, the box lives in the ship's own frame and its world spot is only a
        // projection, which overlaps the hull's rounded world pixels by a pixel as the ship turns (measured in
        // `walk-on-moving-ship`: 7–10 false alarms). The deck detector checks that ship in its own frame instead.
        inside_piece: depth > 0,
        piece_depth_px: depth,
        players_moved: cr.players_moved,
        crushed_px: cr.crushed_px,
        // Fix run 1: the test bench's `PutOnDeck` is a teleport on purpose, excused like a handover.
        handovers: ab.boarded + ab.left + sh.boarded + sh.left + ab.put_on_deck,
        aboard_handovers: ab.boarded + ab.left,
        // Fix run 9 (E-0046/E-0052): the jump detector #5 judges, less the opening rule's lift on purpose.
        handover_jump_max_px: ab.handover_check_max_px,
        width,
        ships: ship_facts(
            s,
            (me.x, me.y),
            (me.on_ground, me.aboard.is_some()),
            width,
            (sink_px, settings.keel_world_down),
            last.map_or(&[], |l| &l.ships),
        ),
        // Run 4 (detector #10): water aboard.
        water_balance: s.water_balance(),
        room_water_px: s.room_water_total(),
        flood_px: {
            let st = s.flood_stats();
            (st.in_px, st.out_px)
        },
        place_tool_switches: s.place_tool_switches(), // fix run 10b (detector #11)
        // Fix run 10a (detector #12): pillars and towers of water above the sea. Fix run 16 (E-0089): only water
        // STANDING on the sea, so a pour spilling off a raft's deck (drops in the air beside it) isn't a tower.
        water_above_sea_px: s.floating_stats().water_standing_above_sea_px,
        // Fix run 10a (detector #13): a floating piece spinning like a windmill.
        float_spin_turns: s.floating_stats().spin_turns,
        // I-0162 (detector #14): mining points the rumble was handed for a player who wasn't mining.
        rumble_strays: s.crumb_stats().rumble_strays,
        // Fix run 15 (detector #17, E-0082): how far from the mining point the rumble has moved a crumb.
        rumble_far_px: s.crumb_stats().rumble_far_px,
        rumble_radius_px: s.tuning().crumbs.rumble_radius_px,
        // Fix run 15 (detector #18, E-0090): rows of water our body holds back like a wall. None under falling
        // water: a waterfall pouring down beside you is water passing, not held back.
        water_held_rows: if walking && s.player_view().is_none_or(|v| v.falling_water == 0) {
            water_held_rows(s, (x0, y0))
        } else {
            0
        },
        // Plan G-0056 (detector #19): grains waiting on a room's open opening (the server's own count).
        cargo_waiting_ticks: s.cargo_stats().waiting_ticks,
        // Room cargo slice 4 (detector #20): cargo messages this guest ignored as broken (0 on the host).
        guest_cargo_broken: s.guest_cargo_seen().map_or(0, |(.., broken)| broken),
        // I-0161 run 2 S1 (detectors #21, #22): bodies ploughing, and grains on the roof of a ship under thrust.
        plough_bodies: plough::plough_body_facts(s),
        pinned_grains_px: plough::pinned_grains_px(s),
        // I-0161 run 2 S3 (detectors #30, #31): bodies fast enough to pay for water, and the momentum ledger.
        water_bodies: water_meet::water_body_facts(s),
        ledger_err: s.crumble_stats().plough.ledger.err,
        // Fix run 21 (detectors #24 and #25): the server's own counts.
        cargo_lost: s.cargo_stats().released_no_room,
        room_over_full_px: s.cargo_stats().over_full_px,
        knock: knock::knock_facts(&s.crumble_stats()), // I-0161 run 2 S2 (detectors #33, #34)
        authors: authors::author_facts(s),             // HS-0 (detector #40)
        quiet_player: s.quietest_player(),             // HS-0 (detector #41)
        // Ship tests S4 (detector #27): the server's own count.
        room_swings: s.flood_stats().down.swings,
        // Gravity everywhere S2 (detector #12's window × 1/√g): the gravity at the player.
        gravity_g: s.tuning().gravity_here(me.x, me.y).g,
        // Gravity everywhere S1 (detector #15): a still floating body at the wrong depth for its weight.
        float_depth: {
            let d = s.floating_stats().depth;
            crate::detectors::FloatDepth {
                id: d.id,
                under_pct: d.under_pct,
                expected_pct: d.expected_pct,
            }
        },
        // Spike 1 M4 (detector #23): the weather's own wind and the most it may move in a tick. Slice 4b (#35): what it
        // is changing between, and whether that was the seed's own doing.
        wind: {
            let w = s.wind_seen();
            crate::detectors::WindFacts {
                time: w.time,
                base_px_s: w.weather.base_px_s,
                most_change: w.most_change,
                auto: s.tuning().weather.force == sa_server::wind::WeatherForce::Auto,
                from: w.weather.from,
                state: w.weather.state,
                past: (w.stats.past).map(|b| (b.body, b.speed, b.wind)), // slice 2 (detector #36)
                slid: w.stats.slid,                                      // slice 2b (detector #38)
                raft_settled: s.floating_stats().rooms.closed_settled,   // slice 2b (detector #39)
            }
        },
    }
}

/// How deep (px) any piece's pixels, other than piece `skip`'s, reach into the box with its top-left at (x0, y0):
/// 0 = they don't touch it, 1 = only its outer ring of pixels, 2 = two pixels in, and so on (capped at 255). (A quick
/// test on each piece's bounds first, so many far pieces cost little.)
///
/// Fix run 3 (E-0010): WHY a depth and not just yes or no. A piece resting against an aboard player's box (a loose
/// stone sliding about on a rocking deck) overlaps it by a pixel: the box Rapier sees turns with the ship while this
/// box is upright, and the piece's world pixels are rounded. That is ordinary contact, not being inside; the detector
/// compares this depth with `dev.push_out_px` aboard (`detectors.rs`).
fn piece_depth(s: &Session, (x0, y0): (i64, i64), skip: Option<u32>) -> u8 {
    let width = s.world.size().width_px();
    let mut deepest = 0i64;
    for p in s.server_pieces().values().filter(|p| Some(p.id) != skip) {
        let (bx0, by0, bx1, by1) = p.bounds();
        let near_x = (x0 - bx0).rem_euclid(width) < bx1 - bx0 + PLAYER_W
            || (bx0 - x0).rem_euclid(width) < PLAYER_W;
        if !near_x || by1 <= y0 || by0 >= y0 + PLAYER_H {
            continue;
        }
        for &(x, y) in &p.footprint {
            let dx = (x - x0).rem_euclid(width);
            let dy = y - y0;
            if dx < PLAYER_W && (0..PLAYER_H).contains(&dy) {
                deepest = deepest.max(depth_in_box(dx, dy));
            }
        }
    }
    deepest.min(255) as u8
}

/// Fix run 15 (E-0090, detector #18): how many rows of the box at (x0, y0) have resting water right against one side
/// and open space right against the other: water the body is holding back like a wall. Open = world air outside
/// every floating body's bounds (WHY the bounds, not just the hull: a ship's rooms are kept dry by the hull and their
/// own flooding rules, so a player in a hull opening with the sea outside isn't what holds the sea back). Resting =
/// not over open space (a drop or a stream falling past isn't held). 0 in the sea (water both sides), on land (air
/// both sides) and beside a wall or a hull.
pub fn water_held_rows(s: &Session, (x0, y0): (i64, i64)) -> u32 {
    let (left, right) = (x0 - 1, x0 + PLAYER_W);
    let width = s.world.size().width_px();
    let near: Vec<(i64, i64, i64, i64)> = (s.server_pieces().values())
        .map(|p| p.bounds())
        .filter(|&(bx0, by0, bx1, by1)| {
            let near_x = (x0 - bx0).rem_euclid(width) < bx1 - bx0 + PLAYER_W + 2
                || (bx0 - x0).rem_euclid(width) < PLAYER_W + 2;
            near_x && by1 > y0 && by0 < y0 + PLAYER_H + 1
        })
        .collect();
    let in_body = |x: i64, y: i64| {
        (near.iter()).any(|&(bx0, by0, bx1, by1)| {
            (x - bx0).rem_euclid(width) < bx1 - bx0 && (by0..by1).contains(&y)
        })
    };
    let water =
        |x: i64, y: i64| s.materials.kind(s.world.get_cell(x, y)) == sa_world::Behaviour::Liquid;
    let open = |x: i64, y: i64| s.world.get_cell(x, y) == 0 && !in_body(x, y);
    let held = |x: i64, y: i64| water(x, y) && !open(x, y + 1);
    (y0..y0 + PLAYER_H)
        .filter(|&y| (held(left, y) && open(right, y)) || (open(left, y) && held(right, y)))
        .count() as u32
}

/// How many pixels in from the box's nearest edge the box pixel (dx, dy) is: 1 on the outer ring.
fn depth_in_box(dx: i64, dy: i64) -> i64 {
    1 + dx.min(PLAYER_W - 1 - dx).min(dy).min(PLAYER_H - 1 - dy)
}

/// Fix run 18 (E-0098): [`piece_depth`] for a player aboard `ship` with their feet at `feet` (the middle of the box's
/// bottom edge, in the ship's own frame: px from the middle of its picture). Every other piece's world pixels are
/// turned into the ship's frame, where the box really is (the game simulates it there, and the physics box turns
/// with the deck), and measured against it: 1 = a pixel's middle just inside the edge, 2 = more than 1 px in, …
///
/// WHY not the upright box [`piece_depth`] uses: on a deck tilted θ the upright box round the same middle sticks out
/// of the real one by up to 11 × sin θ px at its corners (2.7 px at 14°). In E-0098 loose blocks resting against
/// Hearty's side on a 14° deck read 3 px deep, so detector #2 fired, while the real box and the blocks never
/// overlapped (the nearest block pixel's middle stayed 0.4 px outside it on every tick).
fn piece_depth_aboard(s: &Session, ship: &sa_server::Piece, feet: (f64, f64)) -> u8 {
    let width = s.world.size().width_px() as f64;
    let (sin, cos) = ship.pose.angle.sin_cos();
    let h = PLAYER_H as f64;
    // The box's middle in the world, to skip far pieces cheaply.
    let mid = (
        feet.0 * cos + (feet.1 - h / 2.0) * -sin,
        feet.0 * sin + (feet.1 - h / 2.0) * cos,
    );
    let mid = (ship.pose.x + mid.0, ship.pose.y + mid.1);
    let reach = h; // further than any box pixel from its middle
    let mut deepest = 0i64;
    for p in s.server_pieces().values().filter(|p| p.id != ship.id) {
        let (bx0, by0, bx1, by1) = p.bounds();
        let gap_x =
            short_dx(mid.0, (bx0 + bx1) as f64 / 2.0, width).abs() - (bx1 - bx0) as f64 / 2.0;
        if gap_x > reach || by1 as f64 + reach < mid.1 || (by0 as f64) - reach > mid.1 {
            continue;
        }
        for &(x, y) in &p.footprint {
            let px = (x as f64 + 0.5, y as f64 + 0.5);
            deepest = deepest.max(turned_box_depth(px, ship.pose, feet, width));
        }
    }
    deepest.min(255) as u8
}

/// How deep (px rings, 1 = just inside the edge, 0 = outside) world point `px` lies in a player's box aboard a ship at
/// `pose`, the box's feet at `feet` in the ship's own frame (see [`piece_depth_aboard`]); `width` = the planet's.
fn turned_box_depth(px: (f64, f64), pose: sa_server::PieceAt, feet: (f64, f64), width: f64) -> i64 {
    let (sin, cos) = pose.angle.sin_cos();
    let (hw, h) = (PLAYER_W as f64 / 2.0, PLAYER_H as f64);
    // From the ship's middle (short way round the wrap), turned into the ship's axes.
    let dx = short_dx(pose.x, px.0, width);
    let dy = px.1 - pose.y;
    let (u, v) = (dx * cos + dy * sin, -dx * sin + dy * cos);
    let d = (u - (feet.0 - hw))
        .min(feet.0 + hw - u)
        .min(v - (feet.1 - h))
        .min(feet.1 - v);
    if d > 0.0 { d.floor() as i64 + 1 } else { 0 }
}

/// `to` − `from` along a planet `width` px round, the short way (−width/2 to width/2).
fn short_dx(from: f64, to: f64, width: f64) -> f64 {
    let d = (to - from).rem_euclid(width);
    if d > width / 2.0 { d - width } else { d }
}

/// Every ship within [`NEAR_PX`] of the player, with the player's feet in its own frame (see [`ShipFacts`]).
/// `aboard`: the player is aboard a ship (their "up" is the ship's; otherwise the world's, fix run 7). `sink`: how
/// deep the feet must be to be inside a hull (`dev.deck_sink_px`); `world_down`: `dev.keel_world_down` (fix run 19);
/// `last`: these facts a tick ago (empty: none).
fn ship_facts(
    s: &Session,
    (x, y): (f64, f64),
    (on_ground, aboard): (bool, bool),
    width: f64,
    (sink, world_down): (f64, bool),
    last: &[ShipFacts],
) -> Vec<ShipFacts> {
    let feet = (x + PLAYER_W as f64 / 2.0, y + PLAYER_H as f64);
    let pieces = s.server_pieces();
    // Plan G-0045: every walk-aboard body (the ships, and since slice 3 any big body by shape: a raft, a chunk), as
    // the deck detectors (#3, #8) watch them.
    (s.walk_aboard_bodies().into_iter())
        .filter_map(|id| {
            let p = pieces.get(&id)?;
            let pose = sa_server::PieceAt {
                x: p.pose.x,
                y: p.pose.y,
                angle: p.pose.angle,
            };
            let (u, v) = to_local(pose, feet, width);
            let half = (p.bitmap.w as f64 / 2.0, p.bitmap.h as f64 / 2.0);
            if u.hypot(v) > NEAR_PX + half.0.max(half.1) {
                return None;
            }
            let solid = |u: f64, v: f64| {
                let (cx, cy) = ((u + half.0).floor() as i64, (v + half.1).floor() as i64);
                (0..p.bitmap.w).contains(&cx)
                    && (0..p.bitmap.h).contains(&cy)
                    && p.bitmap.cells[(cy * p.bitmap.w + cx) as usize] != 0
            };
            // Fix run 7 (E-0028): "the pixel `sink` px above the feet" is above in the frame the player stands in:
            // the ship's own for a player aboard, the WORLD's for anyone else. WHY: a player standing on the outside
            // of a boat lying tipped on its side had the hull "above" their feet in the ship's frame (it's beside
            // them in the world), so walking along the keel read as being inside the hull.
            let above = if aboard {
                (u, v - sink)
            } else {
                to_local(pose, (feet.0, feet.1 - sink), width)
            };
            // Fix run 19 (E-0101/E-0102): the same for "under the feet" and for the keel (`detectors::keel_gap`): a
            // player on the planet falls along the WORLD's down, which in the ship's frame is turned by its angle. On a
            // ship lying on its side the ship's own down is sideways (walking off its top edge read as falling out
            // through its keel); on an upturned one it's up (standing on the keel read as being below it).
            let tilt = if aboard || !world_down {
                0.0
            } else {
                pose.angle
            };
            let down = tilt.sin_cos(); // the player's down in the ship's frame: (0, 1) when upright
            // Fix run 22: the way from last tick's feet to these, looked at pixel by pixel, `sink` px above them
            // as `above` is. WHY the way and not only its end: at 500 px/s the feet can step right over an 8 px deck.
            let way = last.iter().find(|o| o.id == id).map(|o| o.feet);
            let through_hull = way.is_some_and(|(u0, v0)| {
                let up = (above.0 - u, above.1 - v);
                let steps = (u - u0).hypot(v - v0).ceil().max(1.0) as i64;
                (0..=steps).any(|k| {
                    let t = k as f64 / steps as f64;
                    solid(u0 + (u - u0) * t + up.0, v0 + (v - v0) * t + up.1)
                })
            });
            Some(ShipFacts {
                id,
                feet: (u, v),
                half,
                feet_in_hull: solid(above.0, above.1),
                on_deck: on_ground && solid(u + 0.5 * down.0, v + 0.5 * down.1),
                tilt,
                through_hull,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_net::{DebugCmd, PlayerInput};
    use std::path::PathBuf;

    /// M3 run 6b: a `Load` winds the tick back. The deck got wet after the save and dried after the load, so the
    /// "dry again" note's tick is earlier than "wet since": this subtracted below zero and panicked in a debug build
    /// (save-load-harbour, after fix run 10a). A hang counted from before the load starts again too.
    #[test]
    fn a_load_winding_the_tick_back_does_not_panic_the_log() {
        let mut log = FlightLog::new(FlightLogSettings::default());
        log.deck_water_events(5, 1000);
        log.deck_water_events(0, 500);
        assert!(
            log.events()
                .iter()
                .any(|e| e.what.contains("dry again (wet for 0.0 s)")),
            "{:?}",
            log.events()
        );
        let set = FlightLogSettings::default();
        let (st, line) = hang_step(Some((1000, false)), 99.0, false, 500, &set);
        assert_eq!((st, line), (Some((500, false)), None));
    }

    /// M3 run 6b: a ship hanging at least `ship_hang_pct` under water without sinking is noted once after
    /// `ship_hang_ticks`; sinking, or rising above the line, clears it (and a later hang is noted again).
    #[test]
    fn a_ship_hanging_almost_under_is_noted_once() {
        let set = FlightLogSettings::default(); // 95%, 600 ticks
        let mut state = None;
        let mut notes = Vec::new();
        for tick in 0..1300 {
            let (st, line) = hang_step(state, 99.5, false, tick, &set);
            state = st;
            notes.extend(line);
        }
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(
            notes[0].contains("99.5% under water for 10 s but not sunk"),
            "{notes:?}"
        );
        assert_eq!(
            hang_step(state, 99.5, true, 1300, &set),
            (None, None),
            "sunk: not hanging"
        );
        assert_eq!(
            hang_step(state, 80.0, false, 1300, &set),
            (None, None),
            "back up"
        );
        let (st, line) = hang_step(None, 96.0, false, 2000, &set);
        assert_eq!(
            (st, line),
            (Some((2000, false)), None),
            "a new hang starts counting again"
        );
    }

    /// Fix run 11 (D): a boat rocking across the sunk line every 3 ticks (E-0072's log) makes no lines; a change
    /// that holds `ship_log_hold_ticks` (30) makes one, at the tick it has held. 0 = every change, as before.
    #[test]
    fn a_ship_rocking_across_the_sunk_line_is_told_once() {
        let mut st = None;
        let mut lines = Vec::new();
        for tick in 0..120u64 {
            let sunk = (tick / 3) % 2 == 1; // flips every 3 ticks
            let (s, line) = sunk_step(st, sunk, tick, 30);
            st = Some(s);
            lines.extend(line);
        }
        assert!(lines.is_empty(), "rocking: {lines:?}");
        let mut told = Vec::new();
        for tick in 120..200u64 {
            let (s, line) = sunk_step(st, true, tick, 30);
            st = Some(s);
            told.extend(line.map(|l| (tick, l)));
        }
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].1, "told sunk");
        assert!(told[0].0 <= 150, "{told:?}");
        // hold 0: every change at once
        let (s, _) = sunk_step(None, false, 0, 0);
        assert_eq!(sunk_step(Some(s), true, 1, 0).1, Some(true));
    }

    /// Fix run 11 (D): decks flickering wet/dry every few ticks make one "wet" line and no "dry again" until they
    /// have stayed dry `ship_log_hold_ticks`; the "wet for" time ends where they went dry.
    #[test]
    fn decks_flickering_wet_and_dry_are_one_spell() {
        let mut log = FlightLog::new(FlightLogSettings::default());
        for tick in 0..120u64 {
            log.deck_water_events(if (tick / 2) % 2 == 0 { 3 } else { 0 }, tick);
        }
        for tick in 120..200u64 {
            log.deck_water_events(0, tick);
        }
        let lines: Vec<&str> = log.events().iter().map(|e| e.what.as_str()).collect();
        let wet = lines
            .iter()
            .filter(|l| l.contains("water on a floating"))
            .count();
        let dry: Vec<_> = lines.iter().filter(|l| l.contains("dry again")).collect();
        assert_eq!((wet, dry.len()), (1, 1), "{lines:?}");
        assert!(dry[0].contains("wet for 2.0 s"), "{dry:?}");
    }

    /// Fix run 7 (E-0033, E-0030): a piece leaving as driftmail past the lost-above line, and E finding no room to
    /// get out, are each said in the gameplay log (so a report shows where debris went, and why you stayed in).
    #[test]
    fn driftmail_and_a_refused_exit_are_in_the_log() {
        let was = Counters::default();
        let now = Counters {
            driftmail: [2, 340],
            ship: [0, 0, 1, 0, 0, 0],
            ..Counters::default()
        };
        let said = counter_changes(&was, &now);
        assert!(
            said.iter()
                .any(|l| l
                    == "2 piece(s) (340 px) flew past the lost-above line and left as driftmail"),
            "{said:?}"
        );
        assert!(
            said.iter()
                .any(|l| l.contains("no room to get out near the seat")),
            "{said:?}"
        );
        assert!(
            counter_changes(&now, &now).is_empty(),
            "nothing new: nothing said"
        );
    }

    /// Run 5b (E-0016): the log keeps where the server's ticks went: every world row names its slowest tick's parts,
    /// and the report's "server ticks" line sums up the last ticks (biggest parts first).
    #[test]
    fn the_log_says_where_the_ticks_went() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let (mut s, _) = Session::start(dir, "sea");
        let mut log = FlightLog::new(FlightLogSettings::default());
        assert_eq!(log.tick_cost_line(), None, "nothing timed yet");
        for _ in 0..60 {
            s.step(PlayerInput::default());
            let f = facts(&s);
            log.observe(&s, &f, None);
        }
        let line = log.tick_cost_line().expect("a line after 60 ticks");
        assert!(line.starts_with("server ticks (last 1 s): p50 "), "{line}");
        assert!(line.contains(" ms; the worst: "), "{line}");
        let rows: Vec<&WorldRow> = log.world.iter().collect();
        assert!(
            !rows.is_empty() && rows.iter().all(|r| r.tick_cost.contains(" ms: ")),
            "{rows:?}"
        );
    }

    /// Gravity everywhere (S0): every world row says the gravity at the player, and an F5 gravity change is one event
    /// with from and to (the first tick only remembers it; no change, no event).
    #[test]
    fn the_log_says_the_gravity_and_when_it_changes() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let (mut s, _) = Session::start(dir, "sea");
        let mut log = FlightLog::new(FlightLogSettings::default());
        for t in 0..60u64 {
            if t == 30 {
                s.debug(DebugCmd::Gravity(0.16));
            }
            s.step(PlayerInput::default());
            let f = facts(&s);
            log.observe(&s, &f, None);
        }
        let said: Vec<&str> = (log.events().iter())
            .map(|e| e.what.as_str())
            .filter(|e| e.starts_with("gravity changed"))
            .collect();
        assert_eq!(said, ["gravity changed: 1 g (Earth) → 0.16 g (Moon)"]);
        let gs: Vec<f64> = log.world.iter().map(|r| r.g).collect();
        assert_eq!((gs.first(), gs.last()), (Some(&1.0), Some(&0.16)), "{gs:?}");
    }

    /// Fix run 22: what the feet came through, on a real hull. Ship-pad's ship: a fall from above it to under
    /// its keel in ONE tick is through the hull, though both ends of the way are clear of it; the same drop 10 px
    /// beside it, and a tick with no tick before it, are not.
    #[test]
    fn a_fall_in_one_tick_is_through_the_hull_and_one_beside_it_isnt() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let (mut s, _) = Session::start(dir, "ship-pad");
        s.debug(DebugCmd::BreakOffAtLoad(false));
        s.step(PlayerInput::default());
        let id = s.walk_aboard_bodies()[0];
        let p = &s.server_pieces()[&id];
        let (pose, half) = (p.pose, (p.bitmap.w as f64 / 2.0, p.bitmap.h as f64 / 2.0));
        let width = s.world.size().width_px() as f64;
        // The box's corner that puts the feet at (u, v) of the ship, which stands upright on its pad.
        let at = |u: f64, v: f64| {
            let feet = (pose.x + u, pose.y + v);
            (feet.0 - PLAYER_W as f64 / 2.0, feet.1 - PLAYER_H as f64)
        };
        let facts_at = |spot, last: &[ShipFacts]| {
            let all = ship_facts(&s, spot, (false, false), width, (2.0, true), last);
            all.into_iter().find(|f| f.id == id).unwrap()
        };
        let drop = |u: f64| {
            let above = facts_at(at(u, -half.1 - 4.0), &[]);
            assert!(!above.through_hull, "no tick before it");
            facts_at(at(u, half.1 + 4.0), &[above])
        };
        let through = drop(0.0);
        assert!(through.through_hull && !through.feet_in_hull, "{through:?}");
        assert!(!drop(half.0 + 10.0).through_hull, "beside it");
    }

    /// Walk to the ship pad's ship, get in, thrust: the log keeps only its seconds, names the boarding and the
    /// landing as events, sees the ship and its crate nearby, and the detectors see the ship in its own frame.
    #[test]
    fn the_log_follows_a_flight_and_keeps_its_length() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let (mut s, _) = Session::start(dir, "ship-pad");
        s.debug(DebugCmd::BreakOffAtLoad(false));
        let mut log = FlightLog::new(FlightLogSettings {
            seconds: 2,
            events: 50,
            ..Default::default()
        });
        let mut saw_ship_near = false;
        for t in 0..400u64 {
            let input = PlayerInput {
                move_x: (30..90).contains(&t) as i8,
                interact: t == 92,
                thrust: (100..160).contains(&t),
                ..Default::default()
            };
            s.step(input);
            let f = facts(&s);
            saw_ship_near |= f.ships.iter().any(|sh| sh.half.0 > 0.0);
            log.observe(&s, &f, None);
        }
        assert_eq!(log.ticks().len(), 120, "2 seconds of ticks");
        let events: Vec<&str> = log.events().iter().map(|e| e.what.as_str()).collect();
        assert!(
            events.iter().any(|e| e.starts_with("got into a ship")),
            "{events:?}"
        );
        assert!(
            events.iter().any(|e| e.starts_with("landed at")),
            "{events:?}"
        );
        assert!(saw_ship_near);
        let text = log.to_ron();
        assert!(
            text.contains("kind: \"ship\"") && text.contains("kind: \"crate\""),
            "pieces near: {}",
            &text[..200.min(text.len())]
        );
    }

    /// Fix run 18 (E-0098, fail-first for the measure): a deck tilted 14° (0.25 rad, as in the report) and an 8 × 8
    /// block lying on it right against the aboard player's side, turned with the deck. Its world pixels (the server's
    /// rule: a pixel counts if its middle lands in the block) never reach more than 1 ring into the box as the game
    /// has it (turned), so detector #2's `push_out_px` (2) isn't passed; the old upright box round the same middle
    /// reads it 3 deep (the report's number), a false "inside a piece".
    #[test]
    fn a_block_against_you_on_a_tilted_deck_isnt_inside_your_turned_box() {
        let angle = 0.25f64;
        let ship = sa_server::PieceAt {
            x: 500.0,
            y: 300.0,
            angle,
        };
        let feet = (60.0, -4.0); // the box spans u 55..65, v -26..-4 in the ship's frame
        let width = 4096.0;
        let (sin, cos) = angle.sin_cos();
        let to_world =
            |(u, v): (f64, f64)| (ship.x + u * cos - v * sin, ship.y + u * sin + v * cos);
        // The block's middle in the ship's frame: 4 px left of the box's left edge and 16 px up the box (on top of
        // the pile of blocks beside you, as in the report). Up there the upright box's corner sticks out of the real
        // one most; down beside your feet it's the other way round (the turned box reaches further out).
        let (bu, bv) = (feet.0 - 5.0 - 4.0, feet.1 - 16.0);
        let block_world = to_world((bu, bv));
        let footprint: Vec<(i64, i64)> = (400..600i64)
            .flat_map(|x| (250..350i64).map(move |y| (x, y)))
            .filter(|&(x, y)| {
                let (dx, dy) = (
                    x as f64 + 0.5 - block_world.0,
                    y as f64 + 0.5 - block_world.1,
                );
                let (u, v) = (dx * cos + dy * sin, -dx * sin + dy * cos); // into the block (turned like the deck)
                u.abs() < 4.0 && v.abs() < 4.0
            })
            .collect();
        assert_eq!(footprint.len(), 64, "an 8 × 8 block");
        let turned = (footprint.iter())
            .map(|&(x, y)| turned_box_depth((x as f64 + 0.5, y as f64 + 0.5), ship, feet, width))
            .max()
            .unwrap();
        // The old measure: an upright box round the same middle (`aboard.rs` `world_box_corner`).
        let mid = to_world((feet.0, feet.1 - PLAYER_H as f64 / 2.0));
        let (x0, y0) = (
            (mid.0 - PLAYER_W as f64 / 2.0).floor() as i64,
            (mid.1 - PLAYER_H as f64 / 2.0).floor() as i64,
        );
        let upright = (footprint.iter())
            .filter(|&&(x, y)| {
                (0..PLAYER_W).contains(&(x - x0)) && (0..PLAYER_H).contains(&(y - y0))
            })
            .map(|&(x, y)| depth_in_box(x - x0, y - y0))
            .max()
            .unwrap_or(0);
        assert!(turned <= 1, "turned box: {turned} deep (touching at most)");
        assert!(
            upright > 2,
            "the old upright box: {upright} deep (E-0098's 3)"
        );
        // And a block really 3 px inside the turned box still counts (detector #2 keeps seeing real overlaps).
        let deep = (footprint.iter())
            .map(|&(x, y)| {
                let (x, y) = (x as f64 + 0.5 + 3.0 * cos, y as f64 + 0.5 + 3.0 * sin);
                turned_box_depth((x, y), ship, feet, width)
            })
            .max()
            .unwrap();
        assert!(deep >= 3, "a block 3 px into the box: {deep} deep");
    }
}
