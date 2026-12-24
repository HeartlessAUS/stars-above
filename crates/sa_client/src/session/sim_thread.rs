//! # The simulation thread: the world ticks beside the drawing (plan G-0037, step 1 of idea I-0153)
//!
//! **Why.** A window on a 144 Hz screen has 6.9 ms per frame. A busy world tick (the sea levelling, ships flooding)
//! can take 5-11 ms. With the tick and the drawing on ONE thread, the frame that runs the tick is late, and you see a
//! judder (issues E-0014, E-0016). With the tick on its own thread, the window keeps drawing while the tick runs.
//!
//! **What stays exactly the same.** The server still runs every tick in one fixed order with the same messages, so
//! the world is identical (the tests in this file and `sa_harness`'s `sim_thread` test check that). The harness, the
//! headless replays and hosting keep the server on the calling thread ("plain mode"), so every fingerprint is
//! unchanged.
//!
//! ```text
//!  window thread (144 Hz)                         simulation thread ("sim", 60 Hz)
//!  Session::update ── due tick? ──► Job::Tick(msgs) ──► server.handle(msgs); server.tick()
//!                                                       ServerView::of(server)   (the numbers the window reads)
//!  apply finished ticks ◄──────────── TickDone(msgs, view, µs) ◄─┘
//!  (one tick behind the newest asked for, so drawing blends smoothly)
//!  rare explicit things (save, load, hosting) ──► Job::Home: the server comes back to the window thread
//!  debug/harness reads (fingerprint, full scan) ──► Job::Ask: answered between ticks (the window waits)
//! ```
//!
//! **Reading the server.** [`ServerRead`] is everything the session reads from a server each frame or each tick. Two
//! things implement it: the real [`Server`] (plain mode: read it directly, as before) and [`ServerView`] (thread mode:
//! a copy of those numbers made on the simulation thread right after each tick). Reads that are too big to copy every
//! tick (every pixel's fingerprint, the support map) are asked for instead ([`SimThread::ask`]): they wait for the
//! tick that is running, which is fine for a test or a debug panel but never happens in a normal frame.
//!
//! **A crash on the simulation thread** still writes a crash report: Rust's panic hook is the same for every thread
//! (the window's `report_crash.rs` installs it). The window then sees the thread is gone (its channels close) and
//! stops with the thread's own panic message instead of waiting for ever ([`SimThread::lost`]).
//!
//! No `unsafe`, no new crates: `std::thread` and `std::sync::mpsc` only.

use sa_net::{ClientMsg, PlayerId, PlayerState, ServerMsg};
use sa_server::space::{DriftmailOut, Lap, SpaceStats};
use sa_server::wind::WindSeen; // Spike 1 M4
use sa_server::{
    AboardStats, ClientNetStats, ConservationReport, CrumbleStats, FloatInfo, FloatingStats,
    FloodStats, ParticleStats, Piece, PlayerView, RoomFlow, Server, Ship, ShipDigStats, ShipStats,
    SimStats, SupportStats, TickCost, Tuning, WaterStats,
};
use std::collections::BTreeMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::Instant;

/// The simulation thread's stack (bytes). WHY 8 MB: the window's main thread asks for 8 MB too
/// (`apps/mq_client/build.rs`); a tick must never run out of stack just because it moved threads.
const SIM_STACK_BYTES: usize = 8 * 1024 * 1024;

