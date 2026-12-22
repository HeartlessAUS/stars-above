//! # Ships' rooms and room water as this window knows them (Spike 1 M3 run 4, D6; plan G-0024)
//!
//! **What it's for.** Every window draws the water inside a ship's rooms (the holds and cabin), so a flooding hold
//! looks like water filling a dark room on the host's screen AND on a guest's. The host's window reads its own server.
//! A guest has none: the host sends each ship's ROOM MAP (`ServerMsg::ShipRooms`, when a ship is made or a hole joins
//! a room) and its ROOM WATER (`ServerMsg::RoomWater`: a count per room and the whole-number "down" it lies along),
//! and this file keeps them and lays the water out with the server's own integer fill (`sa_sim::rooms::fill_cells`),
//! so both windows draw the same pixels.
//!
//! ```text
//!   host window ─► Server: ship_rooms(id), room_water_picture(id)
//!   guest window ─► ShipRooms { ship, w, h, runs } ──map_from_runs──► room map + each room's pixel list
//!                   RoomWater { ships: [{ ship, down, counts }] } ──fill_cells(list, count, down)──► wet pixels
//!   both ─► ship_room_pixels(id) (the dark room backdrop) · room_water_pixels(id) · room_water_key(id) (redraw?)
//! ```
//!
//! WHY "down" comes from the host and is never worked out here: the fill is whole numbers, but "down" comes from a
//! sine and cosine, which can differ in the last bit between computers; the host's own whole numbers can't.

use super::Session;
use sa_net::RoomWaterNews;
use sa_sim::rooms::{cells_of_map, fill_cells, map_from_runs};
use std::collections::BTreeMap;

/// One ship's rooms as a guest was told: the picture's size, the room map and each room's pixels (index = id − 1).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShipRoomMap {
    pub w: i64,
    pub h: i64,
    pub map: Vec<u16>,
    pub cells: Vec<Vec<(i64, i64)>>,
}

/// What a guest knows about ships' rooms and their water (kept in its `GuestLink`).
#[derive(Clone, Debug, Default)]
pub struct GuestRooms {
    pub maps: BTreeMap<u32, ShipRoomMap>,
    pub water: BTreeMap<u32, RoomWaterNews>,
    /// The host's tick of the latest `RoomWater` (the harness's `SeesRoomWater`; F3).
    pub water_tick: u64,
    /// Background walls (G-0039): each ship's mined back-wall pixels (`ServerMsg::ShipBack`).
    pub back_holes: BTreeMap<u32, Vec<(u16, u16)>>,
}

impl GuestRooms {
    /// A `ShipRooms` message: keep the ship's room map (a broken one, whose runs don't add up, is ignored).
    pub fn on_ship_rooms(&mut self, ship: u32, w: u16, h: u16, runs: &[(u16, u32)]) {
        let (w, h) = (w as i64, h as i64);
        let Some(map) = map_from_runs(runs, (w * h) as usize) else {
            return;
        };
        let cells = cells_of_map(w, &map);
        self.maps.insert(ship, ShipRoomMap { w, h, map, cells });
    }

    /// A `RoomWater` message: each listed ship's water replaces what we had.
    pub fn on_room_water(&mut self, tick: u64, ships: Vec<RoomWaterNews>) {
        self.water_tick = tick;
        for n in ships {
            self.water.insert(n.ship, n);
        }
    }

    /// Forget ships whose pieces are gone (`keep` says which are still here).
    pub fn retain(&mut self, keep: impl Fn(u32) -> bool) {
        self.maps.retain(|id, _| keep(*id));
        self.water.retain(|id, _| keep(*id));
    }

    /// Ship `id`'s room water as pixels of its picture: (w, h, wet per pixel). None: no map or no water.
    pub fn water_pixels(&self, id: u32) -> Option<(i64, i64, Vec<bool>)> {
        let map = self.maps.get(&id)?;
        let news = self.water.get(&id)?;
        if news.counts.iter().all(|&c| c == 0) {
            return None;
        }
        let down = (news.down.0 as i32, news.down.1 as i32);
        let mut wet = vec![false; (map.w * map.h) as usize];
        for (cells, &count) in map.cells.iter().zip(&news.counts) {
            for (x, y) in fill_cells(cells, count, down) {
                wet[(y * map.w + x) as usize] = true;
            }
        }
        Some((map.w, map.h, wet))
    }
}

