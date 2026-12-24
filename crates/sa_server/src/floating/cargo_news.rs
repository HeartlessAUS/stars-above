//! # Room cargo on every window: what the guests are told about the grains in rooms (plan G-0056, slice 4)
//!
//! **What it's for.** The host's window reads its own server, so it can draw the sand and crumbs lying in a ship's
//! rooms. A guest has no server: it is sent each body's cargo grid (`sa_net::RoomCargoNews`: the grid as byte runs),
//! and draws the grains from it exactly as the host does (`sa_client` `session/room_view.rs`).
//!
//! ```text
//!   end of tick (send_room_news), every ROOM_WATER_EVERY ticks, only while guests are here:
//!     each body whose grains moved (its grid's version or count changed) ─► its runs ─► differ from what was sent?
//!       ─► one RoomCargo { tick, bodies } to every guest, just BEFORE that tick's RoomWater
//!     a body emptied of grains ─► its news with no runs (the guest forgets that body's cargo)
//!   a guest joins (welcome_rooms) ─► every body holding grains, whole
//! ```
//!
//! WHY on the room water's rhythm and in the same batch: the room water news already says which room pixels the
//! water can't use (its `covered` runs include the pixels grains lie on), and a guest draws water and grains from
//! the same tick's two messages, so they never overlap on its screen.
//! WHY only while guests are here: with nobody to tell, working out runs is wasted time on the host's every 4th tick.
//! A guest that joins later is sent everything whole anyway.
//! WHY world lane (`push_must`, through `tell_guests`): cargo is matter (it weighs, you stand on it), not a look.
//!
//! **Numbers for the harness and F3** ([`CargoNewsStats`]): messages and bytes sent to ONE guest since the start, and
//! each body's bytes in this tick's message (the plan's budget: ≤ 20 KB/s a body while it pours).

use crate::Server;
use sa_net::{PlayerId, RoomCargoNews, ServerMsg, codec};
use std::collections::{BTreeMap, BTreeSet};

/// One body's cargo as last sent: its grid's version and grain count then, and the runs.
type SentCargo = (u64, u32, Vec<(u8, u32)>);

/// What the guests were last told about room cargo (in `room_news::RoomNewsState`).
#[derive(Clone, Debug, Default)]
pub(crate) struct CargoNewsState {
    sent: BTreeMap<u32, SentCargo>,
    stats: CargoNewsStats,
}

/// Room cargo news numbers (the harness's `CargoNewsBytes`, F3). Bytes are what ONE guest is sent (every guest gets
/// the same messages).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CargoNewsStats {
    /// `RoomCargo` messages sent since the start, and their bytes.
    pub msgs: u64,
    pub bytes: u64,
    /// This tick's message: each body in it and its bytes (a one-body message's size). Empty on other ticks.
    pub body_bytes: Vec<(u32, u32)>,
}

impl Server {
    /// Room cargo news numbers (see [`CargoNewsStats`]).
    pub fn cargo_news_stats(&self) -> CargoNewsStats {
        self.floating.news.cargo.stats.clone()
    }

    /// Is any guest here (a client that isn't this PC's own player)?
    fn has_guests(&self) -> bool {
        (self.clients.ids().into_iter())
            .any(|id| self.clients.get(id).is_some_and(|v| !v.is_local()))
    }

    /// Body `id`'s cargo as news now, with its grid's version and grain count (no runs: it holds none). None: the
    /// body has no rooms (it has gone).
    fn room_cargo_news(&self, id: u32) -> Option<(RoomCargoNews, u64, u32)> {
        let (w, h) = self.floating.rooms.get(&id)?.size();
        let grid = self
            .floating
            .cargo_grids()
            .find(|(b, _)| **b == id)
            .map(|(_, g)| g);
        let (version, count) = grid.map_or((0, 0), |g| (g.version(), g.count()));
        let runs = match grid {
            Some(g) if count > 0 => sa_net::cargo_runs(g.cells()),
            _ => Vec::new(),
        };
        let news = RoomCargoNews {
            body: id,
            w: w as u16,
            h: h as u16,
            runs,
        };
        Some((news, version, count))
    }

    /// Every 4th tick's cargo news (see the file header): the bodies whose grains changed since they were last sent.
    /// Called by `send_room_news` on the room water's ticks, before the room water message.
    pub(crate) fn send_cargo_news(&mut self) {
        if !self.has_guests() {
            return;
        }
        let ids: BTreeSet<u32> = (self.floating.cargo_grids().map(|(id, _)| *id))
            .chain(self.floating.news.cargo.sent.keys().copied())
            .collect();
        let mut changed = Vec::new();
        for id in ids {
            let grid = self
                .floating
                .cargo_grids()
                .find(|(b, _)| **b == id)
                .map(|(_, g)| g);
            let now = grid.map_or((0, 0), |g| (g.version(), g.count()));
            let sent = self.floating.news.cargo.sent.get(&id);
            // WHY the version first: a resting pile's grid doesn't change, so no runs are worked out at all.
            if sent.is_some_and(|(v, c, _)| (*v, *c) == now) {
                continue;
            }
            let Some((news, version, count)) = self.room_cargo_news(id) else {
                self.floating.news.cargo.sent.remove(&id); // its rooms are gone: the guest drops it with its piece
                continue;
            };
            let same = match sent {
                Some((_, _, runs)) => *runs == news.runs,
                None => news.runs.is_empty(), // never had grains: nothing to say
            };
            let record = (version, count, news.runs.clone());
            self.floating.news.cargo.sent.insert(id, record);
            if !same {
                changed.push(news);
            }
        }
        self.tell_cargo(changed);
    }

