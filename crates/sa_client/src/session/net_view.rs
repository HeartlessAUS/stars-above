//! # The guest's side of a session (M7, G-0017)
//!
//! **What it's for.** A guest has no server. Its [`Session`] (see the `session.rs` header, "Roles") keeps a
//! [`GuestLink`]: the guest's end of the renet link (`sa_link::NetJoin`) and how far joining has got. This file is
//! everything only a guest does:
//!
//! 1. **Each tick** ([`Session::guest_tick`]): renet's clock, and our input to the host (once we've been welcomed).
//!    Step C: each message carries the last few ticks' input (setting `net.inputs_per_message`, default 3), so a
//!    click in a lost packet still arrives; the host applies each tick once (`sa_link` `inputs.rs`).
//! 2. **When packets have arrived** ([`Session::net_receive`]): apply every message, exactly as the local player does.
//! 3. **On `Welcome`** ([`Session::welcome`]): build the host's planet from its scenario and materials (sent as
//!    text), exactly as the host built it, and compare the fingerprint with the host's start fingerprint. The
//!    catch-up chunks that follow are applied on top (counted for "Joining… 63%"). If the fingerprints differ (a
//!    generator difference between builds slipped through), ask for every chunk: `ResyncAll` (G-0017 "Joining").
//! 4. **The host's extras** (step C, [`Session::guest_extra`]): its feel numbers (`Tuning`: the F5 panel shows them,
//!    read-only), its materials after a reload (`Materials`), and its numbers for our F3 (`Stats`).
//!
//! Also here: where a joining guest's player appears on the host ([`guest_spawn`], F5 "guests appear").

use super::{ClientPiece, Session};
use sa_link::NetJoin;
use sa_net::{ClientMsg, GuestSpawn, HostStats, PlayerId, PlayerInput, ServerMsg, Welcome, codec};
use sa_server::{PLAYER_H, PLAYER_W, Server, TICK_DT};
use sa_world::{BLOCK_PX, ID_MASK, MaterialTable};
use std::collections::VecDeque;

/// How far to the right of the host (blocks) a guest appears with F5 "guests appear: next to the host" (G-0017).
pub const SPAWN_BLOCKS_RIGHT: i64 = 3;

/// How many ticks of input each message carries unless the window's settings say otherwise
/// (`net.inputs_per_message`).
pub const INPUTS_PER_MESSAGE: usize = 3;

/// A guest's end of the link and how far joining has got.
pub struct GuestLink {
    pub(super) join: NetJoin,
    /// The host's `Welcome` has arrived and the planet is built.
    pub(super) welcomed: bool,
    /// The host's planet as we built it differed from the host's start: we asked for every chunk.
    pub(super) resync_asked: bool,
    /// Why we're not in the game (the host's goodbye, or a Welcome we couldn't read).
    pub(super) problem: Option<String>,
    /// How many chunks and pieces the host said it would send to catch us up.
    pub(super) catch_up: (u32, u32),
    /// Chunk messages since the latest `Welcome` (for "Joining… %"), and whether the catch-up is done.
    pub(super) chunks_since_welcome: u32,
    pub(super) caught_up: bool,
    /// Our last few ticks' input, oldest first, and our tick count (step C).
    history: VecDeque<PlayerInput>,
    history_len: usize,
    input_tick: u64,
    /// The host's numbers, as last sent (`Stats`).
    pub(super) host_stats: Option<HostStats>,
    /// Every ship's seat, as last sent (`Seats`; M5 + M7 merge): (ship piece id, seat in the ship's own frame).
    pub(super) seats: Vec<(u32, f64, f64)>,
    /// Spike 1 M1 run 2 (C5): every hot ship's re-entry heat as last sent (`ShipHeat`): ship piece id → 0–255.
    pub(super) heat: std::collections::BTreeMap<u32, u8>,
    /// Spike 1 M3 run 4 (D6): ships' room maps and room water as last sent (`ShipRooms`, `RoomWater`; `room_view.rs`).
    pub(super) rooms: super::room_view::GuestRooms,
    /// Background walls part B (G-0039): our own collected tally as last sent (`Collected`; `crumbs_view.rs`).
    pub(super) collected: sa_net::Tally,
}

impl GuestLink {
    pub(super) fn new(join: NetJoin) -> GuestLink {
        GuestLink {
            join,
            welcomed: false,
            resync_asked: false,
            problem: None,
            catch_up: (0, 0),
            chunks_since_welcome: 0,
            caught_up: false,
            history: VecDeque::new(),
            history_len: INPUTS_PER_MESSAGE,
            input_tick: 0,
            host_stats: None,
            seats: Vec::new(),
            heat: std::collections::BTreeMap::new(),
            rooms: Default::default(),
            collected: Default::default(),
        }
    }

