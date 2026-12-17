//! # A crate rides its hull's continuous-collision stop (fix-crate-jam, found by Spike 1 M1 run 4)
//!
//! **What it's for.** Rapier's continuous collision (CCD) stops a FAST body at the first thing in its path by moving
//! it back along its path to where it would first touch ("motion clamping"). It moves the body's POSITION only: the
//! body keeps its speed, for the contacts to deal with on the next step. And it clamps each body on its own.
//!
//! A ship that hits the ground fast (more than half its thinnest wall's half-thickness, 1.9 px, in one substep:
//! from about 115 px/s, less when it spins) is clamped; the loose crate in its hold isn't, because nothing is in ITS
//! path as Rapier sees it: one "bullet" (a body with CCD on) is never swept against another, and a crate already
//! resting on the floor is swept with only a small core of itself. So the crate finishes its move and ends up inside
//! the hull's floor by however far the hull was held back: up to a whole substep's travel (2–3 px at 150–300 px/s),
//! and the hull, still falling at full speed, can be held back several substeps running. The floor pushes a crate out
//! at most 0.8 px a tick, so the depth builds up: past 4 px the crate's middle is in the floor (the harness's
//! `PieceInside` fails), past the floor's middle the contact pushes it out of the BOTTOM (the safety net fires).
//! Measured on crate-in-hold's 375-timing grid: the crate's middle went into the hull in 92 landings out of 375.
//!
//! **The fix:** after every Rapier substep, a ship that was held back carries the crates in its hold back with it, by
//! exactly the same move (a turn and a shift). The crate keeps where it was going IN the hold, and its speed, as if
//! the hull had never been held back.
//!
//! ```text
//!   before each substep: each ship with crates: its centre of mass, angle and speed
//!   Rapier substep (solve, then the CCD clamp)
//!   each such ship (ship-id order), if Rapier flagged it fast (CCD active):
//!     where its own speed took it:  com0 + v1·dt − ahead·(v1 − v0)        (see `free_end`)
//!     held back by more than that sum can be off by?  no ──► nothing (every normal substep)
//!     yes ──► each of its crates: the same turn and shift ("where its speed took it" → "where Rapier left it")
//! ```
//!
//! WHY work out where the hull "would have been": Rapier doesn't keep its unclamped position. Inside one substep it
//! takes `num_solver_iterations` small steps, so a speed that changes evenly from v0 to v1 moves it
//! v1·dt − ahead·(v1 − v0), with ahead = dt·(k − 1) ÷ 2k (the same 3/8 of a step the ring rule measures the pull at,
//! `physics/ring.rs`). Two things can honestly move it differently, and both are bounded: however the change of speed
//! is spread over the small steps (a contact can stop it in the first one), the move is within ahead·|v1 − v0| of
//! that; and Rapier's push out of an overlap (which it doesn't leave in the speed) is at most its
//! `max_corrective_velocity` × dt. So only a hull held back by MORE than those two (plus Rapier's slop) counts as
//! clamped: a hull genuinely stopped, bounced or pushed out by the ground is left alone. Measured on the jam grid: an
//! ordinary fast substep is off by 0.000–0.003 px; a clamp by 1.5–3.2 px.
//!
//! Nothing is kept between ticks (nothing to save). Off (`Physics::set_carry_cargo(false)`, tests only): Spike 1 M1's
//! behaviour, bit for bit (checked: every harness script's fingerprint with it off matched main's).
//!
//! **Measured** (crate-in-hold's 375-timing grid, full air → no air): the crate's middle in the hull 92 → 0 and 98 →
//! 0 landings; safety net 5 → 0 and 8 → 0; deepest corner past the hold 12.7 → 3.4 px and 12.8 → 4.1 px. What's left
//! (up to about 4 px, gone in a tick or two) is a crate floating just clear of the floor when the hull stops dead: no
//! contact is made ahead of time beyond Rapier's prediction distance (0.32 px), so for one substep the crate keeps
//! falling. That's bounded by the substep rule (`physics/reach.rs`: 4 px a substep) and never reaches the middle.
//! `stats.crates_carried` counts the carries: 0 in every harness script but the 7 where a ship hits something fast
//! (1–11 each).
//! Tests: `ship/landing_tests.rs`.
//!
//! A child of `physics.rs` (like `forces.rs`, `ring.rs` and `reach.rs`); its hooks there are one field, one counter
//! and two calls round `world.step()`; `ring.rs` lends it the list of crates in each hold (`holds`).

use super::{Physics, ring};
use rapier2d::prelude::*;

