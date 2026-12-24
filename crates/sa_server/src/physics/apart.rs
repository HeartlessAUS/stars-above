//! # Fast pieces step on their own (I-0161 run 2 S1 finish): far things never touch near things
//!
//! **What it's for.** A tick's physics step is split into substeps while a piece is fast enough to pass through
//! something (`physics/reach.rs`). Rapier steps its whole world at once, so that ONE count was shared by every body on
//! the planet: a block falling onto a cave floor far away made the harbour boat take 3 small steps instead of 2 that
//! tick. Its height came out 0.0004 px different, and a few thousand ticks later the boat, its crumbs and its water had
//! gone another way. (Found with the plough rule: four of the harbour's and raft's recordings passed or failed by how
//! fast debris under the seabed was falling at tick 43.) Now each group of pieces that can touch each other this tick
//! gets the substeps IT needs:
//!
//! ```text
//!   nobody needs substeps this tick ──► one step for everything, as always
//!   somebody does:
//!     1. GROUPS: pieces whose boxes (grown by how far they can go this tick) overlap are one group; a group needs the
//!        most substeps any of its pieces needs
//!     2. each group that needs more than 1:  a small Rapier world of its own, for this tick only
//!            its pieces (as they are now) + the terrain and player boxes in its reach
//!            ──► its own n substeps ──► where its pieces end up is kept
//!     3. everything else (the CALM pieces): one step in the big world, never knowing about the groups
//!     4. the groups' pieces are put where their own steps took them
//! ```
//!
//! WHY a small world for a tick, not one big world with a count per body: Rapier can't leave some of its bodies out of a
//! step without forgetting their contacts. Its own per-body setting (`additional_solver_iterations`) solves more finely
//! but still looks for contacts once a tick, and a crate in a falling ship's hold, or a stack of falling pieces, needs
//! the looking (review V-0010, M6).
//!
//! WHY the calm pieces stay in the big world: a resting pile or a floating boat keeps the pushes Rapier remembers from
//! last tick (its "warm start"). A group starts its tick without them. It is moving fast, so there is little to
//! remember; while it steps apart, its pieces also take the big world's step (their result there is thrown away), so
//! those memories are there again when it slows down.
//!
//! WHY nothing outside a group can be missed: a group's boxes are grown by the FASTEST member's travel (a piece knocked
//! away goes no faster than what hit it, give or take the bounce), and the grouping is repeated until no new piece is
//! reached. Everything here goes in piece-id order, so runs repeat exactly.
//!
//! Setting: `bodies.fast_step_apart` (on). Off: one count for the whole world, as before (`--loose-rules today`).
//! Numbers: [`PhysicsStats::groups_apart`], [`PhysicsStats::pieces_apart`]. Tests: the harbour test
//! `far_debris_never_changes_the_harbour` and this file's.
//!
//! A child of `physics.rs` (like `reach.rs`, whose boxes it uses); its hook there is one branch in `step_in`.

use super::reach::{PxBox, Reachable};
use super::{Physics, plough};
use rapier2d::prelude::*;
use sa_world::{BLOCK_PX, CHUNK_PX};
use std::collections::{BTreeMap, BTreeSet};

/// How close (px) two boxes count as touching when pieces are grouped. WHY 1: Rapier makes a contact up to 0.32 px
/// before two shapes touch, and a collider's outline is pulled in by 0.16 px. Not a setting: it is the engine's own
/// margin, rounded up.
const TOUCH_PX: f64 = 1.0;

/// Pieces that can touch each other this tick, and what they need.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct StepGroup {
    /// The substeps it needs (more than 1).
    pub n: u32,
    /// Its pieces, and the player boxes in its reach (ids, in order).
    pub pieces: Vec<u32>,
    pub players: Vec<u32>,
    /// Where each piece could get to this tick (world px, x as Rapier's strip has it): the terrain it needs.
    pub reach: Vec<PxBox>,
}

