//! # Room water on every window: what the guests are told (Spike 1 M3, D6; plan G-0024)
//!
//! **What it's for.** The host's window reads its own server, so it can draw the water inside a ship's rooms. A
//! guest has no server: it needs the ship's ROOM MAP (which pixels are which room: decided when the ship was made,
//! grown by holes) and each room's WATER (a count, and the "down" it lies along). With those it lays the water out
//! with the shared integer fill (`sa_sim::rooms::fill_cells`), pixel for pixel as the server does.
//!
//! ```text
//!   a ship made / a hole cut ─► room_map_changed ─► end of tick: ShipRooms { ship, w, h, runs } to every guest
//!   end of tick, every ROOM_WATER_EVERY ticks: each ship whose counts or "down" changed ─► RoomWater { tick, ships }
//!   a guest joins ─► every ship's ShipRooms, then one RoomWater with every ship that has water
//! ```
//!
//! WHY the server sends "down" as whole numbers (design gap 8(2) in the run 4 spec): the fill is integers only, but
//! "down" comes from the sine and cosine of the lagged roll, and floating-point sines may differ in the last bit
//! between computers. Sent as the server's own whole numbers, a guest never works it out, so its water lies exactly
//! where the server's weighs.
//!
//! WHY world lane (`push_must`): room water is matter (it weighs, it can sink a ship), not a look like waves.

use crate::Server;
use sa_net::{PlayerId, RoomWaterNews, ServerMsg};
use std::collections::{BTreeMap, BTreeSet};

/// Ticks between room water news for a ship (the plan's "at most every 4 ticks"). WHY not a setting: it trades a
/// fifteenth of a second of drawing lag for bytes, a network tuning that belongs with the other send rates when the
/// net settings are gathered; 4 matches the plan's P2 budget (a sinking ship ≤ 30 KB/s).
const ROOM_WATER_EVERY: u64 = 4;

/// One ship's room water as last sent: (down, counts, covered runs; fix run 17 added the covered runs).
type SentWater = ((i16, i16), Vec<u32>, Vec<(u32, u16)>);

/// What the guests were last told.
#[derive(Clone, Debug, Default)]
pub(crate) struct RoomNewsState {
    /// Ships whose room map must go out at the end of this tick.
    maps_due: BTreeSet<u32>,
    /// Each ship's room water as last sent (see [`SentWater`]).
    water_sent: BTreeMap<u32, SentWater>,
    /// Messages sent (harness and F3): room maps and room water news.
    pub(crate) maps_sent: u64,
    pub(crate) water_sent_count: u64,
    /// Room cargo slice 4 (plan G-0056; appended): what the guests were last told about the grains in rooms
    /// (`floating/cargo_news.rs`).
    pub(crate) cargo: super::cargo_news::CargoNewsState,
}

impl Server {
    /// Ship `id`'s room map changed (made, or a hole joined a room): the guests get it at the end of the tick.
    pub(crate) fn room_map_changed(&mut self, id: u32) {
        self.floating.news.maps_due.insert(id);
    }

    /// Ship `id` has gone: nothing more to tell about it. (A guest drops its rooms with its piece.)
    pub(crate) fn room_ship_gone(&mut self, id: u32) {
        self.floating.news.maps_due.remove(&id);
        self.floating.news.water_sent.remove(&id);
        self.cargo_news_gone(id); // room cargo slice 4: its grains go with it
    }

    /// Ship `id`'s room map as a message (None: no rooms).
    fn ship_rooms_message(&self, id: u32) -> Option<ServerMsg> {
        let rooms = self.floating.rooms.get(&id)?;
        let (w, h) = rooms.size();
        Some(ServerMsg::ShipRooms {
            ship: id,
            w: w as u16,
            h: h as u16,
            runs: sa_sim::rooms::map_runs(rooms.room_map()),
        })
    }

    /// Ship `id`'s room water as news (None: no room water record).
    fn room_water_news(&self, id: u32) -> Option<RoomWaterNews> {
        let w = self.floating.water.get(&id)?;
        let (dx, dy) = self.floating.room_down(id);
        Some(RoomWaterNews {
            ship: id,
            down: (dx as i16, dy as i16),
            counts: w.counts.clone(),
            covered: self.floating.covered_runs(id), // fix run 17: the pixels bodies cover
        })
    }

