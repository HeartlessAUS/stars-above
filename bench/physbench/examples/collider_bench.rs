//! # collider_bench: which colliders should Stars Above's falling pieces and terrain use? (M4 slice 2)
//!
//! In plain English: M4 turns islands of blocks that lost their support into Rapier bodies. They fall onto the
//! terrain and settle back into pixels. Before building that, this benchmark answers four questions with
//! numbers, on real planet terrain (seed 1), at 60 steps a second, with Rapier's default solver settings and
//! ONE physics thread:
//!
//! - **q1 Falling pieces.** Is a piece's collider best made of one box per block, one parry `Voxels` shape, or
//!   a few merged rectangles? Step time, build time, time until everything rests, and whether pieces sink in,
//!   jitter or overlap.
//! - **q2 Terrain edits.** After a dig (or a crumble taking many blocks out at once), is it cheaper to switch
//!   voxels off inside a chunk's existing `Voxels` collider, or to rebuild the chunk's collider? Box compounds
//!   per chunk are measured too, for comparison.
//! - **q3 The wrap seam.** Rapier's world doesn't wrap round. We copy ("ghost") a few chunk columns of terrain
//!   past each end of the strip, and move a body by one planet width when its centre crosses an end. Does a
//!   sliding piece notice? What does it cost?
//! - **q4 Waking.** When terrain under a sleeping piece is removed, does Rapier wake the piece by itself?
//!
//! Why the numbers are medians: other programs (another agent's cargo builds, for example) may run at the same
//! time. So variants run in turn (A B C, B C A, C A B, ...) for several rounds and each table shows the MIDDLE
//! value. Compare variants with each other (the "vs" columns), not with absolute times from another day.
//!
//! Run from `projects/stars-above` (the `--no-default-features` keeps Avian and Bevy out of the build):
//! ```text
//! cargo run --release -p physbench --no-default-features --example collider_bench -- all --rounds 3
//! ```
//! `q1`, `q2`, `q3` or `q4` instead of `all` runs one question. `--out file.tsv` appends every raw measurement.
//!
//! This file only ADDS a benchmark: it reuses physbench's scene helpers (`planet_terrain`, `body_from_cells`)
//! and its result fingerprint, and changes nothing in the library.

use physbench::backend::BodyState;
use physbench::run::fingerprint;
use physbench::scene::{
    BLOCK_M, CHUNK_VOXELS, Kind, body_from_cells, flat_terrain, planet_terrain,
};
use rapier2d::parry::shape::Voxels;
use rapier2d::prelude::*;
use sa_world::noise::hash01;
use sa_world::{Material, WorldSize, generate};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::time::Instant;

// =====================================================================================================
// Shared helpers
// =====================================================================================================

/// Kilograms per square metre for falling pieces (2 kg per 0.5 m block), the same as physbench's debris.
const DENSITY: f32 = 8.0;
/// The planet's width in blocks (Spike 0: 1,024 blocks = 8,192 px = 512 m) and height in blocks.
const PLANET_W: i32 = 1024;
const PLANET_H: i32 = 256;
/// "Moving" means faster than this (m/s): the rule physbench's `run.rs` uses for "settled".
const MOVING: f32 = 0.1;
/// Steps per second.
const HZ: f64 = 60.0;

/// A repeatable pseudo-random number in 0..1.
fn rnd(salt: u64, a: i64, b: i64) -> f32 {
    hash01(salt, a, b) as f32
}

/// A fresh Rapier world: default solver settings, 60 Hz, one thread. WHY one thread: the game server will share
/// its CPU with other work, and one thread is far less disturbed by other programs running at the same time.
fn new_world() -> PhysicsWorld {
    let mut w = PhysicsWorld::new();
    w.gravity = Vector::new(0.0, -9.81);
    w.integration_parameters.dt = 1.0 / 60.0;
    w.configure_thread_pool(1).expect("thread pool");
    w
}

/// The middle value of some measurements (robust against a few runs slowed down by other programs).
fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// Mean of some numbers.
fn mean(v: &[f64]) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.iter().sum::<f64>() / v.len() as f64
}

/// A time in seconds, or "never" (∞ is how "never" is stored, so medians still work).
fn secs(v: f64) -> String {
    if v.is_finite() {
        format!("{v:.1}")
    } else {
        "never".into()
    }
}

/// Which chunk (8×8 blocks, as in the game) a block belongs to.
fn chunk_of(b: [i32; 2]) -> [i32; 2] {
    [b[0].div_euclid(CHUNK_VOXELS), b[1].div_euclid(CHUNK_VOXELS)]
}

/// Prints a Markdown table (so results can be pasted straight into the results note).
fn table(headers: &[&str], rows: &[Vec<String>]) {
    println!("| {} |", headers.join(" | "));
    println!("|{}", "---|".repeat(headers.len()));
    for r in rows {
        println!("| {} |", r.join(" | "));
    }
    println!();
}

/// Raw results, appended to a tab-separated file as `question<TAB>key=value<TAB>key=value…` lines.
struct Out {
    file: Option<std::fs::File>,
}

impl Out {
    fn row(&mut self, q: &str, fields: &[(&str, String)]) {
        if let Some(f) = &mut self.file {
            let cols: Vec<String> = fields.iter().map(|(k, v)| format!("{k}={v}")).collect();
            writeln!(f, "{q}\t{}", cols.join("\t")).expect("write results");
        }
    }
}

// =====================================================================================================
// Merging blocks into rectangles
// =====================================================================================================

/// Greedy-merge grid cells into a few axis-aligned rectangles `[x, y, width, height]` (in cells).
///
/// How: scan rows bottom-up, left to right. From each cell not yet covered, grow right as far as the row allows,
/// then grow that run upward while the whole run above is filled and uncovered. Not the fewest possible
/// rectangles (that's a harder problem), but close for blocky shapes, and fast: every cell is visited a few
/// times.
fn merge_rects(cells: &[[i32; 2]]) -> Vec<[i32; 4]> {
    let minx = cells.iter().map(|c| c[0]).min().unwrap();
    let miny = cells.iter().map(|c| c[1]).min().unwrap();
    let maxx = cells.iter().map(|c| c[0]).max().unwrap();
    let maxy = cells.iter().map(|c| c[1]).max().unwrap();
    let (w, h) = ((maxx - minx + 1) as usize, (maxy - miny + 1) as usize);
    let mut filled = vec![false; w * h];
    for c in cells {
        filled[(c[1] - miny) as usize * w + (c[0] - minx) as usize] = true;
    }
    let mut used = vec![false; w * h];
    let mut out = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if !filled[i] || used[i] {
                continue;
            }
            let mut rw = 1;
            while x + rw < w && filled[i + rw] && !used[i + rw] {
                rw += 1;
            }
            let mut rh = 1;
            'grow: while y + rh < h {
                for xx in x..x + rw {
                    let k = (y + rh) * w + xx;
                    if !filled[k] || used[k] {
                        break 'grow;
                    }
                }
                rh += 1;
            }
            for yy in y..y + rh {
                for xx in x..x + rw {
                    used[yy * w + xx] = true;
                }
            }
            out.push([minx + x as i32, miny + y as i32, rw as i32, rh as i32]);
        }
    }
    out
}

// =====================================================================================================
// Falling pieces (bodies)
// =====================================================================================================

/// How a falling piece's collider is made (question 1).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BodyShape {
    /// (a) A compound of one 0.5 m box per block (what physbench uses today).
    Blocks,
    /// (b) One parry `Voxels` shape holding all the piece's blocks.
    Voxels,
    /// (c) The block grid greedy-merged into as few boxes as `merge_rects` finds, as a compound.
    Rects,
    /// (c) again, with the piece's OUTLINE pulled in by 1 cm ([`INSET`]). WHY: a piece exactly as wide as the
    /// hole under it (a pillar dropping into its own shaft) otherwise rests on the hole's corners (q1 exact-fit
    /// test).
    RectsInset,
}

/// How much smaller than its blocks an inset collider is, on each side (m). 1 cm = 0.16 px.
const INSET: f32 = 0.01;

impl BodyShape {
    const ALL: [BodyShape; 4] = [
        BodyShape::Blocks,
        BodyShape::Voxels,
        BodyShape::Rects,
        BodyShape::RectsInset,
    ];
    fn name(self) -> &'static str {
        match self {
            BodyShape::Blocks => "block boxes",
            BodyShape::Voxels => "voxels",
            BodyShape::Rects => "merged rects",
            BodyShape::RectsInset => "merged rects, 1 cm inset",
        }
    }
}

/// A falling piece before it exists in Rapier: its blocks (world grid cells, y up) and how it starts moving.
#[derive(Clone, Debug)]
struct PieceDef {
    cells: Vec<[i32; 2]>,
    angle: f32,
    vx: f32,
    vy: f32,
    spin: f32,
}

impl PieceDef {
    fn still(cells: Vec<[i32; 2]>) -> PieceDef {
        PieceDef {
            cells,
            angle: 0.0,
            vx: 0.0,
            vy: 0.0,
            spin: 0.0,
        }
    }
}

/// A piece inside Rapier: its body, its block centres in the body's own frame, and its radius.
struct Piece {
    h: RigidBodyHandle,
    local: Vec<Vector>,
    /// Farthest block corner from the centre (m): turns spin into the speed of the piece's edge.
    radius: f32,
}

/// One piece's collider, positioned relative to the body's centre (the average of its block cells, which is
/// where physbench's `body_from_cells` puts the body). Returns the collider and how many sub-shapes it has.
fn piece_collider(shape: BodyShape, cells: &[[i32; 2]]) -> (Collider, usize) {
    let n = cells.len() as f32;
    let cx = cells.iter().map(|c| c[0] as f32).sum::<f32>() / n;
    let cy = cells.iter().map(|c| c[1] as f32).sum::<f32>() / n;
    let half = BLOCK_M / 2.0;
    let (builder, parts) = match shape {
        BodyShape::Blocks => {
            if cells.len() == 1 {
                (ColliderBuilder::cuboid(half, half), 1)
            } else {
                let parts: Vec<(Pose, SharedShape)> = cells
                    .iter()
                    .map(|c| {
                        let at =
                            Vector::new((c[0] as f32 - cx) * BLOCK_M, (c[1] as f32 - cy) * BLOCK_M);
                        (Pose::from_translation(at), SharedShape::cuboid(half, half))
                    })
                    .collect();
                (ColliderBuilder::compound(parts), cells.len())
            }
        }
        BodyShape::Voxels => {
            // Voxel keys start at 0 for the lowest, leftmost cell; voxel (i, j) covers [i, i+1] × [j, j+1] blocks
            // in the collider's frame. Shifting the collider by (min − centre − ½) blocks puts each voxel's centre
            // exactly where body_from_cells puts that block.
            let minx = cells.iter().map(|c| c[0]).min().unwrap();
            let miny = cells.iter().map(|c| c[1]).min().unwrap();
            let keys: Vec<IVector> = cells
                .iter()
                .map(|c| IVector::new(c[0] - minx, c[1] - miny))
                .collect();
            let at = Vector::new(
                (minx as f32 - 0.5 - cx) * BLOCK_M,
                (miny as f32 - 0.5 - cy) * BLOCK_M,
            );
            (
                ColliderBuilder::voxels(Vector::new(BLOCK_M, BLOCK_M), &keys).translation(at),
                1,
            )
        }
        BodyShape::Rects | BodyShape::RectsInset => {
            let rects = merge_rects(cells);
            let set: HashSet<[i32; 2]> = cells.iter().copied().collect();
            // Inset only the sides on the piece's OUTLINE (no block of the piece beyond any part of that side).
            // WHY not every side: insetting sides shared between two rectangles of the same piece would open
            // 2 cm slots inside the piece that other pieces' corners can catch in.
            let inset_sides = |r: &[i32; 4]| -> [f32; 4] {
                if shape != BodyShape::RectsInset {
                    return [0.0; 4];
                }
                let free =
                    |mut it: Box<dyn Iterator<Item = [i32; 2]>>| it.all(|c| !set.contains(&c));
                let (x, y, w, h) = (r[0], r[1], r[2], r[3]);
                [
                    if free(Box::new((y..y + h).map(move |j| [x - 1, j]))) {
                        INSET
                    } else {
                        0.0
                    }, // left
                    if free(Box::new((y..y + h).map(move |j| [x + w, j]))) {
                        INSET
                    } else {
                        0.0
                    }, // right
                    if free(Box::new((x..x + w).map(move |i| [i, y - 1]))) {
                        INSET
                    } else {
                        0.0
                    }, // bottom
                    if free(Box::new((x..x + w).map(move |i| [i, y + h]))) {
                        INSET
                    } else {
                        0.0
                    }, // top
                ]
            };
            // A rectangle over cells x..x+w has its centre at x + w/2 − ½ in "cell centre" units; insets move
            // its sides in and its centre by half the difference.
            let part = |r: &[i32; 4]| {
                let [l, rt, b, t] = inset_sides(r);
                let at = Vector::new(
                    (r[0] as f32 + r[2] as f32 / 2.0 - 0.5 - cx) * BLOCK_M + (l - rt) / 2.0,
                    (r[1] as f32 + r[3] as f32 / 2.0 - 0.5 - cy) * BLOCK_M + (b - t) / 2.0,
                );
                let (hx, hy) = (
                    r[2] as f32 * half - (l + rt) / 2.0,
                    r[3] as f32 * half - (b + t) / 2.0,
                );
                (Pose::from_translation(at), SharedShape::cuboid(hx, hy))
            };
            if rects.len() == 1 {
                let (pose, s) = part(&rects[0]);
                (ColliderBuilder::new(s).position(pose), 1)
            } else {
                (
                    ColliderBuilder::compound(rects.iter().map(part).collect()),
                    rects.len(),
                )
            }
        }
    };
    (builder.density(DENSITY).build(), parts)
}