    /// How far the catch-up after joining has got, 0–99 (None once it's done). WHY "at most 99": other chunk
    /// changes arrive mixed in with the catch-up, so the count can reach the total a little early.
    pub(super) fn catch_up_percent(&self) -> Option<u32> {
        let total = self.catch_up.0;
        if self.caught_up || total == 0 {
            return None;
        }
        Some((self.chunks_since_welcome as u64 * 100 / total as u64).min(99) as u32)
    }

    /// The guest's F3 network lines: the link, then the host's numbers (once they've arrived).
    pub(super) fn lines(&self, me: PlayerId) -> Vec<String> {
        if let Some(why) = &self.problem {
            return vec![format!("Net: not joined: {why}")];
        }
        if !self.welcomed {
            return vec!["Net: joining… (waiting for the host's welcome)".into()];
        }
        let m = self.join.received();
        let (rtt, loss) = self.join.rtt_and_loss();
        let at = (self.join.server_addr()).map_or("in memory".to_string(), |a| a.to_string());
        let mut lines = vec![format!(
            "Net: joined {at} as P{me} | in {:.1} KB/s (peak {:.1}) | rtt {:.0} ms | loss {:.0}%{}",
            m.per_second() as f64 / 1000.0,
            m.peak() as f64 / 1000.0,
            rtt * 1000.0,
            loss * 100.0,
            if self.resync_asked {
                " | resyncing every chunk"
            } else {
                ""
            }
        )];
        if let Some(h) = &self.host_stats {
            lines.extend(host_lines(h));
        }
        lines
    }
}

/// The host's numbers as two F3 lines on the guest (from its `Stats` message). Two, so neither runs under the F5
/// panel.
fn host_lines(h: &HostStats) -> [String; 2] {
    [
        format!(
            "Host: tick {} | sends you {:.1} KB/s (peak {:.1}, budget {:.0}) | waiting {} chunks, oldest {:.1} s",
            h.tick,
            h.sent_per_s as f64 / 1000.0,
            h.peak_per_s as f64 / 1000.0,
            h.budget_per_s as f64 / 1000.0,
            h.waiting_chunks,
            h.oldest_wait as f64 * TICK_DT,
        ),
        format!(
            "Host: sim {} µs, {} chunks awake | pieces {} ({} moving) | {} players",
            h.sim_us, h.active_chunks, h.pieces, h.pieces_awake, h.players
        ),
    ]
}

/// What a guest's joining looks like now (harness checks and reports).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GuestStatus {
    /// The host's `Welcome` has arrived and the planet is built.
    pub welcomed: bool,
    /// Our planet didn't match the host's start, so we asked for every chunk.
    pub resync_asked: bool,
    /// Why we're not in the game, if we aren't.
    pub problem: Option<String>,
    /// Bytes received in the last second, the most in any second, and in total.
    pub bytes_per_s: u64,
    pub peak_per_s: u64,
    pub total_bytes: u64,
    /// What the host said it would send to catch us up.
    pub catch_up_chunks: u32,
    pub catch_up_pieces: u32,
    /// Chunk messages since the latest `Welcome` (step C: "Joining… %").
    pub chunks_received: u32,
}

/// Where a joining guest's player goes (top-left of its box), by F5 "guests appear": [`SPAWN_BLOCKS_RIGHT`] blocks
/// right of the host's player, or at the scenario's start (`start` is its centre). The server then pushes it up out
/// of anything solid (`Player::unstick`).
pub(super) fn guest_spawn(server: &Server, start: (f64, f64)) -> (f64, f64) {
    let at_start = (
        start.0 - PLAYER_W as f64 / 2.0,
        start.1 - PLAYER_H as f64 / 2.0,
    );
    match server.tuning.net.guest_spawn {
        GuestSpawn::ScenarioStart => at_start,
        GuestSpawn::NextToHost => (server.players().iter())
            .find(|p| p.id == super::ME)
            .map_or(at_start, |host| {
                let width = server.world().size().width_px() as f64;
                let x = host.x + (SPAWN_BLOCKS_RIGHT * BLOCK_PX) as f64;
                (x.rem_euclid(width), host.y)
            }),
    }
}

impl Session {
    /// A guest's tick: renet's clock, our input history to the host once we're in the game (see the file header),
    /// and the packets out. A connection that has ended says why (once).
    pub(super) fn guest_tick(&mut self, input: PlayerInput) {
        let Some(g) = self.guest.as_mut() else {
            return;
        };
        g.join.update(sa_link::TICK);
        if g.problem.is_none() && g.join.is_disconnected() {
            let why = g
                .join
                .link_problem()
                .unwrap_or("the connection to the host ended");
            g.problem = Some(why.to_string());
        }
        if g.welcomed && g.problem.is_none() {
            g.input_tick += 1;
            g.history.push_back(input);
            while g.history.len() > g.history_len {
                g.history.pop_front();
            }
            g.join.send(&ClientMsg::Inputs {
                tick: g.input_tick,
                inputs: g.history.iter().copied().collect(),
            });
        }
        g.join.flush();
    }

