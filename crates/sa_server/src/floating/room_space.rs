//! # Room space: which pixels of a ship's rooms are free for room water, and bodies floating in it
//! (fix run 17, item D; issue E-0096)
//!
//! **What it's for.** A ship's room water is a count per room, laid out in the room's deepest pixels
//! (`sa_sim::rooms::fill_cells`). Until fix run 17 it was laid out over EVERY pixel of the room, so water and a loose
//! crate in the hold overlapped: `FillRoom` put 340 px into a hold with 256 px free beside a crate and a chunk, and
//! the crate, standing in water up to its lid, never floated (it felt no water at all: room water isn't world
//! pixels, and buoyancy only read the world's water).
//!
//! ```text
//!   each tick, before flooding (and whenever FillRoom asks):
//!     the bodies in a ship's rooms = every other piece (not a ship with rooms) near it
//!     a room pixel is COVERED if its middle lies inside one of those bodies' pictures (the body's own pixels)
//!     free cells = the room's pixels that aren't covered   ──► the room's capacity, its water's fill and surface,
//!                                                             FillRoom's limit, flooding and pouring all use them
//!   then, after flooding, each body in a room with water (`room_water_floats_bodies`):
//!     its pixels deeper than the room water's surface (a pixel half under: ½, as in the sea) ──► the water they
//!     push aside, pushing the body UP (FloatPlan.displaced_kg, as sea water does) and the ship DOWN by the same force
//!     (nothing made: the water's weight on the ship rises by what the body displaces, as a full bucket's does)
//!     its speed relative to the ship is slowed by the water drag (equal and opposite on the ship)
//! ```
//!
//! WHY "covered" is asked from the room's side (each room pixel's middle → the body's picture), not by turning each
//! body pixel into the room: turned pixels land between grid pixels and would leave gaps or count a pixel twice; asked
//! this way every room pixel is either free or covered, exactly once.
//!
//! **For room cargo (plan G-0056).** Loose grains carried in a room will be one more kind of thing that covers room
//! pixels: add their pixels in [`Server::room_space_of`] (the one place that decides what is covered) and every user
//! of the free cells follows.
//!
//! Settings: `floating.room_water_fits_bodies` (on; ⚠ off = the water overlaps the bodies, as before fix run 17) and
//! `floating.room_water_floats_bodies` (on; off = bodies feel no room water, as before).

use super::room_water::ShipWater;
use crate::Server;
use crate::physics::{FloatPlan, PX_PER_M, PointForce};
use crate::ship::{to_local, to_world};
use sa_sim::rooms::{fill_cells, surface_of};
use std::collections::BTreeMap;

/// One ship's rooms with the pixels bodies cover taken out (index = room id − 1).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct RoomSpace {
    /// The free pixels of each room, row by row (the room's own order, covered ones left out).
    pub(crate) free: Vec<Vec<(i64, i64)>>,
    /// How many room pixels the bodies cover, over every room (the flight log, F3).
    pub(crate) covered: u32,
    /// The bodies that cover any (piece ids).
    pub(crate) bodies: Vec<u32>,
    /// Room cargo (plan G-0056): room pixels cargo grains lie on, over every room (not in `covered`, which is bodies
    /// only), and how many pixels bodies cover in each room (index = room id − 1).
    pub(crate) cargo: u32,
    pub(crate) bodies_px: Vec<u32>,
}

/// Room space's numbers since the start and this tick (the harness, the flight log).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RoomSpaceStats {
    /// Room pixels covered by bodies this tick, over every ship.
    pub covered_px: u32,
    /// Bodies in room water this tick, and the water they push aside (px, fractions added up).
    pub bodies_in_water: u32,
    pub displaced_px: f64,
    /// Rooms holding more water than their free pixels this tick (a body moved into a full room); their extra water
    /// is kept (counted, never lost) and shows once the body moves out.
    pub over_full_rooms: u32,
}

