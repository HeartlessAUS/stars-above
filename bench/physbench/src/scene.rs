//! The tests, described without any physics engine.
//!
//! A [`Scene`] has terrain (a set of solid 0.5 m voxels, grouped into 8×8-voxel chunks like the game's chunks),
//! dynamic bodies (each a group of blocks), and a [`Script`] that can push bodies or dig terrain each step.
//! Each scene is modelled on something Stars Above will do: rubble after an explosion, a structure breaking
//! off, crates in a flying ship, digging under a pile, fast debris.

use sa_world::{Material, WorldSize, generate, noise::hash01, surface_block};
use std::collections::HashSet;

/// Side of one block (= one voxel), in metres.
pub const BLOCK_M: f32 = 0.5;
/// Voxels per terrain chunk side (the game's chunks are 8×8 blocks).
pub const CHUNK_VOXELS: i32 = 8;

/// What a body is, for the scene-specific checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Debris,
    Cluster,
    Crate,
    Ship,
    Slab,
    Bullet,
}

/// One dynamic body: blocks (their centres, relative to the body's centre), where it starts, how it moves.
#[derive(Clone, Debug)]
pub struct BodyDef {
    pub id: u32,
    pub kind: Kind,
    /// Block centres in metres, relative to the body centre. Each block is a 0.5 m square.
    pub blocks: Vec<[f32; 2]>,
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub vx: f32,
    pub vy: f32,
    /// kg per square metre (each block is 0.25 m², so density 4 = 1 kg per block).
    pub density: f32,
    /// Continuous collision detection (for fast bodies).
    pub ccd: bool,
}

impl BodyDef {
    /// Mass in kg (the engines compute the same from density × area).
    pub fn mass(&self) -> f32 {
        self.blocks.len() as f32 * BLOCK_M * BLOCK_M * self.density
    }
}

/// A body built from block grid cells (whole-block offsets); the body's centre is their average.
pub fn body_from_cells(id: u32, kind: Kind, cells: &[[i32; 2]], density: f32) -> BodyDef {
    let n = cells.len() as f32;
    let cx = cells.iter().map(|c| c[0] as f32).sum::<f32>() / n;
    let cy = cells.iter().map(|c| c[1] as f32).sum::<f32>() / n;
    let blocks = cells
        .iter()
        .map(|c| [(c[0] as f32 - cx) * BLOCK_M, (c[1] as f32 - cy) * BLOCK_M])
        .collect();
    // Grid cell (i, j) has its centre at ((i + 0.5) × 0.5 m, (j + 0.5) × 0.5 m).
    BodyDef {
        id,
        kind,
        blocks,
        x: (cx + 0.5) * BLOCK_M,
        y: (cy + 0.5) * BLOCK_M,
        angle: 0.0,
        vx: 0.0,
        vy: 0.0,
        density,
        ccd: false,
    }
}

/// Something the script does during one step.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Push a body this step (newtons, newton-metres), through its centre.
    Force {
        id: u32,
        fx: f32,
        fy: f32,
        torque: f32,
    },
    /// Remove terrain voxels (digging). Each affected chunk's collider is rebuilt, as the game would.
    Dig(Vec<[i32; 2]>),
    /// An explosion at (x, y): bodies within `radius` metres are flung outward (harder when closer). The crater
    /// itself is sent separately as a `Dig`.
    Explode {
        x: f32,
        y: f32,
        radius: f32,
        strength: f32,
    },
}

/// Per-step behaviour of a scene.
#[derive(Clone, Debug)]
pub enum Script {
    None,
    /// A ship flight: lift off, sway, spin, hover, then engines off (a rough landing).
    Ship {
        ship: u32,
        mass: f32,
        crash: bool,
    },
    /// From `start`, dig `per_step` voxels per step from `order` (a trench under a pile).
    Dig {
        start: u32,
        per_step: usize,
        order: Vec<[i32; 2]>,
    },
}

/// A test.
#[derive(Clone, Debug)]
pub struct Scene {
    pub name: String,
    pub about: String,
    pub steps: u32,
    pub terrain: HashSet<[i32; 2]>,
    pub bodies: Vec<BodyDef>,
    pub script: Script,
    /// For the ship check: the hold's inside, in the ship's own frame (min x, min y, max x, max y), metres.
    pub hold: Option<[f32; 4]>,
}

