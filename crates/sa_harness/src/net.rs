//! # The harness's network side (M7, G-0017): bytes per client, and two clients in one process
//!
//! **Bytes.** Every client's outbox lives on the host's server. After each tick the runner reads how many bytes each
//! client was sent ([`sa_client::session::Session::net_stats`]) and keeps the list, so a check can ask for the most
//! bytes in any 60 ticks in a row since a `Mark` (`BytesPerSecond`), and the PASS line can show each client's total,
//! peak and average. Client 0 is the session's own player on the in-process link (no budget): its bytes are what the
//! same messages would cost on the wire.
//!
//! **Two clients** (`clients: 2` in a script): the script's session hosts, and [`Guests`] holds the guests: real
//! guest sessions (no server of their own) joined through renet's in-memory pair. No sockets and no clock, so every
//! run sends the same bytes. One tick, always in this order (G-0017 "Proof"):
//!
//! ```text
//!   each guest sends its input ─► packets move ─► the host reads them, ticks, sends each guest its outbox
//!   ─► packets move ─► each guest applies what arrived
//! ```
//!
//! Client n is player n: guests join in order (a script that joins client 2 before client 1 would swap them).

use sa_client::session::Session;
use sa_net::{PlayerInput, PlayerState};
use sa_world::WorldSize;
use serde::Serialize;

/// Ticks in one second.
pub const SECOND: usize = 60;

/// The most clients a script may ask for (the host included): F5 "most players" tops out at 8.
pub const MOST_CLIENTS: u32 = 8;

/// The build name every harness client says in its `Hello` (they're all this same program).
pub const BUILD: &str = "harness";

/// The guests of a two-client run: client n is `list[n - 1]` (None before it joins and after it leaves).
pub struct Guests {
    list: Vec<Option<Session>>,
}

impl Guests {
    /// Room for `n` guests (0 = an ordinary one-client script).
    pub fn new(n: usize) -> Guests {
        Guests {
            list: (0..n).map(|_| None).collect(),
        }
    }

    /// The script starts: if it has guests, the host starts hosting and every guest that has no `Join` step later
    /// (`late`) joins now.
    pub fn start(&mut self, host: &mut Session, late: &[u32]) -> Result<(), String> {
        if self.list.is_empty() {
            return Ok(());
        }
        host.start_hosting(BUILD);
        for n in 1..=self.list.len() as u32 {
            if !late.contains(&n) {
                self.join(host, n)?;
            }
        }
        Ok(())
    }

    /// Client `n` joins now: a guest session connected to the host in memory. It's welcomed a tick or two later.
    pub fn join(&mut self, host: &mut Session, n: u32) -> Result<(), String> {
        let slot = self.slot(n)?;
        if self.list[slot].is_some() {
            return Err(format!("Join({n}): client {n} has already joined"));
        }
        let Some(link) = host.net_host_mut() else {
            return Err(format!("Join({n}): the script needs `clients: 2` or more"));
        };
        // HS-0: client n is always the same person, so it is player n again when it comes back.
        let join = link.add_memory_guest(BUILD).as_person(n as u128);
        self.list[slot] = Some(Session::guest(host.scenario_dir.clone(), join));
        Ok(())
    }

    /// Client `n` leaves now (closes its window): both ends find out at once.
    pub fn leave(&mut self, host: &mut Session, n: u32) -> Result<(), String> {
        let slot = self.slot(n)?;
        let Some(mut guest) = self.list[slot].take() else {
            return Err(format!("Leave({n}): client {n} isn't in the game"));
        };
        if let (Some(link), Some(join)) = (host.net_host_mut(), guest.net_join_mut()) {
            sa_link::leave(link, join);
        }
        Ok(())
    }

    /// Where client `c`'s own player is (as that client was last told; default before it's welcomed).
    pub fn me(&self, c: u32) -> PlayerState {
        self.get(c).map(Session::me).unwrap_or_default()
    }

    /// One tick for everyone, in the order in the file header. Without guests: just the host's tick, as before M7.
    /// Returns how long the host's own tick took (its server and outboxes; `TickBudget`): the guests' work is
    /// theirs (a joining guest builds the whole planet, a few hundred ms, in its own window).
    pub fn tick(
        &mut self,
        host: &mut Session,
        input: PlayerInput,
        guest_inputs: &[PlayerInput],
    ) -> std::time::Duration {
        if host.net_host_mut().is_none() {
            let started = std::time::Instant::now();
            host.step(input);
            return started.elapsed();
        }
        for (g, i) in self.list.iter_mut().zip(guest_inputs) {
            if let Some(g) = g {
                g.step(*i);
                move_packets(host, g);
            }
        }
        let started = std::time::Instant::now();
        host.step(input);
        let host_time = started.elapsed();
        for g in self.list.iter_mut().flatten() {
            move_packets(host, g);
            g.net_receive();
        }
        host_time
    }

