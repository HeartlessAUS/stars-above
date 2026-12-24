//! # Physics: the Rapier world behind falling pieces (M4 slice 2)
//!
//! **What it's for.** When an island of blocks loses its support it becomes a **piece** (see `crumble.rs`): a rigid
//! body that falls, tumbles and lands. Rapier (plain Rust, no engine; chosen by the physics bench, D-0016/D-0020)
//! does the falling. This file is the only one that talks to Rapier; everything else speaks world pixels.
//!
//! **Units, in one place.** Rapier works in metres with y pointing UP; the game works in world pixels with y
//! pointing DOWN. A block (8 px) is 0.5 m, so [`PX_PER_M`] = 16, as in the physics bench. A piece's
//! [`crate::piece::Pose`] angle turns clockwise on screen; Rapier's angle turns anticlockwise with y up: the same turn,
//! so one is minus the other.
//!
//! **What's in the Rapier world** (decision D-0020, from the collider bench):
//! - **Terrain:** one parry `Voxels` shape per 64 × 64 px chunk (8 × 8 blocks), LINKED to its neighbours so sliding
//!   pieces don't catch on chunk borders, and edited in place (`set_voxel`) as blocks change. A block is solid for
//!   physics when its rock + sand/gravel/crumb pixels reach the support rule's `hold_px` (32 of 64), so pieces rest on
//!   sand, as A-0015 says things do. Water and air are not solid. Built once at load (~45 ms for the planet).
//! - **Pieces:** a dynamic body each, its collider a few merged rectangles of its blocks with the OUTLINE pulled in by
//!   1 cm, so a piece exactly as wide as a hole drops into it instead of resting on its corners.
//! - **Players:** a kinematic box each, moved to where the player is every tick: pieces stop on players (no damage
//!   yet). Players themselves are moved by `player.rs`, not by Rapier.
//! - Rapier wakes resting pieces by itself when the terrain under them changes (measured in the bench), so there is
//!   no wake code here.
//!
//! **The wrap seam (the "seam window", D-0020).** The planet wraps round; Rapier's world doesn't. So Rapier's x runs
//! from a movable **seam** (a chunk column) once round the planet. Chunk columns left of the seam sit one planet width
//! to the right. Whenever a piece or a player comes within `margin` of the seam, the seam is moved into the middle of
//! the biggest empty stretch of planet; everything between the old and the new seam (terrain colliders, pieces,
//! player boxes) moves by exactly one planet width, together, so nothing notices. Only if no empty stretch exists
//! does it give up (counted and logged; ghost terrain, the bench's fallback, isn't built yet).
//!
//! **Repeatable.** Rapier gives the same result for the same inputs in the same order, so: one worker thread, and
//! chunks, pieces and players are always added and walked in a fixed (sorted) order.

use crate::piece::{Bitmap, ColliderRect, Pose as PiecePose};
use rapier2d::parry::shape::Voxels;
use rapier2d::prelude::*;
use sa_world::{
    BLOCK_PX, BLOCKS_PER_CHUNK, Behaviour, CHUNK, CHUNK_PX, Material, MaterialTable, World,
    WorldSize,
};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

// A piece's body in a save, copied exactly (M6): `physics/snapshot.rs`.
mod snapshot;
// Pushing and turning a piece's body: a ship's thruster and tilt (M5): `physics/forces.rs`.
mod forces;
pub use forces::Drive;
// Spike 1 M1 (B1): stored angular momentum and the ring push, what makes pieces orbit: `physics/ring.rs`.
mod ring;
pub use ring::{DragGroups, RingRule};
// Spike 1 M1 run 2 (outside review PH-04): substeps only from pieces that can hit something: `physics/reach.rs`.
mod reach;
// I-0161 run 2 S1 finish: each group of fast pieces takes its own substeps, so far things never touch near things:
// `physics/apart.rs`.
mod apart;
// fix-crate-jam: a crate in a ship's hold is carried back with its hull when Rapier's CCD holds the hull back:
// `physics/cargo.rs`.
mod cargo;
// Spike 1 bridge K6 (G-0025): the sky's terrain blocks and colliders, sparse, beside the planet's: `physics/sky.rs`.
mod sky;
// Spike 1 M3 (B1, B2; outside review PH-02): player boxes that glide every substep, never pin what they stand on,
// and weigh on it instead: `physics/players.rs`.
mod players;
pub use players::{PLAYER_MASS_KG, PlayerBox};
// Spike 1 M3 (C1; outside review GP-06): a mixed piece's mass, centre and inertia from its pixels, material by
// material: `physics/mass.rs`.
mod mass;
pub use mass::pixel_mass;
// Spike 1 M3 (C3): buoyancy and water drag in the force pass, from the server's per-piece plans: `physics/float.rs`.
mod float;
pub use float::FloatPlan;
pub(crate) use float::PointForce; // fix run 17: room water's push on a body and the ship (`floating/room_space.rs`)
// I-0161 run 2 S1 (plan G-0058, "grains give way"): soft blocks switched off ahead of fast bodies and above every
// awake body, and the momentum met grains cost, paid next step: `physics/plough.rs`.
mod plough;
pub use plough::{Debt, PloughBody, PloughRule, PloughStats, Ploughing, is_loose_grain};
// I-0161 run 2 S2 (plan G-0058, "knock it loose"): two bodies meeting fast bounce off each other by a set share; the
// ground never bounces, and calm bodies never do: `physics/bounce.rs`.
mod bounce;
pub use bounce::BounceRule;

/// World pixels per metre: a block (8 px) is 0.5 m, as in the physics bench.
pub const PX_PER_M: f64 = 16.0;
/// A block's side in metres.
const BLOCK_M: f32 = 0.5;
/// How far a piece's collider outline is pulled in on each side (m): 1 cm = 0.16 px (D-0020).
const INSET_M: f32 = 0.01;

/// How far (px) a player's box may move in one tick and still be swept there; further, it jumps (see
/// [`Physics::set_players`]). Nobody walks or falls 32 px in a tick (the default top falling speed is about 8). Not a
/// setting.
const TELEPORT_PX: f64 = 32.0;

/// Work and timing numbers (F5 Crumble tab, harness reports).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PhysicsStats {
    /// How long building the terrain colliders took at load (ms).
    pub build_ms: f64,
    /// Terrain colliders (chunks holding at least one solid block).
    pub chunk_colliders: usize,
    /// How long the last physics step took (µs).
    pub step_us: u64,
    /// Blocks switched on or off in the terrain colliders since the start.
    pub terrain_edits: u64,
    /// Times the seam window moved, and times it found no empty stretch to move to.
    pub seam_moves: u64,
    pub seam_fallbacks: u64,
    /// Blocks switched off in the terrain because a piece covers them (see `Physics::carve`).
    pub carved: usize,
    /// Chunk columns copied as ghost terrain right now (0 normally; 4 while every chunk border crosses a body).
    pub ghost_columns: usize,
    /// Substeps the last tick's physics step was split into (1 normally; more while pieces fall fast, review V-0010
    /// M6).
    pub substeps: u32,
    /// Times the whole terrain was built (1 at load; again only when the hold line or the materials change, review
    /// V-0010 L4).
    pub terrain_builds: u64,
    /// fix-crate-jam: times a crate was carried back with its ship because Rapier's continuous collision held the
    /// ship back (`physics/cargo.rs`). Counts hard landings; 0 in ordinary flight.
    pub crates_carried: u64,
    /// I-0161 run 2 S1: the plough pass (blocks switched off ahead of fast bodies and on top of bodies, momentum paid
    /// for met grains; `physics/plough.rs`).
    pub plough: plough::PloughStats,
    /// I-0161 run 2 S1 finish: groups of fast pieces that stepped on their own this tick, and the pieces in them (0 in
    /// a tick nobody needs substeps; `physics/apart.rs`).
    pub groups_apart: usize,
    pub pieces_apart: usize,
    /// I-0161 run 2 S2: pairs of pieces given the bounce because they were closing fast, added up over every substep
    /// since the start (0 while everything is calm; `physics/bounce.rs`).
    pub fast_pairs: u64,
}