    /// Send `bodies` (if any) to every guest as one `RoomCargo`, counting its bytes.
    fn tell_cargo(&mut self, bodies: Vec<RoomCargoNews>) {
        if bodies.is_empty() {
            return;
        }
        let tick = self.tick;
        let body_bytes: Vec<(u32, u32)> = (bodies.iter())
            .map(|n| {
                let one = ServerMsg::RoomCargo {
                    tick,
                    bodies: vec![n.clone()],
                };
                (n.body, codec::encoded_len(&one) as u32)
            })
            .collect();
        let msg = ServerMsg::RoomCargo { tick, bodies };
        let st = &mut self.floating.news.cargo.stats;
        st.msgs += 1;
        st.bytes += codec::encoded_len(&msg) as u64;
        st.body_bytes = body_bytes;
        self.tell_guests(msg);
    }

    /// The start of each tick's news: last tick's per-body bytes no longer apply.
    pub(crate) fn cargo_news_tick(&mut self) {
        self.floating.news.cargo.stats.body_bytes.clear();
    }

    /// Body `id` has gone: nothing more to tell about its cargo (a guest drops it with its piece).
    pub(crate) fn cargo_news_gone(&mut self, id: u32) {
        self.floating.news.cargo.sent.remove(&id);
    }

    /// A guest has just joined: every body holding grains, whole, in one message (None: no cargo anywhere).
    pub(crate) fn cargo_welcome(&self, _guest: PlayerId) -> Option<ServerMsg> {
        let ids: Vec<u32> = self.cargo_bodies();
        let bodies: Vec<RoomCargoNews> = (ids.iter())
            .filter_map(|&id| self.room_cargo_news(id).map(|(n, _, _)| n))
            .filter(|n| !n.runs.is_empty())
            .collect();
        (!bodies.is_empty()).then_some(ServerMsg::RoomCargo {
            tick: self.tick,
            bodies,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::Server;
    use crate::ship::ShipPlan;
    use sa_net::{CargoGrain, ClientMsg, DebugCmd, FloatingCmd, PlayerInput, ServerMsg};

    /// Every `RoomCargo` news in `msgs`, flattened.
    fn cargo_news(msgs: &[ServerMsg]) -> Vec<sa_net::RoomCargoNews> {
        (msgs.iter())
            .filter_map(|m| match m {
                ServerMsg::RoomCargo { bodies, .. } => Some(bodies.clone()),
                _ => None,
            })
            .flatten()
            .collect()
    }

    /// A guest is told a body's cargo within 4 ticks of it changing, byte for byte as the host's grid; nothing is
    /// sent again while nothing moves; the local player never gets any; with no guests no runs are worked out (no
    /// message, no bytes counted); a guest joining later gets the cargo whole at once.
    #[test]
    fn a_guest_is_told_the_cargo_only_when_it_changes() {
        let mut s = Server::new(crate::tests::flat_world());
        let plan = ShipPlan {
            top_left: (64, 120),
            with_crate: false,
            layout: Vec::new(),
        };
        let (id, _) = s.add_ship(&plan).unwrap();
        s.add_player(0, 300.0, 178.0);
        let run = |s: &mut Server, n: u32, guest: Option<u32>, sent: &mut Vec<ServerMsg>| {
            for _ in 0..n {
                s.handle(ClientMsg::Input(0, PlayerInput::default()));
                let local = s.tick();
                assert!(
                    cargo_news(&local).is_empty(),
                    "the local player reads the server"
                );
                if let Some(g) = guest {
                    sent.extend(s.messages_for(g, sa_net::Room::plenty()));
                }
            }
        };
        let fill = FloatingCmd::FillCargo {
            ship: 0,
            room: 2,
            grain: CargoGrain::Sand,
            px: 40,
        };
        // Alone: grains go in, but nobody is told and nothing is counted.
        s.handle(ClientMsg::Debug(DebugCmd::Floating(fill)));
        let mut sent = Vec::new();
        run(&mut s, 8, None, &mut sent);
        assert_eq!(s.cargo_news_stats().msgs, 0, "no guests: no cargo news");
        // A guest joins: told the 40 grains at once.
        s.join_player(1, 340.0, 178.0);
        run(&mut s, 2, Some(1), &mut sent);
        let news = cargo_news(&sent);
        assert_eq!(news.len(), 1, "{news:?}");
        let host = s.body_cargo(id).expect("the host holds the cargo");
        let cells = sa_net::cargo_from_runs(&news[0].runs, host.cells.len());
        assert_eq!(cells, Some(host.cells.clone()), "byte for byte");
        sent.clear();
        // More grains: within 4 ticks the guest gets the whole grid again, once.
        s.handle(ClientMsg::Debug(DebugCmd::Floating(fill)));
        run(&mut s, 4, Some(1), &mut sent);
        let news = cargo_news(&sent);
        assert_eq!(news.len(), 1, "{news:?}");
        let host = s.body_cargo(id).unwrap();
        assert_eq!(host.per_room.iter().sum::<u32>(), 80);
        let cells = sa_net::cargo_from_runs(&news[0].runs, host.cells.len());
        assert_eq!(cells, Some(host.cells));
        assert!(s.cargo_news_stats().bytes > 0);
        sent.clear();
        // The sand comes to rest: nothing more is sent.
        run(&mut s, 120, Some(1), &mut sent);
        let settling = cargo_news(&sent).len();
        sent.clear();
        run(&mut s, 60, Some(1), &mut sent);
        assert!(
            cargo_news(&sent).is_empty(),
            "at rest: no news ({settling} while settling)"
        );
    }
}