/// A ship with crates, as it was just before a substep (Rapier's units: metres, y up, radians anticlockwise).
#[derive(Clone, Copy, Debug)]
pub(super) struct HullStart {
    id: u32,
    com: Vector,
    angle: f32,
    linvel: Vector,
    angvel: f32,
}

/// Where a hull's own speed took it in one substep: its centre of mass and angle (see `free_end` in the header).
#[derive(Clone, Copy, Debug, PartialEq)]
struct FreeEnd {
    com: Vector,
    angle: f32,
    /// How far (m) the real, unclamped move can be from `com` (ahead·|v1 − v0|, Rapier's push out of an overlap, and
    /// its slop).
    tolerance: f32,
}

impl Physics {
    /// Switch the carry on or off (on by default). Off only in tests: the mutation check that shows the jam again.
    #[cfg(test)]
    pub fn set_carry_cargo(&mut self, on: bool) {
        self.carry_cargo = on;
    }

    /// Before a substep: every ship that has crates in its hold, as it is now (ship-id order). Empty when the carry is
    /// off or no ship has crates.
    pub(super) fn hulls_before(&self) -> Vec<HullStart> {
        if !self.carry_cargo {
            return Vec::new();
        }
        (self.ring.holds().keys())
            .filter_map(|id| {
                let rb = self.world.bodies.get(*self.pieces.get(id)?)?;
                Some(HullStart {
                    id: *id,
                    com: rb.center_of_mass(),
                    angle: rb.rotation().angle(),
                    linvel: rb.linvel(),
                    angvel: rb.angvel(),
                })
            })
            .collect()
    }

    /// After a substep: each hull Rapier held back carries its crates back with it (see the file header).
    pub(super) fn carry_crates(&mut self, hulls: &[HullStart]) {
        for h in hulls {
            if let Some(shift) = self.held_back(h) {
                self.move_crates(h.id, shift);
            }
        }
    }

    /// If Rapier's CCD held hull `h` back in the substep just taken: the move that takes where its own speed took it
    /// to where it is (a turn about the free end's centre of mass, then a shift). None: not held back.
    fn held_back(&self, h: &HullStart) -> Option<Pose> {
        let rb = self.world.bodies.get(*self.pieces.get(&h.id)?)?;
        if !rb.is_dynamic() || !rb.is_ccd_active() {
            return None; // only a fast body is ever clamped (Rapier's post-solve CCD flag)
        }
        let free = free_end(h, rb, &self.world.integration_parameters);
        if (rb.center_of_mass() - free.com).length() <= free.tolerance {
            return None;
        }
        // The hull's frame where its speed took it → where it is: about the free centre of mass.
        let from = Pose::new(free.com, free.angle);
        let to = Pose::new(rb.center_of_mass(), rb.rotation().angle());
        Some(to * from.inverse())
    }

    /// Move every crate in ship `ship`'s hold by `shift` (a turn and a shift in Rapier's frame); speeds unchanged.
    /// WHY not woken: the crate is moving anyway (its hull was fast enough for CCD).
    fn move_crates(&mut self, ship: u32, shift: Pose) {
        let crates = self.ring.holds().get(&ship).cloned().unwrap_or_default();
        for c in crates {
            let Some(rb) = self
                .pieces
                .get(&c)
                .and_then(|h| self.world.bodies.get_mut(*h))
            else {
                continue;
            };
            if rb.is_dynamic() {
                let moved = shift * *rb.position();
                rb.set_position(moved, false);
                self.stats.crates_carried += 1;
            }
        }
    }
}

/// Where hull `h`'s own speed took it in a substep with parameters `p` (its `dt`, split into `num_solver_iterations`
/// small steps), now that it ends the substep moving as `rb` does: com0 + v1·dt − ahead·(v1 − v0), and the same for
/// its angle; and how far the real move can honestly be from that (see the file header).
fn free_end(h: &HullStart, rb: &RigidBody, p: &IntegrationParameters) -> FreeEnd {
    let dt = p.dt;
    let ahead = ring::look_ahead_s(dt as f64, p.num_solver_iterations) as f32;
    let dv = rb.linvel() - h.linvel;
    let pushed_out = p.max_corrective_velocity() * dt; // Rapier's push out of an overlap, at most
    FreeEnd {
        com: h.com + rb.linvel() * dt - dv * ahead,
        angle: h.angle + rb.angvel() * dt - (rb.angvel() - h.angvel) * ahead,
        tolerance: dv.length() * ahead + pushed_out + p.allowed_linear_error(),
    }
}
