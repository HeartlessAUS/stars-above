//! # Substeps only where they buy something (outside review PH-04; Spike 1 M1 run 2)
//!
//! **What it's for.** A tick's physics step is split into substeps when pieces are fast, so nothing moves more than
//! half a thin thing's thickness at a time and can't pass through it (review V-0010, M6). Spike 0 worked the count out
//! from the FASTEST piece anywhere and the THINNEST piece anywhere, so one ship in orbit (600 px/s, high in empty
//! sky) made every piece on the planet take 3 substeps a tick: a collapse on the far side cost 2.6× its physics time
//! (measured in run 1, `space/tests.rs` `ph04_collapse_with_a_ship_in_orbit_or_parked`). In open sky there's nothing
//! to pass through, so the substeps bought nothing there.
//!
//! This file's rule (the setting `space.substeps_from` = "pieces that can hit something", the default): only an
//! awake piece that can REACH something this tick counts, and it counts with the thinner of itself and what it can
//! reach.
//!
//! ```text
//!   every awake piece (piece-id order):
//!     travel = (its speed + the pull where it is × one tick) × one tick          (px; as Spike 0 worked it out)
//!     its box this tick = its colliders' box grown by `travel` on every side       (where it could get to)
//!     can it reach:  a solid terrain block in that box?                  ──► thin = a block (8 px)
//!                    another piece's box (grown by ITS travel if awake)? ──► thin = that piece's thinner side
//!                    a player's box (grown by a block)?                  ──► thin = a block
//!     nothing in reach ──► it doesn't count (1 substep is plenty in open sky)
//!     something        ──► it needs ⌈travel ÷ (min(its thin, thin, 8) ÷ 2)⌉ substeps
//!   the tick's count = the most any piece needs, at least 1, at most `piece_substeps`
//! ```
//!
//! WHY boxes grown on every side (not swept along the speed): simple, and always at least as big as the swept box,
//! so a piece that could reach something is never missed. WHY grow the OTHER piece's box by its own travel: two fast
//! pieces flying at each other in open sky do see each other (the review's edge case). Ghost terrain at the seam is a
//! copy of real columns, so the real blocks stand for it. Determinism: pieces in id order, and only yes/no answers are
//! used, never which thing was found first.
//!
//! The other choice, "the fastest piece anywhere (Spike 0)", is `Physics::substeps_needed`'s old body, kept as it
//! was, so every Spike 0 result can be reproduced bit for bit.
//!
//! A child of `physics.rs` (like `forces.rs` and `ring.rs`); its hooks there are one field, one setter and one line at
//! the top of `substeps_needed`.

use super::{PX_PER_M, Physics};
use rapier2d::prelude::*;
use sa_world::BLOCK_PX;

/// A box in world pixels (y down), x as Rapier's strip has it (not wrapped).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PxBox {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl PxBox {
    /// This box grown by `by` px on every side.
    pub fn grown(self, by: f64) -> PxBox {
        PxBox {
            x0: self.x0 - by,
            y0: self.y0 - by,
            x1: self.x1 + by,
            y1: self.y1 + by,
        }
    }

    /// The smallest box holding both.
    fn union(self, o: PxBox) -> PxBox {
        PxBox {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }

    /// Do the two boxes overlap where they are, wrap or no wrap? For bodies in Rapier's own strip, which never see each
    /// other round the wrap (`physics/apart.rs`).
    pub fn overlaps_here(&self, o: &PxBox) -> bool {
        self.x0 <= o.x1 && o.x0 <= self.x1 && self.y0 <= o.y1 && o.y0 <= self.y1
    }

    /// Do the two boxes overlap, on a planet `width` px round (either may be a whole width further along the strip)?
    pub fn overlaps(&self, o: &PxBox, width: f64) -> bool {
        if self.y1 < o.y0 || o.y1 < self.y0 {
            return false;
        }
        [-width, 0.0, width]
            .iter()
            .any(|shift| self.x0 <= o.x1 + shift && o.x0 + shift <= self.x1)
    }
}

/// One body as the reach rule sees it: its box this tick and how thin it is (px).
#[derive(Clone, Copy, Debug)]
pub(super) struct Reachable {
    pub id: u32,
    pub is_piece: bool,
    pub bbox: PxBox,
    thin: f64,
}

impl Physics {
    /// Switch the substep rule: true = only pieces that can reach something count (this file, the default); false =
    /// the fastest piece anywhere (Spike 0). Set by `crumble.rs` from `space.substeps_from` every tick.
    pub fn set_substeps_by_reach(&mut self, on: bool) {
        self.substeps_by_reach = on;
    }

    /// The substep count by the reach rule (see the file header), at least 1, at most `max_substeps`.
    pub(super) fn substeps_by_reach(&self, dt: f64, gravity_at: &dyn Fn(f64) -> f64) -> u32 {
        (self.substep_needs(dt, gravity_at).into_iter())
            .fold(1, |n, (_, needs)| n.max(needs))
            .clamp(1, self.max_substeps)
    }