/// The per-tick lists of a `Physics` split between a group and everyone else, kept while the group steps.
struct Aside {
    world: PhysicsWorld,
    pieces: BTreeMap<u32, RigidBodyHandle>,
    players: BTreeMap<u32, RigidBodyHandle>,
    debts: BTreeMap<u32, plough::Debt>,
    float_plans: BTreeMap<u32, super::FloatPlan>,
    driven: BTreeSet<u32>,
    mass_stale: BTreeSet<u32>,
}

/// How one piece ended its group's step.
struct Ended {
    id: u32,
    pose: Pose,
    linvel: Vector,
    angvel: f32,
    asleep: bool,
    /// The forces of its last substep: the big world's step of it uses them too (see the file header).
    force: Vector,
    torque: f32,
}

impl Physics {
    /// Switch the rule on or off (`bodies.fast_step_apart`; `crumble.rs` sets it every tick).
    pub fn set_step_apart(&mut self, on: bool) {
        self.step_apart_on = on;
    }

    /// The tick's step when somebody needs substeps (see the file header). `step_in` has done everything that looks at
    /// all the pieces at once (top speed, drag and flight plans).
    pub(super) fn step_apart(&mut self, dt: f64, gravity_at: &dyn Fn(f64) -> f64) {
        let groups = self.step_groups(dt, gravity_at);
        let mut ended: Vec<Ended> = Vec::new();
        for g in &groups {
            let aside = self.enter_group(g);
            self.run_substeps(dt, g.n, gravity_at);
            ended.extend(self.leave_group(aside));
        }
        // The calm pieces: the groups' are still in the big world, but nothing here gives them a force of its own.
        let apart: BTreeMap<u32, RigidBodyHandle> = (ended.iter())
            .filter_map(|e| Some((e.id, self.pieces.remove(&e.id)?)))
            .collect();
        for e in &ended {
            if let Some(rb) = apart.get(&e.id).and_then(|h| self.world.bodies.get_mut(*h)) {
                rb.reset_forces(false);
                rb.reset_torques(false);
                rb.add_force(e.force, false);
                rb.add_torque(e.torque, false);
            }
        }
        self.run_substeps(dt, 1, gravity_at);
        self.pieces.extend(apart);
        for e in &ended {
            self.put_back(e);
        }
        self.stats.groups_apart = groups.len();
        self.stats.pieces_apart = ended.len();
    }

    /// Put a group's piece where its own steps took it. Awake if its group left it awake; a piece still asleep there
    /// was never moved.
    fn put_back(&mut self, e: &Ended) {
        let Some(rb) = (self.pieces.get(&e.id)).and_then(|h| self.world.bodies.get_mut(*h)) else {
            return;
        };
        rb.set_position(e.pose, false);
        rb.set_linvel(e.linvel, false);
        rb.set_angvel(e.angvel, false);
        if !e.asleep && rb.is_sleeping() {
            rb.wake_up(true);
        }
    }

    /// Give a group its own small Rapier world (its pieces, the player boxes and the terrain in its reach) and put it,
    /// with the group's share of the per-tick lists, in this `Physics`'s place, so every pass of the step (weights, drag,
    /// buoyancy, debts, gliding boxes, carried crates) works on the group exactly as it does on the big world. Returns
    /// what was there.
    fn enter_group(&mut self, g: &StepGroup) -> Aside {
        let mut world = PhysicsWorld::new();
        world.integration_parameters = self.world.integration_parameters;
        world.gravity = Vector::ZERO;
        world.set_thread_pool(self.world.thread_pool()); // the same single worker (`Physics::new`)
        for h in self.terrain_in(&g.reach) {
            if let Some(c) = self.world.colliders.get(h) {
                world.insert_collider(c.clone(), None); // cheap: the shape itself is shared
            }
        }
        let pieces = self.copy_bodies(&g.pieces, &self.pieces, &mut world);
        let players = self.copy_bodies(&g.players, &self.players, &mut world);
        let ids: BTreeSet<u32> = g.pieces.iter().copied().collect();
        Aside {
            world: std::mem::replace(&mut self.world, world),
            pieces: std::mem::replace(&mut self.pieces, pieces),
            players: std::mem::replace(&mut self.players, players),
            debts: take_group(&mut self.debts, &ids),
            float_plans: take_group(&mut self.float_plans, &ids),
            driven: take_ids(&mut self.driven, &ids),
            mass_stale: take_ids(&mut self.mass_stale, &ids),
        }
    }

