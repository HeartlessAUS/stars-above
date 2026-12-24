//! # Playing together over UDP, from the session's side (M7 step C, G-0017)
//!
//! **What it's for.** Steps A–B joined a guest in memory (the test harness). This file is what a real game window
//! needs on top, so the window code stays small:
//! - **Hosting over UDP** ([`Session::host_on_udp`]): the built-in server's guests connect from another window on
//!   this PC (`127.0.0.1`, port 7777 or the next free one). **Stop hosting** ([`Session::stop_hosting`]) tells every
//!   guest "the host has left" and takes their players out.
//! - **Joining over UDP** ([`Session::join_udp`]): a guest session whose link is a real socket.
//! - **Leaving** ([`Session::leave_game`]): closing the window tells the other side at once (netcode's goodbye), not
//!   after netcode's 15 s silence.
//! - **Other players, drawn smoothly** ([`Others`], [`Session::others_draw`]): each other player is blended from its
//!   last position to the newest over as many ticks as the gap between them. WHY over the gap: on UDP, positions can
//!   arrive bunched or a tick late; blending over one tick would make them jump and then stand still. Since HS-0 the
//!   gap is each player's own: far players' positions come less often, and one that isn't in a message is still there.
//!   Only the server's `PlayerLeft` takes a player away.
//! - **What the F5 Network tab shows** ([`Session::guest_rows`], [`Session::join_banner`]).

use super::Session;
pub use sa_link::udp::new_person_key; // HS-0: for the window's own key file
use sa_link::{NetHost, NetJoin};
use sa_net::{HostStats, PlayerId, PlayerState};
use sa_server::{NET_BUDGET_MAX_KB, TICK_DT};
use sa_world::shortest_dx;
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;

/// renet's own per-connection allowance on both ends: the top of the F5 budget range, so renet never throttles
/// (our outbox keeps to the budget; see `Session::start_hosting`).
fn renet_allowance() -> u32 {
    (NET_BUDGET_MAX_KB * 1000) as u32
}

/// One guest's line on the host's F5 Network tab.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GuestRow {
    pub id: PlayerId,
    /// Payload bytes sent to it in the last second, and the most in any second.
    pub bytes_per_s: u64,
    pub peak_per_s: u64,
    /// Chunks waiting in its outbox, and how long the oldest has waited (seconds).
    pub waiting_chunks: usize,
    pub oldest_wait_s: f64,
    /// renet's round-trip time (ms) and packet loss (%).
    pub rtt_ms: f64,
    pub loss_pct: f64,
}

/// One other player as drawn: blended from `from` to `to` over `gap` ticks, `since` ticks after `to` arrived.
#[derive(Clone, Copy, Debug)]
struct Blend {
    from: PlayerState,
    to: PlayerState,
    gap: f64,
    since: f64,
    /// The server tick `to` is from (HS-0: each player has its own now).
    tick: u64,
}

impl Blend {
    /// Where the blend is now, `frac` into the next tick, on a planet `width` px round: the spot and, while both ends
    /// are aboard one ship, the feet on its deck.
    fn now(&self, frac: f64, width: f64) -> PlayerState {
        let a = ((self.since + frac) / self.gap).clamp(0.0, 1.0);
        let (from, to) = (&self.from, &self.to);
        let aboard = match (from.aboard, to.aboard) {
            (Some((s, u0, v0)), Some((ship, u, v))) if s == ship => {
                Some((ship, u0 + (u - u0) * a as f32, v0 + (v - v0) * a as f32))
            }
            (_, there) => there,
        };
        PlayerState {
            x: (from.x + shortest_dx(from.x, to.x, width) * a).rem_euclid(width),
            y: from.y + (to.y - from.y) * a,
            aboard,
            ..*to
        }
    }
}

/// A position or a goodbye at most this many ticks older than what we know is late and ignored (UDP: 2 s). Older still,
/// it is no late message but another world, whose ticks started again.
const LATE_TICKS: u64 = 120;

/// Is news from `tick` older than what we know from `known`? (See [`LATE_TICKS`].)
fn is_late(tick: u64, known: u64) -> bool {
    known > tick && known - tick <= LATE_TICKS
}

/// Every other player's blend (see the file header). Ours is drawn by `Session::player_draw_pos` as before.
#[derive(Clone, Debug, Default)]
pub(super) struct Others {
    list: BTreeMap<PlayerId, Blend>,
    /// The server tick of the latest positions.
    last_tick: Option<u64>,
    /// HS-0: who has left, and after which tick: a position from before that, arriving late, brings nobody back.
    gone: BTreeMap<PlayerId, u64>,
}

