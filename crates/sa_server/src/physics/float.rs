//! # Buoyancy and water drag in the force pass (Spike 1 M3, C3; plan G-0024)
//!
//! **What it's for.** Water holds things up. Once a tick the server works out, for every piece touching water, how
//! many of its displacing pixels are under the waterline beside it (`floating/buoyancy.rs`, from
//! `floating/waterline.rs`), and hands the physics one [`FloatPlan`] per piece. The force pass then adds, for the
//! whole tick (held through every substep, because the world doesn't change inside a step):
//!
//! ```text
//!   buoyancy  = the mass of the water those pixels push aside × the pull of gravity there, UP,
//!               at the centre of those pixels (the centre of buoyancy: off the centre of mass it turns the body,
//!               which is what rights a boat with a heavy keel)
//!   water drag = − rate × (share under water) × mass × velocity        (slows it moving; I-0161 run 2 S3: no more
//!                                                                       than at the meet speed, `meet.rs`)
//!                − rate × (share under water) × inertia × spin         (slows it turning)
//! ```
//!
//! Archimedes in pixels: a body of density d settles with d × 100% of itself under water (0.7 → 70% for planks),
//! at any gravity (buoyancy and weight both scale with g; only the bob is slower).
//!
//! WHY drag as a force worked out at the start of the tick (not Rapier's own damping): ships already use Rapier's
//! angular damping for their own spin (`set_spin_damping`), and two owners of one number would fight; as a force it
//! is also counted in the landing check's "expected" change of speed (`physics/ring.rs` C3), so water slowing a
//! falling rock never reads as a hit that chips it.
//!
//! A sleeping body is left asleep (Rapier ignores forces on it) unless its plan says the waterline beside it moved
//! by a pixel or more, which wakes it: a floating plank sleeps on still water and bobs when a wave comes.
//!
//! A child of `physics.rs`; its hooks there are one field and one call in `step_in`, after the players' weights.

use super::{PX_PER_M, Physics};
use rapier2d::prelude::*;
use std::collections::BTreeMap;

/// What the force pass does for one floating piece this tick (built by the server, `floating/buoyancy.rs`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FloatPlan {
    /// The mass of the water the piece's under-water pixels push aside, kg (their count × the water one of its
    /// pixels displaces).
    pub displaced_kg: f64,
    /// Where the water pushes: the middle of those pixels, world px (y down, x as the footprint gives it).
    pub centre: (f64, f64),
    /// The share of the piece under water, 0–1 (water drag works on that share).
    pub share: f64,
    /// The water drag's rate, per second, at full submersion (the calibrated rate × `floating.water_drag`).
    pub drag_per_s: f64,
    /// Wake it first: the waterline beside it moved by a pixel or more since it was last looked at.
    pub wake: bool,
    /// D3: the weight of the water in a ship's rooms, kg (0: none), pulling DOWN at `load_at` (world px, y down).
    pub load_kg: f64,
    pub load_at: (f64, f64),
    /// Run 4 (design gap 8(4)): any other pushes on the piece this tick, each a force at a point: a body in room water,
    /// a script's push, and since Spike 1 M4 slice 2 the wind (`wind/bodies.rs`; thrusters later). Any number of them.
    pub extra: Vec<PointForce>,
    /// Fix run 10a (E-0058): the water surface's slope beside the piece (dy/dx, px per px, y DOWN; 0 = level, or
    /// `floating.slope_buoyancy_px` 0, or the body wider than that). The push then turns the piece as if square to
    /// that surface: see [`slope_point`].
    pub slope: f64,
    /// Fix run 14 (E-0076): × the speed under which Rapier lets this piece fall asleep (its default, 0.05 m/s): √g
    /// where the piece is with `floating.drag_follows_gravity` on and the real model, else 1 (0 or less, a plan built
    /// without it, reads as 1). WHY: a bob's speeds shrink with √g, so on the Moon a boat bobbing the same few pixels
    /// as on Earth moves 2.5 times slower, dipped under Rapier's fixed sleep speed after one bob and fell asleep; a
    /// sleeping body wakes only when the waterline beside it moves a whole pixel, so the Moon boat "bobbed once and
    /// stopped". Scaled the same way, it falls asleep after the same number of bobs on every planet.
    pub sleep_scale: f64,
    /// I-0161 run 2 S3 (`meet.rs`): the speed (px/s) at which the water drag stops growing, the meet speed: a faster
    /// body feels the drag it would feel at this speed, and pays for the water it hits by its mass instead. 0 = never
    /// (`floating.water_meet` today; room water, which nothing meets).
    pub drag_top: f64,
}