/// Put a piece into the world. `x_shift` (m) moves it sideways (used to place copies at the wrap seam).
/// Returns the piece, the collider build time and the insert time (µs), and the number of sub-shapes.
fn add_piece(
    w: &mut PhysicsWorld,
    shape: BodyShape,
    p: &PieceDef,
    x_shift: f32,
) -> (Piece, f64, f64, usize) {
    let def = body_from_cells(0, Kind::Cluster, &p.cells, DENSITY);
    let t0 = Instant::now();
    let (collider, parts) = piece_collider(shape, &p.cells);
    let build_us = t0.elapsed().as_secs_f64() * 1e6;
    let rb = RigidBodyBuilder::dynamic()
        .translation(Vector::new(def.x + x_shift, def.y))
        .rotation(p.angle)
        .linvel(Vector::new(p.vx, p.vy))
        .angvel(p.spin);
    let t1 = Instant::now();
    let (h, _) = w.insert(rb, collider);
    let insert_us = t1.elapsed().as_secs_f64() * 1e6;
    let local: Vec<Vector> = def.blocks.iter().map(|b| Vector::new(b[0], b[1])).collect();
    let radius = local.iter().map(|v| v.length()).fold(0.0, f32::max) + BLOCK_M * 0.71;
    (Piece { h, local, radius }, build_us, insert_us, parts)
}

/// Every piece's state, in the form physbench's harness uses (so its fingerprint can be reused).
fn states(w: &PhysicsWorld, pieces: &[Piece]) -> Vec<BodyState> {
    pieces
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let rb = &w.bodies[p.h];
            let (t, v) = (rb.translation(), rb.linvel());
            BodyState {
                id: i as u32,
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

/// How many pieces have a block whose centre is inside solid terrain (sunk in by half a block or more: stuck
/// or tunnelled), and how many blocks that is. `wrap`: the planet width in blocks, when x wraps round.
fn sunk(
    w: &PhysicsWorld,
    pieces: &[Piece],
    solid: &HashSet<[i32; 2]>,
    wrap: Option<i32>,
) -> (usize, usize) {
    let (mut np, mut nb) = (0, 0);
    for p in pieces {
        let pose = w.bodies[p.h].position();
        let mut any = false;
        for l in &p.local {
            let c = pose.transform_point(*l);
            let mut cx = (c.x / BLOCK_M).floor() as i32;
            if let Some(wb) = wrap {
                cx = cx.rem_euclid(wb);
            }
            if solid.contains(&[cx, (c.y / BLOCK_M).floor() as i32]) {
                nb += 1;
                any = true;
            }
        }
        np += any as usize;
    }
    (np, nb)
}

/// Overlap check from Rapier's own contacts: the deepest penetration between two pieces and between a piece
/// and terrain (m), and how many touching pairs overlap by more than 5 cm.
fn overlaps(w: &PhysicsWorld) -> (f32, f32, usize) {
    let (mut bb, mut bt, mut n) = (0.0f32, 0.0f32, 0);
    for pair in w.narrow_phase.contact_pairs() {
        if !pair.has_any_active_contact() {
            continue;
        }
        let Some((_, c)) = pair.find_deepest_contact() else {
            continue;
        };
        let pen = (-c.dist).max(0.0);
        let body = |h| w.colliders.get(h).and_then(|c| c.parent()).is_some();
        if body(pair.collider1) && body(pair.collider2) {
            bb = bb.max(pen);
        } else {
            bt = bt.max(pen);
        }
        n += (pen > 0.05) as usize;
    }
    (bb, bt, n)
}

/// Move every piece whose centre crossed an end of the strip by one planet width, keeping its velocity.
/// Returns how many moved. WHY read first and only then `get_mut`: Rapier records every body fetched with
/// `get_mut` as "changed" and re-processes it next step, so touching all bodies every step would cost time.
fn wrap_pieces(w: &mut PhysicsWorld, pieces: &[Piece], width_m: f32) -> usize {
    let mut n = 0;
    for p in pieces {
        let t = w.bodies[p.h].translation();
        let nx = if t.x < 0.0 {
            t.x + width_m
        } else if t.x >= width_m {
            t.x - width_m
        } else {
            continue;
        };
        w.bodies
            .get_mut(p.h)
            .unwrap()
            .set_translation(Vector::new(nx, t.y), false);
        n += 1;
    }
    n
}

/// Cut a region into `count` pieces of `min..=max` blocks, the way a break-up might look: each piece grows
/// from the lowest, leftmost free cell by a random flood fill. The region is `width` blocks wide from `x0`, its
/// bottom is `gap` blocks above the highest ground under it (`top(x)` = highest solid row of column x), and it
/// grows upward as needed. Pieces start touching their neighbours, as they would when something breaks apart.
// WHY the allow: every argument is a plain number describing the test layout; a struct would only add noise.
#[allow(clippy::too_many_arguments)]
fn partition(
    count: usize,
    min: usize,
    max: usize,
    x0: i32,
    width: i32,
    top: &dyn Fn(i32) -> i32,
    gap: i32,
    salt: u64,
) -> Vec<Vec<[i32; 2]>> {
    let floor = (x0..x0 + width).map(top).max().unwrap() + 1 + gap;
    let inside = |c: [i32; 2]| c[0] >= x0 && c[0] < x0 + width && c[1] >= floor;
    let mut taken: HashSet<[i32; 2]> = HashSet::new();
    let mut pieces = Vec::new();
    let (mut x, mut y) = (x0, floor);
    while pieces.len() < count {
        while taken.contains(&[x, y]) {
            x += 1;
            if x >= x0 + width {
                x = x0;
                y += 1;
            }
        }
        let id = pieces.len() as i64;
        let want = min + ((rnd(salt, id, 0) * (max - min + 1) as f32) as usize).min(max - min);
        let mut cells = vec![[x, y]];
        taken.insert([x, y]);
        let mut frontier: Vec<[i32; 2]> = Vec::new();
        let mut k = 1i64;
        let mut last = [x, y];
        loop {
            for n in [
                [last[0] + 1, last[1]],
                [last[0] - 1, last[1]],
                [last[0], last[1] + 1],
                [last[0], last[1] - 1],
            ] {
                if inside(n) && !taken.contains(&n) {
                    frontier.push(n);
                }
            }
            if cells.len() >= want || frontier.is_empty() {
                break;
            }
            let i =
                ((rnd(salt + 1, id, k) * frontier.len() as f32) as usize).min(frontier.len() - 1);
            k += 1;
            let c = frontier.swap_remove(i);
            if taken.contains(&c) {
                last = [i32::MIN / 2, 0]; // nothing new to add next time round
                continue;
            }
            taken.insert(c);
            cells.push(c);
            last = c;
        }
        // A seed boxed in by earlier pieces can end up too small: leave those cells empty (a gap in the
        // rubble) so every piece really is min..=max blocks.
        if cells.len() >= min {
            pieces.push(cells);
        }
    }
    pieces
}

/// The `n` solid blocks nearest `seed` (breadth-first over the grid, inside x 0..`width`, y ≥ 0): what a
/// crumble takes out of the terrain in one tick. WHY search through air too: caves would otherwise cut the
/// region short.
fn island(solid: &HashSet<[i32; 2]>, seed: [i32; 2], n: usize, width: i32) -> Vec<[i32; 2]> {
    let mut seen: HashSet<[i32; 2]> = HashSet::from([seed]);
    let mut queue = std::collections::VecDeque::from([seed]);
    let mut out = Vec::new();
    while let Some(c) = queue.pop_front() {
        if out.len() >= n {
            break;
        }
        if solid.contains(&c) {
            out.push(c);
        }
        for nb in [
            [c[0] + 1, c[1]],
            [c[0] - 1, c[1]],
            [c[0], c[1] + 1],
            [c[0], c[1] - 1],
        ] {
            if nb[0] >= 0 && nb[0] < width && nb[1] >= 0 && seen.insert(nb) {
                queue.push_back(nb);
            }
        }
    }
    out
}

// =====================================================================================================
// Terrain colliders
// =====================================================================================================

/// How terrain becomes colliders, and how a dig updates them (question 2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TerrainMode {
    /// One parry `Voxels` collider per 8×8-block chunk; a dig throws the chunk's collider away and builds a new
    /// one (what physbench's Rapier backend does today).
    VoxRebuild,
    /// One `Voxels` collider per chunk; a dig switches voxels off inside the existing shape (`set_voxel`).
    VoxInPlace,
    /// One compound of block-sized boxes per chunk, rebuilt on a dig.
    BoxRebuild,
    /// One compound of merged rectangles per chunk, rebuilt on a dig.
    RectRebuild,
    /// ONE `Voxels` collider for all the terrain, edited in place (parry splits it into 16×16 chunks inside).
    WorldVox,
    /// One `Voxels` collider per chunk, LINKED: each chunk's shape knows the voxels just across its borders
    /// (parry's `combine_voxel_states`), so chunk borders aren't edges pieces can catch on. A dig edits in place
    /// and tells the neighbouring chunk (`propagate_voxel_change`) when the block was on a border.
    VoxLinked,
}

impl TerrainMode {
    const ALL: [TerrainMode; 6] = [
        TerrainMode::VoxRebuild,
        TerrainMode::VoxInPlace,
        TerrainMode::VoxLinked,
        TerrainMode::BoxRebuild,
        TerrainMode::RectRebuild,
        TerrainMode::WorldVox,
    ];
    fn name(self) -> &'static str {
        match self {
            TerrainMode::VoxRebuild => "voxels, rebuild chunk",
            TerrainMode::VoxInPlace => "voxels, edit in place",
            TerrainMode::VoxLinked => "linked voxels, edit in place",
            TerrainMode::BoxRebuild => "block boxes, rebuild chunk",
            TerrainMode::RectRebuild => "merged rects, rebuild chunk",
            TerrainMode::WorldVox => "one world voxels, edit in place",
        }
    }
}

/// Tell each chunk's `Voxels` shape about the voxels just across its borders (parry's `combine_voxel_states`),
/// so faces between chunks count as inside faces. WHY: without this every chunk border is an edge that sliding
/// pieces can catch on (q3 measures it). `wrap`: planet width in blocks, to link the last chunk column with
/// the first one across the seam.
fn link_chunks(shapes: &mut BTreeMap<[i32; 2], Voxels>, wrap: Option<i32>) {
    let keys: Vec<[i32; 2]> = shapes.keys().copied().collect();
    for k in keys {
        let mut pairs = vec![([k[0], k[1] + 1], IVector::ZERO)];
        match wrap {
            // The right neighbour of the last column is column 0; its voxel (0, y) is (width, y) seen from here.
            Some(wb) if k[0] == wb / CHUNK_VOXELS - 1 => {
                pairs.push(([0, k[1]], IVector::new(wb, 0)))
            }
            _ => pairs.push(([k[0] + 1, k[1]], IVector::ZERO)),
        }
        for (nk, shift) in pairs {
            if nk == k {
                continue;
            }
            let Some(mut other) = shapes.remove(&nk) else {
                continue;
            };
            shapes
                .get_mut(&k)
                .unwrap()
                .combine_voxel_states(&mut other, shift);
            shapes.insert(nk, other);
        }
    }
}

