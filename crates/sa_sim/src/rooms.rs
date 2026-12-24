//! # Ship rooms: the region engine's second Rule, on a ship's own grid (Spike 1 M3, D1; plan G-0024, outside review E-01)
//!
//! **What it's for.** A boat floats because its holds are full of air, and it sinks when a hole lets the sea in. To
//! know either, the game needs a ship's ROOMS: the empty spaces its hull closes in. This file finds them on the ship's
//! own picture (no world, no engine), keeps them as the hull is dug, and says where water can get in or out.
//!
//! ```text
//!   the ship's picture, 1 px of OUTSIDE all round, padded to 64 × 64 chunks (no wrap)  = a ShipGrid (regions::Grid)
//!   each pixel: HULL · EMPTY · DOOR (an empty doorway: a wall when finding rooms, open for connections) · OUTSIDE
//!
//!   when the ship is made:  RoomRule { doors_open: false } ──Regions::build──► bodies; the ones not touching OUTSIDE
//!                           are the rooms, numbered 1, 2, … by their first pixel (top row first, then left)
//!                           ──► room_of: a room id per pixel, KEPT with the ship
//!   when hull is dug:       each dug pixel joins the lowest-numbered room it touches (in rounds, so a whole dug block
//!                           joins), or stays outside if it touches none; then the live connectivity is rescanned
//!   live connectivity:      RoomRule { doors_open: true } (incremental Regions) ──► breached(room): is the room's
//!                           space joined to the outside (through holes or doors)?
//!   openings:               room pixels beside the outside, beside another room, or beside a doorway (whose other
//!                           sides it then opens onto)
//! ```
//!
//! WHY rooms are decided when the ship is made and then only grow: the engine hands out fresh body ids on every walk
//! (its header's "not yet"), and a room re-found after a hole would merge with the outside and vanish, together with
//! the water in it. Kept per pixel, rooms never vanish or merge, so water inside a ship always has a room to be in.
//!
//! **Room water's shape** ([`ShipRooms::fill`], D3): a room holding n water pixels has them in its n deepest pixels
//! along "down" (a whole-number direction), ties broken by a fixed order, in integers only, so the server and every
//! client lay the same water out pixel for pixel.
//!
//! **Proof:** unit tests (the tiny ship's two rooms, the boat's three, a hole, a hole through a bulkhead) and the
//! required proptest: random digs on random small ships; after every step the incremental state equals a full rebuild
//! and independent simple versions (room map, openings, breached). Mutation-checked three ways (see the tests).

use crate::regions::{Cell, Grid, Key, Regions, Rule};
use sa_world::CHUNK;

/// A pixel of the ship's picture that is empty space (air, or room water).
pub const EMPTY: u8 = 0;
/// A pixel of hull (any material).
pub const HULL: u8 = 1;
/// A doorway pixel: empty, but a wall when rooms are found (players and water pass through it).
pub const DOOR: u8 = 2;
/// Beyond the ship's picture.
pub const OUTSIDE: u8 = 3;

/// Chunk side, as an i64.
const CK: i64 = CHUNK as i64;

/// A ship's picture as a [`Grid`]: pixel (x, y) of the picture is grid cell (x + 1, y + 1); everything else is
/// [`OUTSIDE`]. No wrap: a ship ends at its edges.
#[derive(Clone, Debug)]
pub struct ShipGrid {
    /// The picture's size, px.
    w: i64,
    h: i64,
    /// The grid's size in chunks (the picture + 2, rounded up to whole chunks).
    cx: i64,
    cy: i64,
    chunks: Vec<Vec<u8>>,
    versions: Vec<u32>,
}

impl ShipGrid {
    /// A grid for a `w` × `h` picture whose pixels (row by row) are [`EMPTY`], [`HULL`] or [`DOOR`].
    pub fn new(w: i64, h: i64, kinds: &[u8]) -> ShipGrid {
        let (cx, cy) = ((w + 2 + CK - 1) / CK, (h + 2 + CK - 1) / CK);
        let n = (cx * cy) as usize;
        let mut g = ShipGrid {
            w,
            h,
            cx,
            cy,
            chunks: vec![vec![OUTSIDE; CHUNK * CHUNK]; n],
            versions: vec![0; n],
        };
        for y in 0..h {
            for x in 0..w {
                g.put(x, y, kinds[(y * w + x) as usize]);
            }
        }
        g
    }