    /// Everything that keeps the guests from equalling the server now (empty = they all agree): not welcomed yet,
    /// a different world, different pieces.
    pub fn differences(&self, host: &Session) -> Vec<String> {
        let mut out = Vec::new();
        for (i, g) in self.list.iter().enumerate() {
            let Some(g) = g else {
                continue;
            };
            let n = i + 1;
            let status = g.guest_status().unwrap_or_default();
            if let Some(why) = status.problem {
                out.push(format!("client {n} isn't in the game: {why}"));
            } else if !status.welcomed {
                out.push(format!("client {n} hasn't been welcomed yet"));
            } else if g.world.fingerprint() != host.server_fingerprint() {
                let diff = chunks_differing(g, host);
                let first: Vec<String> = diff.iter().take(4).map(|c| format!("{c:?}")).collect();
                out.push(format!(
                    "client {n}'s world differs ({} chunks differ from the host's copy, e.g. {})",
                    diff.len(),
                    first.join(" ")
                ));
            } else if let Some(why) = pieces_differ(g, host) {
                out.push(format!("client {n}'s pieces differ: {why}"));
            }
        }
        out
    }

    /// Spike 1 M3 run 5b (E-0023): what keeps the guests from being merely behind (empty = each is only waiting for
    /// chunks on their way, none for more than `max_ticks`; see `Check::GuestsBehind`).
    pub fn behind(&self, host: &Session, max_ticks: u64) -> Vec<String> {
        let now = host.tick_count();
        let mut out = Vec::new();
        for (i, g) in self.list.iter().enumerate() {
            let Some(g) = g else {
                continue;
            };
            let n = i + 1;
            let status = g.guest_status().unwrap_or_default();
            if let Some(why) = status.problem {
                out.push(format!("client {n} isn't in the game: {why}"));
                continue;
            }
            if !status.welcomed {
                out.push(format!("client {n} hasn't been welcomed yet"));
                continue;
            }
            for c in chunks_differing(g, host) {
                match host.chunk_waiting_since(n as u32, c) {
                    Some(since) if now - since <= max_ticks => {}
                    Some(since) => out.push(format!(
                        "client {n}: chunk {c:?} has waited {} ticks",
                        now - since
                    )),
                    None => out.push(format!(
                        "client {n}: chunk {c:?} differs and nothing is on its way"
                    )),
                }
            }
            if let Some(why) = pieces_missing(g, host) {
                out.push(format!("client {n}'s pieces differ: {why}"));
            }
        }
        out
    }

    /// Does client `c` know where `player` is? (Client 0 is the host: the server knows everyone.)
    pub fn sees(&self, host: &Session, c: u32, player: u32) -> bool {
        let who = if c == 0 { Some(host) } else { self.get(c) };
        who.is_some_and(|s| s.all_players().iter().any(|p| p.id == player))
    }

    /// Client `c`'s copy of `player`'s state, if it has one (M5: does it show them riding a ship?).
    pub fn seen_state(&self, host: &Session, c: u32, player: u32) -> Option<sa_net::PlayerState> {
        let who = if c == 0 { Some(host) } else { self.get(c) };
        who.and_then(|s| s.all_players().into_iter().find(|p| p.id == player))
    }

    /// How many flying particles client `c` is drawing now: those in the last `ParticleFrame` its outbox sent it (M4
    /// slices 3–4 through M7's outboxes; client 0 = the host's own view). 0 for a client that isn't in.
    pub fn particles_drawn(&self, host: &Session, c: u32) -> usize {
        let who = if c == 0 { Some(host) } else { self.get(c) };
        who.map_or(0, |s| s.particles.len())
    }

