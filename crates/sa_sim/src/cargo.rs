//! # Room cargo: loose grains lying inside a body's rooms (plan G-0056, slice 1)
//!
//! **What it's for.** A ship's rooms aren't world pixels: the world sees a room as solid (it is in the pieces' mask),
//! so before room cargo the crumbs you dug out of a cabin's roof piled up ON the roof and never dropped into the dark
//! cabin (issue E-0081). Room cargo keeps the grains that get into a room (mining crumbs, sand, gravel) in a small
//! grid of their own, one byte per pixel of the body's picture, and moves them with the ground's own sand rules, but
//! in the body's frame, so the pile rides along with the ship:
//!
//! ```text
//!   CargoGrid (one per body that holds cargo; made when its first grain arrives)
//!     cells[y * w + x] = 0 (empty) or the grain's world cell byte (material + LOOSE flag)
//!     down = one of the picture's four directions, snapped from the real down (snap_down, tip_deg)
//!   each tick, while awake (step):
//!     deepest grains first:  fall straight along down (up to the world's fall budget)
//!                            else slide one pixel diagonally down (random side, seeded by tick and pixel)
//!                            else rest
//!     a grain only ever moves onto an EMPTY pixel of its OWN room (never onto hull, never between rooms)
//!   asleep after `sleep_ticks` ticks in which no grain could move; woken by a grain in or out, or a new down
//! ```
//!
//! **Slices 2 and 3** (`step_with` and [`Around`]: the server says what lies round the rooms): a player's box is solid
//! to grains; grains may cross into a room that touches theirs; and a grain whose straight FALL lands on an opening (a
//! hole under it) leaves into the world when the world takes it. A diagonal SLIDE onto an opening leaves only when
//! [`Around::slides_out`] (the server: the ship is tipped past `tip_deg` or capsized), so upright a doorway holds a
//! pile like a sill, while a hole in the floor drains the sand above it.
//!
//! WHY a grid and not a count per room (like room water): a count can't make piles. Crumbs through a roof hole would
//! appear as a flat layer, and sand would slop like water. WHY "down" snaps to the picture's four directions: a
//! bobbing boat (±10°) then never changes its cargo's down, so a settled pile sleeps; past `tip_deg` (45° by default)
//! the sand runs to the low side, like real sand's slide angle.
//!
//! **Sleep is sound:** "still" means no grain COULD move (not just "none did": at low gravity a grain can roll a fall
//! budget of 0 and wait a tick), so an asleep grid is exactly one a full step wouldn't change. The proptest below
//! checks that after every random step.
//!
//! Engine-free and server-free: the server (`sa_server` `floating/room_cargo.rs`) decides when grains enter and keeps
//! one grid per body; nothing here knows about the world, water or players.

use sa_world::ID_MASK;
use sa_world::noise::hash01;

/// The four picture directions cargo's "down" can be (x right, y down), by index: index k lies k × 90° clockwise from
/// the picture's own down, matching room water's `down()` (sin, cos of the roll): a ship rolled 90° clockwise has its
/// picture's +x pointing at the planet.
pub const DOWNS: [(i64, i64); 4] = [(0, 1), (1, 0), (0, -1), (-1, 0)];

/// Salt for the fall budget's random roll (so it differs from the slide side's).
const FALL_SALT: u64 = 0xc4a6_0f11;
/// Salt for the slide side's random pick.
const SIDE_SALT: u64 = 0x51de_c4a6;

/// What one step of the cargo rules uses (the server fills it from its settings each tick).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepRules {
    /// The average fall in px a tick: the world's `(fall_px − ½) × g`, the fraction rolled at random per grain (so
    /// cargo falls exactly as fast as the world's sand).
    pub fall_mean: f64,
    /// `cargo.slide`: grains slide one pixel diagonally off a pile (on), or stack in straight columns (off).
    pub slide: bool,
    /// The server tick (seeds the random rolls, so every run repeats exactly).
    pub tick: u64,
    /// `cargo.sleep_ticks`: ticks in a row in which no grain could move before the grid sleeps.
    pub sleep_ticks: u32,
}

