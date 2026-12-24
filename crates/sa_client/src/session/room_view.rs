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
//!
//! Fix run 17 (E-0096): the host lays room water only over the room pixels no loose body covers (a crate in the hold).
//! The guest is told which pixels those are (`RoomWaterNews::covered`, picture-index runs) rather than working them out
//! from the bodies' poses: WHY: a guest's poses are the host's sent and blended, so a pixel on a crate's edge could
//! come out the other way, and one pixel differently covered moves the whole fill.

use super::Session;
use sa_net::RoomWaterNews;
use sa_sim::rooms::{cells_of_map, fill_cells, free_cells_of, map_from_runs};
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
    // ---- Room cargo slice 4 (plan G-0056; appended). ----
    /// Each body's cargo grid as last told (`ServerMsg::RoomCargo`): the grains lying in its rooms.
    pub cargo: BTreeMap<u32, GuestCargo>,
    /// The host's tick of the latest `RoomCargo`, the messages applied since joining, and those ignored because
    /// their runs didn't add up to the picture (should stay 0: the flight log says so if not).
    pub cargo_tick: u64,
    pub cargo_news: u64,
    pub cargo_broken: u64,
    /// Fix run 21: room maps ignored for the same reason, or for claiming a picture bigger than any body
    /// (`sa_net::MAX_PICTURE_PX`; `cargo_broken` counts those too).
    pub maps_broken: u64,
}

/// One body's room cargo as a guest was told it (room cargo slice 4): its picture's size, one byte per pixel (0 =
/// no grain, else the world cell byte: material + LOOSE), the grains in all, and a version that moves with every
/// message about it (the picture's redraw key).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GuestCargo {
    pub w: i64,
    pub h: i64,
    pub cells: Vec<u8>,
    pub count: u32,
    pub version: u64,
}

impl GuestRooms {
    /// A `ShipRooms` message: keep the ship's room map. A broken one (its runs don't add up, or it claims a picture
    /// bigger than any body can be: fix run 21, checked before anything is unpacked) is ignored and counted.
    pub fn on_ship_rooms(&mut self, ship: u32, w: u16, h: u16, runs: &[(u16, u32)]) {
        let Some(map) = sa_net::picture_px(w, h).and_then(|px| map_from_runs(runs, px)) else {
            self.maps_broken += 1;
            return;
        };
        let (w, h) = (w as i64, h as i64);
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
        self.cargo.retain(|id, _| keep(*id)); // room cargo slice 4
    }

    /// Room cargo slice 4: a `RoomCargo` message. Each listed body's grid replaces what we had (no runs: it holds
    /// none now). A body whose runs don't add up to its picture is ignored and counted (`cargo_broken`): the next
    /// whole message puts it right.
    pub fn on_room_cargo(&mut self, tick: u64, bodies: Vec<sa_net::RoomCargoNews>) {
        self.cargo_tick = tick;
        self.cargo_news += 1;
        for n in bodies {
            if n.runs.is_empty() {
                self.cargo.remove(&n.body);
                continue;
            }
            let (w, h) = (n.w as i64, n.h as i64);
            let cells = sa_net::picture_px(n.w, n.h) // fix run 21: a picture bigger than any body is refused first
                .and_then(|px| sa_net::cargo_from_runs(&n.runs, px));
            let Some(cells) = cells else {
                self.cargo_broken += 1;
                continue;
            };
            let count = cells.iter().filter(|&&c| c != 0).count() as u32;
            let version = self.cargo_news;
            let cargo = GuestCargo {
                w,
                h,
                cells,
                count,
                version,
            };
            self.cargo.insert(n.body, cargo);
        }
    }