    /// How many ticks of input each message to the host carries (setting `net.inputs_per_message`, 1 to 10). A
    /// guest only; anything else ignores it.
    pub fn set_inputs_per_message(&mut self, n: usize) {
        if let Some(g) = self.guest.as_mut() {
            g.history_len = n.clamp(1, 10);
        }
    }

    /// A chunk message arrived (a guest counts them for "Joining… %"; done once the catch-up count is reached).
    pub(super) fn note_chunk_arrived(&mut self) {
        if let Some(g) = self.guest.as_mut().filter(|g| g.welcomed) {
            g.chunks_since_welcome += 1;
            if g.chunks_since_welcome >= g.catch_up.0 {
                g.caught_up = true;
            }
        }
    }

    /// The host's extras (see the file header): feel numbers, materials, numbers for F3. Only a guest uses them.
    pub(super) fn guest_extra(&mut self, m: ServerMsg) {
        if self.guest.is_none() {
            return;
        }
        match m {
            ServerMsg::Tuning { data } => match codec::from_bytes::<sa_server::Tuning>(&data) {
                Ok(t) => {
                    // Spike 1 bridge (T3, GP-07): held to the settings-table ranges, so a host's NaN or wild number
                    // never reaches this guest's prediction.
                    let (mut t, _held) = t.sanitized();
                    t.set_planet(self.world.size()); // Spike 1 M1: the planet's shape isn't sent; it's the world's
                    self.guest_tuning = t;
                }
                // WHY not leave: `Hello` made sure both ends are the same build, so this can't really happen; the
                // guest just keeps showing the numbers it had.
                Err(e) => self.set_data_status(false, format!("the host's F5 numbers: {e}")),
            },
            ServerMsg::Materials(text) => match MaterialTable::parse(&text) {
                Ok((table, warnings)) => {
                    self.materials = table;
                    self.material_warnings = warnings;
                    self.materials_version += 1; // pictures redraw with the host's new colours
                    self.set_data_status(true, "the host's materials changed".into());
                }
                Err(e) => self.set_data_status(false, format!("the host's materials: {e}")),
            },
            ServerMsg::Stats(s) => {
                if let Some(g) = self.guest.as_mut() {
                    g.host_stats = Some(s);
                }
            }
            // M5 + M7 merge: where each ship's seat is, so an empty seat is drawn here too (`Session::seats`).
            ServerMsg::Seats(list) => {
                if let Some(g) = self.guest.as_mut() {
                    g.seats = (list.into_iter())
                        .map(|(id, u, v)| (id, u as f64, v as f64))
                        .collect();
                }
            }
            // Spike 1 M1 run 2 (C5): ships whose heat changed; 0 = cold again (`Session::ship_heat`).
            ServerMsg::ShipHeat(list) => {
                if let Some(g) = self.guest.as_mut() {
                    for (id, b) in list {
                        if b == 0 {
                            g.heat.remove(&id);
                        } else {
                            g.heat.insert(id, b);
                        }
                    }
                }
            }
            // Spike 1 M3 run 4 (D6): a ship's room map, and ships' room water (`room_view.rs`). Ships whose pieces
            // have gone are forgotten whenever news arrives.
            ServerMsg::ShipRooms { ship, w, h, runs } => {
                if let Some(g) = self.guest.as_mut() {
                    g.rooms.on_ship_rooms(ship, w, h, &runs);
                }
            }
            ServerMsg::RoomWater { tick, ships } => {
                // Room cargo slice 4: no longer forgets ships whose pieces it hasn't heard of here. WHY: a guest
                // joining a running game is sent every ship's rooms and water at once, BEFORE their pieces (those
                // come through the budgeted outbox), so the old "forget ships without a piece" dropped every room
                // map at once and the guest drew no rooms, water or cargo until a map changed (the cargo lab's
                // late-join check, `net-cargo-late-join`). Ships whose pieces go are forgotten on `PieceRemoved`
                // (`session.rs`), and everything on a new `Welcome`.
                if let Some(g) = self.guest.as_mut() {
                    g.rooms.on_room_water(tick, ships);
                }
            }
            // Background walls (G-0039): a ship's mined back wall (`room_view.rs` draws its rooms without it).
            ServerMsg::ShipBack { ship, holes } => {
                if let Some(g) = self.guest.as_mut() {
                    g.rooms.back_holes.insert(ship, holes);
                }
            }
            // Background walls part B (G-0039): our own collected tally, whole.
            ServerMsg::Collected(tally) => {
                if let Some(g) = self.guest.as_mut() {
                    g.collected = tally;
                }
            }
            // Room cargo slice 4 (plan G-0056): the grains in bodies' rooms (`room_view.rs`). A message that didn't
            // add up is logged once per new broken count (the flight log's event, `cargo_log.rs`).
            ServerMsg::RoomCargo { tick, bodies } => {
                if let Some(g) = self.guest.as_mut() {
                    g.rooms.on_room_cargo(tick, bodies);
                }
            }
            _ => {}
        }
    }