/// A short number that changes whenever a ship's room water would be drawn differently (counts or "down"): the
/// window's picture cache redraws on it. 0 = no room water.
pub fn water_key(down: (i32, i32), counts: &[u32]) -> u64 {
    if counts.iter().all(|&c| c == 0) {
        return 0;
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    mix(down.0 as u32 as u64);
    mix(down.1 as u32 as u64);
    for &c in counts {
        mix(c as u64);
    }
    h.max(1)
}

impl Session {
    /// Ship `id`'s room water as pixels of its picture, (w, h, wet per pixel), as this window knows it: the host's
    /// server, or a guest's last news. None: no room water (or no rooms known).
    pub fn room_water_pixels(&self, id: u32) -> Option<(i64, i64, Vec<bool>)> {
        match self.srv() {
            Some(s) => s.room_water_picture(id),
            None => self.guest.as_ref()?.rooms.water_pixels(id),
        }
    }

    /// Ship `id`'s water per room as this window knows it (index = room id − 1; empty: none).
    pub fn room_water_seen(&self, id: u32) -> Vec<u32> {
        match self.srv() {
            Some(s) => s.room_water(id),
            None => (self.guest.as_ref())
                .and_then(|g| g.rooms.water.get(&id))
                .map_or(Vec::new(), |n| n.counts.clone()),
        }
    }

    /// The redraw key of ship `id`'s room water ([`water_key`]; 0 = none). Background walls (G-0039): mixed with its
    /// mined back wall, so a new hole redraws the picture too.
    pub fn room_water_key(&self, id: u32) -> u64 {
        self.room_water_key_only(id)
            ^ (self.ship_back_hole_count(id) as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
    }

    /// How many back-wall pixels of ship `id` are mined, as this window knows it.
    pub fn ship_back_hole_count(&self, id: u32) -> usize {
        match self.srv() {
            Some(s) => s.ship_back_hole_count(id),
            None => (self.guest.as_ref())
                .and_then(|g| g.rooms.back_holes.get(&id))
                .map_or(0, Vec::len),
        }
    }

    /// The redraw key of ship `id`'s room water alone ([`water_key`]; 0 = none).
    fn room_water_key_only(&self, id: u32) -> u64 {
        match self.srv() {
            Some(s) => {
                let down = s.room_water_down(id).map_or((0, 256), |(_, d)| d);
                water_key(down, &s.room_water(id))
            }
            None => (self.guest.as_ref())
                .and_then(|g| g.rooms.water.get(&id))
                .map_or(0, |n| {
                    water_key((n.down.0 as i32, n.down.1 as i32), &n.counts)
                }),
        }
    }

    /// A guest: the host's tick of the latest room water news (None: the host's own window, or none yet).
    pub fn room_water_news_tick(&self) -> Option<u64> {
        let g = self.guest.as_ref()?;
        (!g.rooms.water.is_empty()).then_some(g.rooms.water_tick)
    }

    /// Ship `id`'s room map from a guest's news (None: not told, or the host's window).
    pub(super) fn guest_room_map(&self, id: u32) -> Option<&ShipRoomMap> {
        self.guest.as_ref()?.rooms.maps.get(&id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_sim::rooms::{EMPTY, HULL, ShipRooms, map_runs};

    /// D6's unit test: a guest told the room map and the water lays out exactly the pixels the server's rooms fill,
    /// at a level and a tilted "down"; the key changes when the water does; a broken map is ignored.
    #[test]
    fn a_guests_room_water_is_the_servers_pixel_for_pixel() {
        let (w, h) = (40i64, 24i64);
        let kinds: Vec<u8> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let wall = !(4..36).contains(&x) || !(4..20).contains(&y) || (18..22).contains(&x);
                if wall { HULL } else { EMPTY }
            })
            .collect();
        let rooms = ShipRooms::build(w, h, &kinds);
        let mut g = GuestRooms::default();
        g.on_ship_rooms(7, w as u16, h as u16, &map_runs(rooms.room_map()));
        for down in [(0i16, 256i16), (88, 240)] {
            let counts = vec![100, 37];
            g.on_room_water(
                10,
                vec![RoomWaterNews {
                    ship: 7,
                    down,
                    counts: counts.clone(),
                }],
            );
            let (_, _, wet) = g.water_pixels(7).unwrap();
            let d = (down.0 as i32, down.1 as i32);
            let mut want = vec![false; (w * h) as usize];
            for (i, &c) in counts.iter().enumerate() {
                for (x, y) in rooms.fill(i as u16 + 1, c, d) {
                    want[(y * w + x) as usize] = true;
                }
            }
            assert_eq!(wet, want, "down {down:?}");
        }
        assert_ne!(water_key((0, 256), &[1, 0]), water_key((0, 256), &[2, 0]));
        assert_eq!(water_key((0, 256), &[0, 0]), 0);
        g.on_ship_rooms(8, 4, 4, &[(0, 3)]);
        assert!(
            !g.maps.contains_key(&8),
            "runs that don't add up are ignored"
        );
    }
}