/// Everything the session reads from a server each frame or each tick (see the file header). Implemented by the
/// real [`Server`] and by its per-tick copy, [`ServerView`]. The methods mean exactly what `Server`'s do.
pub(crate) trait ServerRead {
    fn tick_count(&self) -> u64;
    fn tuning(&self) -> &Tuning;
    fn sim_stats(&self) -> SimStats;
    fn support_stats(&self) -> SupportStats;
    fn active_chunks(&self) -> Vec<(i64, i64)>;
    fn crumble_stats(&self) -> CrumbleStats;
    fn water_stats(&self) -> WaterStats;
    fn tick_cost(&self) -> TickCost;
    fn net_us(&self) -> u64;
    fn particle_stats(&self) -> ParticleStats;
    /// How many particles are flying now.
    fn particle_count(&self) -> usize;
    fn pieces(&self) -> &BTreeMap<u32, Piece>;
    fn permanent_pieces(&self) -> usize;
    /// HS-0: how many blocks of the ground players placed (F3).
    fn placed_blocks(&self) -> usize;
    fn ships(&self) -> Vec<Ship>;
    fn crates(&self) -> Vec<u32>;
    fn loose_pieces(&self) -> &[u32];
    fn float_info(&self, id: u32) -> Option<FloatInfo>;
    fn floating_stats(&self) -> FloatingStats;
    fn room_water(&self, id: u32) -> Vec<u32>;
    fn room_water_down(&self, id: u32) -> Option<(f64, (i32, i32))>;
    fn room_water_picture(&self, id: u32) -> Option<(i64, i64, Vec<bool>)>;
    /// Fix run 17: the room pixels loose bodies cover in ship `id` (picture-index runs; empty: none).
    fn room_covered_runs(&self, id: u32) -> Vec<(u32, u16)>;
    /// Which pixels of ship `id`'s picture are in a room: (w, h, in a room per pixel). None: not a ship.
    fn ship_room_mask(&self, id: u32) -> Option<(i64, i64, Vec<bool>)>;
    /// Background walls (G-0039): how many of ship `id`'s back-wall pixels are mined (redraws its picture).
    fn ship_back_hole_count(&self, id: u32) -> usize;
    /// Background walls (G-0039): back-wall pixels mined and built in the world, and ships' back-wall pixels mined,
    /// since the start (F3, the gameplay log).
    fn background_totals(&self) -> (u64, u64, u64);
    /// Background walls part B (G-0039): the mining crumbs' numbers (dropped, collected, flying in, the search's cost).
    fn crumb_stats(&self) -> sa_server::CrumbStats;
    /// Background walls part B: player `id`'s collected tally (empty if they have collected nothing).
    fn collected_of(&self, id: PlayerId) -> sa_net::Tally;
    fn room_flows(&self, id: u32) -> Vec<RoomFlow>;
    fn flood_stats(&self) -> FloodStats;
    fn ship_dig_stats(&self) -> ShipDigStats;
    fn ship_sunk(&self, id: u32) -> Option<bool>;
    fn water_balance(&self) -> i64;
    fn ship_stats(&self) -> ShipStats;
    fn riding(&self, id: PlayerId) -> Option<u32>;
    fn piece_ccd(&self, id: u32) -> bool;
    fn laps(&self) -> &[Lap];
    fn flown_ship(&self) -> Option<u32>;
    fn space_stats(&self) -> SpaceStats;
    fn ship_heat(&self, id: u32) -> f64;
    fn sky_chunk_count(&self) -> usize;
    fn orbiting_pieces(&self) -> usize;
    fn support_band_rows(&self) -> i64;
    fn sky_awake_count(&self) -> usize;
    fn aboard_stats(&self) -> AboardStats;
    fn player_view(&self, id: PlayerId) -> Option<PlayerView>;
    fn players(&self) -> Vec<PlayerState>;
    fn client_ids(&self) -> Vec<PlayerId>;
    fn client_stats(&self, id: PlayerId) -> Option<ClientNetStats>;
    fn piece_outlines(&self) -> Vec<[(f64, f64); 4]>;
    fn physics_seam_col(&self) -> Option<i64>;
    fn conservation(&self) -> ConservationReport;
    fn material_totals(&self) -> [u64; 64];
    fn driftmail(&self) -> Option<&DriftmailOut>;
    fn player_boxes(&self) -> usize;
    /// The recorder's check hash after the last tick (`recorder.rs` `check_hash`).
    fn check_hash(&self) -> u32;
    /// Plan G-0045: every body with rooms, in id order (`crumble/caps.rs` decides; slice 1: the ships).
    fn bodies_with_rooms(&self) -> Vec<u32>;
    /// Plan G-0045: every body walked aboard in its own frame, in id order (the ships; slice 3: any big body).
    fn walk_aboard_bodies(&self) -> Vec<u32>;
    /// Room cargo (plan G-0056): its numbers, body `id`'s cargo (None: none), and grains off room pixels now.
    fn cargo_stats(&self) -> sa_server::CargoStats;
    fn body_cargo(&self, id: u32) -> Option<sa_server::BodyCargo>;
    fn cargo_misplaced(&self) -> u32;
    /// Room cargo: a number that changes whenever body `id`'s grains move (0: no cargo; the picture's redraw key).
    fn cargo_version(&self, id: u32) -> u64;
    /// Spike 1 M4: the wind at player `id` (their seat, if riding) and the weather (None: no such player).
    fn wind_of_player(&self, id: PlayerId) -> Option<WindSeen>;
    /// Spike 1 M4: the world's own clock, which wind and weather go by.
    fn world_time(&self) -> u64;
}