    /// End of a tick: room maps that changed, and (every [`ROOM_WATER_EVERY`] ticks) room water that changed. Room
    /// cargo slice 4: a ship whose room map goes out this tick also gets its water news now if that changed, off the
    /// rhythm. WHY: the guest lays the water out over the map it has; a new map with the old water is a picture the
    /// host never had (a dig growing a room: up to 3 ticks of wrong pixels; `net-dug-room-water-pixels`).
    pub(crate) fn send_room_news(&mut self) {
        self.cargo_news_tick(); // room cargo slice 4: last tick's per-body bytes no longer apply
        let due: Vec<u32> = std::mem::take(&mut self.floating.news.maps_due)
            .into_iter()
            .collect();
        for &id in &due {
            if let Some(m) = self.ship_rooms_message(id) {
                self.floating.news.maps_sent += 1;
                self.tell_guests(m);
            }
        }
        let on_rhythm = self.tick.is_multiple_of(ROOM_WATER_EVERY);
        if !on_rhythm && due.is_empty() {
            return;
        }
        if on_rhythm {
            // Room cargo slice 4 (plan G-0056): the grains first, in the same batch as the water (`cargo_news.rs`).
            self.send_cargo_news();
        }
        let changed: Vec<RoomWaterNews> = (self.floating.water.keys())
            .filter(|id| on_rhythm || due.contains(id))
            .filter_map(|&id| self.room_water_news(id))
            .filter(|n| {
                let sent = self.floating.news.water_sent.get(&n.ship);
                // Fix run 17: a body moving in the room changes the picture too (the covered pixels).
                sent.is_none_or(|(d, c, cov)| *d != n.down || *c != n.counts || *cov != n.covered)
            })
            .collect();
        if changed.is_empty() {
            return;
        }
        for n in &changed {
            let sent = (n.down, n.counts.clone(), n.covered.clone());
            self.floating.news.water_sent.insert(n.ship, sent);
        }
        self.floating.news.water_sent_count += 1;
        self.tell_guests(ServerMsg::RoomWater {
            tick: self.tick,
            ships: changed,
        });
    }

    /// A guest has just joined: every ship's room map (but those already due to every guest at the end of this tick),
    /// then every ship's room water, at once.
    pub(crate) fn welcome_rooms(&mut self, guest: PlayerId) {
        let ids: Vec<u32> = (self.floating.rooms.keys())
            .filter(|id| !self.floating.news.maps_due.contains(id))
            .copied()
            .collect();
        let maps: Vec<ServerMsg> = ids
            .iter()
            .filter_map(|&id| self.ship_rooms_message(id))
            .collect();
        let water: Vec<RoomWaterNews> = (self.floating.water.keys())
            .filter_map(|&id| self.room_water_news(id))
            .collect();
        let cargo = self.cargo_welcome(guest); // room cargo slice 4: every body's grains, whole
        let Some(v) = self.clients.get_mut(guest) else {
            return;
        };
        for m in maps {
            v.push_must(m);
        }
        if let Some(m) = cargo {
            v.push_must(m);
        }
        if !water.is_empty() {
            v.push_must(ServerMsg::RoomWater {
                tick: self.tick,
                ships: water,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::Server;
    use crate::ship::ShipPlan;
    use sa_net::{ClientMsg, DebugCmd, FloatingCmd, PlayerInput, ServerMsg};

    /// A guest joining after a ship is made gets its room map at once; room water put in a room reaches it within
    /// 4 ticks; nothing is sent again while nothing changes; the player on this PC never gets either.
    #[test]
    fn a_guest_is_told_the_rooms_and_their_water() {
        let mut s = Server::new(crate::tests::flat_world());
        let plan = ShipPlan {
            top_left: (64, 120),
            with_crate: false,
            layout: Vec::new(),
        };
        let (id, _) = s.add_ship(&plan).unwrap();
        s.add_player(0, 300.0, 178.0);
        let guest = 1;
        s.join_player(guest, 340.0, 178.0);
        let mut sent = Vec::new();
        let run = |s: &mut Server, n: u32, sent: &mut Vec<ServerMsg>| {
            for _ in 0..n {
                s.handle(ClientMsg::Input(0, PlayerInput::default()));
                let local = s.tick();
                assert!(
                    !local.iter().any(|m| matches!(
                        m,
                        ServerMsg::ShipRooms { .. } | ServerMsg::RoomWater { .. }
                    )),
                    "the local player reads the server"
                );
                sent.extend(s.messages_for(guest, sa_net::Room::plenty()));
            }
        };
        run(&mut s, 2, &mut sent);
        let maps = |v: &[ServerMsg]| {
            v.iter()
                .filter(|m| matches!(m, ServerMsg::ShipRooms { ship, .. } if *ship == id))
                .count()
        };
        assert_eq!(maps(&sent), 1, "the room map on joining");
        sent.clear();
        s.handle(ClientMsg::Debug(DebugCmd::Floating(
            FloatingCmd::FillRoom {
                ship: 0,
                room: 2,
                px: 50,
            },
        )));
        run(&mut s, 4, &mut sent);
        let water: Vec<_> = (sent.iter())
            .filter_map(|m| match m {
                ServerMsg::RoomWater { ships, .. } => Some(ships.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(water.len(), 1, "{sent:?}");
        assert_eq!(water[0][0].counts, vec![0, 50]);
        sent.clear();
        run(&mut s, 12, &mut sent);
        assert_eq!(maps(&sent), 0);
        assert!(
            !sent
                .iter()
                .any(|m| matches!(m, ServerMsg::RoomWater { .. }))
        );
    }
}
