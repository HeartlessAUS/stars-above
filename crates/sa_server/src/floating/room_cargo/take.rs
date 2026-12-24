//! # Taking cargo: collecting, digging and vacuuming it (plan G-0056 slice 2)
//!
//! **What it's for.** Hearty's option A: cargo "can be dug or collected". A player aboard takes room cargo the same
//! three ways they take loose things on the ground, and every grain goes through a path that already exists, so the
//! totals stay in one place:
//!
//! ```text
//!   collect (each tick, `collect.rs` collect_crumbs):  a player aboard body B, in one of its rooms (their box
//!       overlaps or touches it); that room's cargo crumbs (the LOOSE ones; any grain with `crumbs.collect_any`)
//!       within `crumbs.collect_radius_px` of their box, a block's worth
//!       (`crumbs.collect_px`, 64) or more ──► the nearest 64 leave the grid as a HAUL (pulled into the player, banked
//!       in their tally, the `collected` ledger line), exactly as ground crumbs
//!   dig (`floating/dig.rs`): the aim lands on a cargo grain ──► a scoop: the dig's budget builds at the grain's
//!       mining speed; each block's worth paid for takes the 64 grains nearest the aim as a haul
//!   vacuum (the Vacuum tool, dig held): grains within `vacuum_radius_px` of the aim, up to `vacuum_rate` a second,
//!       leave through the ledger as a tool, as the world's vacuum does
//! ```
//!
//! WHY only whole blocks for collecting and digging: the ground's rule (fewer than a block's worth near you stays),
//! so the tally always counts whole blocks. A last handful under 64 grains stays until it pours out or is vacuumed.
//! With `cargo.collect` off (or cargo off) none of this runs.

use crate::Server;
use crate::edit::aim_point;
use crate::place::Place;
use crate::player::{PLAYER_H, PLAYER_W};
use crate::ship::to_local;
use sa_net::{PlayerId, RemoveTool};
use sa_world::{ID_MASK, MATERIAL_IDS, Material, is_loose};

/// A grain to take: (distance² to whoever takes it, picture x, y, its byte).
type Near = (f64, i64, i64, u8);

/// How far (px) the middle of picture pixel (x, y) is from the box x0..x1 × y0..y1, squared (0 inside it).
fn dist2_to_box(x: i64, y: i64, (x0, y0, x1, y1): (f64, f64, f64, f64)) -> f64 {
    let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
    let dx = (x0 - px).max(px - x1).max(0.0);
    let dy = (y0 - py).max(py - y1).max(0.0);
    dx * dx + dy * dy
}

/// Nearest first; ties by row, then column (a fixed order, so every run takes the same grains).
fn nearest_first(near: &mut [Near]) {
    near.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.2, a.1).cmp(&(b.2, b.1))));
}

impl Server {
    /// Once a tick, after the world's crumb search: every player aboard a body holding cargo collects its crumbs
    /// (see the file header).
    pub(crate) fn collect_cargo(&mut self) {
        let c = self.tuning.crumbs;
        if !(self.tuning.cargo.collects() && c.collecting()) {
            return;
        }
        let aboard: Vec<(PlayerId, u32, f64, f64)> = (self.players.iter())
            .filter_map(|p| match p.place {
                Place::Ship(id) if self.floating.cargo_grid(id).is_some() => {
                    Some((p.id, id, p.x, p.y))
                }
                _ => None,
            })
            .collect();
        for (who, id, x, y) in aboard {
            self.collect_cargo_round(who, id, (x, y));
        }
    }

    /// One player's cargo search: body `id`'s collectable grains within the radius of their box (`at`: its top-left,
    /// ship px from the picture's middle); whole blocks' worth of them leave as hauls.
    fn collect_cargo_round(&mut self, who: PlayerId, id: u32, (x, y): (f64, f64)) {
        let c = self.tuning.crumbs;
        let Some(grid) = self.floating.cargo_grid(id) else {
            return;
        };
        let (w, h) = grid.size();
        let (bx, by) = (x + w as f64 / 2.0, y + h as f64 / 2.0);
        let edges = (bx, by, bx + PLAYER_W as f64, by + PLAYER_H as f64);
        let r = c.collect_radius_px.max(0.0);
        let ri = r.ceil() as i64;
        let mut near: Vec<Near> = Vec::new();
        for py in (by.floor() as i64 - ri)..(edges.3.ceil() as i64 + ri) {
            for px in (bx.floor() as i64 - ri)..(edges.2.ceil() as i64 + ri) {
                let cell = grid.get(px, py);
                if cell == 0 || !(c.collect_any || is_loose(cell)) {
                    continue;
                }
                let d2 = dist2_to_box(px, py, edges);
                if d2 <= r * r {
                    near.push((d2, px, py, cell));
                }
            }
        }
        let per = c.collect_px.max(1) as usize;
        // WHY only the rooms you are in: the collect radius reaches through a deck or a roof, and pulling a cabin's
        // crumbs up through its roof (while you dig it from on top, E-0081) would empty the cabin you just filled.
        let mine = self.rooms_round_box(id, edges);
        near.retain(|&(_, px, py, _)| {
            (self.floating.rooms.get(&id)).is_some_and(|r| mine.contains(&r.room_at(px, py)))
        });
        let blocks = near.len() / per;
        if blocks == 0 {
            return;
        }
        nearest_first(&mut near);
        for block in near[..blocks * per].chunks(per) {
            self.haul_cargo(who, id, block);
            self.floating.cargo.stats.collected += per as u64;
        }
    }