/// The collider shape for one chunk's blocks. Positions are in world blocks, so the collider sits at the origin.
fn chunk_shape(mode: TerrainMode, blocks: &[[i32; 2]]) -> SharedShape {
    let half = BLOCK_M / 2.0;
    match mode {
        TerrainMode::BoxRebuild => SharedShape::compound(
            blocks
                .iter()
                .map(|b| {
                    let at =
                        Vector::new((b[0] as f32 + 0.5) * BLOCK_M, (b[1] as f32 + 0.5) * BLOCK_M);
                    (Pose::from_translation(at), SharedShape::cuboid(half, half))
                })
                .collect(),
        ),
        TerrainMode::RectRebuild => SharedShape::compound(
            merge_rects(blocks)
                .iter()
                .map(|r| {
                    let at = Vector::new(
                        (r[0] as f32 + r[2] as f32 / 2.0) * BLOCK_M,
                        (r[1] as f32 + r[3] as f32 / 2.0) * BLOCK_M,
                    );
                    (
                        Pose::from_translation(at),
                        SharedShape::cuboid(r[2] as f32 * half, r[3] as f32 * half),
                    )
                })
                .collect(),
        ),
        _ => {
            let keys: Vec<IVector> = blocks.iter().map(|b| IVector::new(b[0], b[1])).collect();
            SharedShape::voxels(Vector::new(BLOCK_M, BLOCK_M), &keys)
        }
    }
}

/// One terrain chunk: its collider, any ghost copies (at the wrap seam), and its solid blocks.
struct Chunk {
    collider: Option<ColliderHandle>,
    ghosts: Vec<ColliderHandle>,
    blocks: HashSet<[i32; 2]>,
}

/// The terrain as colliders, kept in step with a set of solid blocks.
struct Terrain {
    mode: TerrainMode,
    solid: HashSet<[i32; 2]>,
    chunks: HashMap<[i32; 2], Chunk>,
    world_collider: Option<ColliderHandle>,
    /// Wrap seam ghosts: (planet width in blocks, chunk columns copied past each end). None = no ghosts.
    ghosts: Option<(i32, i32)>,
}

impl Terrain {
    /// Build the colliders. Returns the terrain and how long building took (ms).
    /// WHY chunks are visited in sorted order: Rapier's results depend on insertion order, and a fixed order
    /// keeps every run identical (the "same result every round" check).
    fn build(
        w: &mut PhysicsWorld,
        mode: TerrainMode,
        solid: HashSet<[i32; 2]>,
        ghosts: Option<(i32, i32)>,
    ) -> (Terrain, f64) {
        let t0 = Instant::now();
        let mut t = Terrain {
            mode,
            solid,
            chunks: HashMap::new(),
            world_collider: None,
            ghosts,
        };
        if mode == TerrainMode::WorldVox {
            let mut keys: Vec<IVector> = t.solid.iter().map(|b| IVector::new(b[0], b[1])).collect();
            keys.sort_by_key(|v| (v.x, v.y));
            let c = ColliderBuilder::voxels(Vector::new(BLOCK_M, BLOCK_M), &keys);
            t.world_collider = Some(w.insert_collider(c, None));
        } else {
            let mut map: BTreeMap<[i32; 2], HashSet<[i32; 2]>> = BTreeMap::new();
            for b in &t.solid {
                map.entry(chunk_of(*b)).or_default().insert(*b);
            }
            // Linked mode builds every chunk's Voxels first, links neighbours, and only then makes colliders.
            let mut linked: BTreeMap<[i32; 2], Voxels> = BTreeMap::new();
            if mode == TerrainMode::VoxLinked {
                for (key, blocks) in &map {
                    let mut keys: Vec<IVector> =
                        blocks.iter().map(|b| IVector::new(b[0], b[1])).collect();
                    keys.sort_by_key(|v| (v.x, v.y));
                    linked.insert(*key, Voxels::new(Vector::new(BLOCK_M, BLOCK_M), &keys));
                }
                link_chunks(&mut linked, ghosts.map(|g| g.0));
            }
            for (key, blocks) in map {
                let mut chunk = Chunk {
                    collider: None,
                    ghosts: vec![],
                    blocks,
                };
                match linked.remove(&key) {
                    Some(v) => t.insert_shape(w, key, &mut chunk, SharedShape::new(v)),
                    None => t.insert_chunk_colliders(w, key, &mut chunk),
                }
                t.chunks.insert(key, chunk);
            }
        }
        (t, t0.elapsed().as_secs_f64() * 1000.0)
    }

    /// Where this chunk's ghost copies go (x offsets in metres): one planet width to the right for the first
    /// chunk columns, one planet width to the left for the last ones.
    fn ghost_offsets(&self, key: [i32; 2]) -> Vec<f32> {
        let Some((width, g)) = self.ghosts else {
            return vec![];
        };
        let cols = width / CHUNK_VOXELS;
        let w_m = width as f32 * BLOCK_M;
        let mut v = vec![];
        if key[0] < g {
            v.push(w_m);
        }
        if key[0] >= cols - g {
            v.push(-w_m);
        }
        v
    }

    /// Build one chunk's collider (plus ghosts). Ghosts share the same shape in memory, so they cost only an
    /// insert. (Editing a shared shape in place would copy it first, so in-place mode isn't used with ghosts.)
    fn insert_chunk_colliders(&self, w: &mut PhysicsWorld, key: [i32; 2], chunk: &mut Chunk) {
        if chunk.blocks.is_empty() {
            return;
        }
        let mut list: Vec<[i32; 2]> = chunk.blocks.iter().copied().collect();
        list.sort();
        self.insert_shape(w, key, chunk, chunk_shape(self.mode, &list));
    }

    /// Insert a ready-made chunk shape (plus its ghosts).
    fn insert_shape(
        &self,
        w: &mut PhysicsWorld,
        key: [i32; 2],
        chunk: &mut Chunk,
        shape: SharedShape,
    ) {
        for off in self.ghost_offsets(key) {
            let c = ColliderBuilder::new(shape.clone()).translation(Vector::new(off, 0.0));
            chunk.ghosts.push(w.insert_collider(c, None));
        }
        chunk.collider = Some(w.insert_collider(ColliderBuilder::new(shape), None));
    }

    /// Remove blocks (a dig, or a crumble taking an island out of the terrain) and update the colliders.
    /// Returns how many chunks were touched. Never wakes bodies itself: whatever waking happens is Rapier's.
    fn remove(&mut self, w: &mut PhysicsWorld, blocks: &[[i32; 2]]) -> usize {
        let mut by_chunk: BTreeMap<[i32; 2], Vec<[i32; 2]>> = BTreeMap::new();
        for b in blocks {
            if self.solid.remove(b) {
                by_chunk.entry(chunk_of(*b)).or_default().push(*b);
            }
        }
        match self.mode {
            TerrainMode::WorldVox => {
                if let Some(h) = self.world_collider
                    && !by_chunk.is_empty()
                {
                    let vox = w
                        .colliders
                        .get_mut(h)
                        .unwrap()
                        .shape_mut()
                        .as_voxels_mut()
                        .unwrap();
                    for b in by_chunk.values().flatten() {
                        vox.set_voxel(IVector::new(b[0], b[1]), false);
                    }
                }
            }
            TerrainMode::VoxInPlace | TerrainMode::VoxLinked => {
                let mut emptied = Vec::new();
                for (key, list) in &by_chunk {
                    let chunk = self.chunks.get_mut(key).unwrap();
                    for b in list {
                        chunk.blocks.remove(b);
                    }
                    let Some(h) = chunk.collider else { continue };
                    let vox = w
                        .colliders
                        .get_mut(h)
                        .unwrap()
                        .shape_mut()
                        .as_voxels_mut()
                        .unwrap();
                    for b in list {
                        vox.set_voxel(IVector::new(b[0], b[1]), false);
                    }
                    if chunk.blocks.is_empty() {
                        emptied.push(*key);
                    }
                }
                if self.mode == TerrainMode::VoxLinked {
                    // A removed block on a chunk border: the neighbouring chunk still thinks that face is an
                    // inside face, so tell it (or pieces could sink into its side). Done before emptied
                    // colliders are removed, because the edited shape is what tells the neighbour.
                    for b in by_chunk.values().flatten() {
                        let k = chunk_of(*b);
                        for nb in [
                            [b[0] + 1, b[1]],
                            [b[0] - 1, b[1]],
                            [b[0], b[1] + 1],
                            [b[0], b[1] - 1],
                        ] {
                            let nk = chunk_of(nb);
                            if nk == k || !self.solid.contains(&nb) {
                                continue;
                            }
                            let (Some(h1), Some(h2)) = (
                                self.chunks.get(&k).and_then(|c| c.collider),
                                self.chunks.get(&nk).and_then(|c| c.collider),
                            ) else {
                                continue;
                            };
                            let (Some(c1), Some(c2)) = w.colliders.get_pair_mut(h1, h2) else {
                                continue;
                            };
                            let v1 = c1.shape_mut().as_voxels_mut().unwrap();
                            let v2 = c2.shape_mut().as_voxels_mut().unwrap();
                            v1.propagate_voxel_change(v2, IVector::new(b[0], b[1]), IVector::ZERO);
                        }
                    }
                }
                for key in emptied {
                    // An empty Voxels shape has no sensible bounding box: remove the collider instead.
                    let chunk = self.chunks.get_mut(&key).unwrap();
                    if let Some(h) = chunk.collider.take() {
                        w.remove_collider(h);
                    }
                }
            }
            _ => {
                for (key, list) in &by_chunk {
                    let mut chunk = self.chunks.remove(key).unwrap();
                    for b in list {
                        chunk.blocks.remove(b);
                    }
                    if let Some(h) = chunk.collider.take() {
                        w.remove_collider(h);
                    }
                    for g in chunk.ghosts.drain(..) {
                        w.remove_collider(g);
                    }
                    self.insert_chunk_colliders(w, *key, &mut chunk);
                    self.chunks.insert(*key, chunk);
                }
            }
        }
        by_chunk.len()
    }

    /// How many terrain colliders exist (ghosts included).
    fn collider_count(&self) -> usize {
        if self.world_collider.is_some() {
            return 1;
        }
        self.chunks
            .values()
            .map(|c| c.collider.is_some() as usize + c.ghosts.len())
            .sum()
    }

    /// Highest solid row of a column (or -1).
    fn top(&self, x: i32, from: i32) -> i32 {
        (0..=from)
            .rev()
            .find(|j| self.solid.contains(&[x, *j]))
            .unwrap_or(-1)
    }
}

// =====================================================================================================
// Question 1: body colliders
// =====================================================================================================

/// A falling-pieces test: terrain, pieces, and how long to run.
struct Case {
    name: String,
    about: String,
    terrain: HashSet<[i32; 2]>,
    pieces: Vec<PieceDef>,
    steps: u32,
}