impl Others {
    /// A local tick went by.
    pub(super) fn tick(&mut self) {
        for b in self.list.values_mut() {
            b.since += 1.0;
        }
    }

    /// New positions (server tick `tick`, a planet `width` px round): each other player in them blends from where it is
    /// drawn now to here, over the ticks since ITS last position (HS-0: far players come less often). Players not in
    /// the list are only not due: they stay until [`Others::left`]. Returns the positions that count, ours included:
    /// not those that arrived late.
    ///
    /// WHY the blend may take longer than the ticks since: someone far away is drawn up to a quarter of a second
    /// behind. As they come near and every tick brings a position, the blend gets half a tick shorter each time, so
    /// they catch up at no more than twice their speed; without it they would jump. (A whole tick shorter each time
    /// ends at four times their speed.)
    pub(super) fn arrived(
        &mut self,
        tick: u64,
        mut players: Vec<PlayerState>,
        me: PlayerId,
        width: f64,
    ) -> Vec<PlayerState> {
        players.retain(|p| {
            let had = self.list.get(&p.id).map(|b| b.tick);
            let gone = self.gone.get(&p.id).map(|&t| t + 1); // the tick they left at is late too
            !(had.is_some_and(|t| is_late(tick, t)) || gone.is_some_and(|t| is_late(tick, t)))
        });
        self.last_tick = Some(tick);
        for p in players.iter().filter(|p| p.id != me) {
            self.gone.remove(&p.id);
            let new = match self.list.get(&p.id) {
                Some(b) => Blend {
                    from: b.now(0.0, width),
                    to: *p,
                    gap: (tick.saturating_sub(b.tick) as f64)
                        .max(b.gap - 0.5)
                        .max(1.0),
                    since: 0.0,
                    tick,
                },
                None => Blend {
                    from: *p,
                    to: *p,
                    gap: 1.0,
                    since: 0.0,
                    tick,
                },
            };
            self.list.insert(p.id, new);
        }
        players
    }

    /// The server says player `id` left after `tick`. False if that is old news: they have come back since.
    pub(super) fn left(&mut self, id: PlayerId, tick: u64) -> bool {
        let back = self.list.get(&id).is_some_and(|b| is_late(tick, b.tick));
        if !back {
            self.list.remove(&id);
            self.gone.insert(id, tick);
        }
        !back
    }

    /// HS-0 (detector #41): the player we have heard nothing of for the longest, and for how many server ticks.
    pub(super) fn quietest(&self) -> Option<(PlayerId, u64)> {
        let now = self.last_tick?;
        (self.list.iter())
            .map(|(&id, b)| (id, now.saturating_sub(b.tick)))
            .max_by_key(|&(_, quiet)| quiet)
    }

    /// A new world (a `Welcome`, or another one loaded): nobody to blend from.
    pub(super) fn clear(&mut self) {
        *self = Others::default();
    }

    /// Where to draw each other player (top-left of its box): `frac` = how far into the next tick we are (0–1).
    fn draw(&self, frac: f64, width: f64) -> Vec<(PlayerId, f64, f64, i8)> {
        (self.list.iter())
            .map(|(&id, b)| {
                let p = b.now(frac, width);
                (id, p.x, p.y, p.facing)
            })
            .collect()
    }

    /// Spike 1 M3 (B4): player `id`'s feet aboard a ship, `(ship, u, v)` in the ship's own pixels, blended like its
    /// spot when its last two positions were aboard the same ship (`session/aboard_view.rs` draws it). None when it
    /// isn't aboard.
    pub(super) fn aboard_feet(&self, id: PlayerId, frac: f64) -> Option<(u32, f64, f64)> {
        let b = self.list.get(&id)?;
        let (ship, u, v) = b.to.aboard?;
        let (u, v) = (u as f64, v as f64);
        match b.from.aboard {
            Some((s, u0, v0)) if s == ship => {
                let a = ((b.since + frac) / b.gap).clamp(0.0, 1.0);
                let (u0, v0) = (u0 as f64, v0 as f64);
                Some((ship, u0 + (u - u0) * a, v0 + (v - v0) * a))
            }
            _ => Some((ship, u, v)), // just came aboard: no blend across the handover
        }
    }
}