    /// Room cargo slice 4: body `id`'s cargo as the window and the harness read it (the same shape the host's server
    /// gives): its grains per room are counted against the room map we were told (empty if we have none, or its
    /// size differs). None: no cargo known for it.
    pub fn body_cargo(&self, id: u32) -> Option<sa_server::BodyCargo> {
        let c = self.cargo.get(&id)?;
        let per_room = match self.maps.get(&id) {
            Some(m) if (m.w, m.h) == (c.w, c.h) => grains_per_room(&c.cells, &m.map, m.cells.len()),
            _ => Vec::new(),
        };
        Some(sa_server::BodyCargo {
            w: c.w,
            h: c.h,
            cells: c.cells.clone(),
            per_room,
            awake: false, // a guest doesn't step grains: it is told where they lie
            version: c.version,
            kg: 0.0,
        })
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
            // Fix run 17 (E-0096): only the room's free pixels, as the host fills them (`covered`: what bodies cover).
            let free = free_cells_of(cells, &news.covered, map.w);
            for (x, y) in fill_cells(&free, count, down) {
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

/// Fix run 17: a water redraw `key` ([`water_key`]) mixed with the room pixels bodies cover (picture-index runs). Still
/// 0 when there's no water (nothing to draw, whatever covers the rooms).
pub fn covered_key(key: u64, covered: &[(u32, u16)]) -> u64 {
    if key == 0 || covered.is_empty() {
        return key;
    }
    let mut h = key;
    for &(start, n) in covered {
        h ^= ((start as u64) << 16) | n as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h.max(1)
}

/// Room cargo slice 4: how many grains lie in each room (index = room id − 1; `rooms` rooms), from a cargo grid and
/// the room map of the same picture (the guest's copy of `CargoGrid::per_room`).
fn grains_per_room(cells: &[u8], map: &[u16], rooms: usize) -> Vec<u32> {
    let mut out = vec![0u32; rooms];
    for (&c, &r) in cells.iter().zip(map) {
        if c != 0
            && let Some(n) = (r as usize).checked_sub(1).and_then(|i| out.get_mut(i))
        {
            *n += 1;
        }
    }
    out
}

impl Session {
    /// Room cargo slice 4: body `id`'s room cargo as this window knows it (the host's server, or a guest's last
    /// news; None: it holds none).
    pub(super) fn body_cargo_seen(&self, id: u32) -> Option<sa_server::BodyCargo> {
        match self.srv() {
            Some(s) => s.body_cargo(id),
            None => self.guest.as_ref()?.rooms.body_cargo(id),
        }
    }

    /// Room cargo slice 4: a number that changes whenever body `id`'s grains are drawn differently (0: none), as this
    /// window knows it: the redraw key's cargo part.
    fn cargo_version_seen(&self, id: u32) -> u64 {
        match self.srv() {
            Some(s) => s.cargo_version(id),
            None => (self.guest.as_ref())
                .and_then(|g| g.rooms.cargo.get(&id))
                .map_or(0, |c| c.version),
        }
    }

    /// Room cargo slice 4 (a guest): the grains it knows of in every body, the bodies, the host's tick of the newest
    /// news, the messages applied and those ignored as broken (fix run 21: broken room maps too). None: the host's own
    /// window.
    pub fn guest_cargo_seen(&self) -> Option<(u64, usize, u64, u64, u64)> {
        let r = &self.guest.as_ref()?.rooms;
        let px = r.cargo.values().map(|c| c.count as u64).sum();
        Some((
            px,
            r.cargo.len(),
            r.cargo_tick,
            r.cargo_news,
            r.cargo_broken + r.maps_broken,
        ))
    }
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
            // Room cargo (plan G-0056): grains moving redraw the picture (0 with no cargo: the key as before). Slice 4:
            // a guest's from its cargo news.
            ^ self.cargo_version_seen(id).wrapping_mul(0xc2b2_ae3d_27d4_eb4f)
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

    /// The redraw key of ship `id`'s room water alone ([`water_key`]; 0 = none). Fix run 17: mixed with the pixels
    /// bodies cover ([`covered_key`]), so a crate moving in a flooded hold redraws its water too.
    fn room_water_key_only(&self, id: u32) -> u64 {
        match self.srv() {
            Some(s) => {
                let down = s.room_water_down(id).map_or((0, 256), |(_, d)| d);
                covered_key(water_key(down, &s.room_water(id)), &s.room_covered_runs(id))
            }
            None => (self.guest.as_ref())
                .and_then(|g| g.rooms.water.get(&id))
                .map_or(0, |n| {
                    let key = water_key((n.down.0 as i32, n.down.1 as i32), &n.counts);
                    covered_key(key, &n.covered)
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
                    covered: Vec::new(),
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
        assert_eq!(g.maps_broken, 1, "and counted");
    }

    /// Fix run 21 (fail-first): a message of a few bytes claiming a picture bigger than any body can be, its runs adding
    /// up, is refused before the picture is unpacked: nothing kept, and counted as broken. The same for a cargo message
    /// and a room map. Before the fix a claim of 65,535 × 65,535 px took 4.3 GB (8.6 GB for a room map) from a guest's PC;
    /// this test claims one pixel row too many, which the old code unpacked and kept too.
    #[test]
    fn a_small_message_claiming_a_huge_picture_is_refused() {
        let mut g = GuestRooms::default();
        let (w, h) = (8192u16, 2049u16);
        let px = w as u32 * h as u32;
        let cargo = |runs| sa_net::RoomCargoNews {
            body: 7,
            w,
            h,
            runs,
        };
        g.on_room_cargo(1, vec![cargo(vec![(0x83, px)])]);
        assert_eq!((g.cargo.len(), g.cargo_broken), (0, 1), "cargo");
        g.on_ship_rooms(7, w, h, &[(0, px)]);
        assert_eq!((g.maps.len(), g.maps_broken), (0, 1), "room map");
    }

    /// Fix run 17 (E-0096): the host lays room water round a crate in the hold (its free pixels); a guest told the
    /// room map, the water AND the covered pixels draws exactly the host's pixels. Fail-first: told no covered pixels
    /// (before fix run 17's news), the guest draws water through the crate and the pictures differ.
    #[test]
    fn a_guests_room_water_fits_round_a_crate_as_the_hosts_does() {
        use sa_net::{ClientMsg, DebugCmd, FloatingCmd};
        use sa_server::{Server, ShipPlan};
        use sa_world::{Material, World, WorldSize};
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 4,
        };
        let mut world = World::new_filled(size, 0, Material::Air);
        for x in 0..world.size().width_px() {
            for y in 150..160 {
                world.set(x, y, Material::Stone); // a floor for the ship to rest on
            }
        }
        let mut s = Server::new(world);
        let plan = ShipPlan {
            top_left: (100, 110),
            with_crate: true,
            layout: Vec::new(),
        };
        let (id, _) = s.add_ship(&plan).unwrap();
        for _ in 0..30 {
            s.tick();
        }
        let fill = FloatingCmd::FillRoom {
            ship: 0,
            room: 2,
            px: 200,
        };
        s.handle(ClientMsg::Debug(DebugCmd::Floating(fill)));
        for _ in 0..10 {
            s.tick();
        }
        let rooms = s.ship_rooms(id).expect("the tiny ship has rooms");
        let (w, h) = rooms.size();
        let mut g = GuestRooms::default();
        g.on_ship_rooms(id, w as u16, h as u16, &map_runs(rooms.room_map()));
        let (_, d) = s.room_water_down(id).expect("it has room water");
        let news = |covered| RoomWaterNews {
            ship: id,
            down: (d.0 as i16, d.1 as i16),
            counts: s.room_water(id),
            covered,
        };
        let covered = s.room_covered_runs(id);
        assert!(!covered.is_empty(), "the crate covers part of the hold");
        g.on_room_water(1, vec![news(covered)]);
        let host = s.room_water_picture(id).expect("the host draws it");
        assert_eq!(g.water_pixels(id), Some(host.clone()), "pixel for pixel");
        g.on_room_water(2, vec![news(Vec::new())]);
        assert_ne!(
            g.water_pixels(id),
            Some(host),
            "fail-first: no covered pixels, no match"
        );
    }

    /// Room cargo slice 4: the host lays room water round the sand lying in a hold; a guest told the room map, the
    /// room water news and the `RoomCargo` news draws exactly the host's grains AND exactly the host's water, pixel
    /// for pixel, with no water pixel on a grain. Fail-first: before slice 4 the guest knew no cargo at all
    /// (`body_cargo` None), and a guest that laid its water over the whole room (ignoring what's covered) would draw
    /// water through the sand.
    #[test]
    fn a_guests_cargo_and_the_water_round_it_are_the_hosts_pixel_for_pixel() {
        use sa_net::{CargoGrain, ClientMsg, DebugCmd, FloatingCmd, RoomCargoNews, cargo_runs};
        use sa_server::{Server, ShipPlan};
        use sa_world::{Material, World, WorldSize};
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 4,
        };
        let mut world = World::new_filled(size, 0, Material::Air);
        for x in 0..world.size().width_px() {
            for y in 150..160 {
                world.set(x, y, Material::Stone); // a floor for the ship to rest on
            }
        }
        let mut s = Server::new(world);
        let plan = ShipPlan {
            top_left: (100, 110),
            with_crate: false,
            layout: Vec::new(),
        };
        let (id, _) = s.add_ship(&plan).unwrap();
        for _ in 0..30 {
            s.tick();
        }
        let cmds = [
            FloatingCmd::FillCargo {
                ship: 0,
                room: 2,
                grain: CargoGrain::Sand,
                px: 60,
            },
            FloatingCmd::FillRoom {
                ship: 0,
                room: 2,
                px: 120,
            },
        ];
        for c in cmds {
            s.handle(ClientMsg::Debug(DebugCmd::Floating(c)));
        }
        for _ in 0..20 {
            s.tick();
        }
        let rooms = s.ship_rooms(id).expect("the tiny ship has rooms");
        let (w, h) = rooms.size();
        let mut g = GuestRooms::default();
        g.on_ship_rooms(id, w as u16, h as u16, &map_runs(rooms.room_map()));
        let host_cargo = s.body_cargo(id).expect("the hold holds sand");
        assert_eq!(host_cargo.per_room.iter().sum::<u32>(), 60);
        assert!(g.body_cargo(id).is_none(), "fail-first: no cargo news yet");
        let cargo = RoomCargoNews {
            body: id,
            w: w as u16,
            h: h as u16,
            runs: cargo_runs(&host_cargo.cells),
        };
        g.on_room_cargo(1, vec![cargo]);
        let (_, d) = s.room_water_down(id).expect("it has room water");
        let news = |covered| RoomWaterNews {
            ship: id,
            down: (d.0 as i16, d.1 as i16),
            counts: s.room_water(id),
            covered,
        };
        g.on_room_water(1, vec![news(s.room_covered_runs(id))]);
        let seen = g.body_cargo(id).expect("told the cargo");
        assert_eq!(seen.cells, host_cargo.cells, "the grains, pixel for pixel");
        assert_eq!(seen.per_room, host_cargo.per_room);
        let host = s.room_water_picture(id).expect("the host draws water");
        let wet = g.water_pixels(id).expect("the guest draws water");
        assert_eq!(wet, host, "the water round the grains, pixel for pixel");
        let on_grain = (wet.2.iter().zip(&seen.cells)).filter(|(w, c)| **w && **c != 0);
        assert_eq!(on_grain.count(), 0, "no water on a grain");
        g.on_room_water(2, vec![news(Vec::new())]);
        assert_ne!(
            g.water_pixels(id),
            Some(host),
            "fail-first: water laid over the whole room isn't the host's"
        );
        // A body emptied of grains: its news has no runs and the guest forgets them; broken runs are ignored.
        let broken = RoomCargoNews {
            body: id,
            w: w as u16,
            h: h as u16,
            runs: vec![(0x83, 3)],
        };
        g.on_room_cargo(3, vec![broken]);
        assert_eq!(g.cargo_broken, 1);
        assert_eq!(g.body_cargo(id).map(|c| c.cells), Some(host_cargo.cells));
        let empty = RoomCargoNews {
            body: id,
            w: w as u16,
            h: h as u16,
            runs: Vec::new(),
        };
        g.on_room_cargo(4, vec![empty]);
        assert!(g.body_cargo(id).is_none());
    }
}