    /// The picture's size, px.
    pub fn size(&self) -> (i64, i64) {
        (self.w, self.h)
    }

    /// The kind of picture pixel (x, y): [`OUTSIDE`] beyond the picture.
    pub fn kind(&self, x: i64, y: i64) -> u8 {
        if !(0..self.w).contains(&x) || !(0..self.h).contains(&y) {
            return OUTSIDE;
        }
        self.cell(x + 1, y + 1)
    }

    /// Set picture pixel (x, y) (inside the picture) and move its chunk's change counter.
    fn put(&mut self, x: i64, y: i64, k: u8) {
        let (gx, gy) = (x + 1, y + 1);
        let ci = ((gy / CK) * self.cx + gx / CK) as usize;
        self.chunks[ci][((gy % CK) * CK + gx % CK) as usize] = k;
        self.versions[ci] = self.versions[ci].wrapping_add(1);
    }
}

impl Grid for ShipGrid {
    fn chunks_x(&self) -> i64 {
        self.cx
    }
    fn chunks_y(&self) -> i64 {
        self.cy
    }
    fn wraps_x(&self) -> bool {
        false
    }
    fn chunk_cells(&self, cx: i64, cy: i64) -> &[u8] {
        &self.chunks[(cy * self.cx + cx) as usize]
    }
    fn cell(&self, x: i64, y: i64) -> u8 {
        if x < 0 || y < 0 || x >= self.cx * CK || y >= self.cy * CK {
            return OUTSIDE;
        }
        self.chunks[((y / CK) * self.cx + x / CK) as usize][((y % CK) * CK + x % CK) as usize]
    }
    fn chunk_version(&self, cx: i64, cy: i64) -> u32 {
        self.versions[(cy * self.cx + cx) as usize]
    }
}

/// The ship-room Rule (see the file header): members are the empty pixels (and the outside; and doorways when
/// `doors_open`); a region and a body add up their cells, whether they touch the outside, and their top and bottom
/// rows (grid rows).
#[derive(Clone, Copy, Debug)]
pub struct RoomRule {
    pub doors_open: bool,
}

/// What [`RoomRule`] adds up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoomSummary {
    pub cells: u32,
    pub outside: bool,
    pub top: i64,
    pub bottom: i64,
}

impl Rule for RoomRule {
    type Summary = RoomSummary;
    type Total = RoomSummary;
    fn member(&self, here: u8, _below: u8) -> bool {
        here == EMPTY || here == OUTSIDE || (self.doors_open && here == DOOR)
    }
    fn start(&self) -> RoomSummary {
        RoomSummary {
            cells: 0,
            outside: false,
            top: i64::MAX,
            bottom: i64::MIN,
        }
    }
    fn add(&self, s: &mut RoomSummary, c: &Cell) {
        s.cells += 1;
        s.outside |= c.here == OUTSIDE;
        (s.top, s.bottom) = (s.top.min(c.y), s.bottom.max(c.y));
    }
    fn total(&self) -> RoomSummary {
        self.start()
    }
    fn fold(&self, t: &mut RoomSummary, _key: Key, s: &RoomSummary) {
        t.cells += s.cells;
        t.outside |= s.outside;
        (t.top, t.bottom) = (t.top.min(s.top), t.bottom.max(s.bottom));
    }
}

/// What a room's opening leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    Outside,
    Room(u16),
}

/// One opening: room pixel (x, y) of room `room` (picture px) is next to `to` (directly, or through a doorway).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Opening {
    pub room: u16,
    pub x: i64,
    pub y: i64,
    pub to: Side,
}

