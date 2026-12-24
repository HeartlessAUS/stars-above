//! # Where grass shoots stand, and what each one is like
//!
//! **What it's for.** Pure rules, no memory: the same seed, ground and settings always give the same shoots, on every
//! window, so nobody has to send them.
//!
//! ```text
//!   the planet's seed + the column x ──► Placer::at ──► nothing, or a Plan: how long, how wide, how springy,
//!                                          │            its own shade, maybe a flower
//!                                          └─ long grass only where a slow noise along the planet is at its highest
//!   the window's own pixels ──────────► roots_in ──► the grass pixels a shoot may stand on
//! ```
//!
//! **Which grass pixels count** ([`roots_in`]): air straight above, not a loose crumb, and either on the planet's own
//! ground line or in the top row of a block. WHY that last part: grass ground is 8 px deep, so without it every pixel
//! you dig off a grassy slope would show new grass a pixel further down, and mining would look like mowing. This way
//! dug or covered ground loses its grass at once, and a grass block someone places grows some.

use super::GrassLook;
use sa_world::noise::{hash01, periodic_1d};
use sa_world::{BLOCK_PX, CHUNK_PX, ID_MASK, Material, World, is_loose};

/// Mixed into the seed, so grass has nothing to do with the hills or the weather made from the same seed.
const SHOOT_SALT: u64 = 0x6EA5_5000_0000_0001;
const PATCH_SALT: u64 = 0x6EA5_5000_0000_0002;

/// Long-grass patches come from noise about this wide (px): patches of roughly 50 to 200 px.
const PATCH_PX: f64 = 220.0;
/// Places looked at round the planet to find how high the noise must be for the wanted share of long grass.
const PATCH_SAMPLES: usize = 1024;

/// The flowers: soft colours, so one pixel in thirty is a dot in the grass and not a light.
pub const FLOWERS: [[u8; 3]; 5] = [
    [232, 214, 120], // buttercup
    [226, 224, 214], // daisy
    [214, 150, 170], // clover
    [172, 156, 214], // bellflower
    [222, 160, 104], // hawkweed
];

/// One shoot, as the seed made it (before the ground says how much room it has).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    /// How long it is (px).
    pub len: i64,
    /// How wide at the foot (1 or 2 px; the top is always 1).
    pub wide: u8,
    /// Lighter or darker than the ground it stands on (colour steps).
    pub tint: i16,
    /// How springy next to the others (1 = average), so neighbours never move as one.
    pub spring: f32,
    /// How far the tip hangs to one side at rest (share of its length, − = left): a still field isn't a comb.
    pub rest: f32,
    /// Where in its own little flutter it starts (radians).
    pub phase: f32,
    /// The colour of its flower, if it has one.
    pub flower: Option<[u8; 3]>,
}

/// Says what stands in every column of one planet with one set of settings.
#[derive(Clone, Debug)]
pub struct Placer {
    look: GrassLook,
    seed: u64,
    width: f64,
    /// Long grass grows where the patch noise is above this; `peak` is the highest it gets anywhere.
    cut: f64,
    peak: f64,
}

impl Placer {
    /// For the planet with this seed, `width` px round.
    pub fn new(look: GrassLook, seed: u64, width: f64) -> Placer {
        // WHY measured and not worked out: noise doesn't spread evenly between 0 and 1, so "the top 12%" has to be
        // read off the planet's own noise. Then the setting means what it says on every seed.
        let mut heights: Vec<f64> = (0..PATCH_SAMPLES)
            .map(|k| patch_noise(seed, width * k as f64 / PATCH_SAMPLES as f64, width))
            .collect();
        heights.sort_by(f64::total_cmp);
        let share = look.long_share.clamp(0.0, 1.0);
        let below = ((1.0 - share) * PATCH_SAMPLES as f64) as usize;
        Placer {
            look,
            seed,
            width,
            cut: heights.get(below).copied().unwrap_or(f64::INFINITY),
            peak: heights[PATCH_SAMPLES - 1],
        }
    }

    /// How far into a long-grass patch column `x` is: 0 = outside, 1 = the middle of the thickest one.
    pub fn long_depth(&self, x: i64) -> f64 {
        let n = patch_noise(self.seed, x as f64, self.width);
        if n < self.cut {
            return 0.0;
        }
        // Even the very edge counts as long (just not very long).
        (0.02 + (n - self.cut) / (self.peak - self.cut).max(1e-6)).min(1.0)
    }