/// The Rapier world: terrain, pieces and player boxes (see the file header).
pub struct Physics {
    world: PhysicsWorld,
    size: WorldSize,
    /// Is each block solid for physics? (Index by × width in blocks + bx.) Exactly what the voxels hold.
    solid: Vec<bool>,
    /// Each chunk's terrain collider (index cy × chunks_x + cx); None = no solid block in it.
    chunks: Vec<Option<ColliderHandle>>,
    /// Spike 1 bridge K6: the sky's blocks and colliders (sparse; empty while the sky holds nothing solid).
    sky: sky::SkyTerrain,
    /// For every pixel byte: does it count towards a solid block (rock, sand, gravel, crumbs)?
    counts: [bool; 256],
    /// I-0161 run 2 S1: for every pixel byte, is it a LOOSE GRAIN (sand, gravel, a crumb, held generated sand)? See
    /// `physics/plough.rs` `grain_table`. Counting pixels that aren't grains are FIRM.
    grains: [bool; 256],
    /// I-0161 run 2 S1: is each planet block SOFT, solid for physics only because of loose grains (its counting pixels
    /// reach the hold line, its firm pixels alone don't)? Same index as `solid`; filled whenever a block is counted.
    /// WHY a cache: the look-ahead asks about up to ~60 blocks per fast body per tick (`physics/plough.rs`).
    soft: Vec<bool>,
    /// I-0161 run 2 S1: soft blocks switched OFF for physics because a fast body is ploughing into them or they rest
    /// on a body's top (the pin rule); wrapped block coordinates. Kept apart from `carved` (`physics/plough.rs`).
    ploughed: BTreeSet<(i64, i64)>,
    /// I-0161 run 2 S1: momentum each body owes for the grains it met last tick, paid at the start of the next step
    /// (`physics/plough.rs`).
    debts: BTreeMap<u32, plough::Debt>,
    /// The support rule's hold line: a block is solid with at least this many counting pixels.
    hold_px: u32,
    /// The chunk column Rapier's x starts at (the seam window).
    seam_col: i64,
    /// Blocks switched OFF in the terrain colliders whatever their pixels say (wrapped block coordinates), because a
    /// piece covers them (review V-0010, H2). See [`Physics::carve`].
    carved: BTreeSet<(i64, i64)>,
    /// Ghost terrain (the seam window's last fallback, see [`Physics::keep_seam_clear`]): its colliders, the chunk
    /// columns it copies, and whether a block in one of them changed since it was built.
    ghosts: Vec<ColliderHandle>,
    ghost_cols: Vec<i64>,
    ghosts_dirty: bool,
    pieces: BTreeMap<u32, RigidBodyHandle>,
    /// Each piece's thinner side (px): how far it may move in one substep is half the thinnest (see `step`).
    thin_px: BTreeMap<u32, f64>,
    /// The most substeps one tick may be split into (1 = never split; the F5 setting `piece_substeps`).
    max_substeps: u32,
    /// Player boxes, by player id.
    players: BTreeMap<u32, RigidBodyHandle>,
    /// Spike 1 M0 (B): pieces a ship drove this tick ([`Physics::drive_piece`]): the force pass keeps their push; every
    /// other piece's forces are cleared. Emptied by every step.
    driven: BTreeSet<u32>,
    /// Spike 1 M0 (B): pieces whose collider changed since the last step (new, reshaped): their mass is worked out
    /// again before gravity is applied, exactly as Rapier would at the start of the step.
    mass_stale: BTreeSet<u32>,
    /// Spike 1 M1 (B1): every piece's stored angular momentum, and the ring rule (None = orbit maths off). See
    /// `physics/ring.rs`.
    ring: ring::RingPass,
    /// Spike 1 M1 run 2 (PH-04): true = only pieces that can reach something this tick set the substep count
    /// (`physics/reach.rs`, the default); false = the fastest piece anywhere (Spike 0).
    substeps_by_reach: bool,
    /// I-0161 run 2 S1 finish: true (the default) = each group of pieces that can touch each other gets the substeps it
    /// needs, in a small world of its own (`physics/apart.rs`); false = one count for everything.
    step_apart_on: bool,
    /// fix-crate-jam: true (the default) = a ship that Rapier's CCD holds back carries the crates in its hold back
    /// with it (`physics/cargo.rs`); false only in tests (the mutation check).
    carry_cargo: bool,
    /// Spike 1 M3 (B1, B2): each player box's target for the coming step (`physics/players.rs`); empty when the
    /// Spike 0 way (`set_players`) told the boxes.
    box_plans: players::BoxPlans,
    /// Spike 1 M3 (C3): this tick's buoyancy and water drag per floating piece (`physics/float.rs`); emptied by every
    /// step.
    float_plans: BTreeMap<u32, float::FloatPlan>,
    /// I-0161 run 2 S2: how two bodies meeting fast bounce off each other (`physics/bounce.rs`; 0 = dead, as before).
    bounce: bounce::BounceRule,
    /// I-0161 run 2 S3: what the capped water drag took from each fast body this tick (an impulse, kg·px/s, y DOWN);
    /// it counts towards the price of the water that body meets (`meet.rs`). Emptied when a step begins.
    drag_taken: BTreeMap<u32, (f64, f64)>,
    pub stats: PhysicsStats,
}

impl Physics {
    /// Build the Rapier world for `world`: every chunk's terrain collider, linked to its neighbours. No pieces or
    /// players yet.
    pub fn new(world: &World, table: &MaterialTable, hold_px: u32) -> Physics {
        let started = Instant::now();
        let mut rapier = PhysicsWorld::new();
        rapier.integration_parameters.dt = 1.0 / 60.0;
        // One worker thread: the same answer every run (see the file header).
        let _ = rapier.configure_thread_pool(1);
        let size = world.size();
        let n_chunks = (size.chunks_x * size.chunks_y) as usize;
        let mut p = Physics {
            world: rapier,
            size,
            solid: vec![false; (size.width_blocks() * size.height_blocks()) as usize],
            chunks: vec![None; n_chunks],
            sky: sky::SkyTerrain::default(),
            counts: counting_pixels(table),
            grains: plough::grain_table(table),
            soft: vec![false; (size.width_blocks() * size.height_blocks()) as usize],
            ploughed: BTreeSet::new(),
            debts: BTreeMap::new(),
            drag_taken: BTreeMap::new(),
            hold_px,
            seam_col: 0,
            carved: BTreeSet::new(),
            ghosts: Vec::new(),
            ghost_cols: Vec::new(),
            ghosts_dirty: false,
            pieces: BTreeMap::new(),
            thin_px: BTreeMap::new(),
            max_substeps: 1,
            players: BTreeMap::new(),
            driven: BTreeSet::new(),
            mass_stale: BTreeSet::new(),
            ring: ring::RingPass::default(),
            substeps_by_reach: true,
            step_apart_on: true,
            carry_cargo: true,
            box_plans: players::BoxPlans::new(),
            float_plans: BTreeMap::new(),
            bounce: bounce::BounceRule::default(),
            stats: PhysicsStats::default(),
        };
        p.build_terrain(world);
        p.stats.build_ms = started.elapsed().as_secs_f64() * 1000.0;
        p
    }

    // ---- Units ----

    /// The planet's width in metres.
    fn width_m(&self) -> f32 {
        (self.size.width_px() as f64 / PX_PER_M) as f32
    }

    /// Where the seam is, in world pixels.
    fn seam_px(&self) -> f64 {
        (self.seam_col * CHUNK_PX) as f64
    }

    /// A world pixel position → Rapier metres, x inside the seam window.
    fn to_rapier(&self, x: f64, y: f64) -> Vector {
        let (s, w) = (self.seam_px(), self.size.width_px() as f64);
        let wx = s + (x - s).rem_euclid(w);
        Vector::new((wx / PX_PER_M) as f32, (-y / PX_PER_M) as f32)
    }

    /// Rapier metres → a world pixel position (x wrapped into the strip).
    fn to_world(&self, v: Vector) -> (f64, f64) {
        let w = self.size.width_px() as f64;
        (
            (v.x as f64 * PX_PER_M).rem_euclid(w),
            -(v.y as f64) * PX_PER_M,
        )
    }

    /// The voxel key of block (bx, by): x as it is, y flipped (block row `by` covers −(by+1)..−by blocks of y).
    fn key(bx: i64, by: i64) -> IVector {
        IVector::new(bx as i32, (-by - 1) as i32)
    }

    /// Where chunk column `cx`'s terrain collider sits: one planet width to the right if it's left of the seam.
    fn chunk_shift(&self, cx: i64) -> Vector {
        if cx < self.seam_col {
            Vector::new(self.width_m(), 0.0)
        } else {
            Vector::ZERO
        }
    }

    // ---- Terrain ----

    fn chunks_x(&self) -> i64 {
        self.size.chunks_x as i64
    }

    fn block_index(&self, bx: i64, by: i64) -> usize {
        (by * self.size.width_blocks() + bx.rem_euclid(self.size.width_blocks())) as usize
    }

    /// Count block (bx, by) of `world`: is it solid for physics? A carved block never is (see [`Physics::carve`]), nor
    /// is a ploughed one (I-0161 run 2 S1, `physics/plough.rs`).
    fn count_solid(&self, world: &World, bx: i64, by: i64) -> bool {
        let key = (bx.rem_euclid(self.size.width_blocks()), by);
        if self.carved.contains(&key) || self.ploughed.contains(&key) {
            return false;
        }
        self.count_pixels(world, bx, by).0 >= self.hold_px
    }

    /// Block (bx, by)'s counting pixels and, of those, its FIRM ones (counting pixels that aren't loose grains;
    /// I-0161 run 2 S1). One pass, whatever is carved or ploughed.
    fn count_pixels(&self, world: &World, bx: i64, by: i64) -> (u32, u32) {
        let (cx, cy) = (
            bx.div_euclid(BLOCKS_PER_CHUNK).rem_euclid(self.chunks_x()),
            by.div_euclid(BLOCKS_PER_CHUNK),
        );
        let cells = world.chunk_cells(cx, cy);
        if cells.is_empty() {
            return (0, 0);
        }
        let (lx, ly) = (
            (bx.rem_euclid(BLOCKS_PER_CHUNK) * BLOCK_PX) as usize,
            (by.rem_euclid(BLOCKS_PER_CHUNK) * BLOCK_PX) as usize,
        );
        let (mut n, mut firm) = (0u32, 0u32);
        for dy in 0..BLOCK_PX as usize {
            let row = (ly + dy) * CHUNK + lx;
            for &c in &cells[row..row + BLOCK_PX as usize] {
                let counts = self.counts[c as usize];
                n += counts as u32;
                firm += (counts && !self.grains[c as usize]) as u32;
            }
        }
        (n, firm)
    }

