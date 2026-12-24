//! # Room cargo moving through openings (plan G-0056 slices 2 and 3)
//!
//! **What it's for.** Slice 1's grains stayed in their own room for ever. Here the grid's step (`sa_sim::cargo`,
//! [`Around`]) learns what lies round the rooms, from the server:
//!
//! ```text
//!   cargo_step_round(body):
//!     solid     a player aboard this body: their box's picture pixels are solid to grains (cargo.stand), so sand
//!               rests on your head and never fills the space you stand in (a box that moves wakes the cargo)
//!     between   rooms touching directly (a dug wall): grains fall from one into the other (cargo.pours_out ≠ never);
//!               into a full room, the grain and one pixel of that room's water swap places (fix run 21)
//!     opening   a grain's next move lands on a pixel of no room that isn't hull (a dug hole, a doorway to the
//!               outside, beyond the picture), and pouring out is allowed now (cargo.pours_out). A straight FALL onto
//!               one leaves (a hole in the floor drains the sand above it); a diagonal SLIDE onto one leaves only
//!               while the ship is tipped past tip_deg or capsized (upright, a doorway holds a pile like a sill):
//!       leave   its world cell (turned with the ship) is AIR and free (no body, no room, no player there) ──► the
//!               grain is written there (a poured crumb is an ordinary loose crumb: it packs, never fades)
//!               its world cell is WATER (below the waterline) ──► they SWAP: the grain goes there, and that water
//!               pixel joins the room the grain left (the grain's pixel is free now, so it fits). Exact.
//!               anything else ──► refused: the grain rests; the grid is woken again every sleep_ticks ticks
//!   side entry (cargo_enter, slice 3): a loose world grain resting diagonally above an opening to the outside slides
//!               in, as a pile slumping into a doorway would
//! ```
//!
//! WHY a doorway joining only rooms (a bulkhead's) is wall to cargo: its pixels are world space inside the moving
//! hull, so a grain left there would sit in a pocket of world the ship then moves through. Grains still cross
//! between rooms that touch directly.
//!
//! **Conservation:** every grain that leaves is written into exactly one world cell (claimed, so two grains never
//! land on one cell when a turned picture maps two pixels to it), or swapped with exactly one water pixel that joins
//! the room. Nothing goes through the ledger: matter moves, none is made.

use super::Placement;
use crate::Server;
use crate::place::Place;
use crate::player::{PLAYER_H, PLAYER_W};
use sa_sim::cargo::{Around, StepRules};
use sa_sim::rooms::{DOOR, HULL, ShipRooms};
use sa_world::{Material, World};
use std::cell::OnceCell;
use std::collections::BTreeSet;

/// A player's box in a body's picture: (x0, y0, x1, y1), x1 and y1 not included.
pub(super) type PictureBox = (i64, i64, i64, i64);

/// One grain leaving this step: its world cell, its byte, and the room it left when it swapped with water there
/// (None: it went into air).
type Leaving = ((i64, i64), u8, Option<u16>);

/// What lies round one body's rooms this step (see the file header): the server's side of `sa_sim`'s [`Around`].
struct Round<'a> {
    rooms: &'a ShipRooms,
    /// Doorway pixels opening onto the outside, worked out the first time a grain meets a doorway this step.
    doors: OnceCell<Vec<bool>>,
    boxes: &'a [PictureBox],
    between: bool,
    pours: bool,
    /// The ship is tipped past `tip_deg` (cargo's down isn't the picture's own): grains may slide out diagonally too.
    slides: bool,
    at: Placement,
    world: &'a World,
    mask: &'a sa_sim::PixelMask,
    /// Players' world boxes (top-left, wrapped x), never a destination.
    world_boxes: &'a [(i64, i64)],
    width: i64,
    /// World cells taken this step (two grains never share one) and the grains leaving.
    claimed: BTreeSet<(i64, i64)>,
    leaving: Vec<Leaving>,
    /// Fix run 21: the grains that moved between rooms this step, in order: (room left, room entered).
    crossings: Vec<(u16, u16)>,
}

impl Round<'_> {
    /// Is world cell (x, y) inside a player's box?
    fn in_player(&self, x: i64, y: i64) -> bool {
        (self.world_boxes.iter()).any(|&(bx, by)| {
            (x - bx).rem_euclid(self.width) < PLAYER_W && y >= by && y < by + PLAYER_H
        })
    }
}