    /// Apply everything the host has sent since the last call (a guest; nothing otherwise). The harness calls it
    /// after moving the packets; the game window calls it every frame (through [`Session::update`]).
    pub fn net_receive(&mut self) {
        let msgs = match self.guest.as_mut() {
            Some(g) => g.join.receive(),
            None => return,
        };
        for m in msgs {
            self.receive(m);
        }
    }

    /// How joining is going (None unless this session is a guest).
    pub fn guest_status(&self) -> Option<GuestStatus> {
        let g = self.guest.as_ref()?;
        let m = g.join.received();
        Some(GuestStatus {
            welcomed: g.welcomed,
            resync_asked: g.resync_asked,
            problem: g.problem.clone(),
            bytes_per_s: m.per_second(),
            peak_per_s: m.peak(),
            total_bytes: m.total(),
            catch_up_chunks: g.catch_up.0,
            catch_up_pieces: g.catch_up.1,
            chunks_received: g.chunks_since_welcome,
        })
    }

    /// The host's `Welcome`: become its player `w.player`, and build its planet exactly as it started (see the file
    /// header). The catch-up chunks and pieces follow in later messages.
    pub(super) fn welcome(&mut self, w: Welcome) {
        if self.guest.is_none() {
            return; // only a guest is ever welcomed
        }
        let parsed = sa_scenarios::parse(&w.scenario).and_then(|s| {
            MaterialTable::parse(&w.materials).map(|(table, warnings)| (s, table, warnings))
        });
        let (scenario, materials, warnings) = match parsed {
            Ok(p) => p,
            Err(e) => return self.not_joined(format!("couldn't read the host's world: {e}")),
        };
        self.materials = materials;
        self.material_warnings = warnings;
        self.materials_version += 1;
        let (world, _problems) = self.build_planet(&scenario);
        let matches = world.fingerprint() == w.start_fingerprint;
        self.world = world;
        self.scenario_name = w.scenario_name;
        self.scenario = scenario;
        self.me_id = w.player;
        self.last_tick = w.tick;
        self.pieces.clear();
        self.particles.clear(); // the host's next particle frame brings any that are flying (M4 slices 3–4)
        self.waves.clear(); // Spike 1 M2 D3: the host's next wave kicks start ours again
        self.players.clear();
        self.others.clear();
        self.redraw.clear();
        self.left_over = 0.0;
        self.generation += 1; // front ends start their pictures and camera over
        if let Some(g) = self.guest.as_mut() {
            g.welcomed = true;
            // Room cargo slice 4: a new world's ships (piece ids start again) send their rooms after this message.
            g.rooms = super::room_view::GuestRooms::default();
            g.catch_up = (w.catch_up_chunks, w.catch_up_pieces);
            g.chunks_since_welcome = 0;
            g.caught_up = w.catch_up_chunks == 0;
            if !matches {
                // WHY not fail: the chunks fix it, it just costs bytes. Rare (a generator change between builds
                // that kept the build name), so worth the cost over refusing.
                g.resync_asked = true;
                g.join.send(&ClientMsg::ResyncAll);
            }
        }
    }

    /// Joining failed: say why (F3 line, harness) and leave.
    fn not_joined(&mut self, why: String) {
        if let Some(g) = self.guest.as_mut() {
            g.problem = Some(why);
            g.join.leave();
        }
    }

    /// Every material's pixel count in our own copy: the world and the pieces we've been told about (a guest has
    /// no server to ask).
    pub(super) fn copy_material_totals(&self) -> [u64; 64] {
        // Our copy keeps a running count too (Spike 1 M0), so no scan of every chunk.
        let mut out = self.world.material_counts();
        for p in self.pieces.values() {
            count_piece(p, &mut out);
        }
        out
    }

    /// Every player's latest state as we were last told (ours included). Hosting or alone: the server's answer.
    pub fn all_players(&self) -> Vec<sa_net::PlayerState> {
        match self.srv() {
            Some(s) => s.players(),
            None => self.players.values().copied().collect(),
        }
    }
}