/// The four collapse sizes from the plan, all on real planet terrain (seed 1, 200 columns from the middle).
fn q1_cases() -> Vec<Case> {
    let width = 200;
    let (terrain, tops) = planet_terrain(width);
    let top = |x: i32| tops[x.clamp(0, width - 1) as usize];
    let mut cases = Vec::new();

    // 1. A 2×30-block tower, one body, tipped 4.6° and one block up, so it lands on a corner and topples.
    let x = (0..40)
        .flat_map(|d| [100 + d, 100 - d])
        .find(|&x| top(x) == top(x + 1))
        .unwrap_or(100);
    let base = top(x).max(top(x + 1)) + 2;
    let cells: Vec<[i32; 2]> = (0..2)
        .flat_map(|i| (0..30).map(move |j| [x + i, base + j]))
        .collect();
    cases.push(Case {
        name: "tower-2x30".into(),
        about: "one 2×30-block tower (60 blocks) tips over".into(),
        terrain: terrain.clone(),
        pieces: vec![PieceDef {
            angle: 0.08,
            ..PieceDef::still(cells)
        }],
        steps: 1200,
    });

    // 2. 20 pieces of 5–60 blocks (a cliff overhang breaking up).
    let p20 = partition(20, 5, 60, 85, 30, &top, 2, 101);
    cases.push(Case {
        name: "pieces-20".into(),
        about: "20 pieces of 5–60 blocks fall from 1 m".into(),
        terrain: terrain.clone(),
        pieces: p20.into_iter().map(PieceDef::still).collect(),
        steps: 1200,
    });

    // 3. 200 pieces of 1–20 blocks (a big cave-ceiling collapse, or explosion debris).
    let p200 = partition(200, 1, 20, 70, 60, &top, 2, 202);
    cases.push(Case {
        name: "pieces-200".into(),
        about: "200 pieces of 1–20 blocks fall from 1 m".into(),
        terrain: terrain.clone(),
        pieces: p200.into_iter().map(PieceDef::still).collect(),
        steps: 1200,
    });

    // 4. One slab of exactly 400 blocks: 44×10 with a ragged underside (40 cells missing from the bottom two
    //    rows, like a cave ceiling), dropped 2 m flat.
    let x0 = 78;
    let floor = (x0..x0 + 44).map(top).max().unwrap() + 1 + 4;
    let mut bottom: Vec<i32> = (0..44).collect();
    bottom.sort_by(|a, b| rnd(303, *a as i64, 0).total_cmp(&rnd(303, *b as i64, 0)));
    let gone0: HashSet<i32> = bottom[..30].iter().copied().collect();
    let mut second: Vec<i32> = gone0.iter().copied().collect();
    second.sort_by(|a, b| rnd(304, *a as i64, 0).total_cmp(&rnd(304, *b as i64, 0)));
    let gone1: HashSet<i32> = second[..10].iter().copied().collect();
    let mut cells = Vec::new();
    for i in 0..44 {
        for j in 0..10 {
            if (j == 0 && gone0.contains(&i)) || (j == 1 && gone1.contains(&i)) {
                continue;
            }
            cells.push([x0 + i, floor + j]);
        }
    }
    assert_eq!(cells.len(), 400);
    cases.push(Case {
        name: "slab-400".into(),
        about: "one 400-block slab (44×10, ragged underside) falls 2 m".into(),
        terrain,
        pieces: vec![PieceDef::still(cells)],
        steps: 1200,
    });
    cases
}

/// Everything measured for one case with one collider type.
struct Q1Res {
    case: String,
    ground: TerrainMode,
    shape: BodyShape,
    parts: usize,
    build_us: f64,
    insert_us: f64,
    ms_mean: f64,
    /// Mean over the first 5 s only, while things are still falling (later steps are almost free: asleep).
    ms_first5: f64,
    ms_p95: f64,
    ms_max: f64,
    /// run.rs's rule: every piece slower than 0.1 m/s for good (∞ = never).
    settled_s: f64,
    /// The plan's game rule: every piece's edge slower than 0.1 m/s (spin counted) for 0.5 s.
    rest_s: f64,
    /// Every piece asleep in Rapier for good.
    asleep_s: f64,
    asleep_pct: f64,
    centre_in_ground: usize,
    sunk_pieces: usize,
    fell_out: usize,
    broken: usize,
    pen_bb: f32,
    pen_bt: f32,
    overlap_pairs: usize,
    creeping: usize,
    hash: u64,
}

/// Run one case with one body collider type, on voxel chunk terrain (`ground`: plain, as physbench, or linked).
fn run_q1(case: &Case, shape: BodyShape, ground: TerrainMode) -> Q1Res {
    let mut w = new_world();
    let (terrain, _) = Terrain::build(&mut w, ground, case.terrain.clone(), None);
    let mut pieces = Vec::new();
    let (mut build_us, mut insert_us, mut parts) = (0.0, 0.0, 0);
    for p in &case.pieces {
        let (piece, b, i, n) = add_piece(&mut w, shape, p, 0.0);
        pieces.push(piece);
        build_us += b;
        insert_us += i;
        parts += n;
    }
    let mut times = Vec::with_capacity(case.steps as usize);
    let (mut last_moving, mut last_edge_moving, mut last_awake) = (None, None, None);
    let mut snapshot = Vec::new();
    for step in 0..case.steps {
        let t0 = Instant::now();
        w.step();
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
        let st = states(&w, &pieces);
        if st.iter().any(|s| s.speed() >= MOVING) {
            last_moving = Some(step);
        }
        if st
            .iter()
            .zip(&pieces)
            .any(|(s, p)| s.speed() + s.spin.abs() * p.radius >= MOVING)
        {
            last_edge_moving = Some(step);
        }
        if st.iter().any(|s| !s.sleeping) {
            last_awake = Some(step);
        }
        if step + 120 == case.steps {
            snapshot = st;
        }
    }
    let end = states(&w, &pieces);
    let when = |last: Option<u32>, extra: f64| match last {
        None => 0.0,
        Some(s) if s + 1 < case.steps => (s + 1) as f64 / HZ + extra,
        Some(_) => f64::INFINITY,
    };
    let mut sorted = times.clone();
    sorted.sort_by(f64::total_cmp);
    let (pen_bb, pen_bt, overlap_pairs) = overlaps(&w);
    let centre_in_ground = end
        .iter()
        .filter(|s| {
            terrain.solid.contains(&[
                (s.x / BLOCK_M).floor() as i32,
                (s.y / BLOCK_M).floor() as i32,
            ])
        })
        .count();
    Q1Res {
        case: case.name.clone(),
        ground,
        shape,
        parts,
        build_us,
        insert_us,
        ms_mean: mean(&times),
        ms_first5: mean(&times[..300.min(times.len())]),
        ms_p95: sorted[sorted.len() * 95 / 100],
        ms_max: *sorted.last().unwrap(),
        settled_s: when(last_moving, 0.0),
        rest_s: when(last_edge_moving, 0.5),
        asleep_s: when(last_awake, 0.0),
        asleep_pct: 100.0 * end.iter().filter(|s| s.sleeping).count() as f64 / end.len() as f64,
        centre_in_ground,
        sunk_pieces: sunk(&w, &pieces, &terrain.solid, None).0,
        fell_out: end.iter().filter(|s| s.y < -5.0).count(),
        broken: end
            .iter()
            .filter(|s| !(s.x.is_finite() && s.y.is_finite() && s.angle.is_finite()))
            .count(),
        pen_bb,
        pen_bt,
        overlap_pairs,
        // "Creeping": moved more than 1 cm during the last 2 s (should be resting by then).
        creeping: snapshot
            .iter()
            .zip(&end)
            .filter(|(a, b)| ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt() > 0.01)
            .count(),
        hash: fingerprint(&end),
    }
}

/// Collider build time only (no world): µs per piece, building every piece of the case many times.
fn build_bench(case: &Case, shape: BodyShape) -> f64 {
    let reps = (4000 / case.pieces.len()).max(20);
    let t = Instant::now();
    for _ in 0..reps {
        for p in &case.pieces {
            std::hint::black_box(piece_collider(shape, &p.cells));
        }
    }
    t.elapsed().as_secs_f64() * 1e6 / (reps * case.pieces.len()) as f64
}

/// Piece sizes for the exact-fit test (width × height in blocks).
const FIT_SIZES: [(i32, i32); 5] = [(1, 1), (2, 2), (4, 1), (3, 2), (6, 3)];

/// Grid-aligned pieces dropped from one block up onto holes exactly their own width and 4 blocks deep (a block
/// game does this all the time: a 2-wide piece above a 2-wide shaft). Returns how far each piece dropped (m);
/// all the way in is 2.5 m. WHY: box edges meeting box edges exactly can catch on each other.
fn fit_test(body: BodyShape, ground: TerrainMode) -> Vec<f32> {
    let mut w = new_world();
    let mut solid = flat_terrain(160); // rows 0–5 solid, so the ground top is y = 3 m
    let mut defs = Vec::new();
    for (k, (pw, ph)) in FIT_SIZES.iter().enumerate() {
        let x = 20 + 15 * k as i32;
        for i in x..x + pw {
            for j in 2..6 {
                solid.remove(&[i, j]);
            }
        }
        let cells: Vec<[i32; 2]> = (x..x + pw)
            .flat_map(|i| (7..7 + ph).map(move |j| [i, j]))
            .collect();
        defs.push(cells);
    }
    let _ = Terrain::build(&mut w, ground, solid, None);
    let pieces: Vec<(f32, Piece)> = defs
        .iter()
        .map(|c| {
            let p = add_piece(&mut w, body, &PieceDef::still(c.clone()), 0.0).0;
            (w.bodies[p.h].translation().y, p)
        })
        .collect();
    for _ in 0..180 {
        w.step();
    }
    pieces
        .iter()
        .map(|(y0, p)| y0 - w.bodies[p.h].translation().y)
        .collect()
}

/// Prints the exact-fit table for every terrain kind × piece collider.
fn fit_table(out: &mut Out) {
    println!(
        "Exact-fit holes: grid-aligned pieces dropped from 0.5 m onto holes exactly their width, 4 blocks deep. \
         Number = metres dropped (2.5 = fell all the way in; less = caught on the hole's edge).\n"
    );
    let mut rows = Vec::new();
    for ground in [
        TerrainMode::VoxRebuild,
        TerrainMode::VoxLinked,
        TerrainMode::BoxRebuild,
        TerrainMode::RectRebuild,
    ] {
        for body in BodyShape::ALL {
            let drops = fit_test(body, ground);
            let mut row = vec![ground.name().to_string(), body.name().to_string()];
            for d in &drops {
                row.push(if *d > 2.4 {
                    format!("{d:.2}")
                } else {
                    format!("**{d:.2} stuck**")
                });
            }
            out.row(
                "q1-fit",
                &[
                    ("terrain", ground.name().into()),
                    ("collider", body.name().into()),
                    (
                        "drops_m",
                        drops
                            .iter()
                            .map(|d| format!("{d:.3}"))
                            .collect::<Vec<_>>()
                            .join(","),
                    ),
                ],
            );
            rows.push(row);
        }
    }
    let labels: Vec<String> = FIT_SIZES
        .iter()
        .map(|(a, b)| format!("{a}×{b} piece"))
        .collect();
    let mut headers = vec!["terrain", "piece collider"];
    headers.extend(labels.iter().map(|s| s.as_str()));
    table(&headers, &rows);
}