    /// Count block (bx, by) of `world` as [`Physics::count_solid`] does, and note whether it is SOFT (I-0161 run 2
    /// S1: its counting pixels reach the hold line but its firm pixels alone don't). Sky blocks are never soft (not
    /// cached: nothing ploughs the sky yet).
    fn count_and_note_soft(&mut self, world: &World, bx: i64, by: i64) -> bool {
        let (n, firm) = self.count_pixels(world, bx, by);
        if by >= 0 && by < self.size.height_blocks() {
            let i = self.block_index(bx, by);
            self.soft[i] = n >= self.hold_px && firm < self.hold_px;
        }
        let key = (bx.rem_euclid(self.size.width_blocks()), by);
        if self.carved.contains(&key) || self.ploughed.contains(&key) {
            return false;
        }
        n >= self.hold_px
    }

    /// The voxel keys of chunk (cx, cy)'s solid blocks.
    fn chunk_keys(&self, cx: i64, cy: i64) -> Vec<IVector> {
        let mut keys = Vec::new();
        for ly in 0..BLOCKS_PER_CHUNK {
            for lx in 0..BLOCKS_PER_CHUNK {
                let (bx, by) = (cx * BLOCKS_PER_CHUNK + lx, cy * BLOCKS_PER_CHUNK + ly);
                if self.solid_at(bx, by) {
                    keys.push(Self::key(bx, by));
                }
            }
        }
        keys
    }

    /// Count every block and build every chunk's collider, linked to its neighbours (see `link`).
    fn build_terrain(&mut self, world: &World) {
        self.stats.terrain_builds += 1;
        let (cxs, cys) = (self.chunks_x(), self.size.chunks_y as i64);
        for by in 0..self.size.height_blocks() {
            for bx in 0..self.size.width_blocks() {
                let i = self.block_index(bx, by);
                self.solid[i] = self.count_and_note_soft(world, bx, by);
            }
        }
        let mut shapes: BTreeMap<(i64, i64), Voxels> = BTreeMap::new();
        for cy in 0..cys {
            for cx in 0..cxs {
                let keys = self.chunk_keys(cx, cy);
                if !keys.is_empty() {
                    shapes.insert((cx, cy), Voxels::new(Vector::splat(BLOCK_M), &keys));
                }
            }
        }
        self.count_sky(world, &mut shapes); // Spike 1 bridge K6: the sky's chunks too (none while it's untouched)
        // Link each chunk with the one to its right (round the seam) and the one below.
        let keys: Vec<(i64, i64)> = shapes.keys().copied().collect();
        for (cx, cy) in keys {
            for (nx, ny) in [((cx + 1).rem_euclid(cxs), cy), (cx, cy + 1)] {
                if (nx, ny) == (cx, cy) {
                    continue;
                }
                let Some(mut other) = shapes.remove(&(nx, ny)) else {
                    continue;
                };
                let shift = self.key_shift(cx, nx);
                if let Some(me) = shapes.get_mut(&(cx, cy)) {
                    me.combine_voxel_states(&mut other, shift);
                }
                shapes.insert((nx, ny), other);
            }
        }
        for ((cx, cy), shape) in shapes {
            let c = ColliderBuilder::new(SharedShape::new(shape))
                .translation(self.chunk_shift(cx))
                .build();
            let h = self.world.insert_collider(c, None);
            self.set_chunk_collider(cx, cy, Some(h));
        }
        self.stats.chunk_colliders =
            self.chunks.iter().filter(|c| c.is_some()).count() + self.sky_colliders();
    }

    /// How to turn chunk column `other`'s voxel keys into chunk column `me`'s (keys are world blocks, so only
    /// neighbours across the wrap seam differ, by the planet's width in blocks).
    fn key_shift(&self, me: i64, other: i64) -> IVector {
        let (cxs, wb) = (self.chunks_x(), self.size.width_blocks() as i32);
        if me == cxs - 1 && other == 0 {
            IVector::new(wb, 0)
        } else if me == 0 && other == cxs - 1 {
            IVector::new(-wb, 0)
        } else {
            IVector::ZERO
        }
    }

    /// Bring the terrain colliders up to date with the world in these chunks (count their blocks again; switch any
    /// that changed on or off). A block that would switch ON while `covered(bx, by)` says a piece covers it is carved
    /// instead ([`Physics::carve`]) and comes back when the piece has gone. Returns how many blocks changed.
    ///
    /// WHY (review V-0010, M8): a solid block must never appear around a piece. Sand settling into the block a small
    /// piece sat in made the block solid with the piece INSIDE it, and the piece then fell through the solid ground
    /// below and out of the world (with the lowest hold line, where one grain makes a block solid, 5 of 143 did).
    pub fn sync_chunks(
        &mut self,
        world: &World,
        chunks: impl IntoIterator<Item = (i64, i64)>,
        covered: impl Fn(i64, i64) -> bool,
    ) -> usize {
        let mut changed = 0;
        // Spike 1 bridge K6: the sky's changed chunks are found here (the callers' lists cover the planet only).
        let sky = self.sky_changed(world);
        for (cx, cy) in chunks.into_iter().chain(sky) {
            for ly in 0..BLOCKS_PER_CHUNK {
                for lx in 0..BLOCKS_PER_CHUNK {
                    let (bx, by) = (cx * BLOCKS_PER_CHUNK + lx, cy * BLOCKS_PER_CHUNK + ly);
                    let now = self.count_and_note_soft(world, bx, by);
                    if now == self.solid_at(bx, by) {
                        continue;
                    }
                    if now && covered(bx, by) {
                        self.carved
                            .insert((bx.rem_euclid(self.size.width_blocks()), by));
                        continue;
                    }
                    self.set_block(bx, by, now);
                    changed += 1;
                }
            }
        }
        self.stats.carved = self.carved.len();
        self.stats.terrain_edits += changed as u64;
        changed
    }