    /// Spike 1 M2 run 2: every client's waves this tick (client 0 = the host's own window), for the water checks:
    /// its springs, the wave bytes its outbox has sent in all, and whether its springs equal the server's exactly.
    pub fn wave_views(&self, host: &Session) -> Vec<crate::water_checks::WaveView> {
        let server = host.server_springs();
        (0..=self.list.len() as u32)
            .map(|c| {
                let who = if c == 0 { Some(host) } else { self.get(c) };
                crate::water_checks::WaveView {
                    springs: who.map_or(0, |s| s.waves.springs.len()),
                    wave_bytes: host.net_stats(c).map_or(0, |n| n.wave_bytes),
                    matches: who.is_some_and(|s| Some(&s.waves.springs) == server),
                    // Gravity everywhere S2 (`WavesMatchLate`).
                    stepped_to: who.map_or(0, |s| s.waves.stepped_to()),
                    springs_hash: who
                        .map_or(0, |s| crate::water_checks::springs_hash(&s.waves.springs)),
                    g: who.map_or(0, |s| s.waves.last_g()),
                }
            })
            .collect()
    }

    /// Client `c`'s session (None for the host's own client 0, or a client that isn't in). Run 3: also `heat_seen`.
    pub(crate) fn get(&self, c: u32) -> Option<&Session> {
        (c as usize)
            .checked_sub(1)
            .and_then(|i| self.list.get(i)?.as_ref())
    }

    /// Spike 1 M4 slice 4: client `c`'s session, to keep its window's own wind up to date (drawing only).
    pub(crate) fn get_mut(&mut self, c: u32) -> Option<&mut Session> {
        let i = (c as usize).checked_sub(1)?;
        self.list.get_mut(i)?.as_mut()
    }

    /// Spike 1 M1 run 3: how many guest places this run has (joined or not).
    pub fn count(&self) -> usize {
        self.list.len()
    }

    /// Client `n`'s place in the list, or why there's none.
    fn slot(&self, n: u32) -> Result<usize, String> {
        match (n as usize).checked_sub(1) {
            Some(i) if i < self.list.len() => Ok(i),
            _ => Err(format!(
                "client {n}: this script has clients 1..={} besides the host",
                self.list.len()
            )),
        }
    }
}

/// Move the waiting packets both ways between the host and one in-memory guest.
fn move_packets(host: &mut Session, guest: &mut Session) {
    if let (Some(link), Some(join)) = (host.net_host_mut(), guest.net_join_mut()) {
        sa_link::exchange(link, join);
    }
}

/// Which chunks of the guest's world differ from the host's own copy (for the failure message).
fn chunks_differing(guest: &Session, host: &Session) -> Vec<(i64, i64)> {
    let size = host.world.size();
    (0..size.chunks_y as i64)
        .flat_map(|cy| (0..size.chunks_x as i64).map(move |cx| (cx, cy)))
        .filter(|&(cx, cy)| guest.world.chunk_cells(cx, cy) != host.world.chunk_cells(cx, cy))
        .collect()
}

/// Run 5b (E-0023): does the guest have every piece the server has, with the same pixels? (Poses may lag a few
/// ticks.) None if so, else what differs.
fn pieces_missing(guest: &Session, host: &Session) -> Option<String> {
    let server = host.server_pieces();
    if server.len() != guest.pieces.len() {
        return Some(format!(
            "{} pieces on the client, {} on the server",
            guest.pieces.len(),
            server.len()
        ));
    }
    let bad = (server.values()).find(|sp| {
        !guest
            .pieces
            .get(&sp.id)
            .is_some_and(|cp| cp.cells == sp.bitmap.cells)
    });
    bad.map(|sp| format!("piece {}'s pixels differ", sp.id))
}

/// Does the guest have exactly the server's pieces (ids, pixels, poses)? None if so, else what differs.
fn pieces_differ(guest: &Session, host: &Session) -> Option<String> {
    let server = host.server_pieces();
    if server.len() != guest.pieces.len() {
        return Some(format!(
            "{} pieces on the client, {} on the server",
            guest.pieces.len(),
            server.len()
        ));
    }
    let bad = server.values().find(|sp| {
        !guest.pieces.get(&sp.id).is_some_and(|cp| {
            cp.cells == sp.bitmap.cells
                && (cp.pose.x, cp.pose.y, cp.pose.angle) == (sp.pose.x, sp.pose.y, sp.pose.angle)
        })
    });
    bad.map(|sp| format!("piece {} differs", sp.id))
}

/// How far apart two chunks are, in chunks: the larger of across (the short way round the planet) and up/down.
pub fn chunk_distance(a: (i64, i64), b: (i64, i64), size: WorldSize) -> u64 {
    let w = size.chunks_x as i64;
    let dx = (a.0 - b.0).rem_euclid(w);
    let across = dx.min(w - dx);
    across.max((a.1 - b.1).abs()) as u64
}