/// What one step did (the harness's `CargoSteps`, the flight log).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StepResult {
    /// The grid was awake and stepped (0 or 1).
    pub stepped: u32,
    /// Grains that moved.
    pub moved: u32,
    /// Grains that moved or could have (a grain that rolled a fall budget of 0 is waiting, not resting).
    pub could_move: u32,
    /// Grains looked at.
    pub visited: u32,
    // ---- Slice 3 (appended) ----
    /// Grains that left the grid through an opening (the world took them, [`Around::leave`]).
    pub left: u32,
    /// Grains that moved onto another room's pixel ([`Around::between_rooms`]).
    pub crossed: u32,
    /// Grains whose move onto an opening the world refused (its cell was taken): they rest, but the server wakes the
    /// grid again later, since the world there may change.
    pub refused: u32,
}

/// What lies round a grid's rooms, for one step (slices 2 and 3; the server knows the world, players and hull).
/// [`Closed`] is slice 1's: no player boxes, no crossing between rooms, no way out.
pub trait Around {
    /// Is empty room pixel (x, y) solid to grains anyway (a player's box stands there)? Default: no.
    fn solid(&self, _x: i64, _y: i64) -> bool {
        false
    }
    /// May a grain move onto a pixel of ANOTHER room (rooms touching directly)? Default: no.
    fn between_rooms(&self) -> bool {
        false
    }
    /// Is `to`, a pixel of no room (or beyond the picture), an opening a grain could leave through now (not hull; and
    /// pouring out allowed)? A cheap look that changes nothing. Default: no.
    fn opening(&self, _to: (i64, i64)) -> bool {
        false
    }
    /// May a grain leave by sliding DIAGONALLY onto an opening (not only by falling straight onto one)? The server: only
    /// while the ship is tipped past `tip_deg` (upright, a doorway holds a pile like a sill). Default: no.
    fn slides_out(&self) -> bool {
        false
    }
    /// A grain (`cell`) at picture pixel `from` whose next move lands on `to`, an [`Around::opening`]: does it leave
    /// into the world there? True only when the world took it (its world cell free, or water it swapped with); the grid
    /// then forgets it. Default: never.
    fn leave(&mut self, _from: (i64, i64), _to: (i64, i64), _cell: u8) -> bool {
        false
    }
    /// A grain has just moved from a pixel of room `from` onto one of room `to` (room ids; fix run 21). WHY told: the
    /// grain took a pixel the other room's water may be lying on, and only the server knows about water. Default:
    /// nothing to do.
    fn crossed(&mut self, _from: u16, _to: u16) {}
}

/// Slice 1's surroundings: rooms closed to the world, no boxes, each grain kept in its own room.
pub struct Closed;
impl Around for Closed {}

/// One body's cargo (see the file header).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CargoGrid {
    w: i64,
    h: i64,
    cells: Vec<u8>,
    count: u32,
    /// Index into [`DOWNS`].
    down: usize,
    /// Ticks in a row in which no grain could move.
    still_ticks: u32,
    awake: bool,
    /// Goes up whenever a grain moves, enters or leaves (the window's redraw key).
    version: u64,
}

impl CargoGrid {
    /// An empty grid for a `w` × `h` px picture, down = the picture's own down, awake.
    pub fn new(w: i64, h: i64) -> CargoGrid {
        CargoGrid {
            w: w.max(0),
            h: h.max(0),
            cells: vec![0; (w.max(0) * h.max(0)) as usize],
            count: 0,
            down: 0,
            still_ticks: 0,
            awake: true,
            version: 0,
        }
    }

    /// The picture's size, px.
    pub fn size(&self) -> (i64, i64) {
        (self.w, self.h)
    }

    /// Every pixel's byte, row by row (0 = empty).
    pub fn cells(&self) -> &[u8] {
        &self.cells
    }

    /// How many grains it holds.
    pub fn count(&self) -> u32 {
        self.count
    }

    /// Down now, as a picture direction (one of [`DOWNS`]).
    pub fn down(&self) -> (i64, i64) {
        DOWNS[self.down]
    }

    /// Is it being stepped (a grain could move lately)?
    pub fn is_awake(&self) -> bool {
        self.awake
    }

    /// What a save keeps besides the cells (plan G-0056, `!cargo`): down as an index into [`DOWNS`], and the ticks in
    /// a row nothing could move (with [`CargoGrid::is_awake`], the sleep state).
    pub fn saved_state(&self) -> (u8, u32) {
        (self.down as u8, self.still_ticks)
    }

