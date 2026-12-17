//! Avian adapter. Avian is a Bevy plugin, so physics runs inside a minimal Bevy app with no window (the same
//! way Avian's own tests do it). Each `step()` is one `app.update()` with exactly 1/60 s of time passing, and
//! Avian's fixed 60 Hz step runs once. The measured time therefore includes Bevy's own per-update cost, which
//! is real: it's what using Avian costs.

use crate::backend::{Backend, BodyState};
use crate::scene::{Action, BLOCK_M, CHUNK_VOXELS, Scene};
use avian2d::prelude::*;
use bevy::app::{TaskPoolOptions, TaskPoolPlugin};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// Our id for a body, stored on its entity.
#[derive(Component, Clone, Copy)]
struct BodyId(u32);

/// Counts Avian steps, to prove exactly one runs per update.
#[derive(Resource, Default)]
pub struct StepCount(pub u64);

pub struct AvianBackend {
    app: App,
    by_id: HashMap<u32, Entity>,
    chunks: HashMap<[i32; 2], (Entity, HashSet<[i32; 2]>)>,
    pushed: Vec<Entity>,
    wake_on_dig: bool,
}

impl AvianBackend {
    /// `threads`: Bevy's task pool size. NOTE: Bevy's pools are global, so only the first backend created in a
    /// process decides it; the runner starts a fresh process per thread count.
    pub fn new(threads: usize) -> AvianBackend {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins.set(TaskPoolPlugin {
                task_pool_options: TaskPoolOptions::with_num_threads(threads),
            }),
            TransformPlugin,
            PhysicsPlugins::default(),
            bevy::asset::AssetPlugin::default(),
        ))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / 60.0,
        )))
        .insert_resource(Time::<Fixed>::from_hz(60.0))
        .insert_resource(Gravity(Vec2::new(0.0, -9.81)))
        .init_resource::<StepCount>()
        .add_systems(FixedPostUpdate, |mut c: ResMut<StepCount>| c.0 += 1);
        app.finish();
        app.cleanup();
        AvianBackend {
            app,
            by_id: HashMap::new(),
            chunks: HashMap::new(),
            pushed: vec![],
            wake_on_dig: true,
        }
    }

    /// How many physics steps Avian has run.
    pub fn step_count(&self) -> u64 {
        self.app.world().resource::<StepCount>().0
    }

    fn spawn_chunk(&mut self, key: [i32; 2], voxels: HashSet<[i32; 2]>) {
        if voxels.is_empty() {
            return;
        }
        let mut list: Vec<IVec2> = voxels.iter().map(|v| IVec2::new(v[0], v[1])).collect();
        list.sort_by_key(|v| (v.x, v.y));
        let e = self
            .app
            .world_mut()
            .spawn((
                RigidBody::Static,
                Collider::voxels(Vec2::splat(BLOCK_M), &list),
                Transform::default(),
            ))
            .id();
        self.chunks.insert(key, (e, voxels));
    }
}