impl FloatPlan {
    /// [`FloatPlan::sleep_scale`], with 0 or less (unset) read as 1.
    pub fn sleep_scale_or_one(&self) -> f64 {
        if self.sleep_scale > 0.0 {
            self.sleep_scale
        } else {
            1.0
        }
    }
}

/// Run 4 (design gap 8(4)): one push on a floating piece for a tick: `force_n` newtons (x right, y DOWN, as
/// everywhere in the server) at world pixel `at`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointForce {
    pub at: (f64, f64),
    pub force_n: (f64, f64),
}

impl Physics {
    /// This tick's floating plans (replacing last tick's): see the file header. Pieces without a plan feel no water.
    pub fn set_float_plans(&mut self, plans: BTreeMap<u32, FloatPlan>) {
        self.float_plans = plans;
    }

    /// The force pass's part for floating pieces (see the file header): buoyancy at the centre of the under-water
    /// pixels and water drag, added once for the whole tick; and the change of speed they make, noted as expected
    /// so the landing check doesn't read it as a hit. Wakes a piece whose plan says so; skips sleeping ones.
    pub(super) fn add_float_forces(&mut self, gravity_at: &dyn Fn(f64) -> f64, dt: f64) {
        let plans = std::mem::take(&mut self.float_plans);
        for (id, plan) in &plans {
            let Some(&h) = self.pieces.get(id) else {
                continue;
            };
            let at = self.to_rapier(plan.centre.0, plan.centre.1);
            let load_at = self.to_rapier(plan.load_at.0, plan.load_at.1);
            let Some(rb) = self.world.bodies.get_mut(h).filter(|b| b.is_dynamic()) else {
                continue;
            };
            if plan.wake {
                rb.wake_up(true);
            }
            if rb.is_sleeping() {
                continue;
            }
            // Fix run 14 (E-0076): the speed under which Rapier lets this body fall asleep, × the plan's scale (√g with
            // `floating.drag_follows_gravity`; exactly 1 at 1 g). See `FloatPlan::sleep_scale`. WHY only when it
            // differs: `activation_mut` marks the body changed for Rapier's islands, so at 1 g (scale 1, the default
            // already set) it is never touched and the game runs exactly as before.
            let sleep_at = RigidBodyActivation::default_normalized_linear_threshold()
                * plan.sleep_scale_or_one() as f32;
            if rb.activation().normalized_linear_threshold != sleep_at {
                rb.activation_mut().normalized_linear_threshold = sleep_at;
            }
            let m = rb.mass() as f64;
            if m <= 0.0 {
                continue;
            }
            // Fix run 10a (E-0058): on sloping water, where the push turns the piece (see `slope_point`).
            let at = slope_point(at, rb.center_of_mass(), plan.slope);
            let up = plan.displaced_kg * gravity_at(plan.centre.1) / PX_PER_M; // N
            rb.add_force_at_point(Vector::new(0.0, up as f32), at, false);
            // D3: room water's weight, down at the middle of the filled pixels (`floating/room_water.rs`).
            let load = plan.load_kg * gravity_at(plan.load_at.1) / PX_PER_M; // N
            if load > 0.0 {
                rb.add_force_at_point(Vector::new(0.0, -load as f32), load_at, false);
            }
            // Run 4 (design gap 8(4)): other pushes (wind). Rapier's y is UP, the server's DOWN.
            let mut extra_dv = (0.0, 0.0);
            for f in &plan.extra {
                let p = self.to_rapier(f.at.0, f.at.1);
                let Some(rb) = self.world.bodies.get_mut(h) else {
                    break;
                };
                rb.add_force_at_point(
                    Vector::new(f.force_n.0 as f32, -f.force_n.1 as f32),
                    p,
                    false,
                );
                extra_dv.0 += f.force_n.0 / m * PX_PER_M * dt;
                extra_dv.1 += f.force_n.1 / m * PX_PER_M * dt;
            }
            let Some(rb) = self.world.bodies.get_mut(h) else {
                continue;
            };
            let k = plan.drag_per_s * plan.share; // per s
            let v = rb.linvel();
            // I-0161 run 2 S3: above the meet speed the drag stops growing (`meet.rs`; the spin's drag is as it was). Up
            // to it the share is exactly 1, so everything slow moves by the very same bits.
            let speed = (v.x as f64 * PX_PER_M).hypot(v.y as f64 * PX_PER_M);
            let kv = k * crate::meet::drag_share(speed, plan.drag_top);
            if plan.drag_top > 0.0 && speed > plan.drag_top {
                let j = -kv * m * dt * PX_PER_M;
                let taken = (j * v.x as f64, -j * v.y as f64); // y DOWN
                self.drag_taken.insert(*id, taken);
            }
            rb.add_force(v * (-(kv * m) as f32), false);
            let inertia = rb.mass_properties().local_mprops.principal_inertia() as f64;
            let spin = rb.angvel() as f64;
            rb.add_torque((-k * inertia * spin) as f32, false);
            // The change of speed this makes over the tick (px/s, y DOWN), for the landing check.
            let dv = (
                -kv * v.x as f64 * PX_PER_M * dt + extra_dv.0,
                (((load - up) / m) * PX_PER_M + kv * v.y as f64 * PX_PER_M) * dt + extra_dv.1,
            );
            self.ring.add_expected(*id, dv);
        }
    }