    /// A grid back from a save: `cells` row by row (`w` × `h` of them), down as an index into [`DOWNS`], and its sleep
    /// state. None when it doesn't add up (wrong length, no such down), so a damaged save is refused, never guessed.
    pub fn from_saved(
        w: i64,
        h: i64,
        cells: Vec<u8>,
        down: u8,
        still_ticks: u32,
        awake: bool,
    ) -> Option<CargoGrid> {
        if w < 0 || h < 0 || cells.len() as i64 != w * h || down as usize >= DOWNS.len() {
            return None;
        }
        let count = cells.iter().filter(|c| **c != 0).count() as u32;
        Some(CargoGrid {
            w,
            h,
            cells,
            count,
            down: down as usize,
            still_ticks,
            awake,
            version: 0,
        })
    }

    /// Goes up whenever a grain moves, enters or leaves.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The index of picture pixel (x, y), or None outside the picture.
    fn index(&self, x: i64, y: i64) -> Option<usize> {
        ((0..self.w).contains(&x) && (0..self.h).contains(&y)).then(|| (y * self.w + x) as usize)
    }

    /// The byte at picture pixel (x, y) (0: empty, or outside the picture).
    pub fn get(&self, x: i64, y: i64) -> u8 {
        self.index(x, y).map_or(0, |i| self.cells[i])
    }

    /// Put a grain (`cell`, a world cell byte, not 0) on picture pixel (x, y) if it is empty; wakes the grid. The
    /// caller makes sure (x, y) is a room pixel. Returns whether it went in.
    pub fn put(&mut self, x: i64, y: i64, cell: u8) -> bool {
        let Some(i) = self.index(x, y) else {
            return false;
        };
        if cell == 0 || self.cells[i] != 0 {
            return false;
        }
        self.cells[i] = cell;
        self.count += 1;
        self.touched();
        true
    }

    /// Take the grain off picture pixel (x, y) (0: there was none); wakes the grid.
    pub fn take(&mut self, x: i64, y: i64) -> u8 {
        let Some(i) = self.index(x, y) else {
            return 0;
        };
        let cell = std::mem::take(&mut self.cells[i]);
        if cell != 0 {
            self.count -= 1;
            self.touched();
        }
        cell
    }

    /// Something changed: wake, and move the version on.
    fn touched(&mut self) {
        self.wake();
        self.version += 1;
    }

    /// Wake it (it steps again until it is still for `sleep_ticks`).
    pub fn wake(&mut self) {
        self.awake = true;
        self.still_ticks = 0;
    }

    /// Wake it for ONE look (room cargo slice 4): it steps once, and if nothing could move it is asleep again at
    /// once; if something moves it stays awake as after [`CargoGrid::wake`]. WHY: grains the world refused at an
    /// opening (the cell outside taken) are looked at again now and then in case the world made room; a full wake
    /// for each look kept a resting wreck's cargo stepping every tick (the cargo soak found it).
    pub fn look_again(&mut self) {
        self.awake = true;
        self.still_ticks = self.still_ticks.max(u32::MAX / 2); // one still step reaches any sleep_ticks
    }

    /// Snap "down" from the body's roll `angle` (radians, clockwise +; the down of the picture turned by it). Down
    /// changes only once the real down is more than `tip_deg` from the current one, and then to the nearest of the
    /// picture's four directions. Returns whether it changed (and then wakes the grid).
    pub fn snap_down(&mut self, angle: f64, tip_deg: f64) -> bool {
        use std::f64::consts::{FRAC_PI_2, PI, TAU};
        let now = self.down as f64 * FRAC_PI_2;
        let off = (angle - now + PI).rem_euclid(TAU) - PI; // −π..π, the short way round
        if off.abs().to_degrees() <= tip_deg {
            return false;
        }
        let k = (angle / FRAC_PI_2).round().rem_euclid(4.0) as usize % 4;
        if k == self.down {
            return false;
        }
        self.down = k;
        self.wake();
        true
    }

