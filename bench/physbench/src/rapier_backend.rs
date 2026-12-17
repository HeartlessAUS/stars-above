//! Rapier adapter. Rapier is plain Rust: we own a `PhysicsWorld` and call `step()`. No engine involved.

use crate::backend::{Backend, BodyState};
use crate::scene::{Action, BLOCK_M, CHUNK_VOXELS, Scene};
use rapier2d::prelude::*;
use std::collections::{HashMap, HashSet};

pub struct RapierBackend {
    world: PhysicsWorld,
    /// Our body id → Rapier's handle, in id order.
    bodies: Vec<(u32, RigidBodyHandle)>,
    by_id: HashMap<u32, RigidBodyHandle>,
    /// Terrain: chunk → (its collider, its voxels).
    chunks: HashMap<[i32; 2], (ColliderHandle, HashSet<[i32; 2]>)>,
    /// Bodies pushed last step (their forces are cleared before this step's).
    pushed: Vec<RigidBodyHandle>,
    wake_on_dig: bool,
}

impl RapierBackend {
    /// `threads`: how many CPU threads Rapier may use.
    pub fn new(threads: usize) -> RapierBackend {
        let mut world = PhysicsWorld::new();
        world.gravity = Vector::new(0.0, -9.81);
        world.integration_parameters.dt = 1.0 / 60.0;
        world.configure_thread_pool(threads).expect("thread pool");
        RapierBackend {
            world,
            bodies: vec![],
            by_id: HashMap::new(),
            chunks: HashMap::new(),
            pushed: vec![],
            wake_on_dig: true,
        }
    }

    /// One chunk's voxels → one fixed voxel collider (or none if the chunk is empty).
    fn insert_chunk(&mut self, key: [i32; 2], voxels: HashSet<[i32; 2]>) {
        if voxels.is_empty() {
            return;
        }
        let mut list: Vec<IVector> = voxels.iter().map(|v| IVector::new(v[0], v[1])).collect();
        list.sort_by_key(|v| (v.x, v.y));
        let collider = ColliderBuilder::voxels(Vector::new(BLOCK_M, BLOCK_M), &list);
        let handle = self.world.insert_collider(collider, None);
        self.chunks.insert(key, (handle, voxels));
    }
}

impl Backend for RapierBackend {
    fn name(&self) -> &'static str {
        "rapier 0.36.1"
    }

    fn build(&mut self, scene: &Scene) {
        for (key, voxels) in Scene::terrain_chunks(&scene.terrain) {
            self.insert_chunk(key, voxels.into_iter().collect());
        }
        for b in &scene.bodies {
            let rb = RigidBodyBuilder::dynamic()
                .translation(Vector::new(b.x, b.y))
                .rotation(b.angle)
                .linvel(Vector::new(b.vx, b.vy))
                .ccd_enabled(b.ccd);
            let half = BLOCK_M / 2.0;
            let collider = if b.blocks.len() == 1 {
                ColliderBuilder::cuboid(half, half)
            } else {
                let parts = b
                    .blocks
                    .iter()
                    .map(|[ox, oy]| {
                        (
                            Pose::from_translation(Vector::new(*ox, *oy)),
                            SharedShape::cuboid(half, half),
                        )
                    })
                    .collect();
                ColliderBuilder::compound(parts)
            };
            let (h, _) = self.world.insert(rb, collider.density(b.density));
            self.bodies.push((b.id, h));
            self.by_id.insert(b.id, h);
        }
        self.bodies.sort_by_key(|(id, _)| *id);
    }

    fn apply(&mut self, actions: &[Action]) {
        for h in self.pushed.drain(..) {
            if let Some(rb) = self.world.bodies.get_mut(h) {
                rb.reset_forces(false);
                rb.reset_torques(false);
            }
        }
        for a in actions {
            match a {
                Action::Force { id, fx, fy, torque } => {
                    let h = self.by_id[id];
                    let rb = &mut self.world.bodies[h];
                    rb.add_force(Vector::new(*fx, *fy), true);
                    rb.add_torque(*torque, true);
                    self.pushed.push(h);
                }
                Action::Explode {
                    x,
                    y,
                    radius,
                    strength,
                } => {
                    for (_, h) in &self.bodies {
                        let rb = &mut self.world.bodies[*h];
                        let d = rb.translation() - Vector::new(*x, *y);
                        let dist = d.length();
                        if dist < *radius {
                            let dir = if dist > 1e-3 {
                                d / dist
                            } else {
                                Vector::new(0.0, 1.0)
                            };
                            let impulse = dir * strength * (1.0 - dist / radius) * rb.mass();
                            rb.apply_impulse(impulse, true);
                        }
                    }
                }
                Action::Dig(voxels) => {
                    let mut touched = HashSet::new();
                    for v in voxels {
                        let key = [v[0].div_euclid(CHUNK_VOXELS), v[1].div_euclid(CHUNK_VOXELS)];
                        if let Some((_, set)) = self.chunks.get_mut(&key)
                            && set.remove(v)
                        {
                            touched.insert(key);
                        }
                    }
                    for key in &touched {
                        let (handle, set) = self.chunks.remove(key).unwrap();
                        self.world.remove_collider(handle);
                        self.insert_chunk(*key, set);
                    }
                    // Measured 2026-12-13 (bench/results/collider-bench-2026-12-13.md, q4): Rapier 0.36.1 DOES wake
                    // bodies resting on removed or changed terrain by itself. This extra wake is kept only so the
                    // older physbench results stay comparable; the game won't need it.
                    if self.wake_on_dig {
                        let near: Vec<RigidBodyHandle> = self
                            .bodies
                            .iter()
                            .filter(|(_, h)| {
                                near_chunks(self.world.bodies[*h].translation(), &touched)
                            })
                            .map(|(_, h)| *h)
                            .collect();
                        for h in near {
                            self.world.wake_up(h, true);
                        }
                    }
                }
            }
        }
    }

    fn step(&mut self) {
        self.world.step();
    }

    fn wake_all(&mut self) {
        self.world.wake_up_all(true);
    }

    fn set_wake_on_dig(&mut self, on: bool) {
        self.wake_on_dig = on;
    }

    fn states(&mut self) -> Vec<BodyState> {
        self.bodies
            .iter()
            .map(|(id, h)| {
                let rb = &self.world.bodies[*h];
                let (t, v) = (rb.translation(), rb.linvel());
                BodyState {
                    id: *id,
                    x: t.x,
                    y: t.y,
                    angle: rb.rotation().angle(),
                    vx: v.x,
                    vy: v.y,
                    spin: rb.angvel(),
                    sleeping: rb.is_sleeping(),
                }
            })
            .collect()
    }
}

/// Is a point within any of these chunks (plus a 1 m margin)?
fn near_chunks(p: Vector, chunks: &HashSet<[i32; 2]>) -> bool {
    let size = CHUNK_VOXELS as f32 * BLOCK_M;
    chunks.iter().any(|[cx, cy]| {
        let (x0, y0) = (*cx as f32 * size, *cy as f32 * size);
        p.x > x0 - 1.0 && p.x < x0 + size + 1.0 && p.y > y0 - 1.0 && p.y < y0 + size + 1.0
    })
}
