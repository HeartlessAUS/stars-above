//! # Bodies made whole: ships and crates (M5, plan G-0019)
//!
//! **What it's for.** Every other piece breaks off the ground (`crumble.rs`, `make_piece`). A ship and its crate are
//! built from a picture instead (`ship/layout.rs`) and dropped into the world as pieces that never settle
//! (body kind `Ship` or `Crate`, `crumble/kind.rs`). After that they are ordinary pieces: Rapier moves them, sand and
//! water flow round their footprints, players stand on them, the seam window keeps clear of them, saves keep them
//! (`pieces` section) and every client is told about them (`PieceAdded`, then poses). This file is the small door
//! in: [`Crumble::add_body`], plus the handles `ship.rs` steers them with.
//!
//! ```text
//!  ship/layout.rs picture ──► add_body: a Rapier body like any piece's (merged-rect collider, mass from the
//!                             materials) ──► footprint into the mask ──► PieceAdded goes out with the tick's news
//!  ship.rs every tick ──► drive / set_spin_damping / set_ccd ──► physics/forces.rs
//! ```
//!
//! A child of `crumble.rs` (so it can see the private fields) to keep the hook there to one line.

use super::{Authors, BodyKind, Crumble, MASS_PER_DENSITY, Motion, Piece, average_density};
use crate::physics::{Drive, Physics};
use crate::piece::{Bitmap, Pose, footprint};
use crate::tuning::Tuning;
use sa_net::ServerMsg;
use sa_world::MaterialTable;
use std::sync::Arc;

impl Crumble {
    /// Put a body made from `bitmap` into the world with its picture's top-left at world pixel `top_left`, level and
    /// still, and return its piece id. `kind` = what it is (`crumble/kind.rs`): ships and crates never settle back
    /// into pixels. Its pixels are new (they weren't in the ground), so every material's total goes up by the
    /// picture's pixels. Builds the physics world first if there isn't one yet (F5 break-off off).
    pub(crate) fn add_body(
        &mut self,
        bitmap: Bitmap,
        top_left: (i64, i64),
        kind: BodyKind,
        table: &MaterialTable,
        t: &Tuning,
        world: &sa_world::World,
    ) -> u32 {
        let physics = self
            .physics
            .get_or_insert_with(|| Physics::new(world, table, t.support.hold_px));
        let (w, h) = (bitmap.w, bitmap.h);
        let pose = Pose {
            x: (top_left.0 as f64 + w as f64 / 2.0).rem_euclid(self.size.width_px() as f64),
            y: top_left.1 as f64 + h as f64 / 2.0,
            angle: 0.0,
        };
        let density = average_density(table, &bitmap) * MASS_PER_DENSITY;
        let id = self.next_id;
        self.next_id += 1;
        physics.add_piece(id, &bitmap, pose, t.support.hold_px, density);
        // Spike 1 M3 (C1): a boat of planks with a stone keel is heavy at the keel (`physics/mass.rs`).
        physics.use_pixel_mass(id, &bitmap, table, t.floating.per_material());
        self.stats.physics = physics.stats;
        let mut piece = Piece {
            id,
            footprint: Vec::new(),
            footprint_bounds: (0, 0, 0, 0),
            bitmap,
            origin: top_left,
            pose,
            asleep: false,
            moved: false, // its pose goes out with PieceAdded
            last_good: pose,
            frozen: false,
            kind,
            motion: Motion {
                born: self.ticks,
                ..Motion::default()
            },
            authors: Authors::default(), // HS-0: a scenario's ship or raft is nobody's until someone touches it
        };
        piece.set_footprint(footprint(&piece.bitmap, pose));
        self.outbox.push(ServerMsg::PieceAdded {
            id,
            w,
            h,
            cells: piece.bitmap.cells.clone(),
            origin: top_left,
            pose: piece.net_pose(),
        });
        let mask = Arc::make_mut(&mut self.mask);
        for &(x, y) in &piece.footprint {
            mask.insert(x, y);
        }
        self.pieces.insert(id, piece);
        self.stats.pieces = self.pieces.len();
        id
    }

    /// Push and turn piece `id` for the next physics step (`physics/forces.rs`). `Drive::default()` stops pushing.
    pub(crate) fn drive(&mut self, id: u32, d: Drive) {
        if let Some(p) = self.physics.as_mut() {
            p.drive_piece(id, d);
        }
    }

