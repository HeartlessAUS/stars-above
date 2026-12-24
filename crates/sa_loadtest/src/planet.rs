//! # One planet of the bench: a real server with scripted players
//!
//! ```text
//!   a scenario ─► the game's own Session builds the world ─► the server is taken out, the window's half is dropped
//!   each tick:  the bots press buttons ─► Server::tick ─► each player's messages ─► packed into bytes, as for sending
//! ```
//!
//! **Every player is a guest.** On a hosted server nobody sits at the server's own PC, so player 0 (who would get
//! everything at once, without a byte budget) is taken out and the bots join as players 1, 2, 3…
//!
//! **What isn't here:** a network. The bytes are packed and counted, then thrown away; the connection's own work and
//! its packet headers come on top.

use crate::activity::{Activity, Bot, Deeds};
use crate::keeper::Planet;
use sa_client::session::Session;
use sa_net::{ClientMsg, PlayerId, PlayerState, codec};
use sa_server::{ClientNetStats, PLAYER_H, PLAYER_W, Server, TICK_PARTS, TickPart};
use std::path::Path;
use std::time::{Duration, Instant};

/// Where a planet's players appear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spots {
    /// Everyone near the scenario's start, 16 px apart.
    Crowded,
    /// Evenly spread round the whole planet.
    Spread,
}

impl Spots {
    /// The word used in reports.
    pub fn name(self) -> &'static str {
        match self {
            Spots::Crowded => "crowded",
            Spots::Spread => "spread out",
        }
    }
}

/// What to build.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub activity: Activity,
    /// Which planet this is: shifts its players' timetable, nothing else.
    pub number: u64,
    pub players: usize,
    pub spots: Spots,
    /// How many ticks' work it does each time it is ticked. 1 = a real planet; 20 = one twenty times too heavy.
    pub times: u32,
    /// Send every player everyone's position every tick (the way before HS-0), not by who is near.
    pub all_positions: bool,
}

impl Spec {
    /// An ordinary planet with one player.
    pub fn one(activity: Activity, number: u64) -> Spec {
        Spec {
            activity,
            number,
            players: 1,
            spots: Spots::Crowded,
            times: 1,
            all_positions: false,
        }
    }
}

/// How long building a planet took.
#[derive(Clone, Copy, Debug, Default)]
pub struct BuildTimes {
    /// Everything: reading the scenario, making the world and its server.
    pub total: Duration,
    /// Of that, making the bare planet from its seed.
    pub generate: Duration,
}

/// The parts a tick's time is split into: the server's own, then three the bench adds.
pub const PARTS: usize = TICK_PARTS + 3;
const MESSAGES: usize = TICK_PARTS;
const PACKING: usize = TICK_PARTS + 1;
const BOTS: usize = TICK_PARTS + 2;

/// The name of part `i`.
pub fn part_name(i: usize) -> &'static str {
    match i {
        MESSAGES => "messages",
        PACKING => "packing",
        BOTS => "(the bench's own bots)",
        _ => TickPart::ALL.get(i).map_or("?", |p| p.name()),
    }
}

/// Where the time went since [`GamePlanet::begin_measuring`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Costs {
    pub ticks: u64,
    pub part_us: [u64; PARTS],
    pub part_max_us: [u32; PARTS],
}

impl Costs {
    fn add(&mut self, us: [u32; PARTS]) {
        self.ticks += 1;
        for (i, us) in us.into_iter().enumerate() {
            self.part_us[i] += us as u64;
            self.part_max_us[i] = self.part_max_us[i].max(us);
        }
    }

    /// Add another planet's costs.
    pub fn merge(&mut self, other: &Costs) {
        self.ticks += other.ticks;
        for i in 0..PARTS {
            self.part_us[i] += other.part_us[i];
            self.part_max_us[i] = self.part_max_us[i].max(other.part_max_us[i]);
        }
    }

    /// The average time of part `i`, ms a tick.
    pub fn avg_ms(&self, i: usize) -> f64 {
        self.part_us[i] as f64 / 1000.0 / self.ticks.max(1) as f64
    }

    /// The `n` biggest parts on average, biggest first, as "sim 0.31 (worst 4.0), pieces 0.20 (worst 2.1)" in ms.
    pub fn top_text(&self, n: usize) -> String {
        let text = |i: usize| {
            let worst = self.part_max_us[i] as f64 / 1000.0;
            format!("{} {:.2} (worst {worst:.1})", part_name(i), self.avg_ms(i))
        };
        let parts = self.biggest(n).into_iter().map(text);
        parts.collect::<Vec<_>>().join(", ")
    }