impl Scene {
    /// What the script does at `step`.
    pub fn actions(&self, step: u32) -> Vec<Action> {
        match &self.script {
            Script::None => vec![],
            Script::Ship { ship, mass, crash } => {
                let weight = mass * 9.81;
                let t = step as f32 / 60.0;
                // Thrusters push in world directions (like a hover controller). The spin phases cancel out,
                // so the ship ends the manoeuvre level-ish; `crash` adds a hard spin and cuts the engines high up.
                let spin = if *crash { 6.0 } else { 1.0 } * weight;
                let (fx, fy, torque) = match t {
                    t if t < 1.0 => (0.0, 0.0, 0.0),                // resting
                    t if t < 4.0 => (0.0, 1.6 * weight, 0.0),       // lift off hard
                    t if t < 5.0 => (0.8 * weight, weight, 0.0),    // swerve right
                    t if t < 5.5 => (0.0, weight, spin),            // roll
                    t if t < 6.0 => (-0.8 * weight, weight, -spin), // swerve back, roll back
                    t if t < 6.5 => (-0.8 * weight, weight, 0.0),
                    t if !*crash && t < 11.0 => (0.0, 0.93 * weight, 0.0), // sink slowly, land
                    t if *crash && t < 8.0 => (0.0, 0.9 * weight, 0.0),
                    _ => (0.0, 0.0, 0.0), // engines off
                };
                vec![Action::Force {
                    id: *ship,
                    fx,
                    fy,
                    torque,
                }]
            }
            Script::Dig {
                start,
                per_step,
                order,
            } => {
                if step < *start {
                    return vec![];
                }
                let i = ((step - start) as usize) * per_step;
                if i >= order.len() {
                    return vec![];
                }
                vec![Action::Dig(
                    order[i..(i + per_step).min(order.len())].to_vec(),
                )]
            }
        }
    }

    /// The terrain's voxels grouped by chunk: (chunk x, chunk y) → voxels.
    pub fn terrain_chunks(terrain: &HashSet<[i32; 2]>) -> Vec<([i32; 2], Vec<[i32; 2]>)> {
        let mut map: std::collections::BTreeMap<[i32; 2], Vec<[i32; 2]>> = Default::default();
        for v in terrain {
            map.entry([v[0].div_euclid(CHUNK_VOXELS), v[1].div_euclid(CHUNK_VOXELS)])
                .or_default()
                .push(*v);
        }
        map.into_iter()
            .map(|(k, mut v)| {
                v.sort();
                (k, v)
            })
            .collect()
    }
}

/// The terrain voxels within `radius` metres of (x, y): an explosion's crater.
pub fn crater(terrain: &HashSet<[i32; 2]>, x: f32, y: f32, radius: f32) -> Vec<[i32; 2]> {
    let r = (radius / BLOCK_M).ceil() as i32 + 1;
    let (cx, cy) = ((x / BLOCK_M).floor() as i32, (y / BLOCK_M).floor() as i32);
    let mut out = Vec::new();
    for i in cx - r..=cx + r {
        for j in cy - r..=cy + r {
            let (vx, vy) = (
                (i as f32 + 0.5) * BLOCK_M - x,
                (j as f32 + 0.5) * BLOCK_M - y,
            );
            if vx * vx + vy * vy <= radius * radius && terrain.contains(&[i, j]) {
                out.push([i, j]);
            }
        }
    }
    out
}

/// A repeatable pseudo-random number in 0..1 for (salt, i).
fn rnd(salt: u64, i: i64) -> f32 {
    hash01(salt, i, 7) as f32
}

/// Terrain from the real planet generator (seed 1): `width` block columns around the middle of the strip, down
/// to 30 blocks under the lowest ground, plus a solid floor and side walls so nothing leaves the test area.
/// Returns the voxels and the height (in voxels) of the ground top at each column.
pub fn planet_terrain(width: i32) -> (HashSet<[i32; 2]>, Vec<i32>) {
    let size = WorldSize::SPIKE0;
    let world = generate(1, size);
    let x0 = 512 - width as i64 / 2;
    let surfaces: Vec<i64> = (0..width as i64)
        .map(|i| surface_block(1, size, x0 + i))
        .collect();
    let deepest = *surfaces.iter().max().unwrap();
    let bottom = deepest + 30; // block row (counted downward) of the floor
    let mut voxels = HashSet::new();
    let mut tops = Vec::new();
    for i in 0..width {
        let bx = x0 + i as i64;
        let mut top = 0;
        for by in surfaces[i as usize]..=bottom {
            let solid = by == bottom || world.get(bx * 8, by * 8) != Material::Air;
            if solid {
                let j = (bottom - by) as i32; // y up: the floor is row 0
                voxels.insert([i, j]);
                top = top.max(j);
            }
        }
        tops.push(top);
    }
    let wall_top = (bottom - surfaces.iter().min().unwrap()) as i32 + 60;
    for j in 0..wall_top {
        voxels.insert([-1, j]);
        voxels.insert([width, j]);
    }
    (voxels, tops)
}