    /// The substeps each piece needs that can reach something this tick (not limited to `max_substeps`), in piece-id
    /// order. The tick's count is the most of them; `physics/apart.rs` asks per group instead.
    pub(super) fn substep_needs(
        &self,
        dt: f64,
        gravity_at: &dyn Fn(f64) -> f64,
    ) -> Vec<(u32, u32)> {
        let width = self.size.width_px() as f64;
        let bodies = self.reachables(dt, gravity_at);
        let block = BLOCK_PX as f64;
        let mut needs = Vec::new();
        for (me, travel) in self.movers(dt, gravity_at) {
            let Some(mine) = bodies.iter().find(|b| b.is_piece && b.id == me) else {
                continue;
            };
            let mut thin = f64::INFINITY;
            if self.touches_terrain(&mine.bbox) {
                thin = block;
            }
            for other in bodies.iter().filter(|b| !(b.is_piece && b.id == me)) {
                if other.thin < thin && mine.bbox.overlaps(&other.bbox, width) {
                    thin = other.thin;
                }
            }
            if thin.is_finite() {
                let thinnest = thin.min(mine.thin).min(block);
                needs.push((me, (travel / (thinnest / 2.0)).ceil() as u32));
            }
        }
        needs
    }

    /// Every awake moving piece and how far it could go this tick (px), in piece-id order.
    pub(super) fn movers(&self, dt: f64, gravity_at: &dyn Fn(f64) -> f64) -> Vec<(u32, f64)> {
        (self.pieces.iter())
            .filter_map(|(id, h)| Some((*id, self.world.bodies.get(*h)?)))
            .filter(|(_, rb)| rb.is_dynamic() && !rb.is_sleeping())
            .map(|(id, rb)| (id, travel_px(rb, dt, gravity_at)))
            .collect()
    }

    /// Every piece and player box, each grown by how far it could go this tick (pieces at rest: not grown; players:
    /// by a block).
    pub(super) fn reachables(&self, dt: f64, gravity_at: &dyn Fn(f64) -> f64) -> Vec<Reachable> {
        let mut out = Vec::new();
        for (id, h) in &self.pieces {
            let Some(rb) = self.world.bodies.get(*h) else {
                continue;
            };
            let Some(bbox) = self.body_box(rb) else {
                continue;
            };
            let moving = rb.is_dynamic() && !rb.is_sleeping();
            let grow = if moving {
                travel_px(rb, dt, gravity_at)
            } else {
                0.0
            };
            let thin = self.thin_px.get(id).copied().unwrap_or(BLOCK_PX as f64);
            out.push(Reachable {
                id: *id,
                is_piece: true,
                bbox: bbox.grown(grow),
                thin,
            });
        }
        for (id, h) in &self.players {
            if let Some(bbox) = self.world.bodies.get(*h).and_then(|rb| self.body_box(rb)) {
                out.push(Reachable {
                    id: *id,
                    is_piece: false,
                    bbox: bbox.grown(BLOCK_PX as f64),
                    thin: BLOCK_PX as f64,
                });
            }
        }
        out
    }

    /// A body's colliders' box now, in world pixels. WHY from the body's own pose, not the colliders' stored one: a
    /// body moved since the last step (the seam window, a placed ship) has its colliders caught up only inside the
    /// next step.
    fn body_box(&self, rb: &RigidBody) -> Option<PxBox> {
        let mut all: Option<PxBox> = None;
        for ch in rb.colliders() {
            let Some(c) = self.world.colliders.get(*ch) else {
                continue;
            };
            let pose = match c.position_wrt_parent() {
                Some(local) => *rb.position() * *local,
                None => *c.position(),
            };
            let a = c.shape().compute_aabb(&pose);
            let b = PxBox {
                x0: a.mins.x as f64 * PX_PER_M,
                x1: a.maxs.x as f64 * PX_PER_M,
                y0: -(a.maxs.y as f64) * PX_PER_M, // Rapier's y is up: its top is our smallest y
                y1: -(a.mins.y as f64) * PX_PER_M,
            };
            all = Some(all.map_or(b, |o| o.union(b)));
        }
        all
    }

    /// Is any solid terrain block (as the physics terrain has it, the sky's included) inside this box?
    pub(super) fn touches_terrain(&self, b: &PxBox) -> bool {
        let block = BLOCK_PX as f64;
        let rows = self.size.height_blocks();
        let (top, bottom) = ((b.y0 / block).floor() as i64, (b.y1 / block).floor() as i64);
        let (bx0, bx1) = ((b.x0 / block).floor() as i64, (b.x1 / block).floor() as i64);
        let bx1 = bx1.min(bx0 + self.size.width_blocks() - 1); // never more than once round
        // Spike 1 bridge K6: the part above y = 0 asks the sky's stored chunks (an empty sky answers at once).
        if self.sky_touches(bx0, bx1, top, bottom.min(-1)) {
            return true;
        }
        let (by0, by1) = (top.max(0), bottom.min(rows - 1));
        if by0 > by1 {
            return false; // wholly in the sky or below the world's bottom: no planet terrain there
        }
        (by0..=by1).any(|by| (bx0..=bx1).any(|bx| self.solid[self.block_index(bx, by)]))
    }
}