impl Session {
    /// Start hosting over UDP on 127.0.0.1: `port`, or the next free one (`tries` ports in all). Returns the address
    /// guests join. Already hosting: the address it has. A guest can't host (it has no server).
    pub fn host_on_udp(
        &mut self,
        build: &str,
        port: u16,
        tries: u16,
    ) -> Result<SocketAddr, String> {
        if let Some(addr) = self.host.as_deref().and_then(NetHost::addr) {
            return Ok(addr);
        }
        self.bring_server_home(); // G-0037: hosting runs in plain mode (the network ends live on this thread)
        let Some(server) = self.server.as_ref() else {
            return Err("you joined someone else's game: only its host can host".into());
        };
        if self.host.is_some() {
            return Err("already hosting in memory (a test run)".into());
        }
        let host = NetHost::udp(
            build,
            renet_allowance(),
            server.tuning.net.max_players,
            port,
            tries,
        )?;
        let addr = host.addr().ok_or("the host has no address")?;
        self.host = Some(Box::new(host)); // fix run 5: boxed, so a Session stays small (session.rs)
        Ok(addr)
    }

    /// Stop hosting: every guest is told "the host has left" and disconnected, and their players are taken out of
    /// the world. Alone afterwards (the F5 "Host" button starts again).
    pub fn stop_hosting(&mut self) {
        let Some(mut host) = self.host.take() else {
            return;
        };
        let guests = host.players();
        host.shutdown();
        if let Some(server) = self.server.as_mut() {
            for id in guests {
                server.remove_player(id);
            }
        }
    }

    /// A guest session joining the game hosted at `addr` (127.0.0.1 only) over UDP, as program build `build` and as the
    /// person with key `person` (HS-0: the host gives them the player number they had there before; 0 = a stranger).
    /// The world arrives a few ticks later ([`Session::join_banner`] says how far it has got).
    pub fn join_udp(
        scenario_dir: PathBuf,
        build: &str,
        person: sa_net::PersonKey,
        addr: SocketAddr,
    ) -> Result<Session, String> {
        let join = NetJoin::udp(build, addr, renet_allowance())?.as_person(person);
        Ok(Session::guest(scenario_dir, join))
    }

    /// The window is closing: a guest says goodbye to its host; a host tells its guests it has left.
    pub fn leave_game(&mut self) {
        if let Some(g) = self.guest.as_mut() {
            g.join.leave();
        }
        self.stop_hosting();
    }

    /// The UDP address of this game: where guests join (hosting), or the host we joined (a guest). None alone or in
    /// memory.
    pub fn net_addr(&self) -> Option<SocketAddr> {
        match (&self.host, &self.guest) {
            (Some(h), _) => h.addr(),
            (_, Some(g)) => g.join.server_addr(),
            _ => None,
        }
    }

    /// One row per connected guest for the host's F5 Network tab (empty unless hosting).
    pub fn guest_rows(&self) -> Vec<GuestRow> {
        let (Some(host), Some(server)) = (self.host.as_ref(), self.srv()) else {
            return Vec::new();
        };
        (host.players().into_iter())
            .map(|id| {
                let out = server.client_stats(id).unwrap_or_default();
                let link = host.link_stats(id).unwrap_or_default();
                GuestRow {
                    id,
                    bytes_per_s: out.bytes_per_s,
                    peak_per_s: out.peak_per_s,
                    waiting_chunks: out.waiting_chunks,
                    oldest_wait_s: out.oldest_wait as f64 * TICK_DT,
                    rtt_ms: link.rtt_s * 1000.0,
                    loss_pct: link.loss * 100.0,
                }
            })
            .collect()
    }

    /// The host's numbers, as this guest was last sent them (None unless a guest, or before the first arrives).
    pub fn host_stats(&self) -> Option<HostStats> {
        self.guest.as_ref().and_then(|g| g.host_stats)
    }

    /// What a guest's window shows big in the middle: "Joining 127.0.0.1:7777…", "Joining… 63%", or why it isn't in
    /// the game ("The host has left"). None once it's playing (and always alone or hosting).
    pub fn join_banner(&self) -> Option<String> {
        let g = self.guest.as_ref()?;
        if let Some(why) = &g.problem {
            return Some(capitalised(why));
        }
        if !g.welcomed {
            return Some(match g.join.server_addr() {
                Some(a) => format!("Joining {a}…"),
                None => "Joining…".into(),
            });
        }
        g.catch_up_percent().map(|p| format!("Joining… {p}%"))
    }

    /// HS-0 (detector #41): the other player we heard nothing of for the longest, and for how many server ticks.
    pub fn quietest_player(&self) -> Option<(PlayerId, u64)> {
        self.others.quietest()
    }