/// A ship's rooms (see the file header).
#[derive(Clone, Debug)]
pub struct ShipRooms {
    grid: ShipGrid,
    /// Per picture pixel: 0 = in no room, n = room n.
    room_of: Vec<u16>,
    /// The live connectivity, doors open (incremental).
    live: Regions<RoomRule>,
    /// Each room's pixels (index = id − 1), row by row.
    cells: Vec<Vec<(i64, i64)>>,
    openings: Vec<Opening>,
    breached: Vec<bool>,
    /// Hull changes so far (the engine's tick for its queue).
    changes: u64,
}

/// The four neighbours of a pixel.
const NEAR: [(i64, i64); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];

impl ShipRooms {
    /// Find a new ship's rooms from its picture (`kinds`: [`EMPTY`], [`HULL`] or [`DOOR`] per pixel, row by row).
    pub fn build(w: i64, h: i64, kinds: &[u8]) -> ShipRooms {
        let grid = ShipGrid::new(w, h, kinds);
        let closed = Regions::build(RoomRule { doors_open: false }, &grid);
        let mut room_of = vec![0u16; (w * h) as usize];
        let mut ids: Vec<u32> = Vec::new(); // the engine's body for room id − 1
        for y in 0..h {
            for x in 0..w {
                let Some(b) = closed.body_at(x + 1, y + 1) else {
                    continue;
                };
                if closed.infos()[&b].total.outside {
                    continue;
                }
                let n = ids.iter().position(|&i| i == b).unwrap_or_else(|| {
                    ids.push(b);
                    ids.len() - 1
                });
                room_of[(y * w + x) as usize] = n as u16 + 1;
            }
        }
        let live = Regions::build(RoomRule { doors_open: true }, &grid);
        let mut r = ShipRooms {
            grid,
            room_of,
            live,
            cells: Vec::new(),
            openings: Vec::new(),
            breached: Vec::new(),
            changes: 0,
        };
        r.refresh();
        r
    }

    /// How many rooms.
    pub fn count(&self) -> u16 {
        self.cells.len() as u16
    }

    /// Spike 1 M3 F2 (saves): every picture pixel's kind as the rooms see it now ([`EMPTY`], [`HULL`] or [`DOOR`]),
    /// row by row. With [`ShipRooms::room_map`] it is everything [`ShipRooms::from_saved`] needs to give these rooms
    /// back exactly (dug holes and doorways included, which the ship's picture alone can't say).
    pub fn kinds(&self) -> Vec<u8> {
        let (w, h) = self.grid.size();
        (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| self.grid.kind(x, y))
            .collect()
    }

    /// Spike 1 M3 F2 (saves): rooms as a save kept them: the kinds ([`ShipRooms::kinds`]) and the room map
    /// ([`ShipRooms::room_map`]) of a `w` × `h` picture. The live connectivity, openings and breaches are worked out
    /// again from them, as after a dig. None if they don't fit together (wrong lengths, an unknown kind, a room pixel
    /// that isn't empty space): the caller then finds the rooms from the picture instead.
    pub fn from_saved(w: i64, h: i64, kinds: &[u8], room_of: &[u16]) -> Option<ShipRooms> {
        let n = (w.max(0) * h.max(0)) as usize;
        let fits = w > 0 && h > 0 && kinds.len() == n && room_of.len() == n;
        let sane = (kinds.iter().zip(room_of)).all(|(&k, &r)| k <= DOOR && (r == 0 || k == EMPTY));
        if !fits || !sane {
            return None;
        }
        let grid = ShipGrid::new(w, h, kinds);
        let live = Regions::build(RoomRule { doors_open: true }, &grid);
        let mut r = ShipRooms {
            grid,
            room_of: room_of.to_vec(),
            live,
            cells: Vec::new(),
            openings: Vec::new(),
            breached: Vec::new(),
            changes: 0,
        };
        r.refresh();
        Some(r)
    }

    /// The picture's size, px.
    pub fn size(&self) -> (i64, i64) {
        self.grid.size()
    }

    /// The room of picture pixel (x, y) (0: none).
    pub fn room_at(&self, x: i64, y: i64) -> u16 {
        let (w, h) = self.grid.size();
        if !(0..w).contains(&x) || !(0..h).contains(&y) {
            return 0;
        }
        self.room_of[(y * w + x) as usize]
    }