    /// I-0161 run 2 S3: what the water drag took from body `id` this tick while it was faster than the meet speed (an
    /// impulse, kg·px/s, y DOWN; nothing for a slower body or a dry one).
    pub(crate) fn drag_taken(&self, id: u32) -> (f64, f64) {
        self.drag_taken.get(&id).copied().unwrap_or_default()
    }
}

/// Fix run 10a (E-0058): where the water's straight-up push goes so it turns a body as a push square to a sloping
/// surface would (Rapier metres, y UP; `com` the body's centre of mass, `slope_px` the surface's dy/dx in the world's
/// y-DOWN pixels). Level water (0): `centre` itself.
///
/// ```text
///    water higher on the left          the push square to the surface goes through the centre of what's under
///     ~~~~~~~~~__                      (c), leaning right; straight up, its turn is the same where the line
///        ┌──c──~~~~~___                 through c along that lean meets the height of the centre of mass (g):
///        │  ╲  g        ~~~           shift c right by (c.y − g.y) × the slope (Rapier's y up: × −slope_px)
/// ```
///
/// WHY: water stands level unless something holds it up, and then it pushes square to its surface (Archimedes in a
/// tilted "down"). Straight up at the middle of what's under a sloping line, the push always sat on the deep side, so
/// a small square block (any angle as good as another) was turned the same way at every angle: it spun for ever
/// while the slope lasted. Turned square to the surface, the block comes to rest along the slope instead. Only the
/// turn changes: the push stays straight up (a sideways part would push bodies off every wave, a new behaviour).
fn slope_point(centre: Vector, com: Vector, slope_px: f64) -> Vector {
    if slope_px == 0.0 {
        return centre;
    }
    let s = -slope_px as f32; // y up
    Vector::new(centre.x + (centre.y - com.y) * s, centre.y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::piece::{Bitmap, Pose as PiecePose};
    use sa_world::{Material, MaterialTable, World, WorldSize};

    /// An empty sky (no terrain) and a 16 × 16 px body of density `d` (kg per m² scale as `crumble.rs`).
    fn one_body(d: f32) -> Physics {
        let w = World::new_filled(
            WorldSize {
                chunks_x: 4,
                chunks_y: 8,
            },
            0,
            Material::Air,
        );
        let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
        let mut b = Bitmap::new(16, 16);
        for y in 0..16 {
            for x in 0..16 {
                b.set(x, y, Material::Crate as u8);
            }
        }
        let pose = PiecePose {
            x: 100.0,
            y: 100.0,
            angle: 0.0,
        };
        p.add_piece(1, &b, pose, 32, d * 4.0);
        p
    }

    /// Archimedes with a still waterline at y = 100 (a plan worked out here each tick the way the server does it,
    /// for a 16 × 16 body): a body of density 0.7 comes to rest with 70% (± 5 points) of itself under water, at 1 g
    /// and at 0.38 g. Fail-first: with no buoyancy (displaced 0) it just falls.
    #[test]
    fn a_body_settles_with_its_density_under_water_at_any_gravity() {
        for g in [900.0, 0.38 * 900.0] {
            for d in [0.7f32, 0.4] {
                let mut p = one_body(d);
                let mass = p.piece_motion(1).unwrap().mass;
                // The water one pixel of it displaces: its mass ÷ its density ÷ its 256 pixels.
                let kg_per_px = mass / d as f64 / 256.0;
                for _ in 0..600 {
                    let (pose, _) = p.piece_pose(1).unwrap();
                    let bottom = pose.y + 8.0;
                    let under = (bottom - 100.0).clamp(0.0, 16.0); // rows under the waterline
                    let plan = FloatPlan {
                        displaced_kg: under * 16.0 * kg_per_px,
                        centre: (pose.x, bottom - under / 2.0),
                        share: under / 16.0,
                        drag_per_s: 4.0,
                        wake: false,
                        ..FloatPlan::default()
                    };
                    p.set_float_plans(BTreeMap::from([(1, plan)]));
                    p.step(1.0 / 60.0, g);
                }
                let (pose, _) = p.piece_pose(1).unwrap();
                let under_pct = 100.0 * ((pose.y + 8.0 - 100.0) / 16.0);
                let want = d as f64 * 100.0;
                assert!(
                    (under_pct - want).abs() <= 5.0,
                    "density {d} at {g} px/s²: {under_pct:.1}% under, want {want}%"
                );
            }
        }
    }

    /// Run 4 (design gap 8(4)): an extra force in a plan pushes the body (here sideways, in zero gravity), and the
    /// same body with an empty list doesn't move: the hook M4's wind will fill.
    #[test]
    fn an_extra_force_in_the_plan_pushes_the_body() {
        let run = |extra: Vec<PointForce>| {
            let mut p = one_body(0.7);
            for _ in 0..30 {
                let (pose, _) = p.piece_pose(1).unwrap();
                let plan = FloatPlan {
                    extra: extra
                        .iter()
                        .map(|f| PointForce {
                            at: (pose.x, pose.y),
                            ..*f
                        })
                        .collect(),
                    ..FloatPlan::default()
                };
                p.set_float_plans(BTreeMap::from([(1, plan)]));
                p.step(1.0 / 60.0, 0.0);
            }
            p.piece_pose(1).unwrap().0.x
        };
        assert_eq!(run(Vec::new()), 100.0);
        let pushed = run(vec![PointForce {
            at: (0.0, 0.0),
            force_n: (50.0, 0.0),
        }]);
        assert!(pushed > 100.5, "pushed right: {pushed}");
    }
}