    /// The `n` biggest parts as shares of all the time, as "sim 34 %, pieces 20 %".
    pub fn shares_text(&self, n: usize) -> String {
        let all: u64 = self.part_us.iter().sum();
        let text = |i: usize| {
            let share = 100.0 * self.part_us[i] as f64 / all.max(1) as f64;
            format!("{} {share:.0} %", part_name(i))
        };
        let parts = self.biggest(n).into_iter().map(text);
        parts.collect::<Vec<_>>().join(", ")
    }

    /// The numbers of the `n` parts that took the most time, biggest first (parts that took none are left out).
    fn biggest(&self, n: usize) -> Vec<usize> {
        let mut parts: Vec<usize> = (0..PARTS).filter(|&i| self.part_us[i] > 0).collect();
        parts.sort_by_key(|&i| std::cmp::Reverse(self.part_us[i])); // stable: ties keep the tick's order
        parts.truncate(n);
        parts
    }
}

/// The counters that only ever grow, as they were when measuring began.
#[derive(Clone, Copy, Debug, Default)]
struct Before {
    path_px: f64,
    dug_px: u64,
    broken_off: u64,
    cargo_steps: u64,
}

/// A planet: its server, its players and what they cost.
pub struct GamePlanet {
    pub spec: Spec,
    pub built: BuildTimes,
    pub costs: Costs,
    server: Server,
    bots: Vec<Bot>,
    /// Ticks since it was built (the bots' timetable).
    life: u64,
    /// Bytes packed for each player so far, counted here (the server keeps its own count: they must agree).
    packed: Vec<(PlayerId, u64)>,
    before: Before,
    riding_ticks: u64,
    chunks_sum: u64,
}

impl GamePlanet {
    /// Build a planet from its activity's scenario in `scenarios`, with its players on it.
    pub fn build(spec: Spec, scenarios: &Path) -> Result<GamePlanet, String> {
        let started = Instant::now();
        let name = spec.activity.scenario();
        let (session, problem) = Session::start(scenarios.to_path_buf(), name);
        if let Some(p) = problem {
            return Err(format!("{name}: {p}")); // never measure a different world by accident
        }
        let generate = session.generate_time;
        let start = session.start_position();
        let surface = session.surface.clone();
        let server = session.into_server().ok_or("the session had no server")?;
        let mut planet = GamePlanet {
            spec,
            built: BuildTimes::default(),
            costs: Costs::default(),
            server,
            bots: Vec::new(),
            life: 0,
            packed: Vec::new(),
            before: Before::default(),
            riding_ticks: 0,
            chunks_sum: 0,
        };
        planet.server.remove_player(sa_server::LOCAL_PLAYER);
        planet.server.tuning.net.all_players_every_tick = spec.all_positions;
        for i in 0..spec.players {
            planet.add_player(spot(spec.spots, i, spec.players, start, &surface));
        }
        planet.built = BuildTimes {
            total: started.elapsed(),
            generate,
        };
        Ok(planet)
    }

    /// One more player joins at `at` (the middle of its box), like a guest who has just connected.
    pub fn add_player(&mut self, at: (f64, f64)) -> PlayerId {
        let id = self.bots.len() as PlayerId + 1;
        let corner = (at.0 - PLAYER_W as f64 / 2.0, at.1 - PLAYER_H as f64 / 2.0);
        self.server.join_player(id, corner.0, corner.1);
        let width = self.server.world().size().width_px() as f64;
        let number = self.spec.number + id as u64 - 1;
        self.bots
            .push(Bot::new(id, self.spec.activity, at, width, number));
        self.packed.push((id, 0));
        id
    }

    /// Where player `id` is now (the middle of its box).
    pub fn player_at(&self, id: PlayerId) -> Option<(f64, f64)> {
        let p = self.server.players().into_iter().find(|p| p.id == id)?;
        Some((p.x + PLAYER_W as f64 / 2.0, p.y + PLAYER_H as f64 / 2.0))
    }

    /// Start counting costs and deeds from here (after the warm-up).
    pub fn begin_measuring(&mut self) {
        self.costs = Costs::default();
        self.riding_ticks = 0;
        self.chunks_sum = 0;
        self.before = self.counters();
    }

    fn counters(&self) -> Before {
        Before {
            path_px: self.bots.iter().map(|b| b.path_px).sum(),
            dug_px: self.server.crumb_stats().dropped.iter().sum(),
            broken_off: self.server.crumble_stats().broken_off,
            cargo_steps: self.server.cargo_stats().steps,
        }
    }