    /// What stands in column `x` (0 to the planet's width), if anything.
    pub fn at(&self, x: i64) -> Option<Plan> {
        let dice = |k: i64| hash01(self.seed ^ SHOOT_SALT, x, k);
        if dice(0) >= self.look.density {
            return None;
        }
        let depth = self.long_depth(x);
        let long = depth > 0.0;
        let (lo, hi) = if long {
            self.look.long_px
        } else {
            self.look.short_px
        };
        let hi = hi.max(lo);
        // A patch is a mound: short at its edges, all lengths in the middle.
        let reach = if long {
            0.35 + 0.65 * (depth * 4.0).min(1.0)
        } else {
            1.0
        };
        let len = lo + ((hi - lo + 1) as f64 * dice(1) * reach) as i64;
        let flower = (dice(2) < self.look.flower_chance)
            .then(|| FLOWERS[(dice(3) * FLOWERS.len() as f64) as usize]);
        Some(Plan {
            len: len.clamp(1, hi),
            wide: if dice(4) < if long { 0.4 } else { 0.25 } {
                2
            } else {
                1
            },
            tint: (dice(5) * 27.0) as i16 - 15,
            spring: (0.75 + 0.5 * dice(6)) as f32,
            rest: (0.44 * dice(7) - 0.22) as f32,
            phase: (std::f64::consts::TAU * dice(8)) as f32,
            flower,
        })
    }
}

/// The slow noise long-grass patches are the peaks of (0 to 1; it joins up round the planet).
fn patch_noise(seed: u64, x: f64, width: f64) -> f64 {
    periodic_1d(seed ^ PATCH_SALT, x, width, PATCH_PX)
}

/// The grass pixels of chunk (`cx`, `cy`) a shoot may stand on, as world (x, y) (see the file header).
pub fn roots_in(world: &World, cx: i64, cy: i64) -> Vec<(i64, i64)> {
    let cells = world.chunk_cells(cx, cy);
    let grass = |cell: u8| cell & ID_MASK == Material::Grass as u8 && !is_loose(cell);
    if !cells.iter().any(|&c| grass(c)) {
        return Vec::new(); // nearly every chunk: sky, or deep rock
    }
    let (left, top) = (
        cx.rem_euclid(world.size().chunks_x as i64) * CHUNK_PX,
        cy * CHUNK_PX,
    );
    let ground = &world.natural_back().top;
    let mut out = Vec::new();
    for (i, _) in cells.iter().enumerate().filter(|(_, c)| grass(**c)) {
        let (lx, ly) = (i as i64 % CHUNK_PX, i as i64 / CHUNK_PX);
        let (x, y) = (left + lx, top + ly);
        let above = if ly > 0 {
            cells[i - CHUNK_PX as usize]
        } else {
            world.get_cell(x, y - 1)
        };
        let whole =
            y.rem_euclid(BLOCK_PX) == 0 || ground.get(x as usize).is_some_and(|&g| g as i64 == y);
        if above == 0 && whole {
            out.push((x, y));
        }
    }
    out
}

/// How many pixels of air there are straight above the pixel (`x`, `y`), at most `most`.
pub fn headroom(world: &World, x: i64, y: i64, most: i64) -> i64 {
    (1..=most)
        .take_while(|k| world.get_cell(x, y - k) == 0)
        .count() as i64
}

/// The nearest thing standing beside a root: `free` whole columns of room before it, and how tall it is (px).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wall {
    pub free: f32,
    pub tall: f32,
}

/// What stands beside the root (`x`, `y`) on side `side` (−1 left, 1 right), as far as a shoot `len` px long reaches.
/// WHY only the nearest: a shoot can't get past it anyway, and looking pixels up for every point of every shoot on
/// every tick would cost more than all the rest of the grass.
pub fn wall_beside(world: &World, x: i64, y: i64, side: i64, len: i64) -> Wall {
    let solid = |d: i64, up: i64| world.get(x + side * d, y - up).is_solid();
    match (1..=len).find(|&d| solid(d, 1)) {
        Some(d) => Wall {
            free: (d - 1) as f32,
            tall: (1..=len).take_while(|&up| solid(d, up)).count() as f32,
        },
        None => Wall {
            free: f32::INFINITY,
            tall: 0.0,
        },
    }
}