impl Backend for AvianBackend {
    fn name(&self) -> &'static str {
        "avian 0.8.0"
    }

    fn build(&mut self, scene: &Scene) {
        for (key, voxels) in Scene::terrain_chunks(&scene.terrain) {
            self.spawn_chunk(key, voxels.into_iter().collect());
        }
        let side = BLOCK_M; // Avian takes full side lengths (Rapier takes half-lengths)
        for b in &scene.bodies {
            let collider = if b.blocks.len() == 1 {
                Collider::rectangle(side, side)
            } else {
                Collider::compound(
                    b.blocks
                        .iter()
                        .map(|[ox, oy]| {
                            (
                                Position::from_xy(*ox, *oy),
                                Rotation::IDENTITY,
                                Collider::rectangle(side, side),
                            )
                        })
                        .collect(),
                )
            };
            let mut e = self.app.world_mut().spawn((
                RigidBody::Dynamic,
                collider,
                ColliderDensity(b.density),
                Transform::from_xyz(b.x, b.y, 0.0).with_rotation(Quat::from_rotation_z(b.angle)),
                LinearVelocity(Vec2::new(b.vx, b.vy)),
                BodyId(b.id),
            ));
            if b.ccd {
                e.insert(SweptCcd::default());
            }
            let id = e.id();
            self.by_id.insert(b.id, id);
        }
        // Run once so Avian finishes setting the new bodies up, without advancing time.
        self.app
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        self.app.update();
        self.app
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
                1.0 / 60.0,
            )));
    }

    fn apply(&mut self, actions: &[Action]) {
        for e in self.pushed.drain(..) {
            if let Ok(mut em) = self.app.world_mut().get_entity_mut(e) {
                em.insert((ConstantForce(Vec2::ZERO), ConstantTorque(0.0)));
            }
        }
        for a in actions {
            match a {
                Action::Force { id, fx, fy, torque } => {
                    let e = self.by_id[id];
                    let mut em = self.app.world_mut().entity_mut(e);
                    em.insert((ConstantForce(Vec2::new(*fx, *fy)), ConstantTorque(*torque)));
                    em.remove::<Sleeping>();
                    self.pushed.push(e);
                }
                Action::Explode {
                    x,
                    y,
                    radius,
                    strength,
                } => {
                    let world = self.app.world_mut();
                    let mut q = world.query::<(Entity, &Position, &mut LinearVelocity)>();
                    let mut hit = Vec::new();
                    for (e, p, mut v) in q.iter_mut(world) {
                        let d = Vec2::new(p.x - x, p.y - y);
                        let dist = d.length();
                        if dist < *radius {
                            let dir = if dist > 1e-3 { d / dist } else { Vec2::Y };
                            // Same as Rapier's impulse of (strength × mass): a change in velocity of `strength`.
                            v.0 += dir * strength * (1.0 - dist / radius);
                            hit.push(e);
                        }
                    }
                    for e in hit {
                        world.entity_mut(e).remove::<Sleeping>();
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
                        let (e, set) = self.chunks.remove(key).unwrap();
                        self.app.world_mut().despawn(e);
                        self.spawn_chunk(*key, set);
                    }
                    // The same rule as the Rapier adapter: wake bodies within the edited chunks + 1 m.
                    // (Removing the `Sleeping` marker wakes a body and its island, per Avian's docs.)
                    if self.wake_on_dig {
                        let size = CHUNK_VOXELS as f32 * BLOCK_M;
                        let world = self.app.world_mut();
                        let mut q = world.query_filtered::<(Entity, &Position), With<Sleeping>>();
                        let near: Vec<Entity> = q
                            .iter(world)
                            .filter(|(_, p)| {
                                touched.iter().any(|[cx, cy]| {
                                    let (x0, y0) = (*cx as f32 * size, *cy as f32 * size);
                                    p.x > x0 - 1.0
                                        && p.x < x0 + size + 1.0
                                        && p.y > y0 - 1.0
                                        && p.y < y0 + size + 1.0
                                })
                            })
                            .map(|(e, _)| e)
                            .collect();
                        for e in near {
                            world.entity_mut(e).remove::<Sleeping>();
                        }
                    }
                }
            }
        }
    }

    fn step(&mut self) {
        self.app.update();
    }

    fn wake_all(&mut self) {
        let world = self.app.world_mut();
        let mut q = world.query_filtered::<Entity, With<Sleeping>>();
        let all: Vec<Entity> = q.iter(world).collect();
        for e in all {
            world.entity_mut(e).remove::<Sleeping>();
        }
    }

    fn set_wake_on_dig(&mut self, on: bool) {
        self.wake_on_dig = on;
    }

    fn states(&mut self) -> Vec<BodyState> {
        let world = self.app.world_mut();
        let mut q = world.query::<(
            &BodyId,
            &Position,
            &Rotation,
            &LinearVelocity,
            &AngularVelocity,
            Has<Sleeping>,
        )>();
        let mut out: Vec<BodyState> = q
            .iter(world)
            .map(|(id, p, r, v, w, sleeping)| BodyState {
                id: id.0,
                x: p.x,
                y: p.y,
                angle: r.as_radians(),
                vx: v.x,
                vy: v.y,
                spin: w.0,
                sleeping,
            })
            .collect();
        out.sort_by_key(|s| s.id);
        out
    }
}
