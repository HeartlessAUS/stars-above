//! # Room cargo going back into the world (plan G-0056 slice 3)
//!
//! **What it's for.** Cargo is matter, so when its body or room stops being there, its grains must go somewhere,
//! and the plan says where: "returns to the world when the body is dug away, wet-settles, a room dissolves, or the
//! ship is gone (driftmail exports it)".
//!
//! ```text
//!   body dug down to nothing   (floating/body_dig.rs body_dug_away, after its room water)  ─┐
//!   any other going            (cargo_forget_gone at the next tick)                         ├─► each grain into its own
//!   body settled into blocks   (floating/body_settle.rs after_settle, the same tick): where ─┘   world cell where the
//!                              the body SETTLED, turned and slid onto the block grid with it     body lay (air, or
//!                              (cargo_settle; fix run 21: it used to be where it lay before,     water it swaps with),
//!                              up to 4 px off, and grains caught in the settled hull were lost)  else the nearest
//!                                                                                                free one; nowhere in
//!                                                                                                the world: exported
//!                                                                                                (counted)
//!   a room dissolves (no walls left, `floating.wall_less_rooms_go`) ──► release_misplaced_cargo: its grains likewise
//!   driftmail (space/driftmail.rs export_piece) ──► cargo_export: the whole grid on the exported line, as slice 1
//! ```
//!
//! With `cargo.pours_out` = never every path exports, exactly as slice 1 did.

use super::Placement;
use crate::Server;
use crate::shear::{self, SettledAt};
use sa_sim::cargo::CargoGrid;
use sa_world::{Behaviour, Material};
use std::collections::BTreeSet;

impl Server {
    /// Remember where every body holding cargo lies now (a body that goes pours its cargo out there).
    pub(super) fn cargo_remember_places(&mut self) {
        let pieces = self.crumble.pieces();
        let c = &mut self.floating.cargo;
        c.last_at.retain(|id, _| c.grids.contains_key(id));
        for id in c.grids.keys() {
            if let Some(p) = pieces.get(id) {
                c.last_at.insert(*id, Placement::of(p.pose, &p.bitmap));
            }
        }
    }

    /// Look again at the grids whose grains the world refused at an opening, every `cargo.sleep_ticks` ticks (see
    /// `pour.rs`). Slice 4: one step each ([`sa_sim::cargo::CargoGrid::look_again`]), staying awake only if something moves, so a
    /// resting wreck with refused grains costs one step in 30 ticks instead of one every tick.
    pub(super) fn cargo_wake_refused(&mut self) {
        let every = self.tuning.cargo.sleep_ticks.max(1) as u64;
        if !self.tick_count().is_multiple_of(every) {
            return;
        }
        let c = &mut self.floating.cargo;
        for id in std::mem::take(&mut c.refused) {
            if let Some(g) = c.grids.get_mut(&id) {
                g.look_again();
            }
        }
    }

    /// Body `id` has gone or lost its rooms: its cargo goes into the world where it lay (see the file header).
    pub(crate) fn cargo_release_body(&mut self, id: u32) {
        self.cargo_release_at(id, None);
    }

    /// The same, with where the body lay when it went (`at`; None: where it is now, else where it lay last tick).
    pub(crate) fn cargo_release_at(&mut self, id: u32, at: Option<Placement>) {
        let at = at
            .or_else(|| (self.crumble.pieces().get(&id)).map(|p| Placement::of(p.pose, &p.bitmap)))
            .or_else(|| self.floating.cargo.last_at.get(&id).copied());
        let Some(grid) = self.floating.cargo.grids.remove(&id) else {
            return;
        };
        self.floating.cargo.last_at.remove(&id);
        match at {
            Some(at) if self.tuning.cargo.moves_through_openings() => {
                self.cargo_into_world(&grid, at)
            }
            _ => self.cargo_exported(&grid),
        }
    }