    /// The rooms of body `id` player `who` is in (none when they aren't aboard it): digging and vacuuming cargo reach
    /// only these, as collecting does (never through a deck or a roof).
    pub(crate) fn player_rooms(&self, who: PlayerId, id: u32) -> Vec<u16> {
        let (Some(p), Some(piece)) = (
            self.players.iter().find(|p| p.id == who),
            self.crumble.pieces().get(&id),
        ) else {
            return Vec::new();
        };
        if p.place != Place::Ship(id) {
            return Vec::new();
        }
        let (bx, by) = (
            p.x + piece.bitmap.w as f64 / 2.0,
            p.y + piece.bitmap.h as f64 / 2.0,
        );
        let edges = (bx, by, bx + PLAYER_W as f64, by + PLAYER_H as f64);
        self.rooms_round_box(id, edges)
    }

    /// The rooms of body `id` that a player's box (picture px x0..x1 × y0..y1) overlaps or touches: the rooms they are
    /// in (a box standing in a doorway touches the room beside it).
    fn rooms_round_box(&self, id: u32, (x0, y0, x1, y1): (f64, f64, f64, f64)) -> Vec<u16> {
        let Some(rooms) = self.floating.rooms.get(&id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for y in (y0.floor() as i64 - 1)..=(y1.ceil() as i64) {
            for x in (x0.floor() as i64 - 1)..=(x1.ceil() as i64) {
                let r = rooms.room_at(x, y);
                if r != 0 && !out.contains(&r) {
                    out.push(r);
                }
            }
        }
        out
    }

    /// Take `block`'s grains out of body `id`'s cargo and pull them into player `who` as one haul (`collect.rs`).
    fn haul_cargo(&mut self, who: PlayerId, id: u32, block: &[Near]) {
        let Some(piece) = self.crumble.pieces().get(&id) else {
            return;
        };
        let at = super::Placement::of(piece.pose, &piece.bitmap);
        let Some(grid) = self.floating.cargo.grids.get_mut(&id) else {
            return;
        };
        let mut crumbs = Vec::with_capacity(block.len());
        for &(_, x, y, _) in block {
            let cell = grid.take(x, y);
            if cell != 0 {
                let (wx, wy) = at.world_cell((x, y));
                crumbs.push((cell, wx as f64 + 0.5, wy as f64 + 0.5));
            }
        }
        self.haul_into(who, crumbs);
    }

    /// Is world point `aim` on a grain of body `id`'s cargo (with `cargo.collect` on)? Then a dig there scoops cargo
    /// (`floating/dig.rs`). Returns the picture pixel.
    pub(crate) fn cargo_under(&self, id: u32, aim: (f64, f64)) -> Option<(i64, i64)> {
        if !self.tuning.cargo.collects() {
            return None;
        }
        let grid = self.floating.cargo_grid(id)?;
        let piece = self.crumble.pieces().get(&id)?;
        let width = self.world.size().width_px() as f64;
        let (u, v) = to_local(piece.pose, aim, width);
        let p = (
            (u + piece.bitmap.w as f64 / 2.0).floor() as i64,
            (v + piece.bitmap.h as f64 / 2.0).floor() as i64,
        );
        (grid.get(p.0, p.1) != 0).then_some(p)
    }

    /// Is the cargo grain at picture pixel `at` of body `id` in a room player `who` is in?
    pub(crate) fn cargo_in_reach(&self, who: PlayerId, id: u32, at: (i64, i64)) -> bool {
        let room = (self.floating.rooms.get(&id)).map_or(0, |r| r.room_at(at.0, at.1));
        room != 0 && self.player_rooms(who, id).contains(&room)
    }

    /// Player `who` digs at body `id`'s cargo this tick, the aim on picture pixel `at` (see the file header): the
    /// budget builds at the grain's mining speed, and each block's worth paid for takes the nearest grains as a haul.
    pub(crate) fn scoop_cargo(&mut self, who: PlayerId, id: u32, at: (i64, i64)) {
        let Some(cell) = self.floating.cargo_grid(id).map(|g| g.get(at.0, at.1)) else {
            return;
        };
        let speed = self
            .materials
            .get(Material::from_u8(cell & ID_MASK))
            .mining_speed;
        let per = self.tuning.crumbs.collect_px.max(1) as usize;
        let gain = self.tuning.mining_speed * speed.max(0.0) * crate::TICK_DT;
        let budget = {
            let b = self.floating.cargo.scoops.entry(who).or_default();
            *b += gain;
            *b
        };
        if budget < per as f64 {
            return;
        }
        // A block's worth paid for: the grains nearest the aim (within the collect radius of it).
        let r = self.tuning.crumbs.collect_radius_px.max(1.0);
        let mut near = self.cargo_near_pixel(id, at, r);
        if near.len() < per {
            return; // the budget waits: fewer than a block's worth here
        }
        *self.floating.cargo.scoops.entry(who).or_default() -= per as f64;
        nearest_first(&mut near);
        self.haul_cargo(who, id, &near[..per]);
        self.floating.cargo.stats.scooped += per as u64;
    }

    /// Body `id`'s cargo grains within `r` px of picture pixel `at`.
    fn cargo_near_pixel(&self, id: u32, at: (i64, i64), r: f64) -> Vec<Near> {
        let Some(grid) = self.floating.cargo_grid(id) else {
            return Vec::new();
        };
        let ri = r.ceil() as i64;
        let edges = (
            at.0 as f64,
            at.1 as f64,
            at.0 as f64 + 1.0,
            at.1 as f64 + 1.0,
        );
        let mut near: Vec<Near> = Vec::new();
        for y in at.1 - ri..=at.1 + ri {
            for x in at.0 - ri..=at.0 + ri {
                let c = grid.get(x, y);
                let d2 = dist2_to_box(x, y, edges);
                if c != 0 && d2 <= r * r {
                    near.push((d2, x, y, c));
                }
            }
        }
        near
    }

    /// Player `who` stopped digging cargo: their scoop budget goes (a new scoop starts from scratch, as mining does).
    pub(crate) fn forget_cargo_scoop(&mut self, who: PlayerId) {
        self.floating.cargo.scoops.remove(&who);
    }

    /// The Vacuum tool held by player `who` this tick: cargo grains within `vacuum_radius_px` of the aim, nearest
    /// first, up to `vacuum_rate` a second, leave through the ledger (a tool), as the world's vacuum does.
    pub(crate) fn vacuum_cargo(&mut self, who: PlayerId) {
        let input = self.inputs.get(&who).copied().unwrap_or_default();
        let on =
            input.dig && input.remove_tool == RemoveTool::Vacuum && self.tuning.cargo.collects();
        let Some(p) = on
            .then(|| self.players.iter().find(|p| p.id == who))
            .flatten()
        else {
            self.floating.cargo.vacuum.remove(&who);
            return;
        };
        let width = self.world.size().width_px() as f64;
        let aim = aim_point(
            p.world_centre(self.crumble.places()),
            (input.aim_x, input.aim_y),
            width,
        );
        let budget = self.floating.cargo.vacuum.entry(who).or_default();
        *budget += self.tuning.vacuum_rate * crate::TICK_DT;
        let mut n = budget.floor() as usize;
        let ids = self.cargo_bodies();
        let mut ledger = [0i64; MATERIAL_IDS];
        for id in ids {
            let mine = self.player_rooms(who, id);
            let rooms = self.floating.rooms.get(&id);
            let near: Vec<Near> = (self.cargo_near_aim(id, aim, self.tuning.vacuum_radius_px))
                .into_iter()
                .filter(|&(_, x, y, _)| rooms.is_some_and(|r| mine.contains(&r.room_at(x, y))))
                .collect();
            let Some(grid) = self.floating.cargo.grids.get_mut(&id) else {
                continue;
            };
            for &(_, x, y, _) in near.iter().take(n) {
                let cell = grid.take(x, y);
                ledger[(cell & ID_MASK) as usize] -= (cell != 0) as i64;
                n -= (cell != 0) as usize;
                self.floating.cargo.stats.vacuumed += (cell != 0) as u64;
            }
        }
        let taken: i64 = -ledger.iter().sum::<i64>();
        let budget = self.floating.cargo.vacuum.entry(who).or_default();
        // As the world's vacuum: nothing (or not enough) to take doesn't bank the rest.
        *budget = if n > 0 { 0.0 } else { *budget - taken as f64 };
        if taken > 0 {
            self.note_ledger(&ledger);
        }
    }

    /// Body `id`'s cargo grains within `radius` px of world point `aim`, nearest first.
    fn cargo_near_aim(&self, id: u32, aim: (f64, f64), radius: f64) -> Vec<Near> {
        let (Some(grid), Some(piece)) =
            (self.floating.cargo_grid(id), self.crumble.pieces().get(&id))
        else {
            return Vec::new();
        };
        let width = self.world.size().width_px() as f64;
        let (u, v) = to_local(piece.pose, aim, width);
        let (ax, ay) = (
            u + piece.bitmap.w as f64 / 2.0,
            v + piece.bitmap.h as f64 / 2.0,
        );
        let r = radius.max(0.0);
        let ri = r.ceil() as i64;
        let mut near: Vec<Near> = Vec::new();
        for y in (ay.floor() as i64 - ri)..=(ay.floor() as i64 + ri) {
            for x in (ax.floor() as i64 - ri)..=(ax.floor() as i64 + ri) {
                let c = grid.get(x, y);
                let d2 = (x as f64 + 0.5 - ax).powi(2) + (y as f64 + 0.5 - ay).powi(2);
                if c != 0 && d2 <= r * r {
                    near.push((d2, x, y, c));
                }
            }
        }
        nearest_first(&mut near);
        near
    }
}