    /// Every other player (not ours) and where to draw it (top-left of its box, blended between positions; see the
    /// file header), with the way it faces. Spike 1 M3 (B4): one aboard a ship stands on OUR drawn copy of its deck
    /// (`session/aboard_view.rs`).
    pub fn others_draw(&self) -> Vec<(PlayerId, f64, f64, i8)> {
        let width = self.world.size().width_px() as f64;
        let frac = self.left_over / TICK_DT;
        let mut list = self.others.draw(frac, width);
        for (id, x, y, _) in &mut list {
            let feet = self.others.aboard_feet(*id, frac);
            if let Some(spot) = feet.and_then(|f| self.aboard_draw_spot(f)) {
                (*x, *y) = spot;
            }
        }
        list
    }
}

/// "the host has left" → "The host has left".
fn capitalised(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(first) => first.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(id: PlayerId, x: f64) -> PlayerState {
        PlayerState {
            id,
            x,
            ..PlayerState::default()
        }
    }

    #[test]
    fn another_player_blends_over_the_gap_and_never_jumps() {
        let mut o = Others::default();
        o.arrived(10, vec![at(0, 0.0), at(1, 100.0)], 0, 1000.0);
        assert_eq!(
            o.draw(0.5, 1000.0),
            vec![(1, 100.0, 0.0, 0)],
            "only the other one"
        );
        // The next positions come 3 ticks later (two were lost or late): blend over all 3.
        o.arrived(13, vec![at(0, 0.0), at(1, 130.0)], 0, 1000.0);
        assert_eq!(o.draw(0.0, 1000.0)[0].1, 100.0, "starts where it was");
        o.tick();
        assert_eq!(o.draw(0.5, 1000.0)[0].1, 115.0, "half way after 1.5 ticks");
        o.tick();
        o.tick();
        assert_eq!(o.draw(0.9, 1000.0)[0].1, 130.0, "there, and stays");
        // Across the wrap seam it goes the short way round.
        let mut o = Others::default();
        o.arrived(14, vec![at(1, 995.0)], 0, 1000.0);
        o.arrived(15, vec![at(1, 5.0)], 0, 1000.0);
        let x = o.draw(0.5, 1000.0)[0].1;
        assert!(!(10.0..=990.0).contains(&x), "the short way: {x}");
    }

    /// HS-0: a player who isn't in a message is still there; only the server's word takes them away, and late messages
    /// on either lane change nothing.
    #[test]
    fn nobody_blinks_out_until_the_server_says_they_left() {
        let mut o = Others::default();
        let seen = |o: &Others| o.draw(0.0, 1000.0).len();
        o.arrived(10, vec![at(0, 0.0), at(1, 100.0)], 0, 1000.0);
        for tick in 11..25 {
            o.tick();
            o.arrived(tick, vec![at(0, 0.0)], 0, 1000.0);
            assert_eq!(seen(&o), 1, "tick {tick}");
        }
        assert_eq!(o.quietest(), Some((1, 14)));
        assert!(o.left(1, 24));
        assert_eq!(seen(&o), 0);
        // A position from before they left, late: they don't come back as a ghost.
        assert!(o.arrived(24, vec![at(1, 100.0)], 0, 1000.0).is_empty());
        assert_eq!(seen(&o), 0);
        // They come back; the goodbye from last time, sent again and late, doesn't take them out.
        o.arrived(30, vec![at(1, 200.0)], 0, 1000.0);
        assert!(!o.left(1, 24));
        assert_eq!(seen(&o), 1);
        // An older position doesn't pull them back.
        assert!(o.arrived(29, vec![at(1, 500.0)], 0, 1000.0).is_empty());
        // Another world, whose ticks start again: everything counts.
        assert_eq!(o.arrived(2000, vec![at(1, 1.0)], 0, 1000.0).len(), 1);
        assert_eq!(o.arrived(3, vec![at(1, 2.0)], 0, 1000.0).len(), 1);
    }

    /// HS-0: a runner (3 px a tick) heard of every 15 ticks, then every tick as they come near: drawn moving all the
    /// time, never by more than twice their speed in one tick.
    #[test]
    fn a_far_player_coming_near_never_jumps() {
        let mut o = Others::default();
        let mut last: Option<f64> = None;
        for tick in 0..200_u64 {
            o.tick();
            if tick < 91 && tick % 15 == 0 || tick >= 91 {
                o.arrived(tick, vec![at(1, 100.0 + 3.0 * tick as f64)], 0, 10_000.0);
            }
            let x = o.draw(0.0, 10_000.0)[0].1;
            if let Some(was) = last.filter(|_| tick > 16) {
                let step = x - was;
                assert!((1.5..=6.0).contains(&step), "tick {tick}: {step}");
            }
            last = Some(x);
        }
    }

    #[test]
    fn reasons_start_with_a_capital() {
        assert_eq!(capitalised("the host has left"), "The host has left");
        assert_eq!(capitalised(""), "");
    }
}