/// Keep the longest wait seen at each distance: `worst[d]` = the longest any item `d` chunks from the player (`at`)
/// has waited. `waits` is each waiting item's chunk and ticks waited so far.
pub fn note_waits(
    worst: &mut Vec<u64>,
    at: (i64, i64),
    waits: Vec<((i64, i64), u64)>,
    size: WorldSize,
) {
    for (c, waited) in waits {
        let d = chunk_distance(at, c, size) as usize;
        if worst.len() <= d {
            worst.resize(d + 1, 0);
        }
        worst[d] = worst[d].max(waited);
    }
}

/// The longest wait within `radius` chunks (0 if nothing waited).
pub fn worst_within(worst: Option<&Vec<u64>>, radius: u32) -> u64 {
    worst.map_or(0, |w| {
        w.iter()
            .take(radius as usize + 1)
            .copied()
            .max()
            .unwrap_or(0)
    })
}

/// The PASS line's part for `WaitUntilAgree`: `, agreed after 12 ticks` (nothing if there was none).
pub fn agree_text(ticks: &[u64]) -> String {
    if ticks.is_empty() {
        return String::new();
    }
    let list: Vec<String> = ticks.iter().map(u64::to_string).collect();
    format!(", agreed after {} ticks", list.join(" + "))
}

/// One client's bytes over a run (the PASS line and the saved report).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct NetBytes {
    /// Which client: 0 = the session's own player, 1… = guests.
    pub client: u32,
    /// Every byte sent to it.
    pub total: u64,
    /// The most bytes in any 60 ticks in a row.
    pub peak_per_s: u64,
    /// The total over the run's seconds.
    pub avg_per_s: u64,
}

/// The most bytes in any [`SECOND`] ticks in a row (with fewer ticks than that: all of them).
pub fn peak_window(per_tick: &[u64]) -> u64 {
    if per_tick.len() <= SECOND {
        return per_tick.iter().sum();
    }
    let mut sum: u64 = per_tick[..SECOND].iter().sum();
    let mut best = sum;
    for i in SECOND..per_tick.len() {
        sum = sum + per_tick[i] - per_tick[i - SECOND];
        best = best.max(sum);
    }
    best
}

/// A client's numbers from its bytes per tick.
pub fn net_bytes(client: u32, per_tick: &[u64]) -> NetBytes {
    let total: u64 = per_tick.iter().sum();
    NetBytes {
        client,
        total,
        peak_per_s: peak_window(per_tick),
        avg_per_s: average_per_second(per_tick),
    }
}

/// Spike 1 M1 run 3 (`BytesAverage`): the average bytes a second over these ticks (under a second counts as one).
pub fn average_per_second(per_tick: &[u64]) -> u64 {
    let total: u64 = per_tick.iter().sum();
    let seconds = (per_tick.len() as f64 / SECOND as f64).max(1.0);
    (total as f64 / seconds).round() as u64
}

/// Spike 1 M1 run 3 (`SeesHeat`): how hot ship `ship` looks to client `c` now (0 = the host's own window; a guest's
/// comes from the server's `ShipHeat` news). 0 for a client that isn't in the game.
pub fn heat_seen(guests: &Guests, host: &Session, c: u32, ship: u32) -> f64 {
    if c == 0 {
        return host.ship_heat(ship);
    }
    guests.get(c).map_or(0.0, |g| g.ship_heat(ship))
}

/// The PASS line's part for the bytes: `bytes P0 12345 B (peak 900 B/s, avg 300 B/s)`, one per client.
pub fn bytes_text(net: &[NetBytes]) -> String {
    net.iter()
        .map(|n| {
            format!(
                "P{} {} B (peak {} B/s, avg {} B/s)",
                n.client, n.total, n.peak_per_s, n.avg_per_s
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_peak_is_the_busiest_60_ticks() {
        let mut ticks = vec![0u64; 200];
        ticks[100] = 500;
        ticks[150] = 700;
        assert_eq!(peak_window(&ticks), 1200, "both inside one 60-tick window");
        ticks[150] = 0;
        ticks[170] = 700;
        assert_eq!(
            peak_window(&ticks),
            700,
            "71 ticks apart: never in one window"
        );
        assert_eq!(peak_window(&[5, 5]), 10, "short runs: everything");
        let n = net_bytes(1, &[10; 120]);
        assert_eq!((n.total, n.peak_per_s, n.avg_per_s), (1200, 600, 600));
    }
}