    /// The whole room map, one id per picture pixel, row by row (D6 sends it).
    pub fn room_map(&self) -> &[u16] {
        &self.room_of
    }

    /// The kind of picture pixel (x, y).
    pub fn kind(&self, x: i64, y: i64) -> u8 {
        self.grid.kind(x, y)
    }

    /// Room `room`'s pixels, row by row (empty for an unknown room).
    pub fn cells(&self, room: u16) -> &[(i64, i64)] {
        (room as usize)
            .checked_sub(1)
            .and_then(|i| self.cells.get(i))
            .map_or(&[], |c| c.as_slice())
    }

    /// Every opening, sorted.
    pub fn openings(&self) -> &[Opening] {
        &self.openings
    }

    /// Is room `room`'s space joined to the outside (through holes or doorways)?
    pub fn breached(&self, room: u16) -> bool {
        (room as usize)
            .checked_sub(1)
            .and_then(|i| self.breached.get(i))
            .copied()
            .unwrap_or(false)
    }

    /// Dig hull pixels (picture px; anything not hull is skipped): each joins the lowest-numbered room it touches, in
    /// rounds so a whole dug block joins (see the file header); then the live connectivity is rescanned.
    pub fn dig(&mut self, pixels: &[(i64, i64)]) {
        self.dig_keeping_outside(pixels, false);
    }

    /// Fix run 9 (E-0029, E-0056): [`ShipRooms::dig`], but with `keep_outside` the dug pixels that reach the space
    /// outside the ship (beyond its picture, or empty space in it that is no room), directly or through other pixels
    /// of this same dig, stay outside: they join no room. WHY: a hole dug in from outside joined the room it reached,
    /// so the room grew out to the open air; the dark room colour was then drawn where the cabin's roof and walls had
    /// been, sticking up above the hull in a jagged shape, and the room's mask kept the sea out of the hole. The room
    /// still opens where the hole meets it, so water flows in as before.
    pub fn dig_keeping_outside(&mut self, pixels: &[(i64, i64)], keep_outside: bool) {
        let mut dug: Vec<(i64, i64)> = Vec::new();
        for &(x, y) in pixels {
            if self.grid.kind(x, y) == HULL {
                self.grid.put(x, y, EMPTY);
                dug.push((x, y));
            }
        }
        if keep_outside {
            let open = self.reaching_outside(&dug);
            let now: std::collections::BTreeSet<(i64, i64)> = dug.iter().copied().collect();
            dug.retain(|&(x, y)| !(open.contains(&(x, y)) && self.roof_of_a_room(x, y, &now)));
        }
        self.adopt(&dug);
        self.changes += 1;
        self.live.note_changes(&self.grid, self.changes);
        self.live.rescan(&self.grid, usize::MAX, self.changes);
        self.refresh();
    }

    /// Fix run 9: is picture pixel (x, y) part of a room's roof: straight below it, through hull (or pixels dug just
    /// now, `now`) only, lies a room whose top row is below it? Only such pixels of a hole stay outside. WHY only
    /// roofs: a hole in a hull's side or bottom joins the room as before, so flooding through it (and how fast a holed
    /// boat sinks) doesn't change.
    fn roof_of_a_room(&self, x: i64, y: i64, now: &std::collections::BTreeSet<(i64, i64)>) -> bool {
        let h = self.grid.size().1;
        for below in y + 1..h {
            let room = self.room_at(x, below);
            if room > 0 {
                return self.cells(room).first().is_some_and(|c| c.1 > y);
            }
            if self.grid.kind(x, below) != HULL && !now.contains(&(x, below)) {
                return false; // open space or a doorway first: not a roof
            }
        }
        false
    }

