//! # Bodies bounce off each other (I-0161 run 2, slice S2; plan G-0058)
//!
//! **What it's for.** When a ship hits a loose block in mid-air, how much of the hit comes back? A probe (24 Dec, two
//! stone blocks head-on in empty space at 400 px/s) showed that until now the answer was: nothing. Rapier's own rule
//! left both bodies moving on together, dead, exactly as with a bounce of 0:
//!
//! ```text
//!   a 41 kg block at 400 px/s hits a 94 kg one at rest     the block afterwards   the one it hit
//!     bounce 0 (the same as before S2, bit for bit)              +123                 +123
//!     bounce 0.5 (the setting's default)                           -8                 +180
//!     bounce 1                                                   -138                 +238
//! ```
//!
//! So a block twice a ship's mass didn't stop the ship, it only slowed it to a third. This file gives two BODIES that
//! meet fast the bounce `bodies.bounce`. The ground never bounces, and neither does a player's box.
//!
//! **Only fast meetings bounce.** Rapier has no lower limit of its own: with a plain bounce on every body, each tiny
//! touch of a resting stack, a crate in a hold or a moored boat gives a little push back, and calm things rattle. So
//! right before every substep:
//!
//! ```text
//!   nobody moves faster than half the bounce speed ──► nothing to do (every calm tick)
//!   every pair of pieces whose boxes, grown by how far they can go this substep, overlap:
//!       closing speed at the middle of the overlap (turning counted) > bodies.bounce_speed ?
//!           no  ──► they meet as before S2, dead
//!           yes ──► both colliders get the bounce for this one substep   (rule "the smaller wins", so against the
//!                   ground, a player or a body that isn't in a fast pair it is still 0)
//!   after the substep the marks are taken off again
//! ```
//!
//! WHY the closing speed and not each body's own: a crate in the hold of a flying ship goes 400 px/s, but not against
//! the hull. WHY at the middle of the overlap: a crate riding a turning ship moves exactly with the hull there.
//! WHY per substep: a group of fast pieces steps in a small world of its own (`physics/apart.rs`); this runs inside
//! `run_substeps`, so it acts there and in the big world alike, and nothing has to be carried across.
//!
//! WHY nothing calm changes, bit for bit: a collider that isn't in a fast pair is never touched, so resting stacks give
//! exactly the numbers they gave before.
//!
//! A child of `physics.rs` (like `reach.rs`, whose boxes it uses); its hooks there are two lines in `run_substeps`, two
//! fields and two counters.

use super::reach::{PxBox, Reachable};
use super::{PX_PER_M, Physics};
use rapier2d::prelude::*;
use std::collections::BTreeSet;

/// How close (px) two boxes count as meeting in this substep. WHY 1: Rapier makes a contact up to 0.32 px before two
/// shapes touch, rounded up (as `physics/apart.rs`). Not a setting: it is the engine's own margin.
const MEET_PX: f64 = 1.0;

/// How two bodies bounce off each other (from `Tuning.bodies`): the share of their closing speed they leave with, and
/// the closing speed (px/s) from which they do.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BounceRule {
    pub share: f64,
    pub from_speed: f64,
}

impl Physics {
    /// Set the bounce rule (`crumble.rs`, every tick). A share of 0 is the world before S2, bit for bit.
    pub fn set_bounce(&mut self, rule: BounceRule) {
        self.bounce = rule;
    }

    /// Before a substep of `dt` seconds: give every piece in a fast pair the bounce (see the file header). Returns the
    /// colliders marked, for [`Physics::unmark_bouncy`].
    pub(super) fn mark_bouncy(
        &mut self,
        dt: f64,
        gravity_at: &dyn Fn(f64) -> f64,
    ) -> Vec<ColliderHandle> {
        let pairs = self.fast_pairs(dt, gravity_at);
        self.stats.fast_pairs += pairs.len() as u64;
        let ids: BTreeSet<u32> = pairs.into_iter().flat_map(|(a, b)| [a, b]).collect();
        let marked: Vec<ColliderHandle> = (ids.iter())
            .filter_map(|id| self.world.bodies.get(*self.pieces.get(id)?))
            .flat_map(|rb| rb.colliders().iter().copied())
            .collect();
        for h in &marked {
            if let Some(c) = self.world.colliders.get_mut(*h) {
                c.set_restitution(self.bounce.share as f32);
                c.set_restitution_combine_rule(CoefficientCombineRule::Min);
            }
        }
        marked
    }

    /// After the substep: no piece bounces any more.
    pub(super) fn unmark_bouncy(&mut self, marked: &[ColliderHandle]) {
        for h in marked {
            if let Some(c) = self.world.colliders.get_mut(*h) {
                c.set_restitution(0.0);
                c.set_restitution_combine_rule(CoefficientCombineRule::Average);
            }
        }
    }