    /// Switch block (bx, by) on or off in the terrain colliders, and tell the neighbouring chunk when the block is on
    /// a chunk border (so it isn't left thinking that face is inside ground). An emptied chunk loses its collider; a
    /// chunk that gets its first solid block gets a new one, linked to its neighbours. (The terrain collider lookup,
    /// sky included, is in `physics/sky.rs`.)
    fn set_block(&mut self, bx: i64, by: i64, on: bool) {
        self.set_solid(bx, by, on);
        let (cx, cy) = (
            bx.div_euclid(BLOCKS_PER_CHUNK).rem_euclid(self.chunks_x()),
            by.div_euclid(BLOCKS_PER_CHUNK),
        );
        if self.ghost_cols.contains(&cx) {
            self.ghosts_dirty = true; // ghost terrain copies this column: rebuilt on the next seam check
        }
        let bx = bx.rem_euclid(self.size.width_blocks());
        let Some(h) = self.chunk_collider(cx, cy) else {
            if on {
                self.create_chunk(cx, cy);
            }
            return;
        };
        let key = Self::key(bx, by);
        if let Some(v) = self.world.colliders.get_mut(h).and_then(voxels_of) {
            v.set_voxel(key, on);
        }
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (nbx, nby) = (bx + dx, by + dy);
            let (ncx, ncy) = (
                nbx.div_euclid(BLOCKS_PER_CHUNK).rem_euclid(self.chunks_x()),
                nby.div_euclid(BLOCKS_PER_CHUNK),
            );
            if (ncx, ncy) == (cx, cy) {
                continue;
            }
            let Some(hn) = self.chunk_collider(ncx, ncy) else {
                continue;
            };
            let shift = self.key_shift(cx, ncx);
            if let (Some(c1), Some(c2)) = self.world.colliders.get_pair_mut(h, hn)
                && let (Some(v1), Some(v2)) = (voxels_of(c1), voxels_of(c2))
            {
                v1.propagate_voxel_change(v2, key, shift);
            }
        }
        if !on && self.chunk_keys(cx, cy).is_empty() {
            // An empty Voxels shape has no sensible bounding box: remove the collider instead.
            self.world.remove_collider(h);
            self.set_chunk_collider(cx, cy, None);
            self.stats.chunk_colliders -= 1;
        }
    }

    /// Give chunk (cx, cy) a collider (it just got its first solid block), linked to its four neighbours.
    fn create_chunk(&mut self, cx: i64, cy: i64) {
        let keys = self.chunk_keys(cx, cy);
        if keys.is_empty() {
            return;
        }
        let mut shape = Voxels::new(Vector::splat(BLOCK_M), &keys);
        let cxs = self.chunks_x();
        for (nx, ny) in [
            ((cx + 1).rem_euclid(cxs), cy),
            ((cx - 1).rem_euclid(cxs), cy),
            (cx, cy + 1),
            (cx, cy - 1),
        ] {
            if (nx, ny) == (cx, cy) {
                continue;
            }
            let shift = self.key_shift(cx, nx);
            if let Some(hn) = self.chunk_collider(nx, ny)
                && let Some(other) = self.world.colliders.get_mut(hn).and_then(voxels_of)
            {
                shape.combine_voxel_states(other, shift);
            }
        }
        let c = ColliderBuilder::new(SharedShape::new(shape))
            .translation(self.chunk_shift(cx))
            .build();
        let h = self.world.insert_collider(c, None);
        self.set_chunk_collider(cx, cy, Some(h));
        self.stats.chunk_colliders += 1;
    }

    /// Is block (bx, by) solid for physics right now? (What the terrain colliders hold, the sky's included.)
    pub fn is_solid_block(&self, bx: i64, by: i64) -> bool {
        by < self.size.height_blocks() && self.solid_at(bx, by)
    }

    /// Switch these blocks OFF in the terrain colliders, whatever their pixels say, until [`Physics::release_carved`]
    /// finds nothing covering them any more. Called when a piece breaks off, for every block its pixels came from.
    ///
    /// WHY (review V-0010, H2): a block is solid for physics when rock + sand + crumbs reach `hold_px`. When a block's
    /// rock breaks off, the sand left in it can still reach the line (32 stone + 32 fixed sand), so the block stayed
    /// solid with the new piece INSIDE it. Rapier then pushed the piece out through the bottom: it fell through two
    /// blocks of sand, or out of the world. Carving keeps the hole the piece left open for as long as it's there.
    pub fn carve(&mut self, blocks: impl IntoIterator<Item = (i64, i64)>) {
        for (bx, by) in blocks {
            if by >= self.size.height_blocks() {
                continue; // below the world (the sky counts: Spike 1 bridge K6)
            }
            self.carved
                .insert((bx.rem_euclid(self.size.width_blocks()), by));
            if self.is_solid_block(bx, by) {
                self.set_block(bx, by, false);
                self.stats.terrain_edits += 1;
            }
        }
        self.stats.carved = self.carved.len();
    }

    /// Give carved blocks back to the terrain once `covered(bx, by)` says no piece covers them any more: they're
    /// counted from their pixels again (and switched on if they still hold enough). Returns how many were released.
    pub fn release_carved(&mut self, world: &World, covered: impl Fn(i64, i64) -> bool) -> usize {
        let free: Vec<(i64, i64)> = self
            .carved
            .iter()
            .copied()
            .filter(|&(bx, by)| !covered(bx, by))
            .collect();
        for &(bx, by) in &free {
            self.carved.remove(&(bx, by));
            if self.count_solid(world, bx, by) {
                self.set_block(bx, by, true);
                self.stats.terrain_edits += 1;
            }
        }
        self.stats.carved = self.carved.len();
        free.len()
    }

    /// The hold line changed (F5): count every block again and rebuild every terrain collider.
    pub fn rebuild_terrain(&mut self, world: &World, hold_px: u32) {
        let sky = self.take_sky_colliders(); // Spike 1 bridge K6
        for h in self.chunks.iter_mut().filter_map(Option::take).chain(sky) {
            self.world.remove_collider(h);
        }
        self.hold_px = hold_px;
        self.build_terrain(world);
    }

    // ---- Pieces ----

    /// Add piece `id`: its collider from `bitmap` ([`Bitmap::collider_rects`]: whole blocks where a cell holds at least
    /// `hold_px` pixels, merged into rectangles; a box round just the pixels of every other cell; the outline pulled
    /// in by 1 cm), a dynamic body at `pose`, `density` kg per square metre.
    pub fn add_piece(
        &mut self,
        id: u32,
        bitmap: &Bitmap,
        pose: PiecePose,
        hold_px: u32,
        density: f32,
    ) {
        let body = RigidBodyBuilder::dynamic()
            .translation(self.to_rapier(pose.x, pose.y))
            .rotation(-pose.angle as f32)
            .ccd_enabled(true);
        let (h, _) = self
            .world
            .insert(body, piece_collider(bitmap, hold_px, density));
        self.pieces.insert(id, h);
        self.mass_stale.insert(id); // its mass is worked out before its first gravity (Spike 1 M0)
        self.thin_px
            .insert(id, bitmap.w.min(bitmap.h).max(1) as f64);
    }

    /// Piece `id` lost pixels (crushed out of a player's box, `crumble/crush.rs`): its body gets a new collider,
    /// built as in [`Physics::add_piece`]. It keeps its pose and speed.
    pub fn reshape_piece(&mut self, id: u32, bitmap: &Bitmap, hold_px: u32, density: f32) {
        let Some(&h) = self.pieces.get(&id) else {
            return;
        };
        let old: Vec<ColliderHandle> = self
            .world
            .bodies
            .get(h)
            .map_or(Vec::new(), |rb| rb.colliders().to_vec());
        for c in old {
            self.world.remove_collider(c);
        }
        self.world
            .insert_collider(piece_collider(bitmap, hold_px, density), Some(h));
        self.mass_stale.insert(id); // lighter now: its gravity must use the new mass (Spike 1 M0)
    }

    /// Take piece `id` (its body and collider) out of the physics world.
    pub fn remove_piece(&mut self, id: u32) {
        self.thin_px.remove(&id);
        self.driven.remove(&id);
        self.mass_stale.remove(&id);
        if let Some(h) = self.pieces.remove(&id) {
            self.world.remove_body(h);
        }
    }

    /// Freeze piece `id` at `pose`: it stops moving for good (a fixed body), so nothing can drag it anywhere. Only the
    /// lost-piece safety net uses this (`crumble.rs`, review V-0010 H1).
    pub fn freeze_piece(&mut self, id: u32, pose: PiecePose) {
        let at = self.to_rapier(pose.x, pose.y);
        let Some(rb) = self
            .pieces
            .get(&id)
            .and_then(|h| self.world.bodies.get_mut(*h))
        else {
            return;
        };
        rb.set_body_type(RigidBodyType::Fixed, true);
        rb.set_linvel(Vector::ZERO, false);
        rb.set_angvel(0.0, false);
        rb.set_translation(at, false);
        rb.set_rotation(Rotation::new(-pose.angle as f32), false);
    }

    /// How piece `id` is moving now (M4 slice 3: the rest check, chips and splashes): its speed in world px/s (y DOWN),
    /// its spin in radians/s (clockwise on screen, like the pose's angle) and its mass in kg.
    pub fn piece_motion(&self, id: u32) -> Option<PieceMotion> {
        let rb = self.world.bodies.get(*self.pieces.get(&id)?)?;
        let v = rb.linvel();
        Some(PieceMotion {
            vx: v.x as f64 * PX_PER_M,
            vy: -(v.y as f64) * PX_PER_M,
            spin: -(rb.angvel() as f64),
            mass: rb.mass() as f64,
        })
    }

    /// How far piece `id`'s centre of mass is from its picture's middle, as it lies now (px, y down): a push there never
    /// turns it (Spike 1 M4 slice 2: the wind on ships, `wind/bodies.rs`). An offset, not a place, so it is right for a
    /// body lying across the planet's seam too.
    pub fn balance_offset(&self, id: u32) -> Option<(f64, f64)> {
        let rb = self.world.bodies.get(*self.pieces.get(&id)?)?;
        let d = rb.center_of_mass() - rb.translation();
        Some((d.x as f64 * PX_PER_M, -(d.y as f64) * PX_PER_M))
    }

    /// Where piece `id` is now, and whether Rapier has put it to sleep.
    pub fn piece_pose(&self, id: u32) -> Option<(PiecePose, bool)> {
        let rb = self.world.bodies.get(*self.pieces.get(&id)?)?;
        let (x, y) = self.to_world(rb.translation());
        Some((
            PiecePose {
                x,
                y,
                angle: -(rb.rotation().angle() as f64),
            },
            rb.is_sleeping(),
        ))
    }

    /// Each piece's collider rectangles as four corners each, in world pixels (for the collider debug drawing).
    pub fn piece_outlines(&self) -> Vec<[(f64, f64); 4]> {
        let mut out = Vec::new();
        for h in self.pieces.values() {
            let Some(rb) = self.world.bodies.get(*h) else {
                continue;
            };
            for ch in rb.colliders() {
                let Some(c) = self.world.colliders.get(*ch) else {
                    continue;
                };
                let pose = c.position();
                let mut add = |local: &Pose, cuboid: &Cuboid| {
                    let e = cuboid.half_extents;
                    let corners =
                        [(-e.x, -e.y), (e.x, -e.y), (e.x, e.y), (-e.x, e.y)].map(|(x, y)| {
                            let p = (*pose * *local).transform_point(Vector::new(x, y));
                            let (wx, wy) = self.to_world(p);
                            (wx, wy)
                        });
                    out.push(corners);
                };
                if let Some(cuboid) = c.shape().as_cuboid() {
                    add(&Pose::IDENTITY, cuboid);
                } else if let Some(compound) = c.shape().as_compound() {
                    for (local, shape) in compound.shapes() {
                        if let Some(cuboid) = shape.as_cuboid() {
                            add(local, cuboid);
                        }
                    }
                }
            }
        }
        out
    }

    // ---- Players ----

    /// Put every player's box (top-left in world pixels, `w` × `h`) where the player is now. New players get a box,
    /// players who left lose theirs. WHY kinematic: the player is moved by `player.rs`; Rapier only needs to know where
    /// the box is so pieces stop on it.
    pub fn set_players(&mut self, boxes: &[(u32, f64, f64)], w: f64, h: f64) {
        self.box_plans.clear(); // Spike 1 M3 (B1): this way tells the whole move at once; nothing glides
        let ids: Vec<u32> = self.players.keys().copied().collect();
        for id in ids {
            if !boxes.iter().any(|b| b.0 == id)
                && let Some(handle) = self.players.remove(&id)
            {
                self.world.remove_body(handle);
            }
        }
        let half_width = self.width_m() / 2.0;
        let teleport_m = (TELEPORT_PX / PX_PER_M) as f32;
        for &(id, x, y) in boxes {
            let at = self.to_rapier(x + w / 2.0, y + h / 2.0);
            match self.players.get(&id) {
                Some(&handle) => {
                    if let Some(rb) = self.world.bodies.get_mut(handle) {
                        let gap = rb.translation() - at;
                        if gap.x.abs() > half_width {
                            rb.set_translation(at, true); // walked across the seam: jump, don't sweep
                        } else if gap.x.abs().max(gap.y.abs()) > teleport_m {
                            // Further than anyone walks in a tick (moved out of a piece, or the box went stale while
                            // nothing called this; review V-0010, M7): jump, don't sweep.
                            rb.set_translation(at, true);
                        } else {
                            rb.set_next_kinematic_translation(at);
                        }
                    }
                }
                None => {
                    let body = RigidBodyBuilder::kinematic_position_based().translation(at);
                    // No friction: a piece landing on a player slides off as they walk away instead of riding on
                    // their head.
                    let shape = ColliderBuilder::cuboid(
                        (w / 2.0 / PX_PER_M) as f32,
                        (h / 2.0 / PX_PER_M) as f32,
                    )
                    .friction(0.0);
                    let (handle, _) = self.world.insert(body, shape);
                    self.players.insert(id, handle);
                }
            }
        }
    }

    /// How many player boxes the physics world holds (M7: a player who left must leave none behind).
    pub fn player_boxes(&self) -> usize {
        self.players.len()
    }

    // ---- Stepping ----

    /// The most substeps one tick may be split into (the F5 setting `piece_substeps`; see [`Physics::step`]).
    pub fn set_max_substeps(&mut self, n: u32) {
        self.max_substeps = n.max(1);
    }

    /// One tick of `dt` seconds with the same downward pull (px/s²) everywhere: [`Physics::step_in`] with a constant
    /// gravity (the tests' shorthand).
    #[cfg(test)]
    pub fn step(&mut self, dt: f64, gravity_px: f64) {
        self.step_in(dt, &|_| gravity_px);
    }

    /// The OLD way to step, before Spike 1 M0's force pass: Rapier's own (one, global) gravity, `gravity_px`
    /// everywhere, and nothing else added. Kept for one test only (`a_constant_g_fall_matches_the_old_global_gravity_
    /// bit_for_bit`): it's the reference the force pass must match bit for bit, worked out in the same run on the
    /// same machine (outside review P-05 rule 3) instead of bits recorded on one PC. Rapier itself works out a
    /// reshaped piece's mass at the start of its step, so nothing here does.
    #[cfg(test)]
    fn step_with_global_gravity(&mut self, dt: f64, gravity_px: f64) {
        self.limit_speed(dt);
        let n = self.substeps_needed(dt, &|_| gravity_px);
        self.world.integration_parameters.dt = (dt / n as f64) as f32;
        self.world.gravity = Vector::new(0.0, -(gravity_px / PX_PER_M) as f32);
        self.driven.clear();
        self.mass_stale.clear();
        for _ in 0..n {
            self.world.step();
        }
    }

    /// One tick of `dt` seconds; `gravity_at(y)` is the downward pull (px/s²) at world height y (the server passes
    /// `Tuning::gravity_px_at`). Split into substeps when pieces are fast (review V-0010, M6): WHY: at 5 g a falling
    /// piece moved up to 16 px a tick, twice a block's thickness, and passed through the piece under it. Now no piece
    /// moves more than half the thinnest piece's thickness in one substep, up to `max_substeps`; and no piece is let go
    /// faster than `max_substeps` half-blocks a tick (its top speed). WHY a top speed: past it, even the most substeps
    /// would move a piece more than half a block at a time, so it could end more than half-way into a block (of terrain
    /// or of another piece) and be pushed out of the far side.
    pub fn step_in(&mut self, dt: f64, gravity_at: &dyn Fn(f64) -> f64) {
        let started = Instant::now();
        self.limit_speed(dt);
        let n = self.substeps_needed(dt, gravity_at);
        self.ring.begin_step(dt); // Spike 1 M1 (C3): this tick's expected (non-contact) changes start from nothing
        self.ring_plan_drag(); // run 3: each ship's air drag shared with its crates (physics/ring.rs)
        self.ring_plan_flight(); // flight track (G-0027 A): ships above the edge of space, m1b/m1c (physics/ring.rs)
        (self.stats.plough.paid, self.stats.plough.dropped) = ((0.0, 0.0), (0.0, 0.0));
        self.drag_taken.clear(); // I-0161 run 2 S3: this tick's, added by the big world and by each group apart
        (self.stats.groups_apart, self.stats.pieces_apart) = (0, 0);
        if n > 1 && self.step_apart_on && self.substeps_by_reach {
            self.step_apart(dt, gravity_at); // I-0161 run 2 S1 finish: each group its own count (physics/apart.rs)
        } else {
            self.run_substeps(dt, n, gravity_at);
        }
        self.ring_after_step(); // Spike 1 M1 (B1): ground speed × (r_before ÷ r_after)², angular momentum kept
        self.stats.substeps = n;
        self.stats.step_us = started.elapsed().as_micros() as u64;
    }

    /// The forces and the `n` Rapier substeps of one tick, for every piece in `self.pieces` (all of them, or one group:
    /// `physics/apart.rs`).
    fn run_substeps(&mut self, dt: f64, n: u32, gravity_at: &dyn Fn(f64) -> f64) {
        self.world.integration_parameters.dt = (dt / n as f64) as f32;
        let solver_steps = self.world.integration_parameters.num_solver_iterations;
        self.ring.ahead_s = ring::look_ahead_s(dt / n as f64, solver_steps); // Spike 1 M1 (B1), physics/ring.rs
        self.ring.sub_dt = dt / n as f64; // how long each ring push acts, for the bend (physics/ring.rs)
        self.apply_forces(gravity_at);
        self.pay_debts(); // I-0161 run 2 S1: last tick's met grains, paid now (physics/plough.rs)
        self.add_player_weights(gravity_at); // Spike 1 M3 (B2): players' weight on what they stand on (players.rs)
        self.add_float_forces(gravity_at, dt); // Spike 1 M3 (C3): buoyancy and water drag (physics/float.rs)
        for k in 0..n {
            if k > 0 {
                self.ring_refresh(gravity_at); // Spike 1 M1 (B1): weight and ring push at each substep's height
            }
            let hulls = self.hulls_before(); // fix-crate-jam: ships with crates, before the substep
            self.glide_boxes(k, n); // Spike 1 M3 (B1): player boxes a share of their move (physics/players.rs)
            let bouncy = self.mark_bouncy(dt / n as f64, gravity_at); // I-0161 run 2 S2: fast pairs (physics/bounce.rs)
            self.step_world(); // Rapier's step (B2: with the player contact filter when a box needs it)
            self.unmark_bouncy(&bouncy);
            self.carry_crates(&hulls); // fix-crate-jam: a hull CCD held back carries its crates (physics/cargo.rs)
        }
    }

    /// THE force pass (Spike 1 M0, V-0012 #2): every piece's forces for this step, in one place. Pieces a ship drove
    /// this tick keep their push ([`Physics::drive_piece`]); every other piece's forces are cleared (WHY: Rapier keeps
    /// a body's forces until they're reset, so without this a force added once would push for ever). Then each
    /// dynamic piece gets its weight, `mass × gravity_at(its height)`, and Rapier's own (one, global) gravity is zero.
    ///
    /// WHY per body: M1's gravity fades with height, so pieces at different heights need different pulls, which one
    /// global gravity can't give. WHY it's bit-for-bit the same as before: Rapier adds its gravity as `user force +
    /// gravity × effective mass × gravity scale`; this adds exactly that product (same f32 sums, same order) to the
    /// user force, with Rapier's gravity 0. A piece whose collider changed has its mass worked out first, as Rapier
    /// itself would at the start of the step. Test: `a_constant_g_fall_matches_the_old_global_gravity_bit_for_bit`.
    fn apply_forces(&mut self, gravity_at: &dyn Fn(f64) -> f64) {
        let driven = std::mem::take(&mut self.driven);
        let stale = std::mem::take(&mut self.mass_stale);
        for (id, h) in &self.pieces {
            let Some(rb) = self.world.bodies.get_mut(*h) else {
                continue;
            };
            if !rb.is_dynamic() {
                continue; // a frozen (lost) piece: no forces
            }
            if stale.contains(id) {
                rb.recompute_mass_properties_from_colliders(&self.world.colliders);
            }
            if !driven.contains(id) {
                rb.reset_forces(false);
                rb.reset_torques(false);
            }
            let weight = ring::weight_of(rb, gravity_at, self.ring.ahead_s); // M0's product, measured a little ahead
            let weight = self.ring.flight_weight(*id, weight); // flight track: an m1b ship in space weighs nothing
            rb.add_force(weight, false); // no wake: gravity never woke a sleeping piece either
            // Spike 1 M1 (B1, C2): the ring push and air drag; noted for later substeps and the landing check.
            (self.ring).before_step(*id, rb, weight.y, &self.world.colliders);
        }
        self.world.gravity = Vector::ZERO;
    }

    /// Slow down any piece faster than the top speed: `max_substeps` × half a block per tick (with the default 4
    /// substeps, 16 px a tick = 960 px/s; a player falls at most 500 px/s).
    fn limit_speed(&mut self, dt: f64) {
        let top = (self.max_substeps as f64 * BLOCK_PX as f64 / 2.0 / dt / PX_PER_M) as f32;
        for h in self.pieces.values() {
            if let Some(rb) = self.world.bodies.get_mut(*h) {
                let v = rb.linvel();
                if v.length() > top {
                    rb.set_linvel(v * (top / v.length()), false);
                }
            }
        }
    }

    /// How many substeps this tick needs. Spike 1 M1 run 2 (PH-04): by default only pieces that can reach something
    /// this tick count (`physics/reach.rs`). The rest of this body is Spike 0's rule, kept for the setting "the fastest
    /// piece anywhere": how far the fastest awake piece moves this tick (its speed plus what
    /// gravity adds, at the strongest pull any awake piece feels) over half the thinnest piece's thickness (never more
    /// than a block's), at least 1, at most `max_substeps`. Turning isn't counted: a spinning corner can still move
    /// further (rare, and slice 3 settles it).
    fn substeps_needed(&self, dt: f64, gravity_at: &dyn Fn(f64) -> f64) -> u32 {
        if self.max_substeps <= 1 {
            return 1;
        }
        if self.substeps_by_reach {
            return self.substeps_by_reach(dt, gravity_at);
        }
        let awake: Vec<&RigidBody> = (self.pieces.values())
            .filter_map(|h| self.world.bodies.get(*h))
            .filter(|rb| !rb.is_sleeping())
            .collect();
        let fastest = (awake.iter())
            .map(|rb| rb.linvel().length() as f64 * PX_PER_M)
            .fold(0.0, f64::max);
        // With constant gravity this is that one number, so the count is exactly what it was before M0.
        let gravity_px = (awake.iter())
            .map(|rb| gravity_at(-(rb.translation().y as f64) * PX_PER_M))
            .fold(gravity_at(0.0), f64::max);
        let travel = (fastest + gravity_px * dt) * dt;
        let thinnest = self
            .thin_px
            .values()
            .copied()
            .fold(BLOCK_PX as f64, f64::min);
        ((travel / (thinnest / 2.0)).ceil() as u32).clamp(1, self.max_substeps)
    }

    // ---- The seam window ----

    /// Keep the seam away from everything moving (review V-0010, H1: with pieces spread round the planet the old rule
    /// found no gap, the seam stayed put, and a piece across it fell out of the world). In order:
    /// 1. If every body has its room (awake pieces and players `margin` px, sleeping pieces [`SLEEPER_ROOM_PX`]),
    ///    nothing to do.
    /// 2. Otherwise move the seam to the chunk border where everything has its room, with the most to spare.
    /// 3. If there's no such border: any border no body crosses at all will do (stay if the seam already is one).
    /// 4. If every border crosses a body: **ghost terrain**, copies of the two chunk columns past each end of the
    ///    strip, so a piece across the seam still has ground under both halves (counted in `seam_fallbacks`; pieces on
    ///    opposite ends can't see each other then, D-0020).
    ///
    /// Returns true if the seam moved.
    pub fn keep_seam_clear(&mut self, bodies: &[SeamBody], margin: f64) -> bool {
        let w = self.size.width_px() as f64;
        let need = |b: &SeamBody| if b.awake { margin } else { SLEEPER_ROOM_PX };
        // The least room any body has at world x, beyond what it needs (negative = someone is too close).
        let spare = |x: f64| {
            bodies
                .iter()
                .map(|b| clearance(x, b, w) - need(b))
                .fold(f64::INFINITY, f64::min)
        };
        // The least room any body has at world x (0 = x is inside a body).
        let room = |x: f64| {
            bodies
                .iter()
                .map(|b| clearance(x, b, w))
                .fold(f64::INFINITY, f64::min)
        };
        let seam = self.seam_px();
        if spare(seam) >= 0.0 {
            self.clear_ghosts();
            return false;
        }
        if let Some((col, s)) = self.best_border(&spare)
            && s >= 0.0
        {
            return self.seam_to(col);
        }
        if room(seam) > 0.0 {
            self.clear_ghosts(); // crowded, but the seam crosses nothing: stay put
            return false;
        }
        if let Some((col, r)) = self.best_border(&room)
            && r > 0.0
        {
            return self.seam_to(col);
        }
        // Every chunk border crosses a body: ghost terrain at the strip's two ends.
        if self.stats.seam_fallbacks == 0 {
            eprintln!(
                "physics: every chunk border crosses a piece or player; ghost terrain at the seam (pieces on opposite ends of the strip can't see each other)"
            );
        }
        self.stats.seam_fallbacks += 1;
        if self.ghost_cols.is_empty() || self.ghosts_dirty {
            self.build_ghosts();
        }
        false
    }

    /// The chunk border (column) with the highest `score`, and that score; the lowest column wins a tie, so the
    /// choice repeats exactly.
    fn best_border(&self, score: &dyn Fn(f64) -> f64) -> Option<(i64, f64)> {
        let mut best: Option<(i64, f64)> = None;
        for col in 0..self.chunks_x() {
            let s = score((col * CHUNK_PX) as f64);
            if best.is_none_or(|(_, b)| s > b) {
                best = Some((col, s));
            }
        }
        best
    }

    /// Move the seam to column `col` (if it isn't there already) and drop any ghost terrain. True if it moved.
    fn seam_to(&mut self, col: i64) -> bool {
        self.clear_ghosts();
        if col == self.seam_col {
            return false;
        }
        self.move_seam(col);
        self.stats.seam_moves += 1;
        true
    }

    /// Build ghost terrain (step 4 of [`Physics::keep_seam_clear`]): copies of the two chunk columns at each end of the
    /// strip, placed one planet width away, so the terrain carries on past both ends. Unlinked (a fallback only).
    fn build_ghosts(&mut self) {
        self.clear_ghosts();
        let (cxs, w) = (self.chunks_x(), self.width_m());
        for (k, side) in [(0, 1.0), (1, 1.0), (-1, -1.0), (-2, -1.0)] {
            let cx = (self.seam_col + k).rem_euclid(cxs);
            self.ghost_cols.push(cx);
            // The column's sky chunks first, then the planet's (Spike 1 bridge K6: ghosts carry sky platforms too).
            let rows: Vec<i64> = self
                .sky_rows_in(cx)
                .into_iter()
                .chain(0..self.size.chunks_y as i64)
                .collect();
            for cy in rows {
                let keys = self.chunk_keys(cx, cy);
                if keys.is_empty() {
                    continue;
                }
                let shape = Voxels::new(Vector::splat(BLOCK_M), &keys);
                let at = self.chunk_shift(cx) + Vector::new(w * side, 0.0);
                let c = ColliderBuilder::new(SharedShape::new(shape))
                    .translation(at)
                    .build();
                let h = self.world.insert_collider(c, None);
                self.ghosts.push(h);
            }
        }
        self.ghosts_dirty = false;
        self.stats.ghost_columns = self.ghost_cols.len();
    }

    /// Remove any ghost terrain.
    fn clear_ghosts(&mut self) {
        for h in std::mem::take(&mut self.ghosts) {
            self.world.remove_collider(h);
        }
        self.ghost_cols.clear();
        self.ghosts_dirty = false;
        self.stats.ghost_columns = 0;
    }

    /// Is there ghost terrain at the strip's ends right now (the seam window's last fallback)?
    #[cfg(test)]
    pub fn has_ghosts(&self) -> bool {
        !self.ghost_cols.is_empty()
    }

    /// Move the seam to chunk column `col`: every terrain collider, piece and player box between the old and the new
    /// seam moves by one planet width, so nothing changes relative to anything else.
    pub fn move_seam(&mut self, col: i64) {
        let old: Vec<(RigidBodyHandle, f64)> = self
            .pieces
            .values()
            .chain(self.players.values())
            .filter_map(|&h| {
                let rb = self.world.bodies.get(h)?;
                Some((h, self.to_world(rb.translation()).0))
            })
            .collect();
        let before: Vec<Vector> = (0..self.chunks_x())
            .map(|cx| self.chunk_shift(cx))
            .collect();
        self.seam_col = col;
        for cx in 0..self.chunks_x() {
            let now = self.chunk_shift(cx);
            if now == before[cx as usize] {
                continue;
            }
            // The column's sky chunks too (Spike 1 bridge K6), then the planet's.
            let rows: Vec<i64> = self
                .sky_rows_in(cx)
                .into_iter()
                .chain(0..self.size.chunks_y as i64)
                .collect();
            for cy in rows {
                if let Some(h) = self.chunk_collider(cx, cy)
                    && let Some(c) = self.world.colliders.get_mut(h)
                {
                    c.set_translation(now);
                }
            }
        }
        for (h, wx) in old {
            let Some(rb) = self.world.bodies.get_mut(h) else {
                continue;
            };
            let t = rb.translation();
            let s = (self.seam_col * CHUNK_PX) as f64;
            let w = self.size.width_px() as f64;
            let nx = ((s + (wx - s).rem_euclid(w)) / PX_PER_M) as f32;
            if (nx - t.x).abs() > 1e-3 {
                rb.set_translation(Vector::new(nx, t.y), false);
            }
        }
    }

    /// The chunk column the seam is at.
    pub fn seam_col(&self) -> i64 {
        self.seam_col
    }
}

