//! # A falling piece's physics body in a save (M6, plan G-0018)
//!
//! Copies a piece's Rapier body out exactly as Rapier holds it (position, rotation as cosine and sine, speed, spin;
//! 32-bit numbers in metres, y up) and puts it back, so a loaded piece is bit-for-bit where it was and moving as fast.
//! WHY not just the pose the rest of the game uses: that's in pixels with an angle, and turning an angle back into
//! Rapier's cosine/sine pair isn't exact, so the piece would start a hair off and drift from the original run.
//!
//! What Rapier keeps about contacts (which piece touched what last step) isn't saved; it's rebuilt on the first step
//! after loading, so a piece that was sliding may move very slightly differently from the run that wasn't saved.
//!
//! A child of `physics.rs` (so it can see the body handles) to keep the hook there to one line.

use super::Physics;
use rapier2d::math::Rotation;
use rapier2d::prelude::*;
use sa_save::BodySave;

impl Physics {
    /// Piece `id`'s body exactly as Rapier holds it (None if there's no such piece).
    pub(crate) fn body_save(&self, id: u32) -> Option<BodySave> {
        let rb = self.world.bodies.get(*self.pieces.get(&id)?)?;
        let (t, r, v) = (rb.translation(), rb.rotation(), rb.linvel());
        Some(BodySave {
            x: t.x,
            y: t.y,
            cos: r.re,
            sin: r.im,
            vx: v.x,
            vy: v.y,
            spin: rb.angvel(),
        })
    }

    /// Put piece `id`'s body back exactly as saved (it must already have been added with
    /// [`Physics::add_piece`]); `asleep` puts it straight back to sleep.
    pub(crate) fn set_body(&mut self, id: u32, b: &BodySave, asleep: bool) {
        let Some(&h) = self.pieces.get(&id) else {
            return;
        };
        let Some(rb) = self.world.bodies.get_mut(h) else {
            return;
        };
        rb.set_translation(Vector::new(b.x, b.y), false);
        rb.set_rotation(Rotation::from_cos_sin_unchecked(b.cos, b.sin), false);
        rb.set_linvel(Vector::new(b.vx, b.vy), false);
        rb.set_angvel(b.spin, false);
        if asleep {
            rb.sleep();
        }
    }

    /// The hold line the terrain colliders were counted with.
    pub(crate) fn hold_px(&self) -> u32 {
        self.hold_px
    }

    /// The blocks switched off in the terrain because a piece covers them (review V-0010, H2; see
    /// [`Physics::carve`]), in order. Saved: rebuilt from the pixels alone they would count solid again, with the
    /// piece inside them.
    pub(crate) fn carved_blocks(&self) -> Vec<(i64, i64)> {
        self.carved.iter().copied().collect()
    }

    /// Piece `id`'s body stays exactly where it is and never moves again (a fixed body): a piece the lost-piece
    /// safety net had frozen when the world was saved. Unlike [`Physics::freeze_piece`] it doesn't place the body
    /// from a pose, so the saved body's exact numbers are kept.
    pub(crate) fn fix_in_place(&mut self, id: u32) {
        if let Some(rb) = self
            .pieces
            .get(&id)
            .and_then(|h| self.world.bodies.get_mut(*h))
        {
            rb.set_body_type(RigidBodyType::Fixed, true);
        }
    }
}