/// Plain mode: read the server itself. Each method just calls `Server`'s own method of the same name.
impl ServerRead for Server {
    fn tick_count(&self) -> u64 {
        Server::tick_count(self)
    }
    fn tuning(&self) -> &Tuning {
        &self.tuning
    }
    fn sim_stats(&self) -> SimStats {
        Server::sim_stats(self)
    }
    fn support_stats(&self) -> SupportStats {
        Server::support_stats(self)
    }
    fn active_chunks(&self) -> Vec<(i64, i64)> {
        Server::active_chunks(self)
    }
    fn crumble_stats(&self) -> CrumbleStats {
        Server::crumble_stats(self)
    }
    fn water_stats(&self) -> WaterStats {
        Server::water_stats(self)
    }
    fn tick_cost(&self) -> TickCost {
        Server::tick_cost(self)
    }
    fn net_us(&self) -> u64 {
        Server::net_us(self)
    }
    fn particle_stats(&self) -> ParticleStats {
        Server::particle_stats(self)
    }
    fn particle_count(&self) -> usize {
        self.particles().len()
    }
    fn pieces(&self) -> &BTreeMap<u32, Piece> {
        Server::pieces(self)
    }
    fn permanent_pieces(&self) -> usize {
        Server::permanent_pieces(self)
    }
    fn placed_blocks(&self) -> usize {
        Server::placed_blocks(self)
    }
    fn ships(&self) -> Vec<Ship> {
        Server::ships(self)
    }
    fn crates(&self) -> Vec<u32> {
        Server::crates(self)
    }
    fn loose_pieces(&self) -> &[u32] {
        Server::loose_pieces(self)
    }
    fn float_info(&self, id: u32) -> Option<FloatInfo> {
        Server::float_info(self, id)
    }
    fn floating_stats(&self) -> FloatingStats {
        Server::floating_stats(self)
    }
    fn room_water(&self, id: u32) -> Vec<u32> {
        Server::room_water(self, id)
    }
    fn room_water_down(&self, id: u32) -> Option<(f64, (i32, i32))> {
        Server::room_water_down(self, id)
    }
    fn room_water_picture(&self, id: u32) -> Option<(i64, i64, Vec<bool>)> {
        Server::room_water_picture(self, id)
    }
    fn room_covered_runs(&self, id: u32) -> Vec<(u32, u16)> {
        Server::room_covered_runs(self, id)
    }
    fn ship_room_mask(&self, id: u32) -> Option<(i64, i64, Vec<bool>)> {
        let rooms = self.ship_rooms(id)?;
        let (w, h) = rooms.size();
        let mut mask: Vec<bool> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| rooms.room_at(x, y) > 0)
            .collect();
        // Background walls (G-0039): a mined back-wall pixel isn't backdrop: the world behind shows through.
        for (x, y) in Server::ship_back_holes(self, id) {
            if (0..w).contains(&x) && (0..h).contains(&y) {
                mask[(y * w + x) as usize] = false;
            }
        }
        Some((w, h, mask))
    }
    fn ship_back_hole_count(&self, id: u32) -> usize {
        Server::ship_back_holes(self, id).len()
    }
    fn background_totals(&self) -> (u64, u64, u64) {
        let (mined, built) = Server::back_totals(self);
        (mined, built, Server::ship_back_mined(self))
    }
    fn crumb_stats(&self) -> sa_server::CrumbStats {
        Server::crumb_stats(self)
    }
    fn collected_of(&self, id: PlayerId) -> sa_net::Tally {
        Server::collected_of(self, id)
    }
    fn room_flows(&self, id: u32) -> Vec<RoomFlow> {
        Server::room_flows(self, id)
    }
    fn flood_stats(&self) -> FloodStats {
        Server::flood_stats(self)
    }
    fn ship_dig_stats(&self) -> ShipDigStats {
        Server::ship_dig_stats(self)
    }
    fn ship_sunk(&self, id: u32) -> Option<bool> {
        Server::ship_sunk(self, id)
    }
    fn water_balance(&self) -> i64 {
        Server::water_balance(self)
    }
    fn ship_stats(&self) -> ShipStats {
        Server::ship_stats(self)
    }
    fn riding(&self, id: PlayerId) -> Option<u32> {
        Server::riding(self, id)
    }
    fn piece_ccd(&self, id: u32) -> bool {
        Server::piece_ccd(self, id)
    }
    fn laps(&self) -> &[Lap] {
        Server::laps(self)
    }
    fn flown_ship(&self) -> Option<u32> {
        Server::flown_ship(self)
    }
    fn space_stats(&self) -> SpaceStats {
        Server::space_stats(self)
    }
    fn ship_heat(&self, id: u32) -> f64 {
        Server::ship_heat(self, id)
    }
    fn sky_chunk_count(&self) -> usize {
        Server::sky_chunk_count(self)
    }
    fn orbiting_pieces(&self) -> usize {
        Server::orbiting_pieces(self)
    }
    fn support_band_rows(&self) -> i64 {
        Server::support_band_rows(self)
    }
    fn sky_awake_count(&self) -> usize {
        Server::sky_awake_count(self)
    }
    fn aboard_stats(&self) -> AboardStats {
        Server::aboard_stats(self)
    }
    fn player_view(&self, id: PlayerId) -> Option<PlayerView> {
        Server::player_view(self, id)
    }
    fn players(&self) -> Vec<PlayerState> {
        Server::players(self)
    }
    fn client_ids(&self) -> Vec<PlayerId> {
        Server::client_ids(self)
    }
    fn client_stats(&self, id: PlayerId) -> Option<ClientNetStats> {
        Server::client_stats(self, id)
    }
    fn piece_outlines(&self) -> Vec<[(f64, f64); 4]> {
        Server::piece_outlines(self)
    }
    fn physics_seam_col(&self) -> Option<i64> {
        Server::physics_seam_col(self)
    }
    fn conservation(&self) -> ConservationReport {
        Server::conservation(self)
    }
    fn material_totals(&self) -> [u64; 64] {
        Server::material_totals(self)
    }
    fn driftmail(&self) -> Option<&DriftmailOut> {
        Server::driftmail(self)
    }
    fn player_boxes(&self) -> usize {
        Server::player_boxes(self)
    }
    fn check_hash(&self) -> u32 {
        crate::recorder::check_hash(self)
    }
    fn bodies_with_rooms(&self) -> Vec<u32> {
        Server::bodies_with_rooms(self)
    }
    fn walk_aboard_bodies(&self) -> Vec<u32> {
        Server::walk_aboard_bodies(self)
    }
    fn cargo_stats(&self) -> sa_server::CargoStats {
        Server::cargo_stats(self)
    }
    fn body_cargo(&self, id: u32) -> Option<sa_server::BodyCargo> {
        Server::body_cargo(self, id)
    }
    fn cargo_misplaced(&self) -> u32 {
        Server::cargo_misplaced(self)
    }
    fn cargo_version(&self, id: u32) -> u64 {
        Server::cargo_version(self, id)
    }
    fn wind_of_player(&self, id: PlayerId) -> Option<WindSeen> {
        Server::wind_of_player(self, id)
    }
    fn world_time(&self) -> u64 {
        Server::world_time(self)
    }
}