fn q1(rounds: usize, out: &mut Out) {
    println!("\n## Q1. Falling pieces: block boxes vs voxels vs merged rects\n");
    let cases = q1_cases();
    for c in &cases {
        let sizes: Vec<usize> = c.pieces.iter().map(|p| p.cells.len()).collect();
        let rects: usize = c.pieces.iter().map(|p| merge_rects(&p.cells).len()).sum();
        println!(
            "- **{}**: {} — {} pieces, {}–{} blocks each, {} blocks, {} merged rects in all",
            c.name,
            c.about,
            sizes.len(),
            sizes.iter().min().unwrap(),
            sizes.iter().max().unwrap(),
            sizes.iter().sum::<usize>(),
            rects
        );
    }
    println!();
    let mut res: Vec<Q1Res> = Vec::new();
    let mut build: Vec<(String, BodyShape, f64)> = Vec::new();
    // Terrain: plain voxel chunks (as physbench today) and linked voxel chunks (see q3: no edges at borders).
    let grounds = [TerrainMode::VoxRebuild, TerrainMode::VoxLinked];
    for round in 0..rounds {
        for c in &cases {
            // The order rotates each round (A B C D, B C D A, …) so no variant always runs first.
            let n = BodyShape::ALL.len();
            for k in 0..n {
                let shape = BodyShape::ALL[(k + round) % n];
                for ground in grounds {
                    let r = run_q1(c, shape, ground);
                    eprintln!(
                        "  q1 round {round} {:<11} {:<13} {:<29} {:>7.3} ms/step first 5 s, settled {}",
                        r.case,
                        shape.name(),
                        ground.name(),
                        r.ms_first5,
                        secs(r.settled_s)
                    );
                    out.row(
                        "q1",
                        &[
                            ("case", r.case.clone()),
                            ("terrain", ground.name().into()),
                            ("collider", shape.name().into()),
                            ("round", round.to_string()),
                            ("parts", r.parts.to_string()),
                            ("build_us", format!("{:.1}", r.build_us)),
                            ("insert_us", format!("{:.1}", r.insert_us)),
                            ("ms_mean", format!("{:.4}", r.ms_mean)),
                            ("ms_first5", format!("{:.4}", r.ms_first5)),
                            ("ms_p95", format!("{:.4}", r.ms_p95)),
                            ("ms_max", format!("{:.4}", r.ms_max)),
                            ("settled_s", secs(r.settled_s)),
                            ("rest_s", secs(r.rest_s)),
                            ("asleep_s", secs(r.asleep_s)),
                            ("asleep_pct", format!("{:.0}", r.asleep_pct)),
                            ("centre_in_ground", r.centre_in_ground.to_string()),
                            ("sunk_pieces", r.sunk_pieces.to_string()),
                            ("fell_out", r.fell_out.to_string()),
                            ("broken", r.broken.to_string()),
                            ("pen_body_body_m", format!("{:.4}", r.pen_bb)),
                            ("pen_body_terrain_m", format!("{:.4}", r.pen_bt)),
                            ("overlap_pairs", r.overlap_pairs.to_string()),
                            ("creeping", r.creeping.to_string()),
                            ("hash", format!("{:016x}", r.hash)),
                        ],
                    );
                    res.push(r);
                }
                let b = build_bench(c, shape);
                out.row(
                    "q1-build",
                    &[
                        ("case", c.name.clone()),
                        ("collider", shape.name().into()),
                        ("round", round.to_string()),
                        ("us_per_piece", format!("{b:.3}")),
                    ],
                );
                build.push((c.name.clone(), shape, b));
            }
        }
    }

    println!(
        "Medians over {rounds} rounds. \"first 5 s\" = mean step while pieces are still falling; \"vs boxes\" = \
         that ÷ block boxes' on the same terrain (below 1 = faster). 1 px = 6.25 cm.\n"
    );
    let mut rows = Vec::new();
    for c in &cases {
        for ground in grounds {
            let base = median(
                res.iter()
                    .filter(|r| {
                        r.case == c.name && r.ground == ground && r.shape == BodyShape::Blocks
                    })
                    .map(|r| r.ms_first5)
                    .collect(),
            );
            for shape in BodyShape::ALL {
                let rs: Vec<&Q1Res> = res
                    .iter()
                    .filter(|r| r.case == c.name && r.ground == ground && r.shape == shape)
                    .collect();
                let m = |f: &dyn Fn(&Q1Res) -> f64| median(rs.iter().map(|r| f(r)).collect());
                let worst = |f: &dyn Fn(&Q1Res) -> usize| rs.iter().map(|r| f(r)).max().unwrap();
                let b = median(
                    build
                        .iter()
                        .filter(|(n, s, _)| *n == c.name && *s == shape)
                        .map(|x| x.2)
                        .collect(),
                );
                let same = rs.iter().all(|r| r.hash == rs[0].hash);
                rows.push(vec![
                    c.name.clone(),
                    if ground == TerrainMode::VoxLinked {
                        "linked"
                    } else {
                        "plain"
                    }
                    .into(),
                    shape.name().into(),
                    rs[0].parts.to_string(),
                    format!("{b:.2}"),
                    format!("{:.3}", m(&|r| r.ms_first5)),
                    format!("{:.2}", m(&|r| r.ms_first5) / base),
                    format!("{:.3}", m(&|r| r.ms_mean)),
                    format!("{:.3}", m(&|r| r.ms_p95)),
                    format!("{:.3}", m(&|r| r.ms_max)),
                    secs(m(&|r| r.settled_s)),
                    secs(m(&|r| r.rest_s)),
                    secs(m(&|r| r.asleep_s)),
                    format!("{:.0}", m(&|r| r.asleep_pct)),
                    format!(
                        "{}/{}",
                        worst(&|r| r.sunk_pieces),
                        worst(&|r| r.centre_in_ground)
                    ),
                    format!("{}/{}", worst(&|r| r.fell_out), worst(&|r| r.broken)),
                    format!(
                        "{:.1}/{:.1}",
                        rs.iter().map(|r| r.pen_bb).fold(0.0, f32::max) * 100.0,
                        rs.iter().map(|r| r.pen_bt).fold(0.0, f32::max) * 100.0
                    ),
                    worst(&|r| r.overlap_pairs).to_string(),
                    worst(&|r| r.creeping).to_string(),
                    if same { "yes" } else { "NO" }.into(),
                ]);
            }
        }
    }
    table(
        &[
            "case",
            "voxel terrain",
            "collider",
            "sub-shapes",
            "build µs/piece",
            "step ms first 5 s",
            "vs boxes",
            "step ms mean 20 s",
            "p95",
            "max",
            "settled s",
            "at rest s (game rule)",
            "all asleep s",
            "asleep %",
            "sunk pieces/centre in ground",
            "fell out/broken",
            "deepest overlap cm piece-piece/piece-terrain",
            "pairs >5 cm",
            "creeping last 2 s",
            "same every round",
        ],
        &rows,
    );
    fit_table(out);
}

// =====================================================================================================
// Question 2: terrain updates
// =====================================================================================================

/// Pure shape costs, no physics world: µs to build one chunk's shape (all chunks of the test strip, and full
/// 64-block chunks), and µs per `set_voxel` (switching each voxel off and on again).
fn q2_shapes(rounds: usize, out: &mut Out) {
    let (terrain, _) = planet_terrain(200);
    let mut map: BTreeMap<[i32; 2], Vec<[i32; 2]>> = BTreeMap::new();
    for b in &terrain {
        map.entry(chunk_of(*b)).or_default().push(*b);
    }
    let mut chunks: Vec<Vec<[i32; 2]>> = map.into_values().collect();
    for c in &mut chunks {
        c.sort();
    }
    let full: Vec<&Vec<[i32; 2]>> = chunks.iter().filter(|c| c.len() == 64).collect();
    let kinds = [
        TerrainMode::VoxRebuild,
        TerrainMode::BoxRebuild,
        TerrainMode::RectRebuild,
    ];
    let mut all: HashMap<(usize, bool), Vec<f64>> = HashMap::new();
    let mut setv = Vec::new();
    for round in 0..rounds {
        for (k, mode) in kinds.iter().enumerate() {
            for full_only in [false, true] {
                let list: Vec<&Vec<[i32; 2]>> = if full_only {
                    full.clone()
                } else {
                    chunks.iter().collect()
                };
                let reps = 20;
                let t = Instant::now();
                for _ in 0..reps {
                    for c in &list {
                        std::hint::black_box(chunk_shape(*mode, c));
                    }
                }
                let us = t.elapsed().as_secs_f64() * 1e6 / (reps * list.len()) as f64;
                all.entry((k, full_only)).or_default().push(us);
                out.row(
                    "q2-shape",
                    &[
                        ("kind", mode.name().into()),
                        ("full_only", full_only.to_string()),
                        ("round", round.to_string()),
                        ("us_per_chunk", format!("{us:.3}")),
                    ],
                );
            }
        }
        // set_voxel: switch every voxel of every chunk off and back on, inside its chunk's Voxels shape.
        let mut shapes: Vec<(SharedShape, &Vec<[i32; 2]>)> = chunks
            .iter()
            .map(|c| (chunk_shape(TerrainMode::VoxRebuild, c), c))
            .collect();
        let mut calls = 0usize;
        let t = Instant::now();
        for (s, blocks) in &mut shapes {
            let vox = s.make_mut().as_voxels_mut().unwrap();
            for b in blocks.iter() {
                vox.set_voxel(IVector::new(b[0], b[1]), false);
                vox.set_voxel(IVector::new(b[0], b[1]), true);
                calls += 2;
            }
        }
        let us = t.elapsed().as_secs_f64() * 1e6 / calls as f64;
        setv.push(us);
        out.row(
            "q2-set-voxel",
            &[
                ("round", round.to_string()),
                ("us_per_call", format!("{us:.4}")),
            ],
        );
    }
    println!(
        "Shape-only costs ({} chunks of the 200-column test strip, {} of them full; medians over {rounds} rounds):\n",
        chunks.len(),
        full.len()
    );
    let mut rows = Vec::new();
    for (k, mode) in kinds.iter().enumerate() {
        rows.push(vec![
            mode.name().into(),
            format!("{:.2}", median(all[&(k, false)].clone())),
            format!("{:.2}", median(all[&(k, true)].clone())),
        ]);
    }
    table(
        &[
            "chunk shape",
            "build µs/chunk (all)",
            "build µs/chunk (full 64)",
        ],
        &rows,
    );
    println!(
        "`Voxels::set_voxel` (in place, no world): **{:.3} µs per call** (median).\n",
        median(setv)
    );
}

/// Everything measured for one terrain mode in one round.
struct Q2Res {
    mode: TerrainMode,
    build_ms: f64,
    colliders: usize,
    asleep_before: usize,
    pieces: usize,
    dig_edit_us: Vec<f64>,
    dig_step_ms: Vec<f64>,
    dig_woken: Vec<usize>,
    /// Pieces awake, averaged over every step of the dig phase (awake pieces are what costs step time).
    dig_awake_mean: f64,
    dig_dropped: usize,
    base_step_ms: Vec<f64>,
    /// (name, blocks removed, chunks touched, edit µs, next step ms, woken)
    crumbles: Vec<(String, usize, usize, f64, f64, usize)>,
    /// Pieces left hanging in the air after the digs (they drop once we wake everything).
    floating_after_digs: usize,
    /// The same check after the crumbles and 10 s of settling.
    floating_end: usize,
    /// In-place voxel modes: (voxels whose neighbour flags differ from a fresh build of the same blocks, voxels
    /// checked). Should be (0, n): proves the in-place edits (and, linked, the border updates) are exact.
    state_check: Option<(usize, usize)>,
}

/// Compare every voxel's neighbour flags in an edited in-place terrain with a fresh build of the same blocks.
fn state_mismatches(w: &PhysicsWorld, terrain: &Terrain) -> (usize, usize) {
    let mut w2 = new_world();
    let (fresh, _) = Terrain::build(&mut w2, terrain.mode, terrain.solid.clone(), terrain.ghosts);
    let (mut bad, mut total) = (0, 0);
    for (key, chunk) in &terrain.chunks {
        let other = fresh.chunks.get(key).and_then(|c| c.collider);
        let (Some(h1), Some(h2)) = (chunk.collider, other) else {
            bad += (chunk.collider.is_some() != other.is_some()) as usize;
            continue;
        };
        let v1 = w.colliders.get(h1).unwrap().shape().as_voxels().unwrap();
        let v2 = w2.colliders.get(h2).unwrap().shape().as_voxels().unwrap();
        for b in &chunk.blocks {
            total += 1;
            let k = IVector::new(b[0], b[1]);
            bad += (v1.voxel_state(k) != v2.voxel_state(k)) as usize;
        }
    }
    (bad, total)
}

/// Wake everything, run 1 s, and count pieces that were ASLEEP and then drop more than 0.25 m: those were
/// asleep in mid-air (physbench's dig-test check; pieces still awake and falling don't count).
fn floating(w: &mut PhysicsWorld, pieces: &[Piece]) -> usize {
    let y0: Vec<f32> = pieces
        .iter()
        .map(|p| w.bodies[p.h].translation().y)
        .collect();
    let slept: Vec<bool> = pieces.iter().map(|p| w.bodies[p.h].is_sleeping()).collect();
    w.wake_up_all(true);
    for _ in 0..60 {
        w.step();
    }
    pieces
        .iter()
        .zip(&y0)
        .zip(&slept)
        .filter(|((p, y), s)| **s && *y - w.bodies[p.h].translation().y > 0.25)
        .count()
}