/// A collider's shape as editable voxels (terrain colliders are always voxels).
fn voxels_of(c: &mut Collider) -> Option<&mut Voxels> {
    c.shape_mut().as_voxels_mut()
}

/// A piece's collider from its `bitmap` ([`Bitmap::collider_rects`]: whole blocks where a cell holds at least
/// `hold_px` pixels, merged into rectangles; a box round just the pixels of every other cell; the outline pulled in
/// by 1 cm), `density` kg per square metre, in the body's own frame (centre at the bitmap's centre, y UP, metres).
fn piece_collider(bitmap: &Bitmap, hold_px: u32, density: f32) -> ColliderBuilder {
    let rects = bitmap.collider_rects(hold_px);
    let (hw, hh) = (bitmap.w as f64 / 2.0, bitmap.h as f64 / 2.0);
    let part = |r: &ColliderRect| {
        let [left, right, top, bottom] = r.inset.map(|s| if s { INSET_M } else { 0.0 });
        let px = |v: f64| (v / PX_PER_M) as f32;
        let x0 = px(r.x as f64 - hw) + left;
        let x1 = px((r.x + r.w) as f64 - hw) - right;
        let y_top = -px(r.y as f64 - hh) - top;
        let y_bottom = -px((r.y + r.h) as f64 - hh) + bottom;
        (
            Pose::from_translation(Vector::new((x0 + x1) / 2.0, (y_top + y_bottom) / 2.0)),
            SharedShape::cuboid((x1 - x0) / 2.0, (y_top - y_bottom) / 2.0),
        )
    };
    let builder = if rects.len() == 1 {
        let (at, shape) = part(&rects[0]);
        ColliderBuilder::new(shape).position(at)
    } else {
        ColliderBuilder::compound(rects.iter().map(part).collect())
    };
    builder.density(density).friction(0.7)
}