/// A ship's numbers that are read by ship id (see [`ServerView`]).
#[derive(Clone, Debug, Default)]
pub(crate) struct ShipView {
    room_water: Vec<u32>,
    room_water_down: Option<(f64, (i32, i32))>,
    room_water_picture: Option<(i64, i64, Vec<bool>)>,
    /// Fix run 17: the room pixels loose bodies cover (picture-index runs), for the room water's redraw key.
    room_covered: Vec<(u32, u16)>,
    room_mask: Option<(i64, i64, Vec<bool>)>,
    room_flows: Vec<RoomFlow>,
    sunk: Option<bool>,
    heat: f64,
    /// Background walls (G-0039): mined back-wall pixels.
    back_holes: usize,
    /// Room cargo (plan G-0056): the body's cargo (None: none).
    cargo: Option<sa_server::BodyCargo>,
}

/// A player's numbers that are read by player id (see [`ServerView`]).
#[derive(Clone, Debug, Default)]
pub(crate) struct PlayerExtra {
    riding: Option<u32>,
    view: Option<PlayerView>,
    /// Spike 1 M4: the wind there.
    wind: Option<WindSeen>,
}

/// A copy of everything [`ServerRead`] answers, made on the simulation thread right after a tick (thread mode). The
/// window reads this instead of the server, which is busy with the next tick. Numbers asked for by id (a ship's room
/// water, a piece's floating info) are kept for every ship, piece and player the server has.
#[derive(Clone, Debug)]
pub(crate) struct ServerView {
    tick_count: u64,
    world_time: u64, // Spike 1 M4
    tuning: Tuning,
    sim_stats: SimStats,
    support_stats: SupportStats,
    active_chunks: Vec<(i64, i64)>,
    crumble_stats: CrumbleStats,
    water_stats: WaterStats,
    tick_cost: TickCost,
    net_us: u64,
    particle_stats: ParticleStats,
    particle_count: usize,
    pieces: BTreeMap<u32, Piece>,
    permanent_pieces: usize,
    placed_blocks: usize,
    ships: Vec<Ship>,
    crates: Vec<u32>,
    loose_pieces: Vec<u32>,
    float_info: BTreeMap<u32, FloatInfo>,
    piece_ccd: BTreeMap<u32, bool>,
    floating_stats: FloatingStats,
    by_ship: BTreeMap<u32, ShipView>,
    flood_stats: FloodStats,
    ship_dig_stats: ShipDigStats,
    water_balance: i64,
    ship_stats: ShipStats,
    laps: Vec<Lap>,
    flown_ship: Option<u32>,
    space_stats: SpaceStats,
    sky_chunk_count: usize,
    orbiting_pieces: usize,
    support_band_rows: i64,
    sky_awake_count: usize,
    aboard_stats: AboardStats,
    players: Vec<PlayerState>,
    by_player: BTreeMap<PlayerId, PlayerExtra>,
    client_ids: Vec<PlayerId>,
    client_stats: BTreeMap<PlayerId, ClientNetStats>,
    piece_outlines: Vec<[(f64, f64); 4]>,
    physics_seam_col: Option<i64>,
    conservation: ConservationReport,
    material_totals: [u64; 64],
    driftmail: Option<DriftmailOut>,
    player_boxes: usize,
    check_hash: u32,
    /// Background walls (G-0039): see `ServerRead::background_totals`.
    background_totals: (u64, u64, u64),
    /// Background walls part B (G-0039): see `ServerRead::crumb_stats` and `collected_of` (every player's tally).
    crumb_stats: sa_server::CrumbStats,
    collected: BTreeMap<PlayerId, sa_net::Tally>,
    /// Plan G-0045: see `ServerRead::bodies_with_rooms` and `walk_aboard_bodies`.
    bodies_with_rooms: Vec<u32>,
    walk_aboard_bodies: Vec<u32>,
    /// Room cargo (plan G-0056): see `ServerRead::cargo_stats` and `cargo_misplaced` (each body's in `by_ship`).
    cargo_stats: sa_server::CargoStats,
    cargo_misplaced: u32,
}

