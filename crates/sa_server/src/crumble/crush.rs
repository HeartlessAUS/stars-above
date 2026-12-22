//! # Crushing a piece out of a trapped player's box (review V-0010, H5)
//!
//! **What it's for.** A player caught inside a piece is normally moved out to the nearest free spot (`unstick` in
//! `crumble.rs`), walking out 1 px at a time and never through rock. Sometimes every way out is blocked by rock: a
//! shaft too narrow to step out of and too shallow to drop into, with the piece jammed across its top. Moving the
//! player anyway would jump them through a wall. So instead the PIECE gives way: its pixels inside the player's box
//! are crushed into crumbs and pushed out beside it, exactly like sand pushed out of a footprint (`find_room`).
//!
//! **Nothing made or lost.** Each crushed pixel leaves the piece's bitmap only once it has a free spot in the world;
//! a pixel with nowhere to go stays in the piece. The piece then gets a new collider (`Physics::reshape_piece`), a
//! new footprint and a new client copy (`PieceAdded` again with the same id; the client replaces it). A piece with
//! no pixels left is removed (`PieceRemoved`).
//!
//! **Why not move the piece instead?** Rapier already does that whenever it can (a player's box is a kinematic body
//! that shoves pieces). This rule is only for when it couldn't: the piece is wedged too.

use super::{Crumble, MASS_PER_DENSITY, average_density, find_room};
use crate::piece::{Bitmap, footprint, pixel_under};
use crate::player::{PLAYER_H, PLAYER_W};
use sa_net::ServerMsg;
use sa_sim::Sim;
use sa_world::{LOOSE, MaterialTable, World};
use std::collections::BTreeSet;

impl Crumble {
    /// Crush every piece's pixels inside the player box with its top-left at `at` into crumbs pushed out beside the
    /// piece (see the file header). `boxes` are every player's box (crumbs never land in one). Returns how many
    /// pixels moved.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn crush_box(
        &mut self,
        world: &mut World,
        table: &MaterialTable,
        sim: &mut Sim,
        boxes: &[(i64, i64)],
        at: (i64, i64),
        hold_px: u32,
        dirty: &mut BTreeSet<(i64, i64)>,
    ) -> usize {
        // M5: a ship's hull and its crate are never crushed (`BodyKind::can_crush`): their pixels never leave them
        // (damage is I-0012, later). A player wedged against one is left for `unstick` and Rapier's push.
        let ids: Vec<u32> = (self.pieces.values())
            .filter(|p| p.kind.can_crush())
            .map(|p| p.id)
            .collect();
        let mut crushed = 0;
        for id in ids {
            crushed += self.crush_piece(world, table, sim, boxes, at, id, hold_px, dirty);
        }
        if crushed > 0 {
            self.rebuild_mask();
            self.stats.crushed_px += crushed as u64;
        }
        crushed
    }

    /// [`Crumble::crush_box`] for one piece.
    #[allow(clippy::too_many_arguments)]
    fn crush_piece(
        &mut self,
        world: &mut World,
        table: &MaterialTable,
        sim: &mut Sim,
        boxes: &[(i64, i64)],
        at: (i64, i64),
        id: u32,
        hold_px: u32,
        dirty: &mut BTreeSet<(i64, i64)>,
    ) -> usize {
        let width = world.size().width_px();
        let Some(p) = self.pieces.get(&id) else {
            return 0;
        };
        let in_box = |x: i64, y: i64| {
            (x - at.0).rem_euclid(width) < PLAYER_W && y >= at.1 && y < at.1 + PLAYER_H
        };
        let inside: Vec<(i64, i64)> = p
            .footprint
            .iter()
            .copied()
            .filter(|&(x, y)| in_box(x, y))
            .collect();
        if inside.is_empty() {
            return 0;
        }
        let (mut bitmap, pose) = (p.bitmap.clone(), p.pose);
        let mut moved = 0;
        let mut cut = Vec::new(); // plan G-0045 slice 2: what left a body with rooms (its rooms' dig rule)
        for (x, y) in inside {
            let Some((lx, ly)) = pixel_under(&bitmap, pose, x, y) else {
                continue;
            };
            let cell = bitmap.get(lx, ly);
            if cell == 0 {
                continue; // a turned piece can show one bitmap pixel at two world pixels: already gone
            }
            let Some((tx, ty)) = find_room(world, table, &self.mask, boxes, x, y) else {
                continue; // nowhere to go: it stays in the piece
            };
            world.set_cell(tx, ty, cell | LOOSE);
            bitmap.set(lx, ly, 0);
            sim.pixel_written(tx, ty, cell | LOOSE); // rubble: never inherits a "may fade" mark (outside review WS-03)
            sim.wake_around(tx, ty);
            dirty.insert(world.chunk_of(tx, ty));
            self.disturbed.push((tx, ty)); // a change: held generated sand near it lets go (Q-0019)
            moved += 1;
            cut.push((lx, ly));
        }
        if moved > 0 {
            if self.rooms.contains_key(&id) {
                self.room_cuts.push((id, cut));
            }
            self.reshape(id, bitmap, table, hold_px);
        }
        moved
    }

    /// Piece `id` has lost pixels and now has this `bitmap`: new collider, footprint and client copy; removed if it
    /// has no pixels left.
    pub(super) fn reshape(&mut self, id: u32, bitmap: Bitmap, table: &MaterialTable, hold_px: u32) {
        let Some(physics) = self.physics.as_mut() else {
            return;
        };
        if bitmap.count() == 0 {
            physics.remove_piece(id);
            self.pieces.remove(&id);
            self.outbox.push(ServerMsg::PieceRemoved { id });
            return;
        }
        let density = average_density(table, &bitmap) * MASS_PER_DENSITY;
        physics.reshape_piece(id, &bitmap, hold_px, density);
        physics.use_pixel_mass(id, &bitmap, table, self.per_material); // Spike 1 M3 (C1): mixed pieces
        let Some(p) = self.pieces.get_mut(&id) else {
            return;
        };
        let footprint = footprint(&bitmap, p.pose);
        p.set_footprint(footprint);
        p.bitmap = bitmap;
        self.outbox.push(ServerMsg::PieceAdded {
            id,
            w: p.bitmap.w,
            h: p.bitmap.h,
            cells: p.bitmap.cells.clone(),
            origin: p.origin,
            pose: p.net_pose(),
        });
        self.stats.last_bytes += 40 + p.bitmap.run_length_bytes();
    }
}