impl super::FloatingState {
    /// Spike 1 M4 slice 2: every loose body lying in some ship's room this tick (out of the wind, `wind/bodies.rs`).
    pub(crate) fn bodies_in_rooms(&self) -> impl Iterator<Item = u32> + '_ {
        self.space.values().flat_map(|s| s.bodies.iter().copied())
    }

    /// The free pixels of room `room` of ship `id` this tick (all of the room's when nothing covers it).
    pub(crate) fn free_cells(&self, id: u32, room: u16) -> &[(i64, i64)] {
        let Some(rooms) = self.rooms.get(&id) else {
            return &[];
        };
        match self.space.get(&id) {
            Some(s) => (room as usize)
                .checked_sub(1)
                .and_then(|i| s.free.get(i))
                .map_or(&[], |c| c.as_slice()),
            None => rooms.cells(room),
        }
    }

    /// Room `room` of ship `id`'s `count` water pixels, laid out in its free pixels (the shared fill).
    pub(crate) fn room_fill(
        &self,
        id: u32,
        room: u16,
        count: u32,
        down: (i32, i32),
    ) -> Vec<(i64, i64)> {
        fill_cells(self.free_cells(id, room), count, down)
    }

    /// Fix run 17: ship `id`'s room pixels covered by loose bodies this tick, as picture-index runs
    /// (`sa_sim::rooms::covered_runs`): sent to guests with the room water so they fill the same free pixels. Empty:
    /// nothing covers any.
    pub(crate) fn covered_runs(&self, id: u32) -> Vec<(u32, u16)> {
        let (Some(rooms), Some(space)) = (self.rooms.get(&id), self.space.get(&id)) else {
            return Vec::new();
        };
        let (w, h) = rooms.size();
        let mut covered = vec![false; (w * h) as usize];
        for r in 1..=rooms.count() {
            for &(x, y) in rooms.cells(r) {
                covered[(y * w + x) as usize] = true; // every room pixel …
            }
        }
        for &(x, y) in space.free.iter().flatten() {
            covered[(y * w + x) as usize] = false; // … but the free ones
        }
        sa_sim::rooms::covered_runs(&covered)
    }
}

impl Server {
    /// Fix run 17: ship `id`'s room pixels loose bodies cover now, as picture-index runs (see
    /// `FloatingState::covered_runs`): the host window's redraw key and the guests' news read it.
    pub fn room_covered_runs(&self, id: u32) -> Vec<(u32, u16)> {
        self.floating.covered_runs(id)
    }
}

impl Server {
    /// Every ship's room space for this tick (see the file header). Ships no body covers get no entry (their free
    /// pixels are their rooms').
    pub(crate) fn update_room_spaces(&mut self) {
        self.floating.space.clear();
        let mut covered = 0;
        let mut over = 0;
        let (mut over_cargo_px, mut over_body_px) = (0, 0); // fix run 21 (detector #25, the flight log)
        let ids: Vec<u32> = self.floating.rooms.keys().copied().collect();
        for id in ids {
            if let Some(s) = self.room_space_of(id) {
                covered += s.covered;
                let counts = self.room_water(id);
                for ((free, &bodies), &c) in s.free.iter().zip(&s.bodies_px).zip(&counts) {
                    let extra = c.saturating_sub(free.len() as u32);
                    let by_bodies = extra.min(bodies);
                    over += (extra > 0) as u32;
                    over_body_px += by_bodies;
                    over_cargo_px += extra - by_bodies;
                }
                self.floating.space.insert(id, s);
            }
        }
        let st = &mut self.floating.space_stats;
        (st.covered_px, st.over_full_rooms) = (covered, over);
        let st = &mut self.floating.cargo.stats;
        (st.over_full_px, st.over_full_body_px) = (over_cargo_px, over_body_px);
    }