    /// Fix run 9: of `dug` (just dug, now empty), the pixels that touch the outside space (beyond the picture, or an
    /// empty pixel in no room that wasn't dug just now), and every pixel of `dug` joined to one of those through `dug`.
    fn reaching_outside(&self, dug: &[(i64, i64)]) -> std::collections::BTreeSet<(i64, i64)> {
        let now: std::collections::BTreeSet<(i64, i64)> = dug.iter().copied().collect();
        let outside_space = |x: i64, y: i64| match self.grid.kind(x, y) {
            OUTSIDE => true,
            EMPTY => self.room_at(x, y) == 0 && !now.contains(&(x, y)),
            _ => false,
        };
        let mut open: std::collections::BTreeSet<(i64, i64)> = (dug.iter().copied())
            .filter(|&(x, y)| NEAR.iter().any(|(dx, dy)| outside_space(x + dx, y + dy)))
            .collect();
        let mut stack: Vec<(i64, i64)> = open.iter().copied().collect();
        while let Some((x, y)) = stack.pop() {
            for (dx, dy) in NEAR {
                let n = (x + dx, y + dy);
                if now.contains(&n) && open.insert(n) {
                    stack.push(n);
                }
            }
        }
        open
    }

    /// Fix run 10a (E-0059): the rooms with no walls left: no hull beside or above any of their pixels (only the floor
    /// under them; a doorway isn't a wall). A cabin whose roof is dug away, with a doorway on each side, is such a
    /// "room": nothing round it would hold air or water in, yet it was drawn as a dark rectangle on the deck. Rooms
    /// with no pixels (already gone) aren't listed.
    pub fn wall_less(&self) -> Vec<u16> {
        let walled = |&(x, y): &(i64, i64)| {
            [(-1, 0), (1, 0), (0, -1)]
                .iter()
                .any(|(dx, dy)| self.grid.kind(x + dx, y + dy) == HULL)
        };
        (1..=self.count())
            .filter(|&r| !self.cells(r).is_empty() && !self.cells(r).iter().any(walled))
            .collect()
    }

    /// Fix run 10a (E-0059): room `room` stops being a room: its pixels join no room (they are outside space now).
    /// Its id stays (rooms are numbered once; it simply has no pixels), so other rooms keep their numbers and their
    /// water. The caller makes sure no room water is left in it (`floating/dig.rs`).
    pub fn dissolve(&mut self, room: u16) {
        if room == 0 {
            return;
        }
        for r in self.room_of.iter_mut().filter(|r| **r == room) {
            *r = 0;
        }
        self.refresh();
    }

    /// Dug pixels join the rooms they touch, a round at a time: in each round every dug pixel still in no room takes
    /// the lowest room id among its neighbours as they were at the round's start. Stops when a round changes nothing.
    fn adopt(&mut self, dug: &[(i64, i64)]) {
        let w = self.grid.size().0;
        loop {
            let joins: Vec<((i64, i64), u16)> = (dug.iter())
                .filter(|&&(x, y)| self.room_at(x, y) == 0)
                .filter_map(|&(x, y)| {
                    let id = NEAR
                        .iter()
                        .map(|(dx, dy)| self.room_at(x + dx, y + dy))
                        .filter(|&r| r > 0)
                        .min()?;
                    Some(((x, y), id))
                })
                .collect();
            if joins.is_empty() {
                return;
            }
            for ((x, y), id) in joins {
                self.room_of[(y * w + x) as usize] = id;
            }
        }
    }

    /// Work out each room's pixels, the openings and which rooms are breached, from the room map and the hull.
    fn refresh(&mut self) {
        let (w, h) = self.grid.size();
        let rooms = self.room_of.iter().copied().max().unwrap_or(0) as usize;
        let rooms = rooms.max(self.cells.len()); // rooms never vanish, even if a test digs oddly
        let mut cells = vec![Vec::new(); rooms];
        for y in 0..h {
            for x in 0..w {
                let r = self.room_of[(y * w + x) as usize];
                if r > 0 {
                    cells[r as usize - 1].push((x, y));
                }
            }
        }
        let outside = self.live.body_at(0, 0);
        self.breached = (cells.iter())
            .map(|c| (c.first()).is_some_and(|&(x, y)| self.live.body_at(x + 1, y + 1) == outside))
            .collect();
        self.cells = cells;
        self.openings = self.find_openings();
    }