    /// Is picture pixel (x, y) an empty pixel a grain of room `room` may move onto: a pixel of its own room (or, when
    /// `around` allows it, of any room), with no grain and no player's box on it? (`room_of`: one room id per picture
    /// pixel, 0 = none.)
    fn free(&self, room_of: &[u16], x: i64, y: i64, room: u16, around: &dyn Around) -> bool {
        self.index(x, y).is_some_and(|i| {
            let r = room_of.get(i).copied().unwrap_or(0);
            let ok = r == room || (r != 0 && around.between_rooms());
            self.cells[i] == 0 && ok && !around.solid(x, y)
        })
    }

    /// Is picture pixel (x, y) a way out: a pixel of no room, or beyond the picture? (Hull or an opening: the server's
    /// [`Around::leave`] tells them apart.)
    fn out(&self, room_of: &[u16], x: i64, y: i64) -> bool {
        self.index(x, y)
            .is_none_or(|i| room_of.get(i).copied().unwrap_or(0) == 0)
    }

    /// One step of the cargo rules (see the file header), slice 1's way: rooms closed, no boxes ([`Closed`]). Does
    /// nothing while asleep. `room_of` = the body's room map (one id per picture pixel, row by row, the same size as
    /// the grid).
    pub fn step(&mut self, room_of: &[u16], rules: &StepRules) -> StepResult {
        self.step_with(room_of, rules, &mut Closed)
    }

    /// One step with these surroundings (slices 2 and 3): player boxes are solid, grains may cross between rooms,
    /// and a grain whose move lands on a way out leaves when the world takes it.
    pub fn step_with(
        &mut self,
        room_of: &[u16],
        rules: &StepRules,
        around: &mut dyn Around,
    ) -> StepResult {
        let mut r = StepResult::default();
        if !self.awake || self.count == 0 {
            self.awake = false;
            return r;
        }
        r.stepped = 1;
        for (x, y) in self.deepest_first() {
            let i = (y * self.w + x) as usize;
            if self.cells[i] == 0 {
                continue;
            }
            r.visited += 1;
            let room = room_of.get(i).copied().unwrap_or(0);
            match self.grain_move(room_of, room, x, y, rules, around) {
                Move::Rest => {}
                Move::Refused => r.refused += 1,
                Move::Wait => r.could_move += 1,
                Move::Gone => {
                    self.cells[i] = 0;
                    self.count -= 1;
                    (r.moved, r.could_move, r.left) = (r.moved + 1, r.could_move + 1, r.left + 1);
                }
                Move::To(tx, ty) => {
                    let cell = std::mem::take(&mut self.cells[i]);
                    let to = (ty * self.w + tx) as usize;
                    self.cells[to] = cell;
                    let into = room_of.get(to).copied().unwrap_or(0);
                    if into != room {
                        r.crossed += 1;
                        around.crossed(room, into);
                    }
                    r.moved += 1;
                    r.could_move += 1;
                }
            }
        }
        if r.moved > 0 {
            self.version += 1;
        }
        if r.could_move == 0 {
            self.still_ticks = self.still_ticks.saturating_add(1); // (a look starts it near the top)
            if self.still_ticks >= rules.sleep_ticks.max(1) {
                self.awake = false;
            }
        } else {
            self.still_ticks = 0;
        }
        r
    }

    /// Where the grain at (x, y) in room `room` goes this step (see [`Move`]): fall along down (up to the budget),
    /// else slide diagonally down (a random side first), else rest. A move whose very next pixel is a way out asks
    /// `around` to take the grain into the world.
    fn grain_move(
        &self,
        room_of: &[u16],
        room: u16,
        x: i64,
        y: i64,
        rules: &StepRules,
        around: &mut dyn Around,
    ) -> Move {
        let (dx, dy) = self.down();
        let roll = hash01(rules.tick ^ FALL_SALT, x, y);
        let budget = ((rules.fall_mean + roll).floor() as i64).clamp(0, 64);
        let mut n = 0;
        while n < budget && self.free(room_of, x + dx * (n + 1), y + dy * (n + 1), room, around) {
            n += 1;
        }
        if n > 0 {
            return Move::To(x + dx * n, y + dy * n);
        }
        let cell = self.get(x, y);
        let mut refused = false;
        let below = (x + dx, y + dy);
        if self.free(room_of, below.0, below.1, room, around) {
            return Move::Wait; // it could fall, but rolled a budget of 0 (low gravity)
        }
        if self.out(room_of, below.0, below.1) && around.opening(below) {
            if budget == 0 {
                return Move::Wait;
            }
            if around.leave((x, y), below, cell) {
                return Move::Gone;
            }
            refused = true;
        }
        if !rules.slide {
            return if refused { Move::Refused } else { Move::Rest };
        }
        // Diagonally down: one step along down plus one step across it, a random side first.
        let (px, py) = (-dy, dx);
        let first = if hash01(rules.tick ^ SIDE_SALT, x, y) < 0.5 {
            -1
        } else {
            1
        };
        for s in [first, -first] {
            let (tx, ty) = (x + dx + px * s, y + dy + py * s);
            if self.free(room_of, tx, ty, room, around) {
                return if budget > 0 {
                    Move::To(tx, ty)
                } else {
                    Move::Wait
                };
            }
            if around.slides_out() && self.out(room_of, tx, ty) && around.opening((tx, ty)) {
                if budget == 0 {
                    return Move::Wait; // it could slide out, but rolled a budget of 0
                }
                if around.leave((x, y), (tx, ty), cell) {
                    return Move::Gone;
                }
                refused = true;
            }
        }
        if refused { Move::Refused } else { Move::Rest }
    }