/// One terrain mode: a pile of 150 pieces settles on real terrain; then 40 single-block digs (one every 0.25 s,
/// each under the pile); then three crumbles (islands of exactly 60, 400 and 2,000 blocks taken out in one tick).
fn run_q2(mode: TerrainMode) -> Q2Res {
    let width = 200;
    let (solid, tops) = planet_terrain(width);
    let top = |x: i32| tops[x.clamp(0, width - 1) as usize];
    let mut w = new_world();
    let (mut terrain, build_ms) = Terrain::build(&mut w, mode, solid, None);
    let colliders = terrain.collider_count();
    let pile = partition(150, 1, 8, 40, 120, &top, 1, 77);
    let pieces: Vec<Piece> = pile
        .into_iter()
        .map(|c| add_piece(&mut w, BodyShape::Blocks, &PieceDef::still(c), 0.0).0)
        .collect();
    for _ in 0..600 {
        w.step();
    }
    let asleep = |w: &PhysicsWorld| {
        pieces
            .iter()
            .map(|p| w.bodies[p.h].is_sleeping())
            .collect::<Vec<bool>>()
    };
    let awake_count = |w: &PhysicsWorld| {
        pieces
            .iter()
            .filter(|p| !w.bodies[p.h].is_sleeping())
            .count()
    };
    let asleep_before = asleep(&w).iter().filter(|s| **s).count();
    let ys = |w: &PhysicsWorld| {
        pieces
            .iter()
            .map(|p| w.bodies[p.h].translation().y)
            .collect::<Vec<f32>>()
    };
    let y0 = ys(&w);

    let mut r = Q2Res {
        mode,
        build_ms,
        colliders,
        asleep_before,
        pieces: pieces.len(),
        dig_edit_us: vec![],
        dig_step_ms: vec![],
        dig_woken: vec![],
        dig_awake_mean: 0.0,
        dig_dropped: 0,
        base_step_ms: vec![],
        crumbles: vec![],
        floating_after_digs: 0,
        floating_end: 0,
        state_check: None,
    };
    // Digs: one block every 15 steps (0.25 s), the top block of columns 45, 48, … 162 (under the pile).
    let mut awake_sum = 0usize;
    for k in 0..40 {
        let c = 45 + 3 * k;
        let t = terrain.top(c, top(c));
        let before = asleep(&w);
        let t0 = Instant::now();
        terrain.remove(&mut w, &[[c, t]]);
        r.dig_edit_us.push(t0.elapsed().as_secs_f64() * 1e6);
        let t1 = Instant::now();
        w.step();
        r.dig_step_ms.push(t1.elapsed().as_secs_f64() * 1000.0);
        let after = asleep(&w);
        r.dig_woken.push(
            before
                .iter()
                .zip(&after)
                .filter(|(b, a)| **b && !**a)
                .count(),
        );
        awake_sum += awake_count(&w);
        for _ in 0..14 {
            let t2 = Instant::now();
            w.step();
            r.base_step_ms.push(t2.elapsed().as_secs_f64() * 1000.0);
            awake_sum += awake_count(&w);
        }
    }
    r.dig_awake_mean = awake_sum as f64 / (40.0 * 15.0);
    for _ in 0..120 {
        w.step();
    }
    let y1 = ys(&w);
    r.dig_dropped = y0.iter().zip(&y1).filter(|(a, b)| *a - *b > 0.25).count();
    r.floating_after_digs = floating(&mut w, &pieces);
    for _ in 0..300 {
        w.step(); // let everything fall asleep again before the crumbles
    }
    // Crumbles: islands of exactly N solid blocks leave the terrain in one tick, 60 steps apart.
    let crumbles: [(&str, [i32; 2], usize); 3] = [
        ("crumble 60", [15, 10], 60),
        ("crumble 400", [60, 12], 400),
        ("crumble 2000", [130, 20], 2000),
    ];
    for (name, seed, n) in crumbles {
        let blocks = island(&terrain.solid, seed, n, width);
        let before = asleep(&w);
        let t0 = Instant::now();
        let touched = terrain.remove(&mut w, &blocks);
        let edit = t0.elapsed().as_secs_f64() * 1e6;
        let t1 = Instant::now();
        w.step();
        let step = t1.elapsed().as_secs_f64() * 1000.0;
        let after = asleep(&w);
        let woken = before
            .iter()
            .zip(&after)
            .filter(|(b, a)| **b && !**a)
            .count();
        r.crumbles
            .push((name.into(), blocks.len(), touched, edit, step, woken));
        for _ in 0..59 {
            w.step();
        }
    }
    for _ in 0..600 {
        w.step();
    }
    r.floating_end = floating(&mut w, &pieces);
    if matches!(mode, TerrainMode::VoxInPlace | TerrainMode::VoxLinked) {
        r.state_check = Some(state_mismatches(&w, &terrain));
    }
    r
}

fn q2(rounds: usize, out: &mut Out) {
    println!("\n## Q2. Terrain updates after digging\n");
    q2_shapes(rounds, out);
    let mut res: Vec<Q2Res> = Vec::new();
    let n = TerrainMode::ALL.len();
    for round in 0..rounds {
        for k in 0..n {
            let mode = TerrainMode::ALL[(k + round) % n];
            let r = run_q2(mode);
            eprintln!(
                "  q2 round {round} {:<32} dig edit {:>7.1} µs, step after {:.3} ms, woken {:.1}",
                mode.name(),
                median(r.dig_edit_us.clone()),
                median(r.dig_step_ms.clone()),
                mean(&r.dig_woken.iter().map(|x| *x as f64).collect::<Vec<_>>())
            );
            out.row(
                "q2",
                &[
                    ("mode", mode.name().into()),
                    ("round", round.to_string()),
                    ("build_ms", format!("{:.2}", r.build_ms)),
                    ("colliders", r.colliders.to_string()),
                    ("asleep_before", format!("{}/{}", r.asleep_before, r.pieces)),
                    (
                        "dig_edit_us_median",
                        format!("{:.2}", median(r.dig_edit_us.clone())),
                    ),
                    (
                        "dig_step_ms_median",
                        format!("{:.4}", median(r.dig_step_ms.clone())),
                    ),
                    (
                        "base_step_ms_median",
                        format!("{:.4}", median(r.base_step_ms.clone())),
                    ),
                    (
                        "dig_woken_mean",
                        format!(
                            "{:.2}",
                            mean(&r.dig_woken.iter().map(|x| *x as f64).collect::<Vec<_>>())
                        ),
                    ),
                    ("dig_woken_first", r.dig_woken[0].to_string()),
                    ("dig_awake_mean", format!("{:.1}", r.dig_awake_mean)),
                    ("dig_dropped", r.dig_dropped.to_string()),
                    ("floating_after_digs", r.floating_after_digs.to_string()),
                    ("floating_end", r.floating_end.to_string()),
                    (
                        "state_mismatches",
                        r.state_check
                            .map(|(b, t)| format!("{b}/{t}"))
                            .unwrap_or_else(|| "n/a".into()),
                    ),
                    (
                        "crumbles",
                        r.crumbles
                            .iter()
                            .map(|c| {
                                format!(
                                    "{}:{}blk,{}ch,{:.1}us,{:.3}ms,{}woken",
                                    c.0, c.1, c.2, c.3, c.4, c.5
                                )
                            })
                            .collect::<Vec<_>>()
                            .join(";"),
                    ),
                ],
            );
            res.push(r);
        }
    }
    let pick = |mode: TerrainMode| res.iter().filter(move |r| r.mode == mode);
    let base_edit = median(
        pick(TerrainMode::VoxRebuild)
            .flat_map(|r| r.dig_edit_us.clone())
            .collect(),
    );
    println!(
        "In a world: 200-column planet strip, 150 resting pieces (1–8 blocks). 40 digs, one every 0.25 s, each \
         taking the top block under the pile. Medians over {rounds} rounds × 40 digs. \"vs rebuild\" = edit time \
         ÷ voxels-rebuild's.\n"
    );
    let mut rows = Vec::new();
    for mode in TerrainMode::ALL {
        let rs: Vec<&Q2Res> = pick(mode).collect();
        let edit = median(rs.iter().flat_map(|r| r.dig_edit_us.clone()).collect());
        rows.push(vec![
            mode.name().into(),
            rs[0].colliders.to_string(),
            format!("{:.1}", median(rs.iter().map(|r| r.build_ms).collect())),
            format!("{edit:.1}"),
            format!("{:.2}", edit / base_edit),
            format!(
                "{:.3}",
                median(rs.iter().flat_map(|r| r.dig_step_ms.clone()).collect())
            ),
            format!(
                "{:.3}",
                median(rs.iter().flat_map(|r| r.base_step_ms.clone()).collect())
            ),
            format!(
                "{:.1}",
                mean(
                    &rs.iter()
                        .flat_map(|r| r.dig_woken.iter().map(|x| *x as f64))
                        .collect::<Vec<_>>()
                )
            ),
            format!(
                "{:.0}",
                median(rs.iter().map(|r| r.dig_woken[0] as f64).collect())
            ),
            format!(
                "{:.1}",
                median(rs.iter().map(|r| r.dig_awake_mean).collect())
            ),
            format!("{}/{}", rs[0].asleep_before, rs[0].pieces),
            rs.iter().map(|r| r.dig_dropped).max().unwrap().to_string(),
            format!(
                "{}/{}",
                rs.iter().map(|r| r.floating_after_digs).max().unwrap(),
                rs.iter().map(|r| r.floating_end).max().unwrap()
            ),
        ]);
    }
    table(
        &[
            "terrain colliders",
            "colliders",
            "build all ms",
            "1-block dig: edit µs",
            "vs rebuild",
            "step after dig ms",
            "other steps ms",
            "newly woken per dig",
            "woken by 1st dig",
            "pieces awake (mean over dig phase)",
            "asleep before digs",
            "pieces that dropped during digs",
            "left floating after digs/at end",
        ],
        &rows,
    );
    for mode in [TerrainMode::VoxInPlace, TerrainMode::VoxLinked] {
        let checks: Vec<(usize, usize)> = pick(mode).filter_map(|r| r.state_check).collect();
        let bad: usize = checks.iter().map(|c| c.0).sum();
        let total: usize = checks.iter().map(|c| c.1).sum();
        println!(
            "- {}: after all digs and crumbles, **{bad} of {total}** voxels' neighbour flags differ from a fresh \
             build of the same blocks (all rounds).",
            mode.name()
        );
    }
    println!();
    println!(
        "Crumbles (many blocks out of the terrain in one tick), medians over {rounds} rounds:\n"
    );
    let mut rows = Vec::new();
    for mode in TerrainMode::ALL {
        let rs: Vec<&Q2Res> = pick(mode).collect();
        for i in 0..rs[0].crumbles.len() {
            let c = &rs[0].crumbles[i];
            rows.push(vec![
                mode.name().into(),
                c.0.clone(),
                c.1.to_string(),
                c.2.to_string(),
                format!(
                    "{:.1}",
                    median(rs.iter().map(|r| r.crumbles[i].3).collect())
                ),
                format!(
                    "{:.3}",
                    median(rs.iter().map(|r| r.crumbles[i].4).collect())
                ),
                rs.iter()
                    .map(|r| r.crumbles[i].5)
                    .max()
                    .unwrap()
                    .to_string(),
            ]);
        }
    }
    table(
        &[
            "terrain colliders",
            "crumble",
            "blocks removed",
            "chunks touched",
            "edit µs",
            "next step ms",
            "woken",
        ],
        &rows,
    );
}

// =====================================================================================================
// Question 4: waking
// =====================================================================================================

/// Pieces sleep on flat ground; the ground under some of them is removed WITHOUT any wake-up call from us.
/// Does Rapier wake them so they fall? Returns (label, was asleep, awake after 1 step, fell) per piece.
fn run_q4(mode: TerrainMode) -> Vec<(String, bool, bool, bool)> {
    let mut w = new_world();
    let (mut terrain, _) = Terrain::build(&mut w, mode, flat_terrain(160), None);
    // Flat ground: rows 0–5 solid, so pieces rest on row 6.
    let defs: Vec<(&str, Vec<[i32; 2]>)> = vec![
        ("single block", vec![[20, 6]]),
        ("4×1 plank", (40..44).map(|i| [i, 6]).collect()),
        (
            "crate, bottom of a 3-crate stack",
            vec![[60, 6], [61, 6], [60, 7], [61, 7]],
        ),
        (
            "crate, middle of the stack",
            vec![[60, 8], [61, 8], [60, 9], [61, 9]],
        ),
        (
            "crate, top of the stack",
            vec![[60, 10], [61, 10], [60, 11], [61, 11]],
        ),
        ("2×1 across a chunk border", vec![[79, 6], [80, 6]]),
        ("control (ground kept)", vec![[100, 6]]),
    ];
    let pieces: Vec<Piece> = defs
        .iter()
        .map(|(_, c)| add_piece(&mut w, BodyShape::Blocks, &PieceDef::still(c.clone()), 0.0).0)
        .collect();
    for _ in 0..900 {
        w.step();
        if pieces.iter().all(|p| w.bodies[p.h].is_sleeping()) {
            break;
        }
    }
    let was: Vec<bool> = pieces.iter().map(|p| w.bodies[p.h].is_sleeping()).collect();
    let y0: Vec<f32> = pieces
        .iter()
        .map(|p| w.bodies[p.h].translation().y)
        .collect();
    let mut hole = Vec::new();
    for x in [20, 40, 41, 42, 43, 60, 61, 79, 80] {
        hole.push([x, 5]);
        hole.push([x, 4]);
    }
    terrain.remove(&mut w, &hole);
    w.step();
    let awake: Vec<bool> = pieces
        .iter()
        .map(|p| !w.bodies[p.h].is_sleeping())
        .collect();
    for _ in 0..59 {
        w.step();
    }
    defs.iter()
        .enumerate()
        .map(|(i, (name, _))| {
            let fell = y0[i] - w.bodies[pieces[i].h].translation().y > 0.25;
            (name.to_string(), was[i], awake[i], fell)
        })
        .collect()
}

