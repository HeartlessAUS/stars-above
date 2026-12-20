//! # Pushing and turning a piece's body: what a ship's thruster and tilt do (M5, plan G-0019)
//!
//! **What it's for.** Falling pieces only ever feel gravity and what they bump into. A ship (`ship.rs`) is a piece
//! that is also pushed by its thruster and turned by its tilt keys or the mouse. This file is the one place that
//! hands those pushes to Rapier, in the game's own units (world pixels, y down, angles clockwise on screen), and sets
//! the two per-body switches a ship and its crate need: how fast spin dies down, and continuous collision.
//!
//! ```text
//!  ship.rs works out a Drive for each ship ──► drive_piece: reset last tick's push, then
//!     force = the body's mass × the push (px/s², turned into m/s², y up), at the thruster's spot
//!     torque = the body's own turning inertia × the turn (rad/s², clockwise → Rapier's anticlockwise)
//!  Rapier applies both on every substep of the next step, then they're reset next tick.
//! ```
//!
//! WHY pushes are accelerations (px/s²), not forces: then the same F5 number lifts or turns any ship the same way,
//! whatever its size; the mass and inertia come from the ship's own pixels, here, where Rapier knows them.
//!
//! A child of `physics.rs` (so it can see the body handles) to keep the hook there to one line.

use super::{PX_PER_M, Physics};

/// What to do to one piece's body this tick (worked out by `ship.rs`). Units are the game's: px, y down, angles
/// clockwise on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drive {
    /// A push as an acceleration (px/s², y down): multiplied by the body's mass to give the force. (0, 0) = none.
    pub push: (f64, f64),
    /// Where the push acts, in world pixels (the thruster's spot). Off the centre of mass, it turns the body too.
    pub at: (f64, f64),
    /// A turn as an angular acceleration (radians per second per second, clockwise on screen): multiplied by the
    /// body's own angular inertia to give the torque.
    pub turn: f64,
}

impl Physics {
    /// Push and turn piece `id` for the next step (see the file header). Last tick's push is cleared first, so a
    /// `Drive::default()` simply stops pushing. Wakes the body only when there is something to apply.
    pub fn drive_piece(&mut self, id: u32, d: Drive) {
        let at = self.to_rapier(d.at.0, d.at.1);
        let Some(rb) = self
            .pieces
            .get(&id)
            .and_then(|h| self.world.bodies.get_mut(*h))
        else {
            return;
        };
        self.driven.insert(id); // the force pass keeps this push and adds the weight (Spike 1 M0)
        self.ring.note_push(id, d.push); // Spike 1 M1: scaled sideways (`physics/ring.rs`); not a hit (C3)
        rb.reset_forces(false);
        rb.reset_torques(false);
        let mass = rb.mass();
        // px/s² (y down) → m/s² (y up), times kg = N.
        let force = rapier2d::prelude::Vector::new(
            (d.push.0 / PX_PER_M) as f32 * mass,
            (-d.push.1 / PX_PER_M) as f32 * mass,
        );
        if force.length() > 0.0 {
            rb.add_force_at_point(force, at, true);
        }
        if d.turn != 0.0 {
            let inertia = rb.mass_properties().local_mprops.principal_inertia();
            // Clockwise on screen (y down) is clockwise with y up too, which Rapier counts as negative.
            rb.add_torque(-(d.turn as f32) * inertia, true);
        }
    }

    /// Flight track (G-0027 D, `ship/landing_assist.rs`): the landing helpers' push on piece `id` for the next step,
    /// ON TOP of its drive (call after [`Physics::drive_piece`], which clears last tick's): `lift` px/s² straight up at
    /// its centre of mass (so it never turns it) and `turn` rad/s² clockwise. Noted with the drive's push, so the
    /// landing check doesn't read it as a hit.
    pub fn assist_piece(&mut self, id: u32, lift: f64, turn: f64) {
        let Some(rb) = self
            .pieces
            .get(&id)
            .and_then(|h| self.world.bodies.get_mut(*h))
        else {
            return;
        };
        if lift != 0.0 {
            let up = rapier2d::prelude::Vector::new(0.0, (lift / PX_PER_M) as f32 * rb.mass());
            rb.add_force(up, true);
            self.ring.add_push(id, (0.0, -lift)); // px/s², y down
        }
        if turn != 0.0 {
            let inertia = rb.mass_properties().local_mprops.principal_inertia();
            rb.add_torque(-(turn as f32) * inertia, true); // clockwise on screen = Rapier's negative
        }
    }

    /// How quickly piece `id`'s spin dies down on its own (Rapier's angular damping, per second). 0 = never.
    pub fn set_spin_damping(&mut self, id: u32, per_s: f64) {
        if let Some(rb) = self
            .pieces
            .get(&id)
            .and_then(|h| self.world.bodies.get_mut(*h))
            && (rb.angular_damping() - per_s as f32).abs() > f32::EPSILON
        {
            rb.set_angular_damping(per_s as f32);
        }
    }

    /// Continuous collision on or off for piece `id` (every piece starts with it on, `add_piece`). On, a fast body
    /// can't pass through a thin wall between two steps.
    pub fn set_ccd(&mut self, id: u32, on: bool) {
        if let Some(rb) = self
            .pieces
            .get(&id)
            .and_then(|h| self.world.bodies.get_mut(*h))
            && rb.is_ccd_enabled() != on
        {
            rb.enable_ccd(on);
        }
    }

    /// Is continuous collision on for piece `id`? (Tests and the F5 Ship tab.)
    pub fn ccd_on(&self, id: u32) -> bool {
        self.pieces
            .get(&id)
            .and_then(|h| self.world.bodies.get(*h))
            .is_some_and(|rb| rb.is_ccd_enabled())
    }

    /// Put piece `id`'s body at `pose` (world px, angle clockwise), moving at `vel` (px/s y down, spin rad/s
    /// clockwise), and wake it. For the crate safety net (`ship/crates.rs`): the crumble step reads the new pose
    /// back on the next tick like any other move.
    pub fn place_piece(&mut self, id: u32, pose: crate::piece::Pose, vel: (f64, f64, f64)) {
        let at = self.to_rapier(pose.x, pose.y);
        let Some(rb) = self
            .pieces
            .get(&id)
            .and_then(|h| self.world.bodies.get_mut(*h))
        else {
            return;
        };
        let (s, c) = (-(pose.angle as f32)).sin_cos();
        rb.set_translation(at, true);
        rb.set_rotation(rapier2d::math::Rotation::from_cos_sin_unchecked(c, s), true);
        rb.set_linvel(
            rapier2d::prelude::Vector::new((vel.0 / PX_PER_M) as f32, (-vel.1 / PX_PER_M) as f32),
            true,
        );
        rb.set_angvel(-(vel.2 as f32), true);
    }
}