impl ServerView {
    /// Copy what the window reads from `s` (on the simulation thread, after each tick).
    pub(crate) fn of(s: &Server) -> ServerView {
        let ships = Server::ships(s);
        let bodies_with_rooms = Server::bodies_with_rooms(s);
        // Plan G-0045: every ship's and every roomed body's numbers (slice 1: the same ids).
        let by_ship = (ships.iter().map(|sh| sh.id))
            .chain(bodies_with_rooms.iter().copied())
            .map(|id| (id, ship_view(s, id)))
            .collect();
        let pieces = Server::pieces(s).clone();
        let float_info = (pieces.keys())
            .filter_map(|&id| Server::float_info(s, id).map(|f| (id, f)))
            .collect();
        let piece_ccd = (pieces.keys())
            .map(|&id| (id, Server::piece_ccd(s, id)))
            .collect();
        let players = Server::players(s);
        let by_player = (players.iter())
            .map(|p| {
                let extra = PlayerExtra {
                    riding: Server::riding(s, p.id),
                    view: Server::player_view(s, p.id),
                    wind: Server::wind_of_player(s, p.id),
                };
                (p.id, extra)
            })
            .collect();
        let client_ids = Server::client_ids(s);
        let client_stats = (client_ids.iter())
            .filter_map(|&id| Server::client_stats(s, id).map(|c| (id, c)))
            .collect();
        ServerView {
            tick_count: Server::tick_count(s),
            world_time: Server::world_time(s),
            tuning: s.tuning,
            sim_stats: Server::sim_stats(s),
            support_stats: Server::support_stats(s),
            active_chunks: Server::active_chunks(s),
            crumble_stats: Server::crumble_stats(s),
            water_stats: Server::water_stats(s),
            tick_cost: Server::tick_cost(s),
            net_us: Server::net_us(s),
            particle_stats: Server::particle_stats(s),
            particle_count: s.particles().len(),
            pieces,
            permanent_pieces: Server::permanent_pieces(s),
            placed_blocks: Server::placed_blocks(s),
            ships,
            crates: Server::crates(s),
            loose_pieces: Server::loose_pieces(s).to_vec(),
            float_info,
            piece_ccd,
            floating_stats: Server::floating_stats(s),
            by_ship,
            flood_stats: Server::flood_stats(s),
            ship_dig_stats: Server::ship_dig_stats(s),
            water_balance: Server::water_balance(s),
            ship_stats: Server::ship_stats(s),
            laps: Server::laps(s).to_vec(),
            flown_ship: Server::flown_ship(s),
            space_stats: Server::space_stats(s),
            sky_chunk_count: Server::sky_chunk_count(s),
            orbiting_pieces: Server::orbiting_pieces(s),
            support_band_rows: Server::support_band_rows(s),
            sky_awake_count: Server::sky_awake_count(s),
            aboard_stats: Server::aboard_stats(s),
            players,
            by_player,
            client_ids,
            client_stats,
            piece_outlines: Server::piece_outlines(s),
            physics_seam_col: Server::physics_seam_col(s),
            conservation: Server::conservation(s),
            material_totals: Server::material_totals(s),
            driftmail: Server::driftmail(s).cloned(),
            player_boxes: Server::player_boxes(s),
            check_hash: crate::recorder::check_hash(s),
            background_totals: <Server as ServerRead>::background_totals(s), // background walls (G-0039)
            crumb_stats: Server::crumb_stats(s), // part B: mining crumbs
            collected: Server::collected_tallies(s),
            bodies_with_rooms,
            walk_aboard_bodies: Server::walk_aboard_bodies(s),
            cargo_stats: Server::cargo_stats(s),
            cargo_misplaced: Server::cargo_misplaced(s),
        }
    }
}