/// How far (px) a body could move this tick: its speed plus what the pull where it is adds in one tick, times the
/// tick (Spike 0's `travel`, for one body).
fn travel_px(rb: &RigidBody, dt: f64, gravity_at: &dyn Fn(f64) -> f64) -> f64 {
    let speed = rb.linvel().length() as f64 * PX_PER_M;
    let g = gravity_at(-(rb.translation().y as f64) * PX_PER_M);
    (speed + g * dt) * dt
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::piece::{Bitmap, Pose};
    use sa_world::{Material, MaterialTable, World, WorldSize};

    /// A 4 × 4-chunk world (256 × 256 px): air above row 192, stone below (as `physics.rs`'s tests).
    fn ground() -> World {
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 4,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for y in 192..256 {
            for x in 0..256 {
                w.set(x, y, Material::Stone);
            }
        }
        w
    }

    /// A physics world on `ground()` with one 16 × 16 px stone piece whose middle is at (128, y), moving down at
    /// `speed` px/s, and the reach rule `by_reach`.
    fn one_fast_piece(y: f64, speed: f64, by_reach: bool) -> Physics {
        let world = ground();
        let mut p = Physics::new(&world, &MaterialTable::builtin(), 32);
        let mut b = Bitmap::new(16, 16);
        for (x, yy) in (0..16).flat_map(|x| (0..16).map(move |yy| (x, yy))) {
            b.set(x, yy, Material::Stone as u8);
        }
        let pose = Pose {
            x: 128.0,
            y,
            angle: 0.0,
        };
        p.add_piece(1, &b, pose, 32, 4.0);
        p.place_piece(1, pose, (0.0, speed, 0.0));
        p.set_max_substeps(4);
        p.set_substeps_by_reach(by_reach);
        p
    }

    /// PH-04 (outside review): a piece at 900 px/s high in empty sky (y = −500, nothing within reach) needs only 1
    /// substep; the same piece just above the ground (its bottom 10 px above it) needs the full 4. With the Spike 0
    /// rule both get 4. Failed first (4 in open sky) before `substeps_needed` asked this file.
    #[test]
    fn a_fast_piece_in_open_sky_needs_one_substep_but_near_the_ground_four() {
        let dt = 1.0 / 60.0;
        let g = |_: f64| 900.0;
        let sky = one_fast_piece(-500.0, 900.0, true);
        assert_eq!(sky.substeps_needed(dt, &g), 1, "nothing to hit up there");
        let near = one_fast_piece(192.0 - 8.0 - 10.0, 900.0, true);
        assert_eq!(near.substeps_needed(dt, &g), 4, "10 px above the ground");
        let old = one_fast_piece(-500.0, 900.0, false);
        assert_eq!(
            old.substeps_needed(dt, &g),
            4,
            "Spike 0's rule: the fastest anywhere"
        );
    }

    /// PH-04's edge case: two fast pieces flying at each other in open sky see each other (each box grows by its own
    /// travel), so they get substeps; far apart, they don't.
    #[test]
    fn two_fast_pieces_near_each_other_in_the_sky_still_get_substeps() {
        let dt = 1.0 / 60.0;
        let g = |_: f64| 900.0;
        let mut p = one_fast_piece(-500.0, 900.0, true);
        let mut b = Bitmap::new(16, 16);
        for (x, y) in (0..16).flat_map(|x| (0..16).map(move |y| (x, y))) {
            b.set(x, y, Material::Stone as u8);
        }
        let at = |y: f64| Pose {
            x: 128.0,
            y,
            angle: 0.0,
        };
        p.add_piece(2, &b, at(-470.0), 32, 4.0); // 14 px below the first, coming up at 900 px/s
        p.place_piece(2, at(-470.0), (0.0, -900.0, 0.0));
        assert_eq!(p.substeps_needed(dt, &g), 4);
        p.place_piece(2, at(-200.0), (0.0, -900.0, 0.0)); // 284 px apart: out of reach this tick
        assert_eq!(p.substeps_needed(dt, &g), 1);
    }

    /// Boxes overlap the short way round the planet too, and not when they only share a corner's row.
    #[test]
    fn boxes_overlap_across_the_wrap() {
        let a = PxBox {
            x0: 0.0,
            y0: 0.0,
            x1: 10.0,
            y1: 10.0,
        };
        let far = PxBox {
            x0: 995.0,
            y0: 5.0,
            x1: 1003.0,
            y1: 8.0,
        };
        assert!(
            a.overlaps(&far, 1000.0),
            "1,000..1,003 is 0..3 round the wrap"
        );
        assert!(!a.overlaps(&far, 2000.0));
        let below = PxBox {
            y0: 11.0,
            y1: 20.0,
            ..a
        };
        assert!(!a.overlaps(&below, 1000.0));
        assert!(a.grown(1.0).overlaps(&below, 1000.0));
    }
}