/// Add a piece's pixels to the counts.
fn count_piece(p: &ClientPiece, out: &mut [u64; 64]) {
    for &c in p.cells.iter().filter(|&&c| c != 0) {
        out[(c & ID_MASK) as usize] += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Role;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    /// A host on the default planet and one guest joined in memory.
    fn host_and_guest() -> (Session, Session) {
        host_and_guest_on("default")
    }

    /// The same on another scenario (M5 + M7 merge: `ship-pad`).
    fn host_and_guest_on(scenario: &str) -> (Session, Session) {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let (mut host, problem) = Session::start(dir.clone(), scenario);
        assert!(problem.is_none(), "{problem:?}");
        // As the harness does: no cave collapses at the start, so the world goes quiet and the copies can agree.
        host.debug(sa_net::DebugCmd::BreakOffAtLoad(false));
        host.start_hosting("test");
        let join = host.net_host_mut().unwrap().add_memory_guest("test");
        (host, Session::guest(dir, join))
    }

    /// One tick in the harness's order: guest input, packets, host tick, packets, guest applies.
    fn tick(host: &mut Session, guest: &mut Session, host_in: PlayerInput, guest_in: PlayerInput) {
        guest.step(guest_in);
        sa_link::exchange(host.net_host_mut().unwrap(), guest.net_join_mut().unwrap());
        host.step(host_in);
        sa_link::exchange(host.net_host_mut().unwrap(), guest.net_join_mut().unwrap());
        guest.net_receive();
    }

    #[test]
    fn a_guest_is_welcomed_builds_the_same_planet_and_moves_its_own_player() {
        let (mut host, mut guest) = host_and_guest();
        assert_eq!((host.role(), guest.role()), (Role::Host, Role::Guest));
        let still = PlayerInput::default();
        for _ in 0..120 {
            tick(&mut host, &mut guest, still, still);
        }
        let status = guest.guest_status().unwrap();
        assert!(status.welcomed && !status.resync_asked, "{status:?}");
        assert_eq!(guest.me_id(), 1, "the first guest is player 1");
        assert_eq!(
            guest.world.fingerprint(),
            host.server_fingerprint(),
            "same world"
        );
        let start_x = guest.me().x;
        let left = PlayerInput {
            move_x: -1,
            ..PlayerInput::default()
        };
        for _ in 0..60 {
            tick(&mut host, &mut guest, still, left);
        }
        let host_view = host.all_players();
        let p1 = host_view.iter().find(|p| p.id == 1).unwrap();
        assert!(guest.me().x < start_x - 20.0, "the guest walked left");
        assert_eq!(
            p1.x,
            guest.me().x,
            "the guest's own position is the server's"
        );
        assert!(host.me().x == host_view[0].x, "the host stood still");
    }

    /// HS-0 row 6 over a real link: the guest hears of the host's player only every 15 ticks, sees them all the time
    /// and never far from where they are, and stops seeing someone only when the server says they left.
    #[test]
    fn a_guest_who_hears_of_others_now_and_then_never_loses_them() {
        let (mut host, mut guest) = host_and_guest();
        let still = PlayerInput::default();
        let walk = PlayerInput { move_x: 1, ..still };
        let net = &mut host.server.as_mut().unwrap().tuning.net;
        (net.players_near_most, net.players_crowd_every) = (0, 15);
        (0..30).for_each(|_| tick(&mut host, &mut guest, still, still));
        let sent = |h: &Session| h.server.as_ref().unwrap().client_stats(1).unwrap();
        let before = sent(&host).players_bytes;
        let width = host.world.size().width_px() as f64;
        let mut heard = 0;
        for t in 0..120 {
            let was = guest.players[&0];
            tick(&mut host, &mut guest, walk, still);
            heard += (guest.players[&0] != was) as u32;
            let drawn = guest.others_draw();
            assert_eq!(drawn.len(), 1, "tick {t}: the host's player is there");
            let off = sa_world::shortest_dx(drawn[0].1, host.me().x, width).abs();
            assert!(off < 120.0, "tick {t}: drawn {off} px away");
        }
        assert!(
            (7..=9).contains(&heard),
            "heard of {heard} times in 120 ticks"
        );
        let few = sent(&host).players_bytes - before;
        host.server
            .as_mut()
            .unwrap()
            .tuning
            .net
            .all_players_every_tick = true;
        (0..120).for_each(|_| tick(&mut host, &mut guest, walk, still));
        let all = sent(&host).players_bytes - before - few;
        assert!(few * 3 < all * 2, "{few} B against {all} B every tick");
        // Another guest comes and goes: there, then gone, because the server said so.
        let link = host.net_host_mut().unwrap().add_memory_guest("test");
        let mut other = Session::guest(host.scenario_dir.clone(), link);
        for _ in 0..30 {
            other.step(still);
            sa_link::exchange(host.net_host_mut().unwrap(), other.net_join_mut().unwrap());
            tick(&mut host, &mut guest, still, still);
        }
        assert_eq!(guest.others_draw().len(), 2);
        sa_link::leave(host.net_host_mut().unwrap(), other.net_join_mut().unwrap());
        (0..30).for_each(|_| tick(&mut host, &mut guest, still, still));
        assert_eq!(guest.others_draw().len(), 1);
        assert_eq!(guest.players.len(), 2);
    }

    /// HS-0 row 3's "done when": one person leaves, a stranger joins, the first comes back. Each has their own number and
    /// finds their own things (what they collected, the blocks they placed), and so it is after a save and a load, where
    /// a third person still gets a number nobody ever had.
    #[test]
    fn leave_let_a_stranger_join_and_come_back_to_your_own_things() {
        let (mut host, _) = host_and_guest();
        let dir = host.scenario_dir.clone();
        let still = PlayerInput::default();
        // A window of the person with this key, joined and playing.
        let join = |host: &mut Session, key: u128| {
            let link = host.net_host_mut().unwrap();
            let mut guest =
                Session::guest(dir.clone(), link.add_memory_guest("test").as_person(key));
            (0..20).for_each(|_| tick(host, &mut guest, still, still));
            guest
        };
        let leave = |host: &mut Session, mut guest: Session| {
            sa_link::leave(host.net_host_mut().unwrap(), guest.net_join_mut().unwrap());
            host.step(still);
        };
        // Digging the ground they stand on for a second: the crumbs they pick up are theirs, their tally.
        let collect = |host: &mut Session, guest: &mut Session| {
            let me = guest.me();
            let dig = PlayerInput {
                dig: true,
                aim_x: me.x + 4.0,
                aim_y: me.y + 28.0,
                ..still
            };
            (0..60).for_each(|_| tick(host, guest, still, dig));
            (0..240).for_each(|_| tick(host, guest, still, still));
            host.server.as_ref().unwrap().collected_of(guest.me_id())
        };
        let (anna, ben) = (0xa11a, 0xbe4);
        let mut guest = join(&mut host, anna);
        assert_eq!(guest.me_id(), 1);
        let annas = collect(&mut host, &mut guest);
        assert!(!annas.is_empty(), "she collected something");
        leave(&mut host, guest);

        let guest = join(&mut host, ben);
        assert_eq!(guest.me_id(), 2, "a stranger never gets her number");
        let server = |host: &Session| host.server.as_ref().unwrap().collected_of(2);
        assert!(server(&host).is_empty(), "nor her things");
        let again = join(&mut host, anna);
        assert_eq!(again.me_id(), 1, "and she has it back, with Ben still here");
        leave(&mut host, guest);
        leave(&mut host, again);

        // The same after a save and a load, both gone in between.
        let file = host.server.as_mut().unwrap().snapshot(false);
        let bytes = file.to_bytes().unwrap();
        let (file, _) = sa_save::SaveFile::from_bytes(&bytes).unwrap();
        let scenario = sa_scenarios::load(&dir, "default").unwrap();
        host.load("default".into(), scenario); // a new world: nobody's numbers
        assert!(host.server.as_ref().unwrap().people.is_empty());
        let base = host.server.as_ref().unwrap().world().clone();
        let (server, _) = sa_server::Server::restore(base, host.materials.clone(), &file).unwrap();
        host.world = server.world().clone();
        host.install_server(server);
        let ben_again = join(&mut host, ben);
        assert_eq!(ben_again.me_id(), 2);
        leave(&mut host, ben_again);
        let stranger = join(&mut host, 0x5742);
        assert_eq!(stranger.me_id(), 3);
        leave(&mut host, stranger);
        let anna_again = join(&mut host, anna);
        assert_eq!(anna_again.me_id(), 1);
        assert_eq!(host.server.as_ref().unwrap().collected_of(1), annas);
    }

    /// The host loads another scenario (number keys): every guest gets a fresh Welcome and rebuilds (G-0017).
    #[test]
    fn a_new_scenario_on_the_host_welcomes_the_guest_again() {
        let (mut host, mut guest) = host_and_guest();
        let still = PlayerInput::default();
        for _ in 0..10 {
            tick(&mut host, &mut guest, still, still);
        }
        let first = guest.generation;
        let lab = sa_scenarios::load(&host.scenario_dir, "collapse-lab").unwrap();
        assert!(host.load("collapse-lab".into(), lab).is_empty());
        for _ in 0..3 {
            tick(&mut host, &mut guest, still, still);
        }
        assert_eq!(guest.scenario_name, "collapse-lab");
        assert!(guest.generation > first, "pictures start over");
        assert_eq!(guest.me_id(), 1, "still player 1");
        assert_eq!(host.all_players().len(), 2, "re-added next to the host");
        assert!(
            !guest.guest_status().unwrap().resync_asked,
            "the rebuilt planet matched"
        );
    }

    // ---- Step C: the host's extras, joining, the host leaving ----

    /// The guest's F5 shows the host's numbers, its F3 the host's, and a materials reload on the host reaches it.
    #[test]
    fn a_guest_gets_the_hosts_numbers_and_materials() {
        let (mut host, mut guest) = host_and_guest();
        assert_eq!(guest.join_banner().as_deref(), Some("Joining…"));
        // Before the Welcome a window can already draw the guest's world (one tile of sky; it used to panic).
        assert_eq!(crate::view::tile_counts(&guest.world), (1, 1));
        assert_eq!(guest.surface.len(), 512);
        let still = PlayerInput::default();
        host.debug(sa_net::DebugCmd::Gravity(0.38));
        // Merge of M7 C–D with slices 3–4: the F5 Particles tab's numbers are part of `Tuning`, so they travel too.
        host.debug(sa_net::DebugCmd::Particles(
            sa_net::ParticleCmd::MaxParticles(1234),
        ));
        // Merge of M5 with M7 C–D: the F5 Ship tab's numbers are part of `Tuning` too (`Tuning.ship`).
        host.debug(sa_net::DebugCmd::Ship(sa_net::ShipCmd::Thrust(2.25)));
        for _ in 0..70 {
            tick(&mut host, &mut guest, still, still);
        }
        assert_eq!(guest.join_banner(), None, "playing");
        // The window put its camera on the guest once it knew where it stands: a generation after the Welcome's.
        assert_eq!(
            guest.generation, 2,
            "the Welcome, then the first sight of itself"
        );
        assert_eq!(guest.tuning().planet_g, 0.38, "the host's gravity");
        assert_eq!(
            guest.tuning().particles,
            host.tuning().particles,
            "the host's Particles tab numbers"
        );
        assert_eq!(guest.tuning().particles.max_particles, 1234);
        assert_eq!(guest.tuning().ship, host.tuning().ship, "the Ship tab's");
        assert_eq!(guest.tuning().ship.thrust, 2.25);
        // M5's hull and crate materials reach the guest, so it draws ships in their colours (not as air).
        for m in [sa_world::Material::Hull, sa_world::Material::Crate] {
            assert_eq!(guest.materials.colour(m), host.materials.colour(m), "{m:?}");
            assert_ne!(guest.materials.colour(m), [0, 0, 0], "{m:?}");
        }
        let stats = guest.host_stats().expect("the host's numbers arrived");
        assert_eq!(stats.players, 2);
        assert!(
            guest
                .net_lines()
                .iter()
                .any(|l| l.starts_with("Host: tick"))
        );
        assert!(guest.net_lines()[0].starts_with("Net: joined in memory as P1"));
        let before = guest.materials_version;
        host.reload_materials().unwrap();
        tick(&mut host, &mut guest, still, still);
        assert!(guest.materials_version > before, "the host's table arrived");
    }

    /// M5 + M7 merge: a guest knows where the ship's seat is (`ServerMsg::Seats`), so it draws the empty seat too,
    /// and has the ship's piece to draw it on.
    #[test]
    fn a_guest_knows_where_the_ships_seat_is() {
        let (mut host, mut guest) = host_and_guest_on("ship-pad");
        let still = PlayerInput::default();
        for _ in 0..120 {
            tick(&mut host, &mut guest, still, still);
        }
        let seats = host.seats();
        assert_eq!(seats.len(), 1, "ship-pad has one ship");
        let back: Vec<(u32, f64, f64)> = (seats.iter())
            .map(|&(id, u, v)| (id, u as f32 as f64, v as f32 as f64)) // they travel as f32
            .collect();
        assert_eq!(guest.seats(), back);
        assert!(guest.pieces.contains_key(&seats[0].0), "the ship itself");
    }

    /// The host closes: the guest's window says so (and stays); the other player is drawn until then. (In memory the
    /// goodbye is sent as a kick, which waits for it to go before disconnecting; over UDP `shutdown` sends it at
    /// once: `sa_link`'s UDP test.)
    #[test]
    fn a_guest_is_told_when_the_host_leaves() {
        let (mut host, mut guest) = host_and_guest();
        let still = PlayerInput::default();
        for _ in 0..10 {
            tick(&mut host, &mut guest, still, still);
        }
        assert_eq!(guest.others_draw().len(), 1, "the guest sees P0");
        assert_eq!(host.others_draw().len(), 1, "the host sees P1");
        assert_eq!(host.guest_rows().len(), 1);
        host.net_host_mut().unwrap().kick(1, sa_link::HOST_LEFT);
        for _ in 0..4 {
            tick(&mut host, &mut guest, still, still);
        }
        assert_eq!(guest.join_banner().as_deref(), Some("The host has left"));
        assert!(host.others_draw().is_empty(), "P1 is gone from the host");
    }

    #[test]
    fn a_guest_can_not_load_scenarios_or_reload_materials() {
        let (_, mut guest) = host_and_guest();
        assert!(
            !guest
                .load(String::new(), sa_scenarios::Scenario::default())
                .is_empty()
        );
        assert!(guest.reload_materials().is_err());
        assert!(guest.server_pieces().is_empty() && guest.net_players().is_empty());
    }

    // ---- Saves and guests (merge of M6 and M7) ----

    fn scenarios() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios")
    }

    /// A saves folder of the test's own under `target/` (never `saves/`), emptied first.
    fn saves_dir(test: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/agent/test-saves")
            .join(format!("net-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in std::fs::read_dir(&dir).unwrap().flatten() {
            let _ = std::fs::remove_file(f.path());
        }
        dir
    }

    /// Remove the test's saves folder (its files, then the folder).
    fn tidy(dir: &std::path::Path) {
        for f in std::fs::read_dir(dir).unwrap().flatten() {
            let _ = std::fs::remove_file(f.path());
        }
        let _ = std::fs::remove_dir(dir);
    }

    /// The drop lab 20 ticks in, its slab falling, saved as world "drop-lab" in `dir`.
    fn save_the_drop_lab_mid_fall(dir: &std::path::Path) {
        let (mut s, _) = Session::start(scenarios(), "drop-lab");
        s.debug(sa_net::DebugCmd::BreakOffAtLoad(false)); // like the harness: only the slab falls
        for _ in 0..20 {
            s.step(PlayerInput::default());
        }
        assert_eq!(s.server_pieces().len(), 1, "the slab is falling");
        s.save(dir, &crate::session::SaveOptions::default())
            .unwrap();
    }

    /// Does `copy` (pieces as a client was told) equal the server's pieces exactly (ids, pixels, poses)?
    fn same_pieces(copy: &BTreeMap<u32, ClientPiece>, host: &Session) -> bool {
        let server = host.server_pieces();
        copy.len() == server.len()
            && server.values().all(|p| {
                copy.get(&p.id).is_some_and(|c| {
                    c.cells == p.bitmap.cells
                        && (c.pose.x, c.pose.y, c.pose.angle) == (p.pose.x, p.pose.y, p.pose.angle)
                })
            })
    }

    /// Tick (nobody pressing anything) until the guest's world and pieces equal the host's server; the ticks it took.
    fn ticks_until_agree(host: &mut Session, guest: &mut Session, most: u32) -> Option<u32> {
        let still = PlayerInput::default();
        (1..=most).find(|_| {
            tick(host, guest, still, still);
            guest.guest_status().is_some_and(|g| g.welcomed)
                && guest.world.fingerprint() == host.server_fingerprint()
                && same_pieces(&guest.pieces, host)
        })
    }

    /// M7 plan ("Working beside … M6"): loading a save sets the "changed since the start" chunks, so a guest can join
    /// a loaded world. The guest rebuilds the SAVE's untouched world (same start fingerprint: no resync), then gets the
    /// saved chunks and the falling slab as catch-up, and stays in step while the slab lands.
    #[test]
    fn a_guest_joining_a_loaded_save_gets_the_saved_world() {
        let dir = saves_dir("join-loaded");
        save_the_drop_lab_mid_fall(&dir);
        let (mut host, _) = Session::start(scenarios(), "default");
        let loaded = host.load_save(&dir, "drop-lab").unwrap();
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        host.start_hosting("test");
        let join = host.net_host_mut().unwrap().add_memory_guest("test");
        let mut guest = Session::guest(scenarios(), join);
        let took = ticks_until_agree(&mut host, &mut guest, 120);
        assert!(took.is_some(), "the guest never agreed with the host");
        let status = guest.guest_status().unwrap();
        assert!(!status.resync_asked, "the rebuilt untouched world matched");
        assert_eq!(guest.scenario_name, "drop-lab");
        assert!(
            status.catch_up_chunks >= 1 && status.catch_up_pieces == 1,
            "the saved chunks and the slab came as catch-up: {status:?}"
        );
        // Play on until the slab has landed: still in step, and the host's own copy of the pieces too (its outbox
        // knows the loaded slab, so the slab's poses reach the host's client).
        let still = PlayerInput::default();
        for _ in 0..360 {
            tick(&mut host, &mut guest, still, still);
        }
        assert!(host.server_pieces().values().all(|p| p.asleep), "landed");
        assert!(ticks_until_agree(&mut host, &mut guest, 120).is_some());
        assert!(same_pieces(&host.pieces, &host), "the host's own copy");
        assert_eq!(host.world.fingerprint(), host.server_fingerprint());
        tidy(&dir);
    }

    /// The host loads a save while a guest is connected: the guest is welcomed again onto the loaded world, as after
    /// a new scenario. A guest itself can't save or load (the world is the host's): it is told so plainly.
    #[test]
    fn loading_a_save_while_hosting_welcomes_the_guest_onto_it_and_a_guest_cannot_save() {
        let dir = saves_dir("load-hosting");
        save_the_drop_lab_mid_fall(&dir);
        let (mut host, mut guest) = host_and_guest();
        let still = PlayerInput::default();
        for _ in 0..10 {
            tick(&mut host, &mut guest, still, still);
        }
        let first = guest.generation;
        host.load_save(&dir, "drop-lab").unwrap();
        assert!(ticks_until_agree(&mut host, &mut guest, 120).is_some());
        assert_eq!(guest.scenario_name, "drop-lab");
        assert!(guest.generation > first, "pictures start over");
        assert_eq!(guest.me_id(), 1, "still player 1");
        assert_eq!(host.all_players().len(), 2, "re-added on the loaded world");
        assert!(!guest.guest_status().unwrap().resync_asked);
        let opts = crate::session::SaveOptions::default();
        for e in [
            guest.save(&dir, &opts).unwrap_err(),
            guest.load_save(&dir, "drop-lab").unwrap_err(),
        ] {
            assert!(e.contains("only the host"), "{e}");
        }
        tidy(&dir);
    }
}