    /// What players and planet did since [`GamePlanet::begin_measuring`].
    pub fn deeds(&self) -> Deeds {
        let (now, before) = (self.counters(), self.before);
        // Up in the open air: down where the player is, a hill or their own pit may shelter them for a moment.
        let wind = self
            .player_at(1)
            .map(|(x, y)| self.server.wind_at(x, y - 500.0));
        Deeds {
            ticks: self.costs.ticks,
            players: self.bots.len(),
            path_px: now.path_px - before.path_px,
            riding_ticks: self.riding_ticks,
            climb_px: self.bots.first().map_or(0.0, |b| b.highest_px),
            dug_px: now.dug_px - before.dug_px,
            broken_off: now.broken_off - before.broken_off,
            cargo_steps: now.cargo_steps - before.cargo_steps,
            cargo_px: self.server.cargo_stats().total_px,
            chunks_avg: self.chunks_sum as f64 / self.costs.ticks.max(1) as f64,
            crumb_chunks: self.server.sim_stats().crumb_chunks,
            bodies: self.server.pieces().len(),
            wind_px_s: wind.map_or(0.0, |w| w.vx.hypot(w.vy)),
        }
    }

    /// Why this planet's numbers are of an idle planet, if they are.
    pub fn idle_reason(&self) -> Option<String> {
        self.spec.activity.idle_reason(&self.deeds())
    }

    /// The game's own fingerprint of the world and everything moving in it (the one the test scripts compare).
    pub fn fingerprint(&self) -> u64 {
        self.server.fingerprint()
    }

    /// Every player as the server has them now.
    pub fn players(&self) -> Vec<PlayerState> {
        self.server.players()
    }

    /// The server's numbers about player `id`'s messages.
    pub fn net_stats(&self, id: PlayerId) -> Option<ClientNetStats> {
        self.server.client_stats(id)
    }

    /// Bytes packed for player `id` so far, as counted here.
    pub fn packed_bytes(&self, id: PlayerId) -> u64 {
        (self.packed.iter())
            .find(|(p, _)| *p == id)
            .map_or(0, |(_, n)| *n)
    }

    /// What doesn't add up between the pixels there are and the pixels there should be (nothing, or a bug in the
    /// game: no pixel may be made or lost).
    pub fn lost_or_made(&self) -> Vec<sa_server::Mismatch> {
        self.server.conservation().mismatches
    }

    /// Ticks since it was built.
    pub fn life(&self) -> u64 {
        self.life
    }

    /// Tick `n` times on this thread, now, whatever the clock says (warming up; the runs that measure no time).
    pub fn run_ticks(&mut self, n: u64) {
        for _ in 0..n {
            self.one_tick();
        }
    }

    /// One real server tick, its messages packed, everything timed.
    fn one_tick(&mut self) {
        let mut us = [0; PARTS];
        let mut last = Instant::now();
        let mut lap = || {
            let now = Instant::now();
            let us = now.duration_since(last).as_micros() as u32;
            last = now;
            us
        };
        for state in self.server.players() {
            if let Some(bot) = self.bots.iter_mut().find(|b| b.id == state.id) {
                let input = bot.decide(self.life, &state);
                self.server.handle(ClientMsg::Input(state.id, input));
                if bot.id == 1 && state.riding.is_some() {
                    self.riding_ticks += 1;
                }
            }
        }
        for cmd in self.spec.activity.command(self.life) {
            self.server.handle(ClientMsg::Debug(cmd));
        }
        us[BOTS] = lap();
        self.server.tick(); // no messages come back: there is no player on the server's own PC
        let cost = self.server.tick_cost();
        us[..TICK_PARTS].copy_from_slice(&cost.us);
        lap();
        for (id, packed) in &mut self.packed {
            // The link here never fills up: only the player's byte budget holds messages back.
            let messages = self.server.messages_for(*id, sa_net::Room::plenty());
            us[MESSAGES] += lap();
            for m in &messages {
                *packed += codec::encode_server(m).len() as u64;
            }
            us[PACKING] += lap();
        }
        self.chunks_sum += self.server.sim_stats().active_chunks as u64;
        self.costs.add(us);
        self.life += 1;
    }
}

impl Planet for GamePlanet {
    fn step(&mut self) {
        for _ in 0..self.spec.times {
            self.one_tick();
        }
    }
}

/// Where player `i` of `n` appears (the middle of its box).
fn spot(spots: Spots, i: usize, n: usize, start: (f64, f64), surface: &[i64]) -> (f64, f64) {
    let width = surface.len() as f64;
    if i == 0 {
        return start;
    }
    let right = match spots {
        Spots::Crowded => i as f64 * 16.0,
        Spots::Spread => (width * i as f64 / n as f64).floor(),
    };
    let x = (start.0 + right).rem_euclid(width);
    let ground = surface.get(x as usize).copied().unwrap_or(0) as f64;
    (x, ground - 24.0) // a little above the ground, like the scenario's own start
}