    /// Ship `id`'s room space now (None: no body covers any of its room pixels and no cargo lies in them).
    /// `floating.room_water_fits_bodies` off: bodies don't count (the water overlaps them, as before fix run 17);
    /// room cargo (plan G-0056) always does, since grains and water never share a pixel.
    pub(crate) fn room_space_of(&self, id: u32) -> Option<RoomSpace> {
        let rooms = self.floating.rooms.get(&id)?;
        let bodies = if self.tuning.floating.room_water_fits_bodies {
            self.bodies_near_rooms(id)
        } else {
            Vec::new() // ⚠ off: the water overlaps bodies, as before fix run 17
        };
        // Room cargo (plan G-0056): the grains lying in the rooms take their pixels too (`room_cargo.rs`).
        let cargo = self.floating.cargo_grid(id);
        if bodies.is_empty() && cargo.is_none() {
            return None;
        }
        let pieces = self.crumble.pieces();
        let ship = pieces.get(&id)?;
        let width = self.world.size().width_px() as f64;
        let (w, h) = rooms.size();
        let mut space = RoomSpace::default();
        for r in 1..=rooms.count() {
            let mut free = Vec::new();
            let mut bodies_px = 0;
            for &(x, y) in rooms.cells(r) {
                if cargo.is_some_and(|g| g.get(x, y) != 0) {
                    space.cargo += 1;
                    continue;
                }
                if bodies.is_empty() {
                    free.push((x, y));
                    continue;
                }
                let mid = to_world(
                    ship.pose,
                    (
                        x as f64 + 0.5 - w as f64 / 2.0,
                        y as f64 + 0.5 - h as f64 / 2.0,
                    ),
                );
                let by = bodies.iter().find(|b| {
                    pieces
                        .get(b)
                        .is_some_and(|p| crate::ship::in_picture(p, mid, width))
                });
                match by {
                    Some(&b) => {
                        space.covered += 1;
                        bodies_px += 1;
                        if !space.bodies.contains(&b) {
                            space.bodies.push(b);
                        }
                    }
                    None => free.push((x, y)),
                }
            }
            space.free.push(free);
            space.bodies_px.push(bodies_px);
        }
        (space.covered > 0 || space.cargo > 0).then_some(space)
    }

    /// The pieces that may lie in ship `id`'s rooms: every other piece close enough to overlap its picture, except
    /// ships with rooms of their own and bodies a safety net froze. Sorted by id.
    fn bodies_near_rooms(&self, id: u32) -> Vec<u32> {
        let pieces = self.crumble.pieces();
        let Some(ship) = pieces.get(&id) else {
            return Vec::new();
        };
        let width = self.world.size().width_px() as f64;
        let reach = |p: &crate::Piece| (p.bitmap.w as f64).hypot(p.bitmap.h as f64) / 2.0;
        (pieces.values())
            .filter(|p| p.id != id && !self.floating.rooms.contains_key(&p.id))
            .filter(|p| p.kind().floats() && !p.is_frozen())
            .filter(|p| {
                let (u, v) = to_local(ship.pose, (p.pose.x, p.pose.y), width);
                u.hypot(v) < reach(ship) + reach(p)
            })
            .map(|p| p.id)
            .collect()
    }

    /// Each room's water surface for ship `id` with `counts` lying along `down` (the depth of its shallowest water
    /// pixel, in its free pixels; None = no water). Index = room id − 1.
    pub(crate) fn room_surfaces(
        &self,
        id: u32,
        counts: &[u32],
        down: (i32, i32),
    ) -> Vec<Option<i64>> {
        let n = self.floating.rooms.get(&id).map_or(0, |r| r.count());
        (1..=n)
            .map(|r| {
                let c = counts.get(r as usize - 1).copied().unwrap_or(0);
                surface_of(self.floating.free_cells(id, r), c, down)
            })
            .collect()
    }

    /// Each room's space for water (its free pixels' count) for ship `id`. Index = room id − 1.
    pub(crate) fn room_sizes(&self, id: u32) -> Vec<u32> {
        let n = self.floating.rooms.get(&id).map_or(0, |r| r.count());
        (1..=n)
            .map(|r| self.floating.free_cells(id, r).len() as u32)
            .collect()
    }

    /// After flooding: every body lying in a ship's room water gets the water's push (and the ship the same push
    /// down) and the water's drag relative to the ship (see the file header). Adds to `plans`.
    pub(crate) fn room_water_floats(&mut self, plans: &mut BTreeMap<u32, FloatPlan>) {
        let st = &mut self.floating.space_stats;
        (st.bodies_in_water, st.displaced_px) = (0, 0.0);
        let f = self.tuning.floating;
        if !(f.rooms_on() && f.buoyancy_on() && f.room_water_floats_bodies) {
            return; // off: bodies feel no room water, as before fix run 17
        }
        let ships: Vec<u32> = self.floating.space.keys().copied().collect();
        for id in ships {
            let bodies = self.floating.space[&id].bodies.clone();
            for b in bodies {
                self.float_in_room_water(id, b, plans);
            }
        }
    }