    /// Driftmail (`space/driftmail.rs`): ship `id` leaves the world with its cargo, which goes on the exported line.
    pub(crate) fn cargo_export(&mut self, id: u32) {
        if let Some(grid) = self.floating.cargo.grids.remove(&id) {
            self.cargo_exported(&grid);
        }
        self.floating.cargo.last_at.remove(&id);
    }

    /// After body `id`'s rooms changed (a dig, a chip) and its room mask was renewed: grains lying on pixels that are
    /// no longer room pixels (a room that dissolved) go into the world there.
    pub(crate) fn release_misplaced_cargo(&mut self, id: u32) {
        let (Some(grid), Some(rooms), Some(p)) = (
            self.floating.cargo.grids.get(&id),
            self.floating.rooms.get(&id),
            self.crumble.pieces().get(&id),
        ) else {
            return;
        };
        if grid.misplaced(rooms.room_map()) == 0 {
            return;
        }
        let at = Placement::of(p.pose, &p.bitmap);
        let mut grid = self
            .floating
            .cargo
            .grids
            .remove(&id)
            .expect("looked at above");
        let map = self.floating.rooms[&id].room_map().to_vec();
        let (w, _) = grid.size();
        let mut gone = CargoGrid::new(grid.size().0, grid.size().1);
        for (i, &room) in map.iter().enumerate() {
            let (x, y) = (i as i64 % w, i as i64 / w);
            if room == 0 && grid.get(x, y) != 0 {
                let cell = grid.take(x, y);
                gone.put(x, y, cell);
            }
        }
        if self.tuning.cargo.moves_through_openings() {
            self.cargo_into_world(&gone, at);
        } else {
            self.cargo_exported(&gone);
        }
        if grid.count() > 0 {
            self.floating.cargo.grids.insert(id, grid);
        }
    }

    /// Write every grain of `grid` into its own world cell where the body lay (`at`); see [`Server::cargo_place`].
    fn cargo_into_world(&mut self, grid: &CargoGrid, at: Placement) {
        let (w, _) = grid.size();
        let grains = (grid.cells().iter().enumerate())
            .filter(|(_, c)| **c != 0)
            .map(|(i, &cell)| (at.world_cell((i as i64 % w, i as i64 / w)), cell))
            .collect::<Vec<_>>();
        self.cargo_place(&grains);
    }

    /// Fix run 21: body `went.id` has just settled into blocks, turned and slid as `went` says: its cargo goes into the
    /// world with it, turned by the same three shears about the same centre. WHY the shears and not
    /// [`Placement::world_cell`]: they give every pixel of the picture a cell of its own (`shear.rs`), so no grain
    /// lands on the settled hull or on the room water that settled with it, at any angle.
    pub(crate) fn cargo_settle(&mut self, went: &SettledAt) {
        let Some(grid) = self.floating.cargo.grids.remove(&went.id) else {
            return;
        };
        self.floating.cargo.last_at.remove(&went.id);
        if !self.tuning.cargo.moves_through_openings() {
            self.cargo_exported(&grid); // ⚠ cargo.pours_out = never: slice 1's way, as every other path
            return;
        }
        let (w, h) = grid.size();
        let mut picture = crate::piece::Bitmap::new(w, h);
        for (i, &cell) in grid.cells().iter().enumerate() {
            picture.set(i as i64 % w, i as i64 / w, cell);
        }
        let grains: Vec<_> = (shear::turn(&picture, went.angle).into_iter())
            .map(|t| (shear::world_pixel(t, went.centre), t.cell))
            .collect();
        self.cargo_place(&grains);
    }