/// For every pixel byte: does it count towards a block being solid for physics? Rock (anything that stays put,
/// bedrock included), sand, gravel and crumbs do; water and air don't. The same pixels the support rule counts.
fn counting_pixels(table: &MaterialTable) -> [bool; 256] {
    let mut out = [false; 256];
    for byte in 0..=255u8 {
        let m = Material::from_u8(byte);
        out[byte as usize] = m != Material::Air && table.get(m).behaviour != Behaviour::Liquid;
    }
    out
}

/// How a piece is moving ([`Physics::piece_motion`]): speed in world px/s (y down), spin in radians/s (clockwise on
/// screen) and mass in kg.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PieceMotion {
    pub vx: f64,
    pub vy: f64,
    pub spin: f64,
    pub mass: f64,
}

/// A body the seam window keeps clear of: the x range it covers (world pixels, x0 < x1, not wrapped) and whether it's
/// moving. Awake pieces and players need the full seam margin; a sleeping piece only [`SLEEPER_ROOM_PX`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeamBody {
    pub x0: f64,
    pub x1: f64,
    pub awake: bool,
}

/// The room (px) a SLEEPING piece needs from the seam (review V-0010, H1). WHY so little: it isn't moving, so it can't
/// reach the seam before the window looks again next tick; it only mustn't lie across it. Giving sleepers the full
/// margin is what made ~32 pieces resting round the planet enough to leave the seam nowhere to go. Not a setting: it's
/// the smallest gap that means "not touching", not a feel number.
const SLEEPER_ROOM_PX: f64 = 1.0;