/// Flat ground `width` wide and 6 voxels thick (top at y = 3 m), with tall side walls.
pub fn flat_terrain(width: i32) -> HashSet<[i32; 2]> {
    let mut v = HashSet::new();
    for i in -1..=width {
        for j in 0..6 {
            v.insert([i, j]);
        }
    }
    for j in 6..80 {
        v.insert([-1, j]);
        v.insert([width, j]);
    }
    v
}
const FLAT_TOP: i32 = 6; // first free voxel row above flat ground

/// Rubble: `n` single-block debris dropped in a loose grid over real planet terrain, with a little spin and drift.
pub fn rubble(n: u32) -> Scene {
    let width = 200;
    let (terrain, tops) = planet_terrain(width);
    let highest = *tops.iter().max().unwrap();
    let cols = 150u32;
    let mut bodies = Vec::new();
    for id in 0..n {
        let (c, r) = ((id % cols) as i32, (id / cols) as i32);
        let mut b = body_from_cells(id, Kind::Debris, &[[25 + c, highest + 6 + r * 2]], 8.0);
        b.angle = rnd(1, id as i64) * 1.5;
        b.vx = (rnd(2, id as i64) - 0.5) * 2.0;
        b.vy = -rnd(3, id as i64) * 2.0;
        bodies.push(b);
    }
    Scene {
        name: format!("rubble-{n}"),
        about: format!(
            "{n} single blocks of debris rain onto real planet terrain (an explosion's aftermath). Stress test."
        ),
        steps: 600,
        terrain,
        bodies,
        script: Script::None,
        hold: None,
    }
}

/// A tower of `w`×`h` blocks standing on flat ground, already broken into random clusters of 1–8 blocks, with
/// a push at the top: the M4 "break-off" moment. Clusters are compound bodies.
pub fn collapse(w: i32, h: i32, name: &str) -> Scene {
    let terrain = flat_terrain(160);
    // Grow clusters: walk the tower cells in order; each unassigned cell starts a cluster that takes up to 7
    // unassigned neighbours (right/up), sizes chosen pseudo-randomly. Simple and repeatable.
    let x0 = 70;
    let mut owner = vec![vec![u32::MAX; h as usize]; w as usize];
    let mut clusters: Vec<Vec<[i32; 2]>> = Vec::new();
    for j in 0..h {
        for i in 0..w {
            if owner[i as usize][j as usize] != u32::MAX {
                continue;
            }
            let id = clusters.len() as u32;
            let want = 1 + (rnd(9, id as i64) * 8.0) as usize;
            let mut cells = vec![[i, j]];
            owner[i as usize][j as usize] = id;
            let mut k = 0;
            while cells.len() < want && k < cells.len() {
                let [ci, cj] = cells[k];
                for [ni, nj] in [[ci + 1, cj], [ci, cj + 1]] {
                    if ni < w
                        && nj < h
                        && owner[ni as usize][nj as usize] == u32::MAX
                        && cells.len() < want
                    {
                        owner[ni as usize][nj as usize] = id;
                        cells.push([ni, nj]);
                    }
                }
                k += 1;
            }
            clusters.push(cells);
        }
    }
    let mut bodies = Vec::new();
    for (id, cells) in clusters.iter().enumerate() {
        let world_cells: Vec<[i32; 2]> =
            cells.iter().map(|[i, j]| [x0 + i, FLAT_TOP + j]).collect();
        let mut b = body_from_cells(id as u32, Kind::Cluster, &world_cells, 8.0);
        // Shrink each block a hair in the solver's eyes by starting exactly in place; the push topples it.
        let height_frac = (b.y - FLAT_TOP as f32 * BLOCK_M) / (h as f32 * BLOCK_M);
        b.vx = 4.0 * height_frac * height_frac; // the top is pushed hardest
        bodies.push(b);
    }
    Scene {
        name: name.into(),
        about: format!(
            "A {w}×{h}-block tower breaks into {} clusters (1–8 blocks each, compound bodies) and topples onto flat ground. The M4 break-off moment.",
            bodies.len()
        ),
        steps: 900,
        terrain,
        bodies,
        script: Script::None,
        hold: None,
    }
}