    /// The pairs of moving pieces that can meet in the next `dt` seconds with a closing speed over the line, lower id
    /// first, in id order.
    fn fast_pairs(&self, dt: f64, gravity_at: &dyn Fn(f64) -> f64) -> BTreeSet<(u32, u32)> {
        let mut out = BTreeSet::new();
        if self.bounce.share <= 0.0 {
            return out;
        }
        // Two bodies closing faster than the line: at least one goes faster than half of it.
        let half = self.bounce.from_speed / 2.0;
        let fast: BTreeSet<u32> = (self.pieces.iter())
            .filter_map(|(id, h)| Some((*id, self.world.bodies.get(*h)?)))
            .filter(|(_, rb)| rb.is_dynamic() && !rb.is_sleeping() && top_speed(self, rb) > half)
            .map(|(id, _)| id)
            .collect();
        if fast.is_empty() {
            return out;
        }
        let boxes: Vec<Reachable> = (self.reachables(dt, gravity_at).into_iter())
            .filter(|b| b.is_piece)
            .collect();
        for a in boxes.iter().filter(|b| fast.contains(&b.id)) {
            let mine = a.bbox.grown(MEET_PX);
            for b in boxes.iter().filter(|b| b.id != a.id) {
                if mine.overlaps_here(&b.bbox)
                    && self.closing_speed(a.id, b.id, middle(&mine, &b.bbox))
                        > self.bounce.from_speed
                {
                    out.insert((a.id.min(b.id), a.id.max(b.id)));
                }
            }
        }
        out
    }

    /// How fast (px/s) pieces `a` and `b` move against each other at world point `at` (px), their turning counted. 0 if
    /// one of them doesn't move freely (a frozen piece is ground: it never bounces).
    fn closing_speed(&self, a: u32, b: u32, at: (f64, f64)) -> f64 {
        // Rapier's frame: metres, y up. The boxes' x is the strip's own, so nothing wraps here.
        let p = Vector::new((at.0 / PX_PER_M) as f32, (-at.1 / PX_PER_M) as f32);
        let speed = |id: u32| {
            let rb = self.world.bodies.get(*self.pieces.get(&id)?)?;
            rb.is_dynamic().then(|| rb.velocity_at_point(p))
        };
        match (speed(a), speed(b)) {
            (Some(va), Some(vb)) => (va - vb).length() as f64 * PX_PER_M,
            _ => 0.0,
        }
    }
}

/// The fastest any part of a piece can be moving (px/s): its speed plus its turning at its longest reach.
fn top_speed(p: &Physics, rb: &RigidBody) -> f64 {
    let reach = (rb.colliders().iter())
        .filter_map(|h| p.world.colliders.get(*h))
        .map(|c| c.shape().compute_local_bounding_sphere().radius)
        .fold(0.0, f32::max);
    (rb.linvel().length() + rb.angvel().abs() * reach) as f64 * PX_PER_M
}