    /// The openings (see [`Opening`]): each room pixel beside the outside, another room or a doorway.
    fn find_openings(&self) -> Vec<Opening> {
        let doors = self.doorways();
        let mut out = std::collections::BTreeSet::new();
        for (i, c) in self.cells.iter().enumerate() {
            let room = i as u16 + 1;
            for &(x, y) in c {
                for (dx, dy) in NEAR {
                    let (nx, ny) = (x + dx, y + dy);
                    let k = self.grid.kind(nx, ny);
                    let sides: Vec<Side> = match (k, self.room_at(nx, ny)) {
                        (HULL, _) => Vec::new(),
                        (DOOR, _) => doors.sides_of(nx, ny),
                        (_, 0) => vec![Side::Outside],
                        (_, r) => vec![Side::Room(r)],
                    };
                    for to in sides.into_iter().filter(|s| *s != Side::Room(room)) {
                        out.insert(Opening { room, x, y, to });
                    }
                }
            }
        }
        out.into_iter().collect()
    }

    /// The doorways: connected doorway pixels, each group with the sides it opens onto (rooms, or the outside).
    fn doorways(&self) -> Doorways {
        let (w, h) = self.grid.size();
        let mut group = vec![usize::MAX; (w * h) as usize];
        let mut sides: Vec<Vec<Side>> = Vec::new();
        for start in 0..(w * h) {
            let (sx, sy) = (start % w, start / w);
            if self.grid.kind(sx, sy) != DOOR || group[start as usize] != usize::MAX {
                continue;
            }
            let g = sides.len();
            let mut found = std::collections::BTreeSet::new();
            let mut stack = vec![(sx, sy)];
            group[start as usize] = g;
            while let Some((x, y)) = stack.pop() {
                for (dx, dy) in NEAR {
                    let (nx, ny) = (x + dx, y + dy);
                    match (self.grid.kind(nx, ny), self.room_at(nx, ny)) {
                        (HULL, _) => {}
                        (DOOR, _) if group[(ny * w + nx) as usize] == usize::MAX => {
                            group[(ny * w + nx) as usize] = g;
                            stack.push((nx, ny));
                        }
                        (DOOR, _) => {}
                        (_, 0) => {
                            found.insert(Side::Outside);
                        }
                        (_, r) => {
                            found.insert(Side::Room(r));
                        }
                    }
                }
            }
            sides.push(found.into_iter().collect());
        }
        Doorways { w, group, sides }
    }

    /// D3: room `room`'s `count` deepest pixels along `down` (a whole-number direction, e.g. (0, 256) = straight down
    /// the picture), deepest first; ties: lower along the perpendicular first, then by row and column. Integers only,
    /// so every copy gives the same pixels. More than the room holds: all of it. (The rule is [`fill_cells`]'s, which
    /// a guest's window runs on the room map it was sent.)
    pub fn fill(&self, room: u16, count: u32, down: (i32, i32)) -> Vec<(i64, i64)> {
        fill_cells(self.cells(room), count, down)
    }

    /// Run 4 (D4): how deep the surface of room `room`'s water lies along `down` (the [`depth`] of its shallowest
    /// filled pixel), or None when it holds none. A pixel with a depth at or past it is under the room's water.
    pub fn surface(&self, room: u16, count: u32, down: (i32, i32)) -> Option<i64> {
        surface_of(self.cells(room), count, down)
    }

    /// Room cargo slice 3 (plan G-0056): for every picture pixel (row by row), is it a doorway pixel whose doorway
    /// opens onto the outside (a cabin's side door, a door in a roof)? A doorway joining only rooms (a bulkhead's) is
    /// false: a grain in it would sit in a pocket of world inside the moving ship, so cargo treats it as wall.
    pub fn doors_to_outside(&self) -> Vec<bool> {
        let doors = self.doorways();
        (0..doors.group.len())
            .map(|i| {
                let g = doors.group[i];
                g != usize::MAX && doors.sides[g].contains(&Side::Outside)
            })
            .collect()
    }
}