/// One ship's numbers for [`ServerView`].
fn ship_view(s: &Server, id: u32) -> ShipView {
    ShipView {
        room_water: Server::room_water(s, id),
        room_water_down: Server::room_water_down(s, id),
        room_water_picture: Server::room_water_picture(s, id),
        room_covered: Server::room_covered_runs(s, id),
        room_mask: <Server as ServerRead>::ship_room_mask(s, id),
        room_flows: Server::room_flows(s, id),
        sunk: Server::ship_sunk(s, id),
        heat: Server::ship_heat(s, id),
        back_holes: Server::ship_back_holes(s, id).len(),
        cargo: Server::body_cargo(s, id),
    }
}

/// Thread mode: answer from the copy made after the last finished tick.
impl ServerRead for ServerView {
    fn tick_count(&self) -> u64 {
        self.tick_count
    }
    fn tuning(&self) -> &Tuning {
        &self.tuning
    }
    fn sim_stats(&self) -> SimStats {
        self.sim_stats
    }
    fn support_stats(&self) -> SupportStats {
        self.support_stats
    }
    fn active_chunks(&self) -> Vec<(i64, i64)> {
        self.active_chunks.clone()
    }
    fn crumble_stats(&self) -> CrumbleStats {
        self.crumble_stats
    }
    fn water_stats(&self) -> WaterStats {
        self.water_stats
    }
    fn tick_cost(&self) -> TickCost {
        self.tick_cost
    }
    fn net_us(&self) -> u64 {
        self.net_us
    }
    fn particle_stats(&self) -> ParticleStats {
        self.particle_stats
    }
    fn particle_count(&self) -> usize {
        self.particle_count
    }
    fn pieces(&self) -> &BTreeMap<u32, Piece> {
        &self.pieces
    }
    fn permanent_pieces(&self) -> usize {
        self.permanent_pieces
    }
    fn placed_blocks(&self) -> usize {
        self.placed_blocks
    }
    fn ships(&self) -> Vec<Ship> {
        self.ships.clone()
    }
    fn crates(&self) -> Vec<u32> {
        self.crates.clone()
    }
    fn loose_pieces(&self) -> &[u32] {
        &self.loose_pieces
    }
    fn float_info(&self, id: u32) -> Option<FloatInfo> {
        self.float_info.get(&id).copied()
    }
    fn floating_stats(&self) -> FloatingStats {
        self.floating_stats
    }
    fn room_water(&self, id: u32) -> Vec<u32> {
        self.ship(id).map_or(Vec::new(), |v| v.room_water.clone())
    }
    fn room_water_down(&self, id: u32) -> Option<(f64, (i32, i32))> {
        self.ship(id)?.room_water_down
    }
    fn room_water_picture(&self, id: u32) -> Option<(i64, i64, Vec<bool>)> {
        self.ship(id)?.room_water_picture.clone()
    }
    fn room_covered_runs(&self, id: u32) -> Vec<(u32, u16)> {
        self.ship(id).map_or(Vec::new(), |v| v.room_covered.clone())
    }
    fn ship_room_mask(&self, id: u32) -> Option<(i64, i64, Vec<bool>)> {
        self.ship(id)?.room_mask.clone()
    }
    fn ship_back_hole_count(&self, id: u32) -> usize {
        self.ship(id).map_or(0, |v| v.back_holes)
    }
    fn background_totals(&self) -> (u64, u64, u64) {
        self.background_totals
    }
    fn crumb_stats(&self) -> sa_server::CrumbStats {
        self.crumb_stats
    }
    fn collected_of(&self, id: PlayerId) -> sa_net::Tally {
        self.collected.get(&id).cloned().unwrap_or_default()
    }
    fn room_flows(&self, id: u32) -> Vec<RoomFlow> {
        self.ship(id).map_or(Vec::new(), |v| v.room_flows.clone())
    }
    fn flood_stats(&self) -> FloodStats {
        self.flood_stats
    }
    fn ship_dig_stats(&self) -> ShipDigStats {
        self.ship_dig_stats
    }
    fn ship_sunk(&self, id: u32) -> Option<bool> {
        self.ship(id)?.sunk
    }
    fn water_balance(&self) -> i64 {
        self.water_balance
    }
    fn ship_stats(&self) -> ShipStats {
        self.ship_stats
    }
    fn riding(&self, id: PlayerId) -> Option<u32> {
        self.by_player.get(&id)?.riding
    }
    fn piece_ccd(&self, id: u32) -> bool {
        self.piece_ccd.get(&id).copied().unwrap_or(false)
    }
    fn laps(&self) -> &[Lap] {
        &self.laps
    }
    fn flown_ship(&self) -> Option<u32> {
        self.flown_ship
    }
    fn space_stats(&self) -> SpaceStats {
        self.space_stats
    }
    fn ship_heat(&self, id: u32) -> f64 {
        self.ship(id).map_or(0.0, |v| v.heat)
    }
    fn sky_chunk_count(&self) -> usize {
        self.sky_chunk_count
    }
    fn orbiting_pieces(&self) -> usize {
        self.orbiting_pieces
    }
    fn support_band_rows(&self) -> i64 {
        self.support_band_rows
    }
    fn sky_awake_count(&self) -> usize {
        self.sky_awake_count
    }
    fn aboard_stats(&self) -> AboardStats {
        self.aboard_stats
    }
    fn player_view(&self, id: PlayerId) -> Option<PlayerView> {
        self.by_player.get(&id)?.view
    }
    fn wind_of_player(&self, id: PlayerId) -> Option<WindSeen> {
        self.by_player.get(&id)?.wind
    }
    fn world_time(&self) -> u64 {
        self.world_time
    }
    fn players(&self) -> Vec<PlayerState> {
        self.players.clone()
    }
    fn client_ids(&self) -> Vec<PlayerId> {
        self.client_ids.clone()
    }
    fn client_stats(&self, id: PlayerId) -> Option<ClientNetStats> {
        self.client_stats.get(&id).copied()
    }
    fn piece_outlines(&self) -> Vec<[(f64, f64); 4]> {
        self.piece_outlines.clone()
    }
    fn physics_seam_col(&self) -> Option<i64> {
        self.physics_seam_col
    }
    fn conservation(&self) -> ConservationReport {
        self.conservation.clone()
    }
    fn material_totals(&self) -> [u64; 64] {
        self.material_totals
    }
    fn driftmail(&self) -> Option<&DriftmailOut> {
        self.driftmail.as_ref()
    }
    fn player_boxes(&self) -> usize {
        self.player_boxes
    }
    fn check_hash(&self) -> u32 {
        self.check_hash
    }
    fn bodies_with_rooms(&self) -> Vec<u32> {
        self.bodies_with_rooms.clone()
    }
    fn walk_aboard_bodies(&self) -> Vec<u32> {
        self.walk_aboard_bodies.clone()
    }
    fn cargo_stats(&self) -> sa_server::CargoStats {
        self.cargo_stats
    }
    fn body_cargo(&self, id: u32) -> Option<sa_server::BodyCargo> {
        self.ship(id)?.cargo.clone()
    }
    fn cargo_misplaced(&self) -> u32 {
        self.cargo_misplaced
    }
    fn cargo_version(&self, id: u32) -> u64 {
        (self.ship(id))
            .and_then(|s| s.cargo.as_ref())
            .map_or(0, |c| c.version)
    }
}