/// How far (px) world x `x` is from body `b`'s range, the short way round a planet `w` px wide; 0 inside it.
fn clearance(x: f64, b: &SeamBody, w: f64) -> f64 {
    let len = (b.x1 - b.x0).max(0.0);
    if len >= w {
        return 0.0; // a body as wide as the planet covers every x
    }
    let past_start = (x - b.x0).rem_euclid(w);
    if past_start < len {
        0.0
    } else {
        (past_start - len).min(w - past_start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small world: 4 × 4 chunks (256 × 256 px), air above row 192, stone below.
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

    /// A 16 × 16 px stone bitmap (2 × 2 blocks).
    fn crate_bitmap() -> Bitmap {
        let mut b = Bitmap::new(16, 16);
        for y in 0..16 {
            for x in 0..16 {
                b.set(x, y, Material::Stone as u8);
            }
        }
        b
    }

    fn fall(p: &mut Physics, ticks: u32) {
        for _ in 0..ticks {
            p.step(1.0 / 60.0, 900.0);
        }
    }

    /// Spike 1 M0 (B, V-0012 #2): 120 ticks of constant gravity on a free-falling piece that gets reshaped half-way
    /// (its mass changes), and on a driven one (a ship's thrust off its centre, plus a turn). The poses and speeds,
    /// bit for bit, are what the code gave BEFORE the force pass moved gravity out of Rapier (recorded on a5866e7):
    /// the per-body force `mass × gravity` must add exactly what Rapier's own gravity added.
    #[test]
    fn a_constant_g_fall_matches_the_old_global_gravity_bit_for_bit() {
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 64,
        };
        let w = World::new_filled(size, 0, Material::Air);
        let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
        let at = |x, y| PiecePose { x, y, angle: 0.0 };
        p.add_piece(1, &crate_bitmap(), at(60.0, 100.0), 32, 10.0);
        p.add_piece(2, &crate_bitmap(), at(180.0, 100.0), 32, 10.0);
        let mut small = Bitmap::new(8, 16);
        for y in 0..16 {
            for x in 0..8 {
                small.set(x, y, Material::Stone as u8);
            }
        }
        for tick in 0..120 {
            if tick == 30 {
                p.reshape_piece(1, &small, 32, 10.0);
            }
            p.drive_piece(
                2,
                forces::Drive {
                    push: (0.0, -1300.0),
                    at: (183.0, 108.0),
                    turn: 0.5,
                },
            );
            p.step(1.0 / 60.0, 900.0);
        }
        let bits = |p: &Physics, id: u32| {
            let (pose, _) = p.piece_pose(id).unwrap();
            let m = p.piece_motion(id).unwrap();
            [pose.x, pose.y, pose.angle, m.vx, m.vy, m.spin].map(f64::to_bits)
        };
        // Outside review P-05 rule 3: the reference is worked out in the same run, on the same machine, by the old
        // global-gravity step (kept for this test only), not bits recorded on one PC.
        let old = old_global_gravity_run();
        for (id, what) in [
            (1, "the falling piece (reshaped at tick 30)"),
            (2, "the driven piece"),
        ] {
            assert_eq!(bits(&p, id), bits(&old, id), "{what}");
        }
    }

    /// The same 120 ticks as `a_constant_g_fall_matches_the_old_global_gravity_bit_for_bit`, stepped the OLD way
    /// (Rapier's own global gravity, [`Physics::step_with_global_gravity`]): that test's reference.
    fn old_global_gravity_run() -> Physics {
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 64,
        };
        let w = World::new_filled(size, 0, Material::Air);
        let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
        let at = |x, y| PiecePose { x, y, angle: 0.0 };
        p.add_piece(1, &crate_bitmap(), at(60.0, 100.0), 32, 10.0);
        p.add_piece(2, &crate_bitmap(), at(180.0, 100.0), 32, 10.0);
        let mut small = Bitmap::new(8, 16);
        for y in 0..16 {
            for x in 0..8 {
                small.set(x, y, Material::Stone as u8);
            }
        }
        for tick in 0..120 {
            if tick == 30 {
                p.reshape_piece(1, &small, 32, 10.0);
            }
            let push = (0.0, -1300.0);
            p.drive_piece(
                2,
                forces::Drive {
                    push,
                    at: (183.0, 108.0),
                    turn: 0.5,
                },
            );
            p.step_with_global_gravity(1.0 / 60.0, 900.0);
        }
        p
    }

    #[test]
    fn a_piece_falls_onto_the_terrain_and_rests_on_it() {
        let w = ground();
        let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
        assert_eq!(p.stats.chunk_colliders, 4, "the bottom chunk row");
        p.add_piece(
            1,
            &crate_bitmap(),
            PiecePose {
                x: 100.0,
                y: 100.0,
                angle: 0.0,
            },
            32,
            10.0,
        );
        fall(&mut p, 240);
        let (pose, _) = p.piece_pose(1).unwrap();
        assert!(
            (pose.y - 184.0).abs() < 1.0,
            "resting on the ground (row 192): centre {}",
            pose.y
        );
        assert!((pose.x - 100.0).abs() < 1.0 && pose.angle.abs() < 0.01);
    }

    #[test]
    fn digging_the_ground_away_under_a_resting_piece_drops_it() {
        let mut w = ground();
        let table = MaterialTable::builtin();
        let mut p = Physics::new(&w, &table, 32);
        let pose = PiecePose {
            x: 100.0,
            y: 100.0,
            angle: 0.0,
        };
        p.add_piece(1, &crate_bitmap(), pose, 32, 10.0);
        fall(&mut p, 300);
        // A hole 4 blocks wide and 2 deep under it (rows 192..208, x 88..120), across a chunk border.
        for y in 192..208 {
            for x in 88..120 {
                w.set(x, y, Material::Air);
            }
        }
        assert!(p.sync_chunks(&w, [(1, 3)], |_, _| false) > 0);
        fall(&mut p, 240);
        let (now, _) = p.piece_pose(1).unwrap();
        assert!(
            (now.y - 200.0).abs() < 1.0,
            "fell into the hole (bottom at 208): centre {}",
            now.y
        );
        assert!(!p.is_solid_block(12, 24) && p.is_solid_block(12, 26));
    }

    #[test]
    fn a_piece_exactly_as_wide_as_a_hole_drops_into_it() {
        // D-0020: the 1 cm inset. A 2-block-wide hole, 4 blocks deep, and a 2 × 2 piece right above it.
        let mut w = ground();
        for y in 192..224 {
            for x in 96..112 {
                w.set(x, y, Material::Air);
            }
        }
        let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
        p.add_piece(
            1,
            &crate_bitmap(),
            PiecePose {
                x: 104.0,
                y: 176.0,
                angle: 0.0,
            },
            32,
            10.0,
        );
        fall(&mut p, 240);
        let (pose, _) = p.piece_pose(1).unwrap();
        assert!(
            (pose.y - 216.0).abs() < 1.0,
            "at the bottom of the hole (224): {}",
            pose.y
        );
    }

    #[test]
    fn a_piece_falling_onto_a_player_box_stops_on_it() {
        let w = ground();
        let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
        // A 10 × 22 player standing on the ground (top-left 95, 170), and a crate dropped from above it.
        p.set_players(&[(0, 95.0, 170.0)], 10.0, 22.0);
        p.add_piece(
            1,
            &crate_bitmap(),
            PiecePose {
                x: 100.0,
                y: 120.0,
                angle: 0.0,
            },
            32,
            10.0,
        );
        for _ in 0..90 {
            p.set_players(&[(0, 95.0, 170.0)], 10.0, 22.0);
            p.step(1.0 / 60.0, 900.0);
        }
        let (pose, _) = p.piece_pose(1).unwrap();
        assert!(
            (pose.y - 162.0).abs() < 1.0,
            "resting on the player's head (row 170): centre {}",
            pose.y
        );
    }

    /// V-0010 M7: a player box the physics world hasn't heard about for a while (no pieces, so nobody called
    /// `set_players`) must not sweep from its old spot to the new one at thousands of px/s, smashing into whatever
    /// it ends up next to. The spec's set-up: the box last at x 100; 600 ticks later it is set at x 885, its right
    /// side 3 px into a crate resting at x 892..908 on a planet 2,048 px round.
    #[test]
    fn a_player_box_far_from_where_it_was_jumps_there_and_doesnt_sweep_through_pieces() {
        let size = WorldSize {
            chunks_x: 32,
            chunks_y: 4,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for y in 192..256 {
            for x in 0..size.width_px() {
                w.set(x, y, Material::Stone);
            }
        }
        let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
        p.set_players(&[(0, 100.0, 170.0)], 10.0, 22.0);
        p.add_piece(
            1,
            &crate_bitmap(),
            PiecePose {
                x: 900.0,
                y: 184.0,
                angle: 0.0,
            },
            32,
            10.0,
        );
        fall(&mut p, 600); // no set_players: the box goes stale
        let (rest, _) = p.piece_pose(1).unwrap();
        let mut fastest: f64 = 0.0;
        let mut last = rest;
        for _ in 0..30 {
            p.set_players(&[(0, 885.0, 170.0)], 10.0, 22.0);
            p.step(1.0 / 60.0, 900.0);
            let (now, _) = p.piece_pose(1).unwrap();
            fastest = fastest.max((now.x - last.x).abs().max((now.y - last.y).abs()));
            last = now;
        }
        assert!(
            fastest < 2.0,
            "the crate is only nudged out of the box, never flung: fastest {fastest:.1} px a tick ({rest:?} → {last:?})"
        );
    }

    /// Not a check: the spec's "Rapier step with 200 pieces" measurement. 200 crates (2 × 2 blocks each) dropped in
    /// four rows onto flat ground; prints the step time while they fall and pile up, and once they've settled. Run
    /// with `cargo test -p sa_server -- --ignored --nocapture rapier_step_with_200_pieces`.
    #[test]
    #[ignore]
    fn rapier_step_with_200_pieces() {
        let size = WorldSize {
            chunks_x: 16,
            chunks_y: 4,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for y in 192..256 {
            for x in 0..1024 {
                w.set(x, y, Material::Stone);
            }
        }
        let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
        for i in 0..200u32 {
            let (col, row) = ((i % 50) as f64, (i / 50) as f64);
            let pose = PiecePose {
                x: 12.0 + col * 20.0,
                y: 30.0 + row * 36.0,
                angle: 0.0,
            };
            p.add_piece(i + 1, &crate_bitmap(), pose, 32, 10.0);
        }
        let (mut worst, mut total, mut settled_at) = (0u64, 0u64, None);
        for t in 1..=600 {
            p.step(1.0 / 60.0, 900.0);
            worst = worst.max(p.stats.step_us);
            total += p.stats.step_us;
            let awake = (1..=200).filter(|&id| !p.piece_pose(id).unwrap().1).count();
            if awake == 0 && settled_at.is_none() {
                settled_at = Some(t);
            }
            if t % 60 == 0 {
                println!("tick {t}: step {} µs, {awake} awake", p.stats.step_us);
            }
        }
        println!(
            "200 pieces: worst step {worst} µs, average {} µs over 600 ticks, all asleep from tick {settled_at:?}",
            total / 600
        );
    }

    #[test]
    fn clearance_is_measured_the_short_way_round_the_planet() {
        let b = |x0, x1| SeamBody {
            x0,
            x1,
            awake: true,
        };
        assert_eq!(clearance(15.0, &b(10.0, 20.0), 100.0), 0.0, "inside");
        assert_eq!(clearance(25.0, &b(10.0, 20.0), 100.0), 5.0, "past the end");
        assert_eq!(
            clearance(4.0, &b(10.0, 20.0), 100.0),
            6.0,
            "before the start"
        );
        assert_eq!(
            clearance(0.0, &b(90.0, 110.0), 100.0),
            0.0,
            "across the seam"
        );
        assert_eq!(
            clearance(50.0, &b(-30.0, 75.0), 100.0),
            0.0,
            "wider than half"
        );
        assert_eq!(clearance(3.0, &b(0.0, 100.0), 100.0), 0.0, "planet-wide");
    }

    #[test]
    fn the_seam_window_finds_room_for_moving_bodies_then_any_border_then_builds_ghosts() {
        // H1 (V-0010): ground() is 256 px round, 4 chunk borders (x 0, 64, 128, 192).
        let w = ground();
        let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
        let body = |x0, x1, awake| SeamBody { x0, x1, awake };
        // A sleeping piece needs only 1 px: 2 px from the seam is fine.
        assert!(!p.keep_seam_clear(&[body(2.0, 18.0, false)], 32.0));
        assert_eq!(p.seam_col(), 0);
        // Awake, it needs the margin: the seam goes to the border with the most room to spare (x 128).
        assert!(p.keep_seam_clear(&[body(2.0, 18.0, true)], 32.0));
        assert_eq!(p.seam_col(), 2);
        // Crowded: awake bodies everywhere (no border has 100 px of room), one across the seam (x 128). The seam goes
        // to a border nobody crosses, the one with the most room (x 64 is 4 px from the nearest body; x 0 and x 192
        // only 2).
        let crowded = [
            body(30.0, 60.0, true),
            body(68.0, 100.0, true),
            body(120.0, 136.0, true),
            body(150.0, 190.0, true),
            body(194.0, 254.0, true),
        ];
        assert!(p.keep_seam_clear(&crowded, 100.0));
        assert_eq!(p.seam_col(), 1);
        assert!(!p.has_ghosts());
        // Every border crossed: no move, ghost terrain instead (and gone again once there's room).
        let full = [
            body(-8.0, 8.0, false),
            body(56.0, 72.0, false),
            body(120.0, 136.0, false),
            body(184.0, 200.0, false),
        ];
        assert!(!p.keep_seam_clear(&full, 32.0));
        assert!(p.has_ghosts());
        assert_eq!(p.stats.ghost_columns, 4);
        assert_eq!(p.stats.seam_fallbacks, 1);
        assert!(!p.keep_seam_clear(&[], 32.0));
        assert!(!p.has_ghosts());
    }

    #[test]
    fn moving_the_seam_disturbs_nothing() {
        // Two crates resting on the ground; move the seam between them and back: they stay exactly where they were.
        let w = ground();
        let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
        for (id, x) in [(1, 40.0), (2, 200.0)] {
            p.add_piece(
                id,
                &crate_bitmap(),
                PiecePose {
                    x,
                    y: 176.0,
                    angle: 0.0,
                },
                32,
                10.0,
            );
        }
        fall(&mut p, 120);
        let before: Vec<PiecePose> = [1, 2].map(|id| p.piece_pose(id).unwrap().0).to_vec();
        p.move_seam(2);
        fall(&mut p, 60);
        p.move_seam(0);
        fall(&mut p, 60);
        for (id, b) in [1, 2].into_iter().zip(before) {
            let now = p.piece_pose(id).unwrap().0;
            assert!(
                (now.x - b.x).abs() < 0.05 && (now.y - b.y).abs() < 0.05,
                "piece {id}: {b:?} → {now:?}"
            );
        }
        // A moving piece near the seam makes it move away (to the border with the most room).
        assert!(p.keep_seam_clear(
            &[SeamBody {
                x0: 2.0,
                x1: 18.0,
                awake: true
            }],
            32.0
        ));
        assert_ne!(p.seam_col(), 0);
    }
}