    /// Body `b` in ship `id`'s room water (see [`Server::room_water_floats`]).
    fn float_in_room_water(&mut self, id: u32, b: u32, plans: &mut BTreeMap<u32, FloatPlan>) {
        let Some(found) = self.under_room_water(id, b) else {
            return;
        };
        let Some(motion) = self.crumble.physics().and_then(|p| p.piece_motion(b)) else {
            return;
        };
        let ship_v = self
            .crumble
            .pieces()
            .get(&id)
            .map_or((0.0, 0.0, 0.0), |p| p.velocity());
        let piece = &self.crumble.pieces()[&b];
        let kg_per_px =
            super::buoyancy::water_kg_per_px(&self.materials, &piece.bitmap, motion.mass);
        let f = self.tuning.floating;
        let push = f.push_factor(self.tuning.planet_g);
        let kg = found.under * kg_per_px * push;
        let g = self.tuning.gravity_px_at(found.centre.1);
        // The push up on the body, N (the ship gets the same, down).
        let up_n = kg * g / PX_PER_M;
        // The drag, relative to the ship (the water moves with it), on the share under: N, y down.
        let here = self.tuning.gravity_here(piece.pose.x, piece.pose.y);
        let k =
            super::buoyancy::WATER_DRAG_PER_S * f.water_drag * f.drag_factor(&here) * found.share;
        let rel = (motion.vx - ship_v.0, motion.vy - ship_v.1);
        let drag_n = (
            -k * motion.mass * rel.0 / PX_PER_M,
            -k * motion.mass * rel.1 / PX_PER_M,
        );
        let changed = self.floating.water.get(&id).is_some_and(|w| w.changed);
        let body = plans.entry(b).or_insert(FloatPlan {
            centre: found.centre,
            ..FloatPlan::default()
        });
        let total = body.displaced_kg + kg;
        if total > 0.0 {
            // The push's middle: the sea's and the room water's, weighted by the water each pushes aside.
            body.centre = (
                (body.centre.0 * body.displaced_kg + found.centre.0 * kg) / total,
                (body.centre.1 * body.displaced_kg + found.centre.1 * kg) / total,
            );
        }
        body.displaced_kg = total;
        body.share = (body.share + found.share).min(1.0);
        body.wake |= changed;
        body.extra.push(PointForce {
            at: found.centre,
            force_n: drag_n,
        });
        let ship = plans.entry(id).or_insert_with(|| {
            let p = &self.crumble.pieces()[&id].pose;
            FloatPlan {
                centre: (p.x, p.y),
                ..FloatPlan::default()
            }
        });
        ship.extra.push(PointForce {
            at: found.centre,
            force_n: (-drag_n.0, up_n - drag_n.1),
        });
        ship.wake |= changed;
        let st = &mut self.floating.space_stats;
        st.bodies_in_water += 1;
        st.displaced_px += found.under;
    }