impl Around for Round<'_> {
    fn solid(&self, x: i64, y: i64) -> bool {
        (self.boxes.iter()).any(|&(x0, y0, x1, y1)| (x0..x1).contains(&x) && (y0..y1).contains(&y))
    }

    fn between_rooms(&self) -> bool {
        self.between
    }

    fn slides_out(&self) -> bool {
        self.slides
    }

    fn opening(&self, (x, y): (i64, i64)) -> bool {
        if !self.pours || self.solid(x, y) {
            return false;
        }
        match self.rooms.kind(x, y) {
            HULL => false,
            DOOR => {
                let (w, _) = self.rooms.size();
                let doors = self.doors.get_or_init(|| self.rooms.doors_to_outside());
                doors.get((y * w + x) as usize).copied().unwrap_or(false)
            }
            _ => true, // a dug hole outside every room, or beyond the picture
        }
    }

    fn leave(&mut self, from: (i64, i64), to: (i64, i64), cell: u8) -> bool {
        let (cx, cy) = self.at.world_cell(to);
        let cx = cx.rem_euclid(self.width);
        let free = self.world.holds_row(cy)
            && !self.mask.contains(cx, cy)
            && !self.in_player(cx, cy)
            && !self.claimed.contains(&(cx, cy));
        let here = self.world.get_cell(cx, cy);
        let swap = match here {
            _ if !free => return false,
            h if h == Material::Air as u8 => None,
            h if h == Material::Water as u8 => match self.rooms.room_at(from.0, from.1) {
                0 => return false, // no room to hand the water to (never for a grain on a room pixel)
                r => Some(r),
            },
            _ => return false,
        };
        self.claimed.insert((cx, cy));
        self.leaving.push(((cx, cy), cell, swap));
        true
    }

    fn crossed(&mut self, from: u16, to: u16) {
        // (A grain off every room, id 0, has no room to hand water to; `CargoMisplaced` watches for those.)
        if from > 0 && to > 0 {
            self.crossings.push((from, to));
        }
    }
}

impl Server {
    /// Slice 3 (c), side entry: the loose world grains (Powder: sand, gravel, a LOOSE crumb) resting diagonally above
    /// opening pixel `op`, whose world cell is (cx, cy): each would slide diagonally down into the room if the room
    /// weren't solid to the world, so it comes in (`cargo_enter` puts it in, under the same cap). "Resting" = the
    /// cell under it holds something (not air or water) or is under a body: otherwise it falls, as world sand does.
    pub(super) fn side_grains(
        &self,
        op: &sa_sim::rooms::Opening,
        (cx, cy): (i64, i64),
        mask: &sa_sim::PixelMask,
    ) -> Vec<super::Waiting> {
        let width = self.world.size().width_px();
        let mut out = Vec::new();
        for s in [-1, 1] {
            let (gx, gy) = ((cx + s).rem_euclid(width), cy - 1);
            if !self.world.holds_row(gy) || !self.world.holds_row(cy) || mask.contains(gx, gy) {
                continue;
            }
            let cell = self.world.get_cell(gx, gy);
            if self.materials.kind(cell) != sa_world::Behaviour::Powder {
                continue;
            }
            let under = self.world.get_cell(gx, cy);
            let rests = mask.contains(gx, cy)
                || !(under == Material::Air as u8
                    || self.materials.kind(under) == sa_world::Behaviour::Liquid);
            if rests {
                out.push((op.room, op.x, op.y, (gx, gy), cell));
            }
        }
        out
    }

    /// Does body `id`'s step need its surroundings (slices 2 and 3)? With `cargo.pours_out` = never and nobody aboard
    /// standing on cargo, slice 1's closed step is exactly right (and cheaper).
    pub(super) fn cargo_round_matters(&self, id: u32) -> bool {
        let t = self.tuning.cargo;
        t.moves_through_openings() || (t.stand_on() && !self.boxes_aboard(id).is_empty())
    }

    /// The boxes (picture pixels) of the players aboard body `id` (with `cargo.stand` = stand on it; else none).
    pub(super) fn boxes_aboard(&self, id: u32) -> Vec<PictureBox> {
        let Some(piece) = self.crumble.pieces().get(&id) else {
            return Vec::new();
        };
        if !self.tuning.cargo.stand_on() {
            return Vec::new();
        }
        let (hw, hh) = (piece.bitmap.w as f64 / 2.0, piece.bitmap.h as f64 / 2.0);
        (self.players.iter())
            .filter(|p| p.place == Place::Ship(id))
            .map(|p| {
                let (x0, y0) = ((p.x + hw).floor() as i64, (p.y + hh).floor() as i64);
                (x0, y0, x0 + PLAYER_W, y0 + PLAYER_H)
            })
            .collect()
    }