    /// Put the big world back after a group's steps, and say how each of its pieces ended.
    fn leave_group(&mut self, aside: Aside) -> Vec<Ended> {
        let world = std::mem::replace(&mut self.world, aside.world);
        let pieces = std::mem::replace(&mut self.pieces, aside.pieces);
        self.players = aside.players;
        self.debts = aside.debts;
        self.float_plans = aside.float_plans;
        self.driven = aside.driven;
        self.mass_stale = aside.mass_stale;
        (pieces.iter())
            .filter_map(|(id, h)| {
                let rb = world.bodies.get(*h)?;
                Some(Ended {
                    id: *id,
                    pose: *rb.position(),
                    linvel: rb.linvel(),
                    angvel: rb.angvel(),
                    asleep: rb.is_sleeping(),
                    force: rb.user_force(),
                    torque: rb.user_torque(),
                })
            })
            .collect()
    }

    /// Copy these bodies (looked up in `from`) with their colliders into `world`, in id order.
    fn copy_bodies(
        &self,
        ids: &[u32],
        from: &BTreeMap<u32, RigidBodyHandle>,
        world: &mut PhysicsWorld,
    ) -> BTreeMap<u32, RigidBodyHandle> {
        let mut out = BTreeMap::new();
        for id in ids {
            let Some(rb) = from.get(id).and_then(|h| self.world.bodies.get(*h)) else {
                continue;
            };
            let h = world.insert_body(rb.clone());
            for c in rb.colliders() {
                if let Some(c) = self.world.colliders.get(*c) {
                    world.insert_collider(c.clone(), Some(h));
                }
            }
            // WHY: a copied body brings its mass along, and each collider added to it adds its own again.
            if let Some(copy) = world.bodies.get_mut(h) {
                copy.recompute_mass_properties_from_colliders(&world.colliders);
            }
            out.insert(*id, h);
        }
        out
    }

    /// The terrain colliders (the sky's and any ghost terrain included) under these boxes, in chunk order.
    fn terrain_in(&self, reach: &[PxBox]) -> Vec<ColliderHandle> {
        let mut chunks: BTreeSet<(i64, i64)> = BTreeSet::new();
        let chunk = CHUNK_PX as f64;
        for b in reach {
            let b = b.grown(BLOCK_PX as f64); // a block more: a contact is made just before two shapes touch
            for cy in (b.y0 / chunk).floor() as i64..=(b.y1 / chunk).floor() as i64 {
                for cx in (b.x0 / chunk).floor() as i64..=(b.x1 / chunk).floor() as i64 {
                    chunks.insert((cy, cx.rem_euclid(self.chunks_x())));
                }
            }
        }
        (chunks.into_iter())
            .filter_map(|(cy, cx)| self.chunk_collider(cx, cy))
            .chain(self.ghosts.iter().copied())
            .collect()
    }

    /// The groups that need more than one substep this tick (see the file header), by their lowest piece id.
    pub(super) fn step_groups(&self, dt: f64, gravity_at: &dyn Fn(f64) -> f64) -> Vec<StepGroup> {
        let bodies = self.reachables(dt, gravity_at);
        let needs: BTreeMap<u32, u32> = self.substep_needs(dt, gravity_at).into_iter().collect();
        let travels: BTreeMap<u32, f64> = self.movers(dt, gravity_at).into_iter().collect();
        let (pieces, players): (Vec<Reachable>, Vec<Reachable>) =
            bodies.into_iter().partition(|b| b.is_piece);
        let need: Vec<u32> = (pieces.iter())
            .map(|p| {
                needs
                    .get(&p.id)
                    .copied()
                    .unwrap_or(1)
                    .min(self.max_substeps)
            })
            .collect();
        let travel: Vec<f64> = (pieces.iter())
            .map(|p| travels.get(&p.id).copied().unwrap_or(0.0))
            .collect();
        groups_of(&pieces, &need, &travel)
            .into_iter()
            .map(|(n, members, grow)| {
                let reach: Vec<PxBox> = (members.iter())
                    .map(|&i| pieces[i].bbox.grown(TOUCH_PX + grow))
                    .collect();
                // WHY a player box joins every group that reaches it: nothing pushes it (it is moved, not simulated), so
                // it never carries a push from one group to another.
                let near = |p: &&Reachable| reach.iter().any(|b| p.bbox.overlaps_here(b));
                StepGroup {
                    n,
                    pieces: members.iter().map(|&i| pieces[i].id).collect(),
                    players: players.iter().filter(near).map(|p| p.id).collect(),
                    reach,
                }
            })
            .collect()
    }
}