/// How deep picture pixel (x, y) lies along `down` (whole numbers: px × 256 for a unit-length `down`). Bigger is
/// deeper. The fill's own sort key, so a pixel's depth and the fill always agree.
pub fn depth(x: i64, y: i64, down: (i32, i32)) -> i64 {
    x * down.0 as i64 + y * down.1 as i64
}

/// The shared integer fill (D3; run 4 shares it with every window, D6): of `cells` (a room's pixels, row by row),
/// the `count` deepest along `down`, deepest first; ties lower along the perpendicular first, then by row and column.
///
/// M3 close-out (P1 speed, "same answers, less time"): the old version sorted the whole room every call (a few
/// thousand pixels, re-working each pixel's key at every comparison), several times a tick per flooded ship. Now each
/// pixel's key is worked out once, only the `count` deepest are picked out (`select_nth_unstable`, no full sort), and
/// just those are sorted. WHY it gives exactly the old list: the key ends in the pixel's own row and column, so no two
/// different pixels share a key; with every key different there is only one right order, whichever sort finds it.
/// `the_fast_fill_matches_the_full_sort` compares it with the old version ([`fill_cells_by_full_sort`]).
pub fn fill_cells(cells: &[(i64, i64)], count: u32, down: (i32, i32)) -> Vec<(i64, i64)> {
    let mut keyed: Vec<(FillKey, (i64, i64))> = cells
        .iter()
        .map(|&(x, y)| (fill_key(x, y, down), (x, y)))
        .collect();
    let count = (count as usize).min(keyed.len());
    if count < keyed.len() {
        // Everything before index `count` is now one of the `count` smallest keys (the deepest pixels).
        keyed.select_nth_unstable(count);
        keyed.truncate(count);
    }
    keyed.sort_unstable();
    keyed.into_iter().map(|(_, cell)| cell).collect()
}

/// The fill's sort key for picture pixel (x, y): deeper first (minus the depth), then lower along the perpendicular,
/// then by row and column (so every pixel's key is different).
type FillKey = (i64, i64, i64, i64);

/// See [`FillKey`].
fn fill_key(x: i64, y: i64, down: (i32, i32)) -> FillKey {
    let (dx, dy) = (down.0 as i64, down.1 as i64);
    (-depth(x, y, down), x * dy - y * dx, y, x)
}

/// The fill as it was first written (run 4): a full sort of the room. Kept so a test can show [`fill_cells`] gives
/// the same pixels in the same order.
#[cfg(test)]
pub(crate) fn fill_cells_by_full_sort(
    cells: &[(i64, i64)],
    count: u32,
    down: (i32, i32),
) -> Vec<(i64, i64)> {
    let (dx, dy) = (down.0 as i64, down.1 as i64);
    let mut c = cells.to_vec();
    c.sort_by_key(|&(x, y)| (-depth(x, y, down), x * dy - y * dx, y, x));
    c.truncate(count as usize);
    c
}

/// The depth of the shallowest of `cells`' `count` filled pixels (see [`ShipRooms::surface`]).
///
/// M3 close-out (P1 speed): the old version built the whole fill (a sort of the room) only to read its last pixel's
/// depth. That depth is just the `count`-th biggest depth in the room (ties don't matter: tied pixels have the same
/// depth), so it is picked out of the depths directly (`select_nth_unstable`, no sort). Whole numbers, so exactly
/// the old answer; `the_fast_surface_matches_the_fill` checks it against the fill.
pub fn surface_of(cells: &[(i64, i64)], count: u32, down: (i32, i32)) -> Option<i64> {
    if count == 0 || cells.is_empty() {
        return None;
    }
    // Minus the depth, so the deepest pixel comes first (as in the fill's key).
    let mut shallow: Vec<i64> = cells.iter().map(|&(x, y)| -depth(x, y, down)).collect();
    let last = (count as usize).min(shallow.len()) - 1; // the fill's last pixel
    let (_, nth, _) = shallow.select_nth_unstable(last);
    Some(-*nth)
}