fn q4(out: &mut Out) {
    println!("\n## Q4. Does removing terrain wake sleeping pieces?\n");
    println!(
        "Pieces sleep on flat ground; the two block rows under some of them are removed with NO wake-up call from \
         us; then 1 s of steps. \"fell\" = dropped more than 0.25 m.\n"
    );
    let mut rows = Vec::new();
    for mode in TerrainMode::ALL {
        for (name, was, awake, fell) in run_q4(mode) {
            out.row(
                "q4",
                &[
                    ("mode", mode.name().into()),
                    ("piece", name.clone()),
                    ("asleep_before", was.to_string()),
                    ("awake_after_1_step", awake.to_string()),
                    ("fell", fell.to_string()),
                ],
            );
            rows.push(vec![
                mode.name().into(),
                name,
                if was { "yes" } else { "no" }.into(),
                if awake { "yes" } else { "no" }.into(),
                if fell { "yes" } else { "no" }.into(),
            ]);
        }
    }
    table(
        &[
            "terrain colliders",
            "piece",
            "asleep before",
            "awake 1 step after",
            "fell",
        ],
        &rows,
    );
}

// =====================================================================================================
// Question 3: the wrap seam
// =====================================================================================================

/// The whole planet's solid blocks (seed 1), y up: row 0 is the planet's bottom.
fn full_planet() -> HashSet<[i32; 2]> {
    let size = WorldSize::SPIKE0;
    let world = generate(1, size);
    let mut solid = HashSet::new();
    for bx in 0..PLANET_W as i64 {
        for by in 0..PLANET_H as i64 {
            if world.get(bx * 8, by * 8) != Material::Air {
                solid.insert([bx as i32, PLANET_H - 1 - by as i32]);
            }
        }
    }
    solid
}

/// One step's record of a sliding piece: x travelled (unwrapped), height, velocity, angle.
#[derive(Clone, Copy, Default)]
struct Track {
    dx: f32,
    y: f32,
    vx: f32,
    vy: f32,
    angle: f32,
}

/// A 4×2-block piece slides on flat ground at 6 m/s, starting `start_x` m from the left end, on voxel chunk
/// terrain (`ground`: plain or linked). Returns its track for 2 s, the number of seam shifts, and the deepest
/// piece-terrain penetration seen.
fn slide(
    shape: BodyShape,
    ground: TerrainMode,
    start_x: f32,
    vx: f32,
    ghosts: i32,
) -> (Vec<Track>, usize, f32) {
    let width_m = PLANET_W as f32 * BLOCK_M;
    let mut solid = HashSet::new();
    for i in 0..PLANET_W {
        for j in 0..10 {
            solid.insert([i, j]);
        }
    }
    let mut w = new_world();
    let _ = Terrain::build(&mut w, ground, solid, Some((PLANET_W, ghosts)));
    // Cells (0..4, 10..12): centre x = 1.0 m, bottom exactly on the ground top (y = 5 m).
    let cells: Vec<[i32; 2]> = (0..4).flat_map(|i| (10..12).map(move |j| [i, j])).collect();
    let def = PieceDef {
        vx,
        ..PieceDef::still(cells)
    };
    let (p, ..) = add_piece(&mut w, shape, &def, start_x - 1.0);
    let pieces = [p];
    let mut track = Vec::new();
    let (mut shifts, mut unwrap, mut pen) = (0usize, 0.0f32, 0.0f32);
    for _ in 0..120 {
        w.step();
        let before = w.bodies[pieces[0].h].translation().x;
        if wrap_pieces(&mut w, &pieces, width_m) > 0 {
            shifts += 1;
            unwrap += before - w.bodies[pieces[0].h].translation().x;
        }
        pen = pen.max(overlaps(&w).1);
        let rb = &w.bodies[pieces[0].h];
        track.push(Track {
            dx: rb.translation().x + unwrap - start_x,
            y: rb.translation().y,
            vx: rb.linvel().x,
            vy: rb.linvel().y,
            angle: rb.rotation().angle(),
        });
    }
    (track, shifts, pen)
}

/// Two 4×2 pieces meet: A rests at `a_x`, B slides into it from the right at 8 m/s. Returns the deepest
/// piece-piece penetration seen and the fastest A ever moved.
fn meet(a_x: f32, b_x: f32) -> (f32, f32) {
    let width_m = PLANET_W as f32 * BLOCK_M;
    let mut ground = HashSet::new();
    for i in 0..PLANET_W {
        for j in 0..10 {
            ground.insert([i, j]);
        }
    }
    let mut w = new_world();
    let _ = Terrain::build(&mut w, TerrainMode::VoxLinked, ground, Some((PLANET_W, 2)));
    let cells: Vec<[i32; 2]> = (0..4).flat_map(|i| (10..12).map(move |j| [i, j])).collect();
    let a = add_piece(
        &mut w,
        BodyShape::Blocks,
        &PieceDef::still(cells.clone()),
        a_x - 1.0,
    )
    .0;
    let b = add_piece(
        &mut w,
        BodyShape::Blocks,
        &PieceDef {
            vx: -8.0,
            ..PieceDef::still(cells)
        },
        b_x - 1.0,
    )
    .0;
    let pieces = [a, b];
    let (mut pen, mut fastest) = (0.0f32, 0.0f32);
    for _ in 0..120 {
        w.step();
        wrap_pieces(&mut w, &pieces, width_m);
        pen = pen.max(overlaps(&w).0);
        fastest = fastest.max(w.bodies[pieces[0].h].linvel().length());
    }
    (pen, fastest)
}

/// Results of a pile run at the seam or away from it.
struct PileRes {
    ms_mean: f64,
    wrap_us: f64,
    shifts: usize,
    settled_s: f64,
    sunk: usize,
    fell_out: usize,
    /// Deepest piece-piece overlap seen at any step (m).
    peak_bb: f32,
    pen_bb: f32,
    pen_bt: f32,
    overlap_pairs: usize,
}