impl ServerView {
    /// Ship `id`'s numbers (None: no such ship).
    fn ship(&self, id: u32) -> Option<&ShipView> {
        self.by_ship.get(&id)
    }
}

/// What the window asks the simulation thread to do, in order.
enum Job {
    /// Handle these messages, then run one tick (exactly what plain mode's `run_tick` does with the server).
    Tick(Vec<ClientMsg>),
    /// Run this between ticks with the server (a read the window waits for: see [`SimThread::ask`]).
    Ask(Box<dyn FnOnce(&mut Server) + Send>),
    /// Stop and send the server back to the window thread (a save, a load, hosting: [`SimThread::bring_home`]).
    Home(Sender<Box<Server>>),
}

/// One finished tick, sent back to the window.
pub(crate) struct TickDone {
    /// What the server sent its players this tick (applied to our copy exactly as plain mode applies them).
    pub msgs: Vec<ServerMsg>,
    /// The server's numbers after the tick.
    pub view: Box<ServerView>,
    /// How long the tick took on the simulation thread (handling the messages and `Server::tick`), µs.
    pub tick_us: u64,
    /// How long making the view took, µs (the price of the thread; shown in F3 and the speed log).
    pub view_us: u64,
}

/// The simulation thread and the two channels to it (see the file header).
pub(crate) struct SimThread {
    jobs: Option<Sender<Job>>,
    done: Receiver<TickDone>,
    handle: Option<JoinHandle<()>>,
    /// Ticks sent and not yet back.
    in_flight: usize,
}