    /// Every picture pixel, deepest along down first. WHY that order: a grain falling or sliding always lands on a
    /// deeper row, one already looked at, so nothing moves twice in a step and a falling column moves together.
    fn deepest_first(&self) -> Vec<(i64, i64)> {
        let (w, h) = (self.w, self.h);
        let mut out = Vec::with_capacity((w * h) as usize);
        match self.down() {
            (0, 1) => (0..h)
                .rev()
                .for_each(|y| (0..w).for_each(|x| out.push((x, y)))),
            (0, _) => (0..h).for_each(|y| (0..w).for_each(|x| out.push((x, y)))),
            (1, _) => (0..w)
                .rev()
                .for_each(|x| (0..h).for_each(|y| out.push((x, y)))),
            _ => (0..w).for_each(|x| (0..h).for_each(|y| out.push((x, y)))),
        }
        out
    }

    /// Grains on a pixel that isn't a room pixel (`room_of` 0, or beyond the map): should always be 0
    /// (`CargoMisplaced`).
    pub fn misplaced(&self, room_of: &[u16]) -> u32 {
        (self.cells.iter().enumerate())
            .filter(|(i, c)| **c != 0 && room_of.get(*i).copied().unwrap_or(0) == 0)
            .count() as u32
    }

    /// Grains in each room (index = room id − 1), for `rooms` rooms.
    pub fn per_room(&self, room_of: &[u16], rooms: u16) -> Vec<u32> {
        let mut out = vec![0u32; rooms as usize];
        for (i, _) in self.cells.iter().enumerate().filter(|(_, c)| **c != 0) {
            let r = room_of.get(i).copied().unwrap_or(0) as usize;
            if let Some(n) = r.checked_sub(1).and_then(|r| out.get_mut(r)) {
                *n += 1;
            }
        }
        out
    }

    /// Add its grains to `out`, by material id (the world's material totals).
    pub fn add_totals(&self, out: &mut [u64; 64]) {
        for &c in self.cells.iter().filter(|&&c| c != 0) {
            out[(c & ID_MASK) as usize] += 1;
        }
    }

    /// Of `cells` (a room's pixels, in the room's order), the ones no grain lies on, in the same order: the room's
    /// space for water. With no cargo it is exactly `cells`.
    pub fn free_of(&self, cells: &[(i64, i64)]) -> Vec<(i64, i64)> {
        (cells.iter().copied())
            .filter(|&(x, y)| self.get(x, y) == 0)
            .collect()
    }

    /// A short number that changes with every grain's place and byte (the server's fingerprint mixes it in).
    pub fn hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for (i, &c) in self.cells.iter().enumerate().filter(|(_, c)| **c != 0) {
            for v in [i as u64, c as u64] {
                h ^= v;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        h
    }
}

/// Where one grain goes in a step.
enum Move {
    /// Nowhere: it rests.
    Rest,
    /// It could move but rolled a fall budget of 0 this tick (low gravity): it waits.
    Wait,
    /// To this picture pixel.
    To(i64, i64),
    /// Out of the grid through an opening: the world took it (slice 3).
    Gone,
    /// It rests because the world refused it at an opening (that cell was taken; slice 3).
    Refused,
}

#[cfg(test)]
mod tests;