    /// One step of body `id`'s cargo with its surroundings (see the file header), then the world writes and water
    /// swaps of the grains that left.
    pub(super) fn cargo_step_round(&mut self, id: u32, rules: &StepRules) {
        let boxes = self.boxes_aboard(id);
        self.wake_cargo_if_boxes_moved(id, &boxes);
        let t = self.tuning.cargo;
        let Some(mut grid) = self.floating.cargo.grids.remove(&id) else {
            return;
        };
        let Some(piece) = self.crumble.pieces().get(&id) else {
            self.floating.cargo.grids.insert(id, grid);
            return;
        };
        let at = Placement::of(piece.pose, &piece.bitmap);
        let places = self.crumble.places();
        let world_boxes: Vec<(i64, i64)> =
            (self.players.iter()).map(|p| p.world_box(places)).collect();
        let rooms = &self.floating.rooms[&id];
        let mask = self.crumble.mask();
        let mut round = Round {
            rooms,
            doors: OnceCell::new(),
            boxes: &boxes,
            between: t.moves_through_openings(),
            pours: t.pours_now(grid.saved_state().0 as usize),
            // Upright a doorway holds a pile like a sill; tipped past tip_deg (or capsized) grains slide out of it.
            slides: grid.saved_state().0 != 0,
            at,
            world: &self.world,
            mask: &mask,
            world_boxes: &world_boxes,
            width: self.world.size().width_px(),
            claimed: BTreeSet::new(),
            leaving: Vec::new(),
            crossings: Vec::new(),
        };
        let r = grid.step_with(rooms.room_map(), rules, &mut round);
        let leaving = std::mem::take(&mut round.leaving);
        let crossings = std::mem::take(&mut round.crossings);
        if r.refused > 0 && !grid.is_awake() {
            // The world refused some grains at an opening; it may make room later (sand below drains away).
            self.floating.cargo.refused.insert(id);
        }
        if grid.count() > 0 {
            self.floating.cargo.grids.insert(id, grid);
        }
        let st = &mut self.floating.cargo.stats;
        st.steps += r.stepped as u64;
        st.steps_tick += r.stepped;
        st.moved_tick += r.moved;
        st.between_rooms += r.crossed as u64;
        self.cargo_write_leaving(id, &leaving);
        self.cargo_swap_crossings(id, &crossings);
    }

    /// Fix run 21: grains crossed between body `id`'s rooms (`crossings`, in order: room left, room entered). A grain
    /// that entered a room whose water no longer fits beside the grains swaps places with one pixel of it: that pixel
    /// goes to the room the grain left, where the grain's own pixel is free now. Exact: nothing made or lost, and a
    /// room that fitted its water before the step fits it after.
    ///
    /// WHY one crossing at a time, starting from the free pixels BEFORE the crossings: in one step a grain can leave a
    /// full room downwards while another enters it from above, and only in the order they happened does each water
    /// pixel find the pixel its own grain left.
    fn cargo_swap_crossings(&mut self, id: u32, crossings: &[(u16, u16)]) {
        if crossings.is_empty() || !self.floating.water.contains_key(&id) {
            return; // the usual case: no grain crossed, or the body holds no water
        }
        let Some(rooms) = self.floating.rooms.get(&id) else {
            return;
        };
        let count = rooms.count() as usize;
        let grains = self.floating.cargo_per_room(id);
        let bodies = self.floating.space.get(&id).map(|s| &s.bodies_px);
        // Each room's free pixels now (its pixels less the grains and bodies on them), wound back to before the
        // crossings.
        let mut free: Vec<i64> = (0..count)
            .map(|r| {
                rooms.cells(r as u16 + 1).len() as i64
                    - grains.get(r).copied().unwrap_or(0) as i64
                    - bodies.and_then(|b| b.get(r)).copied().unwrap_or(0) as i64
            })
            .collect();
        for &(from, to) in crossings {
            free[from as usize - 1] -= 1;
            free[to as usize - 1] += 1;
        }
        let w = self.floating.water.get_mut(&id).expect("checked above");
        w.counts.resize(count.max(w.counts.len()), 0);
        let mut swapped = 0;
        for &(from, to) in crossings {
            let (from, to) = (from as usize - 1, to as usize - 1);
            free[from] += 1;
            free[to] -= 1;
            if w.counts[to] as i64 > free[to] && (w.counts[from] as i64) < free[from] {
                w.counts[to] -= 1;
                w.counts[from] += 1;
                swapped += 1;
            }
        }
        w.changed |= swapped > 0;
        self.floating.cargo.stats.crossing_swaps += swapped;
    }

    /// Write the grains that left body `id` into their world cells; a grain that swapped with water hands that water
    /// pixel to the room it left (see the file header).
    fn cargo_write_leaving(&mut self, id: u32, leaving: &[Leaving]) {
        let rooms = self
            .floating
            .rooms
            .get(&id)
            .map_or(0, |r| r.count() as usize);
        for &((x, y), cell, swap) in leaving {
            self.cargo_write_world(x, y, cell);
            self.held_changes.push((x, y));
            let st = &mut self.floating.cargo.stats;
            st.out_tick += 1;
            let Some(room) = swap else {
                st.poured_out += 1;
                continue;
            };
            st.poured_into_water += 1;
            let w = self.floating.water.entry(id).or_default();
            w.counts.resize(rooms.max(w.counts.len()), 0);
            if let Some(c) = w.counts.get_mut(room as usize - 1) {
                *c += 1;
                w.changed = true;
            }
        }
    }

    /// Wake body `id`'s cargo when a player aboard it moved (grains may fall into the space they left), and remember
    /// the boxes for next tick.
    fn wake_cargo_if_boxes_moved(&mut self, id: u32, boxes: &[PictureBox]) {
        let c = &mut self.floating.cargo;
        if c.boxes.get(&id).map(Vec::as_slice).unwrap_or(&[]) != boxes {
            if let Some(g) = c.grids.get_mut(&id) {
                g.wake();
            }
            c.boxes.insert(id, boxes.to_vec());
        }
    }
}