    /// How much of body `b` lies under ship `id`'s room water: its pixels' under-water shares added up (each 0–1,
    /// as in the sea: a pixel whose middle is at the water's top edge is half under), their middle (world px), and
    /// the share of the body under. None: none of it is.
    fn under_room_water(&self, id: u32, b: u32) -> Option<Under> {
        let rooms = self.floating.rooms.get(&id)?;
        let water: &ShipWater = self.floating.water.get(&id)?;
        let down = self.floating.room_down(id);
        let surfaces = self.room_surfaces(id, &water.counts, down);
        if surfaces.iter().all(Option::is_none) {
            return None;
        }
        let pieces = self.crumble.pieces();
        let (ship, body) = (pieces.get(&id)?, pieces.get(&b)?);
        let width = self.world.size().width_px() as f64;
        let (w, h) = rooms.size();
        let len = ((down.0 as f64).powi(2) + (down.1 as f64).powi(2))
            .sqrt()
            .max(1.0);
        let (bw, bh) = (body.bitmap.w, body.bitmap.h);
        let (mut under, mut sx, mut sy, mut total) = (0.0, 0.0, 0.0, 0u32);
        for (i, _) in body
            .bitmap
            .cells
            .iter()
            .enumerate()
            .filter(|(_, c)| **c != 0)
        {
            total += 1;
            let (bx, by) = (i as i64 % bw, i as i64 / bw);
            let p = to_world(
                body.pose,
                (
                    bx as f64 + 0.5 - bw as f64 / 2.0,
                    by as f64 + 0.5 - bh as f64 / 2.0,
                ),
            );
            let (u, v) = to_local(ship.pose, p, width);
            let (px, py) = (u + w as f64 / 2.0, v + h as f64 / 2.0);
            let room = rooms.room_at(px.floor() as i64, py.floor() as i64);
            let Some(s) = (room as usize)
                .checked_sub(1)
                .and_then(|r| surfaces.get(r))
                .copied()
                .flatten()
            else {
                continue;
            };
            // Depth along down, in px, measured so a room pixel's middle sits at its whole-number depth.
            let d = ((px - 0.5) * down.0 as f64 + (py - 0.5) * down.1 as f64) / len;
            let share = (d - s as f64 / len + 1.0).clamp(0.0, 1.0);
            (under, sx, sy) = (under + share, sx + share * p.0, sy + share * p.1);
        }
        (under > 0.0).then(|| Under {
            under,
            centre: (sx / under, sy / under),
            share: under / total.max(1) as f64,
        })
    }

    /// Room space's numbers (the harness, the flight log).
    pub fn room_space_stats(&self) -> RoomSpaceStats {
        self.floating.space_stats
    }
}

/// What [`Server::under_room_water`] found.
struct Under {
    under: f64,
    centre: (f64, f64),
    share: f64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ship::ShipPlan;
    use sa_world::{Material, World, WorldSize};

    /// A tiny ship with its crate on an empty sky's floor... (a stone floor under it so it rests), ticked once.
    fn ship_with_crate(fits: bool) -> (Server, u32) {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 4,
                chunks_y: 4,
            },
            0,
            Material::Air,
        );
        for x in 0..w.size().width_px() {
            for y in 150..160 {
                w.set(x, y, Material::Stone);
            }
        }
        let mut s = Server::new(w);
        s.tuning.floating.room_water_fits_bodies = fits;
        let plan = ShipPlan {
            top_left: (100, 110),
            with_crate: true,
            layout: Vec::new(),
        };
        let (id, _) = s.add_ship(&plan).unwrap();
        for _ in 0..30 {
            s.tick();
        }
        (s, id)
    }

    /// Fail-first (setting off = before fix run 17): the crate covers 64 of the hold's 384 pixels, so FillRoom can
    /// put only 320 in; off, all 384 go in and overlap it.
    #[test]
    fn room_water_fits_round_a_crate() {
        let (mut s, id) = ship_with_crate(true);
        s.fill_room(0, 2, 999);
        let held = s.room_water(id)[1];
        assert!((318..=322).contains(&held), "fits round the crate: {held}");
        let (mut old, id) = ship_with_crate(false);
        old.fill_room(0, 2, 999);
        assert_eq!(old.room_water(id)[1], 384, "off: the whole room");
    }

    /// Water in a room never lands on a covered pixel, and the count is all there (conservation of the fill).
    #[test]
    fn the_fill_skips_covered_pixels() {
        let (mut s, id) = ship_with_crate(true);
        s.fill_room(0, 2, 100);
        s.update_room_spaces();
        let space = s
            .floating
            .space
            .get(&id)
            .expect("the crate covers the hold");
        let free: std::collections::BTreeSet<_> = space.free[1].iter().copied().collect();
        let fill = s.floating.room_fill(id, 2, 100, (0, 256));
        assert_eq!(fill.len(), 100);
        assert!(fill.iter().all(|c| free.contains(c)));
    }
}