/// What moving the seam costs (the alternative to ghosts: keep the seam where no piece is). The whole planet
/// (linked voxel chunks) with a settled 200-piece pile at x ≈ 256 m; then the seam moves from x = 0 to `s` m.
/// `window` = false: EVERY terrain collider and piece is re-placed (x − s, wrapped), so physics x always
/// starts at 0. `window` = true: physics x runs from the seam to seam + planet width, so only the terrain the
/// seam passed over (x < s) moves, by one planet width, and no piece moves at all. `s` = 0 re-places nothing
/// new (the control). Returns (colliders moved, move µs, next step ms, a normal step ms, how far any piece
/// ended from where it should be 2 s later in m).
fn seam_move(planet: &HashSet<[i32; 2]>, s: f32, window: bool) -> (usize, f64, f64, f64, f32) {
    let width_m = PLANET_W as f32 * BLOCK_M;
    let top_of = |x: i32| {
        let x = x.rem_euclid(PLANET_W);
        (0..PLANET_H)
            .rev()
            .find(|j| planet.contains(&[x, *j]))
            .unwrap_or(0)
    };
    let defs = partition(200, 1, 20, PLANET_W / 2 - 30, 60, &top_of, 2, 202);
    let mut w = new_world();
    let (terrain, _) = Terrain::build(&mut w, TerrainMode::VoxLinked, planet.clone(), None);
    let pieces: Vec<Piece> = defs
        .into_iter()
        .map(|c| add_piece(&mut w, BodyShape::Blocks, &PieceDef::still(c), 0.0).0)
        .collect();
    for _ in 0..600 {
        w.step();
    }
    let mut normal = Vec::new();
    for _ in 0..30 {
        let t = Instant::now();
        w.step();
        normal.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let before: Vec<Vector> = pieces.iter().map(|p| w.bodies[p.h].translation()).collect();
    let t0 = Instant::now();
    let mut moved = 0;
    for (key, chunk) in &terrain.chunks {
        // Voxel keys are world blocks, so a chunk collider's translation IS its shift from world position.
        let x = key[0] as f32 * CHUNK_VOXELS as f32 * BLOCK_M;
        let off = match (window, x < s) {
            (true, true) => width_m,
            (true, false) => continue,
            (false, true) => width_m - s,
            (false, false) => -s,
        };
        if let Some(h) = chunk.collider {
            w.colliders
                .get_mut(h)
                .unwrap()
                .set_translation(Vector::new(off, 0.0));
            moved += 1;
        }
    }
    if !window {
        for p in &pieces {
            let t = w.bodies[p.h].translation();
            let nx = (t.x - s).rem_euclid(width_m);
            w.bodies
                .get_mut(p.h)
                .unwrap()
                .set_translation(Vector::new(nx, t.y), false);
        }
    }
    let move_us = t0.elapsed().as_secs_f64() * 1e6;
    let t1 = Instant::now();
    w.step();
    let next_ms = t1.elapsed().as_secs_f64() * 1000.0;
    for _ in 0..120 {
        w.step();
    }
    let drift = pieces
        .iter()
        .zip(&before)
        .map(|(p, b)| {
            let t = w.bodies[p.h].translation();
            let ex = if window {
                b.x
            } else {
                (b.x - s).rem_euclid(width_m)
            };
            ((t.x - ex).powi(2) + (t.y - b.y).powi(2)).sqrt()
        })
        .fold(0.0, f32::max);
    (moved, move_us, next_ms, median(normal), drift)
}

/// 200 pieces of 1–20 blocks fall onto the real planet, centred on block column `centre`. Pieces left of x = 0
/// start one planet width to the right, as the game would store them.
fn pile(planet: &HashSet<[i32; 2]>, centre: i32, ghosts: i32) -> PileRes {
    let width_m = PLANET_W as f32 * BLOCK_M;
    let top_of = |x: i32| {
        let x = x.rem_euclid(PLANET_W);
        (0..PLANET_H)
            .rev()
            .find(|j| planet.contains(&[x, *j]))
            .unwrap_or(0)
    };
    let defs = partition(200, 1, 20, centre - 30, 60, &top_of, 2, 202);
    let mut w = new_world();
    let g = if ghosts > 0 {
        Some((PLANET_W, ghosts))
    } else {
        None
    };
    let (terrain, _) = Terrain::build(&mut w, TerrainMode::VoxLinked, planet.clone(), g);
    let pieces: Vec<Piece> = defs
        .into_iter()
        .map(|c| {
            let n = c.len() as f32;
            let cx = (c.iter().map(|b| b[0] as f32).sum::<f32>() / n + 0.5) * BLOCK_M;
            let shift = if cx < 0.0 {
                width_m
            } else if cx >= width_m {
                -width_m
            } else {
                0.0
            };
            add_piece(&mut w, BodyShape::Blocks, &PieceDef::still(c), shift).0
        })
        .collect();
    let steps = 900u32;
    let (mut times, mut wrap_t, mut shifts, mut last_moving) = (Vec::new(), 0.0, 0, None);
    let mut peak_bb = 0.0f32;
    for step in 0..steps {
        let t0 = Instant::now();
        w.step();
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
        let t1 = Instant::now();
        shifts += wrap_pieces(&mut w, &pieces, width_m);
        wrap_t += t1.elapsed().as_secs_f64() * 1e6;
        if states(&w, &pieces).iter().any(|s| s.speed() >= MOVING) {
            last_moving = Some(step);
        }
        peak_bb = peak_bb.max(overlaps(&w).0);
    }
    let end = states(&w, &pieces);
    let (pen_bb, pen_bt, overlap_pairs) = overlaps(&w);
    PileRes {
        ms_mean: mean(&times),
        wrap_us: wrap_t / steps as f64,
        shifts,
        settled_s: match last_moving {
            None => 0.0,
            Some(s) if s + 1 < steps => (s + 1) as f64 / HZ,
            Some(_) => f64::INFINITY,
        },
        sunk: sunk(&w, &pieces, &terrain.solid, Some(PLANET_W)).0,
        fell_out: end.iter().filter(|s| s.y < -5.0).count(),
        peak_bb,
        pen_bb,
        pen_bt,
        overlap_pairs,
    }
}

fn q3(rounds: usize, out: &mut Out) {
    println!("\n## Q3. The wrap seam: ghost terrain + shifting bodies by one planet width\n");
    let width_m = PLANET_W as f32 * BLOCK_M;

    // 3a. Building the whole planet's terrain colliders, with and without ghosts, plain and linked.
    let planet = full_planet();
    let mut rows = Vec::new();
    for mode in [TerrainMode::VoxRebuild, TerrainMode::VoxLinked] {
        for g in [0, 2, 4] {
            let mut ms = Vec::new();
            let mut count = 0;
            for _ in 0..rounds {
                let mut w = new_world();
                let ghosts = if g > 0 { Some((PLANET_W, g)) } else { None };
                let (t, build) = Terrain::build(&mut w, mode, planet.clone(), ghosts);
                ms.push(build);
                count = t.collider_count();
            }
            out.row(
                "q3-build",
                &[
                    ("terrain", mode.name().into()),
                    ("ghost_chunk_columns", g.to_string()),
                    ("colliders", count.to_string()),
                    ("build_ms", format!("{:.2}", median(ms.clone()))),
                ],
            );
            rows.push(vec![
                mode.name().into(),
                g.to_string(),
                count.to_string(),
                format!("{:.1}", median(ms)),
            ]);
        }
    }
    println!("Whole planet (1,024 × 256 blocks, seed 1) as voxel chunk colliders:\n");
    table(
        &[
            "terrain",
            "ghost chunk columns per end",
            "terrain colliders",
            "build ms (median)",
        ],
        &rows,
    );

    // 3b. A piece sliding across the seam vs the same slide in the middle of the strip (also across a chunk
    //     border at the same moment, since x = 256 m and x = 512 m are both chunk borders).
    println!(
        "A 4×2-block piece slides on flat ground at 6 m/s (friction 0.5) across the seam, compared with the same \
         slide across an ordinary chunk border mid-strip. \"Δ\" columns = largest difference between the two runs \
         over 2 s (should be ~0). Free sliding goes 3.66 m; much less means it caught on an edge.\n"
    );
    let mut rows = Vec::new();
    for ground in [TerrainMode::VoxRebuild, TerrainMode::VoxLinked] {
        for shape in BodyShape::ALL {
            for dir in [1.0f32, -1.0] {
                let seam_x = if dir > 0.0 { width_m - 1.5 } else { 1.5 };
                let mid_x = width_m / 2.0 - 1.5 * dir;
                let (a, shifts, pen_a) = slide(shape, ground, seam_x, 6.0 * dir, 2);
                let (b, _, pen_b) = slide(shape, ground, mid_x, 6.0 * dir, 2);
                let d = |f: &dyn Fn(&Track) -> f32| {
                    a.iter()
                        .zip(&b)
                        .map(|(x, y)| (f(x) - f(y)).abs())
                        .fold(0.0, f32::max)
                };
                let rest_y = b[0].y.min(a[0].y);
                let lift = |t: &[Track]| t.iter().map(|s| s.y - rest_y).fold(0.0, f32::max);
                let maxvy = |t: &[Track]| t.iter().map(|s| s.vy.abs()).fold(0.0, f32::max);
                let r = vec![
                    if ground == TerrainMode::VoxLinked {
                        "linked"
                    } else {
                        "plain"
                    }
                    .to_string(),
                    shape.name().to_string(),
                    if dir > 0.0 {
                        "→ right".into()
                    } else {
                        "← left".into()
                    },
                    shifts.to_string(),
                    format!("{:.3}", d(&|s| s.dx) * 1000.0),
                    format!("{:.3}", d(&|s| s.y) * 1000.0),
                    format!("{:.4}", d(&|s| s.vx)),
                    format!("{:.4}", d(&|s| s.angle).to_degrees()),
                    format!("{:.2}/{:.2}", lift(&a) * 1000.0, lift(&b) * 1000.0),
                    format!("{:.3}/{:.3}", maxvy(&a), maxvy(&b)),
                    format!("{:.1}/{:.1}", pen_a * 1000.0, pen_b * 1000.0),
                    format!(
                        "{:.2}/{:.2}",
                        a.last().unwrap().dx.abs(),
                        b.last().unwrap().dx.abs()
                    ),
                ];
                out.row(
                    "q3-slide",
                    &[
                        ("terrain", r[0].clone()),
                        ("collider", r[1].clone()),
                        ("dir", r[2].clone()),
                        ("shifts", r[3].clone()),
                        ("max_dx_diff_mm", r[4].clone()),
                        ("max_y_diff_mm", r[5].clone()),
                        ("max_vx_diff", r[6].clone()),
                        ("max_angle_diff_deg", r[7].clone()),
                        ("max_lift_mm_seam_mid", r[8].clone()),
                        ("max_vy_seam_mid", r[9].clone()),
                        ("pen_mm_seam_mid", r[10].clone()),
                        ("slid_m_seam_mid", r[11].clone()),
                    ],
                );
                rows.push(r);
            }
        }
    }
    table(
        &[
            "voxel terrain",
            "collider",
            "direction",
            "seam shifts",
            "max Δx mm",
            "max Δy mm",
            "max Δvx m/s",
            "max Δangle °",
            "max lift mm seam/mid",
            "max |vy| m/s seam/mid",
            "deepest into ground mm seam/mid",
            "slid m seam/mid",
        ],
        &rows,
    );

    // 3c. Two pieces meeting across the seam (the case ghost TERRAIN doesn't cover). B starts 1.2 m from A.
    let (pen_seam, fast_seam) = meet(width_m - 0.6, 2.6);
    let (pen_mid, fast_mid) = meet(width_m / 2.0 - 0.6, width_m / 2.0 + 2.6);
    out.row(
        "q3-meet",
        &[
            ("pen_seam_m", format!("{pen_seam:.3}")),
            ("fastest_a_seam", format!("{fast_seam:.2}")),
            ("pen_mid_m", format!("{pen_mid:.3}")),
            ("fastest_a_mid", format!("{fast_mid:.2}")),
        ],
    );
    println!(
        "Two 4×2 pieces meeting: A rests just left of the seam (overhanging it), B slides into it from the right \
         at 8 m/s, starting 1.2 m away.\n"
    );
    table(
        &[
            "where",
            "deepest piece-piece overlap cm",
            "fastest A moved m/s",
        ],
        &[
            vec![
                "across the seam".into(),
                format!("{:.1}", pen_seam * 100.0),
                format!("{fast_seam:.2}"),
            ],
            vec![
                "mid-strip (control)".into(),
                format!("{:.1}", pen_mid * 100.0),
                format!("{fast_mid:.2}"),
            ],
        ],
    );

    // 3d. A 200-piece collapse centred on the seam vs mid-strip (same recipe as q1's pieces-200), and once on
    //     the seam with no ghosts at all.
    let mut seam = Vec::new();
    let mut mid = Vec::new();
    for round in 0..rounds {
        let order: [(i32, &mut Vec<PileRes>); 2] = if round % 2 == 0 {
            [(0, &mut seam), (PLANET_W / 2, &mut mid)]
        } else {
            [(PLANET_W / 2, &mut mid), (0, &mut seam)]
        };
        for (centre, store) in order {
            let r = pile(&planet, centre, 2);
            eprintln!(
                "  q3 pile round {round} centre {centre}: {:.3} ms/step, {} shifts",
                r.ms_mean, r.shifts
            );
            out.row(
                "q3-pile",
                &[
                    ("centre_block", centre.to_string()),
                    ("round", round.to_string()),
                    ("ms_mean", format!("{:.4}", r.ms_mean)),
                    ("wrap_us_per_step", format!("{:.3}", r.wrap_us)),
                    ("shifts", r.shifts.to_string()),
                    ("settled_s", secs(r.settled_s)),
                    ("sunk", r.sunk.to_string()),
                    ("fell_out", r.fell_out.to_string()),
                    ("peak_bb_m", format!("{:.4}", r.peak_bb)),
                    ("pen_bb_m", format!("{:.4}", r.pen_bb)),
                    ("pen_bt_m", format!("{:.4}", r.pen_bt)),
                    ("overlap_pairs", r.overlap_pairs.to_string()),
                ],
            );
            store.push(r);
        }
    }
    let none = pile(&planet, 0, 0);
    let row = |name: &str, rs: &[PileRes]| {
        vec![
            name.to_string(),
            format!("{:.3}", median(rs.iter().map(|r| r.ms_mean).collect())),
            format!("{:.2}", median(rs.iter().map(|r| r.wrap_us).collect())),
            rs[0].shifts.to_string(),
            secs(median(rs.iter().map(|r| r.settled_s).collect())),
            rs.iter().map(|r| r.sunk).max().unwrap().to_string(),
            rs.iter().map(|r| r.fell_out).max().unwrap().to_string(),
            format!(
                "{:.1}",
                rs.iter().map(|r| r.peak_bb).fold(0.0, f32::max) * 100.0
            ),
            format!(
                "{:.1}/{:.1}",
                rs.iter().map(|r| r.pen_bb).fold(0.0, f32::max) * 100.0,
                rs.iter().map(|r| r.pen_bt).fold(0.0, f32::max) * 100.0
            ),
            rs.iter()
                .map(|r| r.overlap_pairs)
                .max()
                .unwrap()
                .to_string(),
        ]
    };
    println!(
        "A 200-piece collapse (1–20 blocks each) on the real planet (linked voxel terrain), 15 s, medians over \
         {rounds} rounds:\n"
    );
    table(
        &[
            "where",
            "step ms mean",
            "wrap check µs/step",
            "seam shifts",
            "settled s",
            "sunk pieces",
            "fell out",
            "worst piece-piece overlap at any step cm",
            "overlap at end cm piece-piece/piece-terrain",
            "pairs >5 cm at end",
        ],
        &[
            row("on the seam, 2 ghost chunk columns", &seam),
            row("mid-strip (control)", &mid),
            row(
                "on the seam, NO ghosts (1 run)",
                std::slice::from_ref(&none),
            ),
        ],
    );

    // 3e. The alternative: move the seam to where no piece is. What does re-placing everything cost?
    let mut table_rows = Vec::new();
    for (s, window, what) in [
        (128.0f32, false, "seam moved 128 m: shift everything"),
        (
            128.0,
            true,
            "seam moved 128 m: window (move only the terrain passed over)",
        ),
        (0.0, false, "control: everything re-placed where it was"),
    ] {
        let mut rows = Vec::new();
        for round in 0..rounds {
            let (moved, move_us, next_ms, normal_ms, drift) = seam_move(&planet, s, window);
            out.row(
                "q3-seam-move",
                &[
                    ("what", what.into()),
                    ("round", round.to_string()),
                    ("colliders_moved", moved.to_string()),
                    ("move_us", format!("{move_us:.1}")),
                    ("next_step_ms", format!("{next_ms:.3}")),
                    ("normal_step_ms", format!("{normal_ms:.3}")),
                    ("max_drift_m", format!("{drift:.4}")),
                ],
            );
            rows.push((moved, move_us, next_ms, normal_ms, drift));
        }
        table_rows.push(vec![
            what.to_string(),
            rows[0].0.to_string(),
            format!("{:.0}", median(rows.iter().map(|r| r.1).collect())),
            format!("{:.3}", median(rows.iter().map(|r| r.2).collect())),
            format!("{:.3}", median(rows.iter().map(|r| r.3).collect())),
            format!(
                "{:.2}",
                rows.iter().map(|r| r.4).fold(0.0, f32::max) * 100.0
            ),
        ]);
    }
    println!(
        "Moving the seam instead (re-place every terrain collider and piece, wrapped), with a settled 200-piece \
         pile; medians over {rounds} rounds:\n"
    );
    table(
        &[
            "what",
            "terrain colliders moved",
            "move µs",
            "next step ms",
            "normal step ms",
            "largest piece drift after 2 s cm",
        ],
        &table_rows,
    );
}

// =====================================================================================================

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let what = args.get(1).cloned().unwrap_or_else(|| "all".into());
    let rounds: usize = arg("--rounds").and_then(|r| r.parse().ok()).unwrap_or(3);
    let mut out = Out {
        file: arg("--out").map(|p| {
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(p)
                .expect("results file")
        }),
    };
    println!(
        "# collider_bench — Rapier 0.36.1, parry2d 0.31.1, 1 thread, 60 Hz, default solver settings, seed 1, {rounds} rounds"
    );
    let all = what == "all";
    if all || what == "q1" {
        q1(rounds, &mut out);
    }
    if all || what == "q2" {
        q2(rounds, &mut out);
    }
    if all || what == "q3" {
        q3(rounds, &mut out);
    }
    if all || what == "q4" {
        q4(&mut out);
    }
}