    /// Put `grains` (the world cell each belongs in, its byte) into the world, each in the first of these that takes
    /// it:
    ///
    /// 1. its own cell, or the nearest one up to 2 px away, if that is free air (`free_cell_near`);
    /// 2. the same, if that is water: the grain takes the cell and the water pixel rises to the top of the water over
    ///    it (fix run 21). WHY: under the sea every cell a sunk body leaves holds water, and a grain sinks in water;
    /// 3. the nearest free cell anywhere (fix run 21; the search a new particle starts with);
    /// 4. nowhere at all (a world with no air left): exported and counted, so `MaterialTotal` stays exact.
    pub(super) fn cargo_place(&mut self, grains: &[((i64, i64), u8)]) {
        let mut taken = BTreeSet::new();
        let mut lost = Vec::new();
        for &(to, cell) in grains {
            let at = if let Some(air) = self.free_cell_near(to, &taken) {
                air
            } else if let Some(wet) = self.water_cell_near(to, &taken) {
                self.raise_water(wet);
                self.floating.cargo.stats.released_into_water += 1;
                wet
            } else if let Some(far) = self.nearest_air(to) {
                far
            } else {
                lost.push(cell);
                continue;
            };
            taken.insert(at);
            self.cargo_write_world(at.0, at.1, cell);
            self.held_changes.push(at);
        }
        let st = &mut self.floating.cargo.stats;
        st.released += taken.len() as u64;
        st.released_no_room += lost.len() as u64;
        st.left_with_body += lost.len() as u64;
        for cell in lost {
            self.conservation.exported.add(cell, -1);
        }
    }

    /// The water pixel at world cell (x, y) makes way for a grain: it goes to the first free cell straight up, past
    /// water, loose grains, bodies and players (so to the sea's surface), or, under a rock roof, to the nearest free
    /// cell anywhere. With no free cell in the whole world it is exported (counted as room water with nowhere to go).
    fn raise_water(&mut self, (x, y): (i64, i64)) {
        let water = Material::Water as u8;
        let mask = self.crumble.mask();
        let mut up = y - 1;
        while self.world.holds_row(up) && !self.free_for_water(x, up) {
            let rock = self.materials.kind(self.world.get_cell(x, up)) == Behaviour::Static;
            if rock && self.world.get_cell(x, up) != 0 && !mask.contains(x, up) {
                break;
            }
            up -= 1;
        }
        let spot = if self.world.holds_row(up) && self.free_for_water(x, up) {
            Some((x, up))
        } else {
            self.nearest_air((x, y))
        };
        match spot {
            Some((tx, ty)) => {
                self.cargo_write_world(tx, ty, water);
                self.held_changes.push((tx, ty));
            }
            None => {
                self.floating.dig_stats.water_no_room += 1;
                self.conservation.exported.add(water, -1);
            }
        }
    }

    /// The nearest cell to `to` (itself first, then up to 2 px away, `free_cell_near`'s order) that holds world water, is
    /// under no body or room or player and isn't in `taken`.
    fn water_cell_near(&self, to: (i64, i64), taken: &BTreeSet<(i64, i64)>) -> Option<(i64, i64)> {
        self.cell_near(to, taken, Material::Water)
    }

    /// The nearest free cell to `to` anywhere, searching through anything: exactly where a new particle made there
    /// would start (`particles.rs` `Ground::start_cell`).
    fn nearest_air(&mut self, (x, y): (i64, i64)) -> Option<(i64, i64)> {
        let mask = self.crumble.mask();
        let places = self.crumble.places();
        let boxes: Vec<(i64, i64)> = self.players.iter().map(|p| p.world_box(places)).collect();
        let ground = crate::particles::Ground {
            world: &mut self.world,
            table: &self.materials,
            pieces: &mask,
            boxes: &boxes,
            sim: &mut self.sim,
            dirty: &mut self.dirty,
            changes: &mut self.held_changes,
            heavy_sink: self.tuning.particles.heavy_sink_in_water, // only for landing; a start cell doesn't ask
        };
        ground.start_cell(x, y, &mut Default::default())
    }

    /// `grid`'s grains leave the world through the ledger's exported line (counted as leaving with their body).
    fn cargo_exported(&mut self, grid: &CargoGrid) {
        let mut by = [0u64; 64];
        grid.add_totals(&mut by);
        for (m, &n) in by.iter().enumerate().filter(|(_, n)| **n > 0) {
            self.conservation.exported.add(m as u8, -(n as i64));
        }
        self.floating.cargo.stats.left_with_body += grid.count() as u64;
    }
}