    /// Flight track (G-0027 D): the landing helpers' lift (px/s² up) and turn (rad/s² clockwise) on ship `id`, on top
    /// of its drive (`physics/forces.rs` `assist_piece`).
    pub(crate) fn assist(&mut self, id: u32, lift: f64, turn: f64) {
        if let Some(p) = self.physics.as_mut() {
            p.assist_piece(id, lift, turn);
        }
    }

    /// How quickly piece `id`'s spin dies down on its own (per second).
    pub(crate) fn set_spin_damping(&mut self, id: u32, per_s: f64) {
        if let Some(p) = self.physics.as_mut() {
            p.set_spin_damping(id, per_s);
        }
    }

    /// Continuous collision on or off for piece `id`.
    pub(crate) fn set_ccd(&mut self, id: u32, on: bool) {
        if let Some(p) = self.physics.as_mut() {
            p.set_ccd(id, on);
        }
    }

    /// Is continuous collision on for piece `id`?
    pub fn ccd_on(&self, id: u32) -> bool {
        self.physics.as_ref().is_some_and(|p| p.ccd_on(id))
    }

    /// Spike 1 M3 (C3): this tick's buoyancy and water drag for the coming physics step, by piece (the server's
    /// floating step, `floating/buoyancy.rs`; `physics/float.rs`).
    pub(crate) fn set_float_plans(
        &mut self,
        plans: std::collections::BTreeMap<u32, crate::physics::FloatPlan>,
    ) {
        if let Some(p) = self.physics.as_mut() {
            p.set_float_plans(plans);
        }
    }

    /// Spike 1 M3 (C1): `floating.density_model` (or the floating model) was switched while pieces exist: give every
    /// mixed piece its mass the new way (from its pixels, or averaged), so the F5 switch acts at once.
    pub(crate) fn switch_density_model(&mut self, table: &MaterialTable, per_material: bool) {
        self.per_material = per_material;
        let Some(physics) = self.physics.as_mut() else {
            return;
        };
        for p in self.pieces.values() {
            if per_material {
                physics.use_pixel_mass(p.id, &p.bitmap, table, true);
            } else if crate::physics::pixel_mass(table, &p.bitmap).is_some() {
                physics
                    .use_average_mass(p.id, average_density(table, &p.bitmap) * MASS_PER_DENSITY);
            }
        }
    }

    /// Put piece `id` at `pose`, moving at `vel` (the crate safety net, `ship/crates.rs`). Its pose, footprint and
    /// clients' copies catch up on the next step, like any move.
    pub(crate) fn place(&mut self, id: u32, pose: Pose, vel: (f64, f64, f64)) {
        if let Some(p) = self.physics.as_mut() {
            p.place_piece(id, pose, vel);
        }
    }

    /// fix-crate-jam, tests only: switch off "a crate rides its hull's CCD stop" (`physics/cargo.rs`), to show the
    /// jam it prevents (`ship/landing_tests.rs`).
    #[cfg(test)]
    pub(crate) fn set_carry_cargo(&mut self, on: bool) {
        if let Some(p) = self.physics.as_mut() {
            p.set_carry_cargo(on);
        }
    }

    /// Spike 1 M1 run 2 (driftmail, `space/driftmail.rs`): take piece `id` out of the world entirely, body and all,
    /// and tell the clients it's gone. Returns it (the caller writes its pixels down in the ledger as exported).
    pub(crate) fn take_piece(&mut self, id: u32) -> Option<Piece> {
        let piece = self.pieces.remove(&id)?;
        if let Some(p) = self.physics.as_mut() {
            p.remove_piece(id);
        }
        self.outbox.push(sa_net::ServerMsg::PieceRemoved { id });
        self.rebuild_mask();
        self.stats.pieces = self.pieces.len();
        Some(piece)
    }
}

impl Piece {
    /// Spike 1 M1 run 2: frozen by a safety net (fell out of the bottom, or past the lost-above line)?
    pub fn is_frozen(&self) -> bool {
        self.frozen
    }

    /// How it moved in the last physics step: speed in px/s (y down) and spin in radians/s (clockwise on screen).
    /// For ships (mouse steering) and the harness's ship checks.
    pub fn velocity(&self) -> (f64, f64, f64) {
        (self.motion.vx, self.motion.vy, self.motion.spin)
    }
}