/// Run 4 (D6): a room map (one room id per pixel, row by row) as runs of (id, how many), so it travels in a few
/// hundred bytes: a ship's picture is mostly long runs of "no room" and of one room.
pub fn map_runs(map: &[u16]) -> Vec<(u16, u32)> {
    let mut runs: Vec<(u16, u32)> = Vec::new();
    for &id in map {
        match runs.last_mut() {
            Some((last, n)) if *last == id => *n += 1,
            _ => runs.push((id, 1)),
        }
    }
    runs
}

/// The room map back from [`map_runs`], or None if the runs don't add up to exactly `len` pixels (a damaged message).
pub fn map_from_runs(runs: &[(u16, u32)], len: usize) -> Option<Vec<u16>> {
    let total: u64 = runs.iter().map(|&(_, n)| n as u64).sum();
    if total != len as u64 {
        return None;
    }
    let mut map = Vec::with_capacity(len);
    for &(id, n) in runs {
        map.extend(std::iter::repeat_n(id, n as usize));
    }
    Some(map)
}

/// Each room's pixels (index = id − 1), row by row, from a `w`-wide room map: the same lists the server's rooms keep,
/// so [`fill_cells`] lays a guest's room water out exactly as the server's.
pub fn cells_of_map(w: i64, map: &[u16]) -> Vec<Vec<(i64, i64)>> {
    let rooms = map.iter().copied().max().unwrap_or(0) as usize;
    let mut cells = vec![Vec::new(); rooms];
    if w <= 0 {
        return cells;
    }
    for (i, &id) in map.iter().enumerate() {
        if id > 0 {
            cells[id as usize - 1].push((i as i64 % w, i as i64 / w));
        }
    }
    cells
}

/// The doorway groups (see [`ShipRooms::doorways`]).
struct Doorways {
    w: i64,
    group: Vec<usize>,
    sides: Vec<Vec<Side>>,
}

impl Doorways {
    /// The sides the doorway at picture pixel (x, y) opens onto.
    fn sides_of(&self, x: i64, y: i64) -> Vec<Side> {
        let g = self.group[(y * self.w + x) as usize];
        self.sides.get(g).cloned().unwrap_or_default()
    }
}

/// Fix run 17 (E-0096): the picture pixels a ship's loose bodies cover in its rooms, as (first index, how many) runs of
/// `y * w + x` indices: what the host sends a guest beside the room water's counts (`RoomWaterNews::covered`), so the
/// guest lays its water over exactly the host's free pixels. `covered` = one flag per picture pixel.
pub fn covered_runs(covered: &[bool]) -> Vec<(u32, u16)> {
    let mut runs: Vec<(u32, u16)> = Vec::new();
    for (i, _) in covered.iter().enumerate().filter(|(_, c)| **c) {
        match runs.last_mut() {
            // WHY the u16 limit: a run longer than 65,535 px starts a new one (no ship picture row is that wide).
            Some((start, n)) if *start as usize + *n as usize == i && *n < u16::MAX => *n += 1,
            _ => runs.push((i as u32, 1)),
        }
    }
    runs
}

/// Fix run 17: one room's FREE pixels: its `cells` (row by row, as the rooms keep them) without the ones the `runs`
/// ([`covered_runs`]) cover, in the same order, so [`fill_cells`] on them gives the host's and a guest's water pixel
/// for pixel. `w` = the picture's width.
pub fn free_cells_of(cells: &[(i64, i64)], runs: &[(u32, u16)], w: i64) -> Vec<(i64, i64)> {
    if runs.is_empty() {
        return cells.to_vec();
    }
    let hit = |i: i64| -> bool {
        // The last run starting at or before i covers it?
        let k = runs.partition_point(|&(s, _)| s as i64 <= i);
        k > 0 && {
            let (s, n) = runs[k - 1];
            i < s as i64 + n as i64
        }
    };
    (cells.iter().copied())
        .filter(|&(x, y)| !hit(y * w + x))
        .collect()
}

#[cfg(test)]
mod tests;