/// The middle of the overlap of two boxes that overlap.
fn middle(a: &PxBox, b: &PxBox) -> (f64, f64) {
    (
        (a.x0.max(b.x0) + a.x1.min(b.x1)) / 2.0,
        (a.y0.max(b.y0) + a.y1.min(b.y1)) / 2.0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::PieceMotion;
    use crate::piece::{Bitmap, Pose as PiecePose};
    use sa_world::{Material, MaterialTable, World, WorldSize};

    const DT: f64 = 1.0 / 60.0;

    fn stone(w: i64, h: i64) -> Bitmap {
        let mut b = Bitmap::new(w, h);
        for (x, y) in (0..w).flat_map(|x| (0..h).map(move |y| (x, y))) {
            b.set(x, y, Material::Stone as u8);
        }
        b
    }

    /// Air above row 400 of a 1,024 × 512 px world, stone below.
    fn world() -> World {
        let size = WorldSize {
            chunks_x: 16,
            chunks_y: 8,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for (x, y) in (0..1024).flat_map(|x| (400..512).map(move |y| (x, y))) {
            w.set(x, y, Material::Stone);
        }
        w
    }

    fn physics(share: f64, from_speed: f64, apart: bool) -> Physics {
        let mut p = Physics::new(&world(), &MaterialTable::builtin(), 32);
        p.set_max_substeps(4);
        p.set_substeps_by_reach(true);
        p.set_step_apart(apart);
        p.set_bounce(BounceRule { share, from_speed });
        p
    }

    /// A 32 px block at 400 px/s head-on into a resting one `size` px wide, no gravity: how both move afterwards.
    fn head_on(size: i64, share: f64, apart: bool) -> (PieceMotion, PieceMotion, usize) {
        let mut p = physics(share, 120.0, apart);
        let at = |x| PiecePose {
            x,
            y: 200.0,
            angle: 0.0,
        };
        let there = at(200.0 + 16.0 + size as f64 / 2.0 + 20.0);
        p.add_piece(1, &stone(32, 32), at(200.0), 32, 4.0);
        p.add_piece(2, &stone(size, size), there, 32, 4.0);
        p.place_piece(1, at(200.0), (400.0, 0.0, 0.0));
        let mut most_apart = 0;
        for _ in 0..12 {
            p.step(DT, 0.0);
            most_apart = most_apart.max(p.stats.pieces_apart);
        }
        let m = |id| p.piece_motion(id).unwrap();
        (m(1), m(2), most_apart)
    }

    /// The probe, kept as a test: bounce 0 is dead (both go on together), 0.5 stops a block against one 2.25 times its
    /// mass and knocks a small one ahead at about 1.4 times its own speed, and the momentum is kept. The same in the big
    /// world and when the pair steps in a small world of its own (`physics/apart.rs`).
    #[test]
    fn two_bodies_leave_a_hit_with_the_set_share_of_its_speed() {
        for apart in [false, true] {
            for (size, share, v1, v2) in [
                (48, 0.0, 123.0, 123.0),
                (48, 0.5, -8.0, 180.0),
                (48, 1.0, -138.0, 238.0),
                (8, 0.0, 378.0, 378.0),
                (8, 0.5, 368.0, 547.0),
            ] {
                let (a, b, most_apart) = head_on(size, share, apart);
                let what = format!(
                    "{size} px, bounce {share}, apart {apart}: {} {}",
                    a.vx, b.vx
                );
                assert_eq!(most_apart, if apart { 2 } else { 0 }, "{what}");
                assert!((a.vx - v1).abs() < 3.0 && (b.vx - v2).abs() < 3.0, "{what}");
                let kept = (a.vx * a.mass + b.vx * b.mass) / (400.0 * a.mass);
                assert!((kept - 1.0).abs() < 0.01, "momentum kept: {what}");
            }
        }
    }

    /// The ground never bounces: a block dropped on it at 500 px/s stops there, whatever the bounce.
    #[test]
    fn the_ground_never_bounces() {
        for apart in [false, true] {
            let mut p = physics(1.0, 0.0, apart);
            let at = PiecePose {
                x: 300.0,
                y: 330.0,
                angle: 0.0,
            };
            p.add_piece(1, &stone(16, 16), at, 32, 4.0);
            p.place_piece(1, at, (0.0, 500.0, 0.0));
            let mut up: f64 = 0.0;
            for _ in 0..60 {
                p.step(DT, 900.0);
                up = up.min(p.piece_motion(1).unwrap().vy);
            }
            assert!(up > -20.0, "apart {apart}: it went back up at {} px/s", -up);
        }
    }

    /// Nothing calm changes, bit for bit: a stack of four blocks set down 1 px apart gives the same numbers with the
    /// bounce as without. With no line to be faster than (`bounce_speed` 0, a plain bounce) it doesn't: that is what the
    /// line is for. And a block carried along on another at 400 px/s is calm too: they don't close on each other.
    #[test]
    fn a_calm_stack_gives_the_same_numbers_with_and_without_the_bounce() {
        let run = |share: f64, from: f64, speed: f64, y: f64, ticks: usize| {
            let mut p = physics(share, from, true);
            for id in 1..=4u32 {
                let at = PiecePose {
                    x: 300.0,
                    y: y - 17.0 * (id - 1) as f64,
                    angle: 0.0,
                };
                p.add_piece(id, &stone(16, 16), at, 32, 4.0);
                p.place_piece(id, at, (speed, 0.0, 0.0));
            }
            let mut all = Vec::new();
            for _ in 0..ticks {
                p.step(DT, 900.0);
                for id in 1..=4 {
                    let m = p.piece_motion(id).unwrap();
                    all.push([m.vx, m.vy, m.spin].map(f64::to_bits));
                }
            }
            (all, p.stats.fast_pairs)
        };
        let on_the_ground = |share, from| run(share, from, 0.0, 392.0, 240);
        let (dead, _) = on_the_ground(0.0, 120.0);
        let (with, pairs) = on_the_ground(0.5, 120.0);
        assert!(pairs == 0 && dead == with, "the same, bit for bit");
        let (plain, pairs) = on_the_ground(0.5, 0.0);
        assert!(pairs > 0 && plain != dead, "a plain bounce changes it");
        let (_, pairs) = run(0.5, 120.0, 400.0, 200.0, 20);
        assert_eq!(pairs, 0, "flying along together");
    }
}