/// A pyramid of 2×2-block crates, 14 rows: stacking stability. Should stand still and fall asleep.
pub fn stack() -> Scene {
    let terrain = flat_terrain(120);
    let rows = 14;
    let mut bodies = Vec::new();
    let mut id = 0;
    for r in 0..rows {
        for c in 0..(rows - r) {
            let x = 30 + r + c * 2; // each row shifts by one block (half a crate)
            let y = FLAT_TOP + r * 2;
            bodies.push(body_from_cells(
                id,
                Kind::Crate,
                &[[x, y], [x + 1, y], [x, y + 1], [x + 1, y + 1]],
                4.0,
            ));
            id += 1;
        }
    }
    Scene {
        name: "stack".into(),
        about: format!(
            "A 14-row pyramid of {} crates (2×2 blocks) on flat ground. Should stand still and sleep.",
            bodies.len()
        ),
        steps: 900,
        terrain,
        bodies,
        script: Script::None,
        hold: None,
    }
}

/// A heavy slab (50× denser) resting on six small crates: mass-ratio stability (a ship parked on cargo).
pub fn heavy_on_light() -> Scene {
    let terrain = flat_terrain(120);
    let mut bodies = Vec::new();
    for k in 0..6 {
        bodies.push(body_from_cells(
            k,
            Kind::Crate,
            &[[40 + k as i32 * 4, FLAT_TOP]],
            4.0,
        ));
    }
    let slab: Vec<[i32; 2]> = (0..24)
        .flat_map(|i| (0..4).map(move |j| [39 + i, FLAT_TOP + 1 + j]))
        .collect();
    bodies.push(body_from_cells(6, Kind::Slab, &slab, 200.0));
    Scene {
        name: "heavy-on-light".into(),
        about: "A 24×4-block slab weighing ~4.8 t rests on six 1 kg crates. They shouldn't be crushed into the ground or shoot out.".into(),
        steps: 600,
        terrain,
        bodies,
        script: Script::None,
        hold: None,
    }
}

/// A small ship (closed hull, 16×8 blocks outside) with 12 loose crates in its hold, flown by script.
/// `crash`: a violent spin and engines cut high up (a worst case); otherwise a firm flight and landing.
pub fn ship_cargo(crash: bool) -> Scene {
    ship_cargo_variant(crash, 0)
}

/// The same flight with the crates nudged differently (`variant` 0 = no nudge), to average out luck.
pub fn ship_cargo_variant(crash: bool, variant: u32) -> Scene {
    let terrain = flat_terrain(200);
    let (x0, y0) = (90, FLAT_TOP);
    let mut hull = Vec::new();
    for i in 0..16 {
        for j in 0..8 {
            let edge = !(1..=14).contains(&i) || !(1..=6).contains(&j); // walls 1 block thick
            if edge {
                hull.push([x0 + i, y0 + j]);
            }
        }
    }
    let ship = body_from_cells(0, Kind::Ship, &hull, 40.0);
    // The hold's inside in ship-local metres: cells 1..=14 × 1..=6, relative to the hull's centre.
    let (scx, scy) = (ship.x, ship.y);
    let hold = [
        (x0 + 1) as f32 * BLOCK_M - scx,
        (y0 + 1) as f32 * BLOCK_M - scy,
        (x0 + 15) as f32 * BLOCK_M - scx,
        (y0 + 7) as f32 * BLOCK_M - scy,
    ];
    let mut bodies = vec![ship];
    for k in 0..12 {
        let (i, j) = (2 + (k % 6) * 2, 1 + (k / 6) * 2);
        let mut c = body_from_cells(1 + k as u32, Kind::Crate, &[[x0 + i, y0 + j]], 4.0);
        if variant > 0 {
            let r = (variant * 100 + k as u32) as i64;
            c.vx = (rnd(20, r) - 0.5) * 2.0;
            c.angle = (rnd(21, r) - 0.5) * 0.4;
        }
        bodies.push(c);
    }
    let mass = bodies[0].mass();
    Scene {
        name: if crash {
            "ship-crash".into()
        } else {
            "ship-flight".into()
        },
        about: if crash {
            "Worst case: the ship (with 12 loose crates) is spun hard (~4 turns/s) and its engines cut high up. Counts crates that leave the hold.".into()
        } else {
            "A closed 16×8 ship with 12 loose crates: lift-off, swerves, a roll and back, then a firm landing. No crate should leave the hold.".into()
        },
        steps: if crash { 900 } else { 1080 },
        terrain,
        bodies,
        script: Script::Ship {
            ship: 0,
            mass,
            crash,
        },
        hold: Some(hold),
    }
}