impl SimThread {
    /// Start a simulation thread that owns `server`. Returns the thread and the view of the server as it is now.
    pub(crate) fn start(server: Box<Server>) -> (SimThread, Box<ServerView>) {
        let view = Box::new(ServerView::of(&server));
        let (jobs_tx, jobs_rx) = mpsc::channel::<Job>();
        let (done_tx, done_rx) = mpsc::channel::<TickDone>();
        let handle = std::thread::Builder::new()
            .name("sim".into())
            .stack_size(SIM_STACK_BYTES)
            .spawn(move || run(server, jobs_rx, done_tx))
            .expect("the simulation thread couldn't start");
        let thread = SimThread {
            jobs: Some(jobs_tx),
            done: done_rx,
            handle: Some(handle),
            in_flight: 0,
        };
        (thread, view)
    }

    /// Ask for one tick with these messages (never waits).
    pub(crate) fn send_tick(&mut self, msgs: Vec<ClientMsg>) {
        self.send(Job::Tick(msgs));
        self.in_flight += 1;
    }

    /// Ticks asked for and not yet finished.
    pub(crate) fn in_flight(&self) -> usize {
        self.in_flight
    }

    /// Every finished tick that has arrived (never waits).
    pub(crate) fn finished(&mut self) -> Vec<TickDone> {
        let mut out = Vec::new();
        loop {
            match self.done.try_recv() {
                Ok(d) => out.push(d),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => self.lost(),
            }
        }
        self.in_flight -= out.len();
        out
    }

    /// Wait for the next finished tick (None if nothing is asked for).
    pub(crate) fn wait_one(&mut self) -> Option<TickDone> {
        if self.in_flight == 0 {
            return None;
        }
        match self.done.recv() {
            Ok(d) => {
                self.in_flight -= 1;
                Some(d)
            }
            Err(_) => self.lost(),
        }
    }

    /// Wait for every tick asked for so far (a save, a load or a test needs the world exactly up to date).
    pub(crate) fn wait_all(&mut self) -> Vec<TickDone> {
        let mut out = Vec::new();
        while self.in_flight > 0 {
            match self.done.recv() {
                Ok(d) => {
                    out.push(d);
                    self.in_flight -= 1;
                }
                Err(_) => self.lost(),
            }
        }
        out
    }

    /// Run `f` on the server between ticks and wait for its answer (after every tick already asked for). For reads
    /// too big to copy each tick: tests, the harness and debug views only, never a normal frame.
    pub(crate) fn ask<R: Send + 'static>(
        &self,
        f: impl FnOnce(&Server) -> R + Send + 'static,
    ) -> R {
        let (tx, rx) = mpsc::channel();
        self.send(Job::Ask(Box::new(move |s: &mut Server| {
            let _ = tx.send(f(s));
        })));
        rx.recv().unwrap_or_else(|_| self.lost())
    }

    /// Stop the thread and take the server back (after every tick already asked for). The caller must first take
    /// the finished ticks ([`SimThread::wait_all`]): their messages belong to our copy.
    pub(crate) fn bring_home(mut self) -> Box<Server> {
        let (tx, rx) = mpsc::channel();
        self.send(Job::Home(tx));
        let server = rx.recv().unwrap_or_else(|_| self.lost());
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        server
    }

    /// Hand a job to the thread.
    fn send(&self, job: Job) {
        let sent = self.jobs.as_ref().map(|j| j.send(job));
        if !matches!(sent, Some(Ok(()))) {
            self.lost();
        }
    }

    /// The thread has gone (it panicked: its crash report is already written by the panic hook, and its message is
    /// printed above). Stop the window too, instead of waiting for an answer that will never come.
    fn lost(&self) -> ! {
        panic!(
            "the simulation thread stopped unexpectedly (see its crash report or the panic above)"
        )
    }
}

impl Drop for SimThread {
    /// Closing the jobs channel ends the thread's loop; wait for it so the server is dropped before we go on.
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(h) = self.handle.take() {
            let _ = h.join(); // a panicked thread already reported itself through the panic hook
        }
    }
}

/// The simulation thread's loop: one job at a time, in the order they were sent.
fn run(mut server: Box<Server>, jobs: Receiver<Job>, done: Sender<TickDone>) {
    while let Ok(job) = jobs.recv() {
        match job {
            Job::Tick(msgs) => {
                let started = Instant::now();
                for m in msgs {
                    server.handle(m);
                }
                let out = server.tick();
                server.post_mail(); // HS-0: what left the planet goes into the outbox folder, after the tick
                let tick_us = started.elapsed().as_micros() as u64;
                let viewed = Instant::now();
                let view = Box::new(ServerView::of(&server));
                let view_us = viewed.elapsed().as_micros() as u64;
                let finished = TickDone {
                    msgs: out,
                    view,
                    tick_us,
                    view_us,
                };
                if done.send(finished).is_err() {
                    return; // the window has gone
                }
            }
            Job::Ask(f) => f(&mut server),
            Job::Home(back) => {
                let _ = back.send(server);
                return;
            }
        }
    }
}