/// Group boxes that overlap (`bodies` in id order; `need` = each one's substeps, `travel` = how far each could go), and
/// keep the groups needing more than 1: (substeps, members in id order, how much further than its own travel each
/// member's box was grown). A fast group's boxes grow by its fastest member's travel, which can reach new bodies, so it
/// repeats until nothing changes.
fn groups_of(bodies: &[Reachable], need: &[u32], travel: &[f64]) -> Vec<(u32, Vec<usize>, f64)> {
    let mut grow = vec![0.0; bodies.len()];
    loop {
        let root = joined(bodies, &grow);
        let mut most: BTreeMap<usize, (u32, f64)> = BTreeMap::new();
        for (i, r) in root.iter().enumerate() {
            let m = most.entry(*r).or_insert((1, 0.0));
            *m = (m.0.max(need[i]), m.1.max(travel[i]));
        }
        let next: Vec<f64> = (root.iter())
            .map(|r| if most[r].0 > 1 { most[r].1 } else { 0.0 })
            .collect();
        if next != grow {
            grow = next; // only ever more: groups join, none splits
            continue;
        }
        let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (i, r) in root.iter().enumerate() {
            members.entry(*r).or_default().push(i);
        }
        return (members.into_iter())
            .filter(|(r, _)| most[r].0 > 1)
            .map(|(r, m)| (most[&r].0, m, most[&r].1))
            .collect();
    }
}

/// For each body the lowest body it is joined to by overlapping boxes (each grown by [`TOUCH_PX`] + `grow`), directly
/// or through others. Sorted by left edge and swept, so far-apart bodies are never compared.
fn joined(bodies: &[Reachable], grow: &[f64]) -> Vec<usize> {
    let boxes: Vec<PxBox> = (bodies.iter().zip(grow))
        .map(|(b, g)| b.bbox.grown(TOUCH_PX + g))
        .collect();
    let mut order: Vec<usize> = (0..bodies.len()).collect();
    order.sort_by(|&a, &b| boxes[a].x0.total_cmp(&boxes[b].x0).then(a.cmp(&b)));
    let mut root: Vec<usize> = (0..bodies.len()).collect();
    fn top(root: &mut [usize], mut i: usize) -> usize {
        while root[i] != i {
            root[i] = root[root[i]];
            i = root[i];
        }
        i
    }
    let mut open: Vec<usize> = Vec::new(); // boxes the sweep line still crosses
    for &i in &order {
        open.retain(|&j| boxes[j].x1 >= boxes[i].x0);
        for &j in &open {
            if boxes[i].overlaps_here(&boxes[j]) {
                let (a, b) = (top(&mut root, i), top(&mut root, j));
                root[a.max(b)] = a.min(b);
            }
        }
        open.push(i);
    }
    (0..bodies.len()).map(|i| top(&mut root, i)).collect()
}

/// Move the entries of these ids out of `map`, leaving the rest in the returned map: `map` keeps the group's.
fn take_group<T>(map: &mut BTreeMap<u32, T>, ids: &BTreeSet<u32>) -> BTreeMap<u32, T> {
    let (mine, rest) = (std::mem::take(map).into_iter()).partition(|(id, _)| ids.contains(id));
    *map = mine;
    rest
}

/// [`take_group`] for a set of ids.
fn take_ids(set: &mut BTreeSet<u32>, ids: &BTreeSet<u32>) -> BTreeSet<u32> {
    let (mine, rest) = std::mem::take(set)
        .into_iter()
        .partition(|id| ids.contains(id));
    *set = mine;
    rest
}

#[cfg(test)]
mod tests;