/// Fast debris (200 m/s, 3.3 m per step) at a wall one block thick. With CCD none should get through.
pub fn bullets(ccd: bool) -> Scene {
    let mut terrain = flat_terrain(200);
    for j in FLAT_TOP..FLAT_TOP + 20 {
        terrain.insert([120, j]);
    }
    let mut bodies = Vec::new();
    for k in 0..40 {
        let mut b = body_from_cells(
            k,
            Kind::Bullet,
            &[[40, FLAT_TOP + 2 + (k as i32 % 16)]],
            8.0,
        );
        b.x += (k / 16) as f32 * 3.0;
        b.vx = 200.0;
        b.vy = 1.0;
        b.ccd = ccd;
        bodies.push(b);
    }
    Scene {
        name: if ccd {
            "bullets-ccd".into()
        } else {
            "bullets-no-ccd".into()
        },
        about: format!(
            "40 blocks fired at 200 m/s at a wall one block (0.5 m) thick, CCD {}. Counts how many pass through.",
            if ccd {
                "on"
            } else {
                "off (engine defaults only)"
            }
        ),
        steps: 120,
        terrain,
        bodies,
        script: Script::None,
        hold: None,
    }
}

/// 1,000 debris settle on real terrain for 5 s, then a trench is dug under them (4 voxels per step for 5 s).
/// Checks that bodies wake up and fall into the hole instead of floating.
pub fn dig_under_pile() -> Scene {
    let mut s = rubble(1000);
    let width = 200;
    let (_, tops) = planet_terrain(width);
    // Dig columns 40..140, top-down, up to 6 voxels deep below each column's ground.
    let mut order = Vec::new();
    for depth in 0..6 {
        for i in 40..140 {
            order.push([i, tops[i as usize] - depth]);
        }
    }
    order.retain(|v| s.terrain.contains(v));
    s.name = "dig-under-pile".into();
    s.about = "1,000 debris settle (5 s), then a 100-column trench is dug under them, 4 voxels per step. Bodies must wake and fall in, not float.".into();
    s.steps = 900;
    s.script = Script::Dig {
        start: 300,
        per_step: 4,
        order,
    };
    s
}

/// The scenes shown in the live physics lab (front ends), in number-key order.
pub fn lab_scenes() -> Vec<Scene> {
    vec![
        rubble(1000),
        collapse(12, 40, "collapse"),
        ship_cargo(false),
        stack(),
        heavy_on_light(),
        dig_under_pile(),
        rubble(2500),
        collapse(40, 60, "big-collapse"),
        rubble(5000),
    ]
}

/// Every scene, smallest first.
pub fn all() -> Vec<Scene> {
    vec![
        stack(),
        heavy_on_light(),
        ship_cargo(false),
        ship_cargo(true),
        bullets(true),
        bullets(false),
        collapse(12, 40, "collapse"),
        rubble(250),
        rubble(1000),
        dig_under_pile(),
        rubble(2500),
        collapse(40, 60, "big-collapse"),
        rubble(5000),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenes_are_well_formed() {
        for s in all() {
            assert!(!s.bodies.is_empty() && !s.terrain.is_empty(), "{}", s.name);
            let ids: HashSet<u32> = s.bodies.iter().map(|b| b.id).collect();
            assert_eq!(ids.len(), s.bodies.len(), "{}: duplicate body ids", s.name);
            // No body may start inside terrain.
            for b in &s.bodies {
                for [ox, oy] in &b.blocks {
                    let v = [
                        ((b.x + ox) / BLOCK_M).floor() as i32,
                        ((b.y + oy) / BLOCK_M).floor() as i32,
                    ];
                    assert!(
                        !s.terrain.contains(&v),
                        "{}: body {} starts inside terrain at {v:?}",
                        s.name,
                        b.id
                    );
                }
            }
        }
    }

    #[test]
    fn clusters_cover_the_tower_exactly_once() {
        let s = collapse(12, 40, "c");
        let blocks: usize = s.bodies.iter().map(|b| b.blocks.len()).sum();
        assert_eq!(blocks, 12 * 40);
        assert!(s.bodies.iter().all(|b| (1..=8).contains(&b.blocks.len())));
    }
}
