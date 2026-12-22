//! Planet generation: seed in, planet strip out. Same seed → same planet, on every PC.
//!
//! Done block by block (each block is 8×8 pixels of one material), top to bottom in each column:
//! 1. **Sky** down to the surface height. The surface is fractal noise ([`surface_block`]): rolling hills.
//! 2. **Dirt** for 3–5 blocks (the depth varies slowly along the strip), and an 8 px band of **grass** on top.
//! 3. **Stone** below, with **caves** (air where 2D noise is high) and **sand pockets** (sand where another 2D
//!    noise is high). Caves stay a few blocks under the surface and above the bedrock. The sand is HELD: it holds
//!    like rock until something changes near it (Hearty, Q-0019), so caves keep their sand ceilings.
//! 4. **Bedrock** on the bottom 2–3 rows: the unbreakable core (structures need a path to it, M4).
//! 5. **Softened edges** (pixel pass): block corners on the surface are rounded a little and the foot of each step
//!    gets a small fillet, so single-block steps can be run up; cave walls get rounded corners too. Everything
//!    still reads as blocks: flat stretches stay perfectly flat.
//! 6. **A sea**, only if the [`PlanetRecipe`] asks for one (Spike 1 M2; `sea.rs`): air open to the sky below the sea
//!    line becomes water. The default recipe has none, so [`generate`] makes the same planets as always.
//!
//! The numbers below are first guesses, tuned by eye. Each becomes a world-generation setting later
//! ("options for everything"). Each feature uses its own `SALT_*` so they don't line up with each other.

use crate::background::NaturalBack;
use crate::coords::BLOCK_PX;
use crate::material::{HELD, Material};
use crate::noise;
use crate::sea::{PlanetRecipe, add_sea};
use crate::world::{World, WorldSize};

const SALT_HILLS: u64 = 0x1111_0001;
const SALT_DIRT: u64 = 0x2222_0002;
const SALT_CAVES: u64 = 0x3333_0003;
const SALT_SAND: u64 = 0x4444_0004;
const SALT_BEDROCK: u64 = 0x5555_0005;

/// Which version of this generator made a world. **Bump it whenever a change in this file makes the same seed give a
/// different planet** (the test `the_generator_version_matches_what_it_makes` fails until you do, and tells you the
/// new fingerprint to write in). Saves store it (M6): untouched ground isn't saved, it's generated again, so a save
/// made by an older generator still loads, with a warning that untouched ground may look different.
/// Version 2: sand pockets are written HELD (Q-0019).
pub const GENERATOR_VERSION: u32 = 2;

/// Where the average ground level sits, as a fraction of the height from the top.
const GROUND_LEVEL: f64 = 0.30;
/// How far hills rise and valleys dip from that level, in blocks (at most).
const HILL_BLOCKS: f64 = 32.0;
/// Roughly how wide the biggest hills are, in blocks.
const HILL_STEP: f64 = 64.0;
/// Noise above this becomes cave (higher = fewer caves).
const CAVE_THRESHOLD: f64 = 0.64;
/// How much block corners are softened (0 = sharp blocks, 1 = fully blurred slopes). Hearty, 2026-12-10: "keep
/// a blocky look, but smooth corners and edges a little", so the player can run up single-block steps.
const EDGE_SOFTNESS: f64 = 0.55;
/// How far (pixels) the softening reaches either side of a block edge.
const EDGE_RADIUS_PX: i64 = 4;
/// Underground blocks whose cave value is this close to the threshold are decided pixel by pixel (rounded walls).
const CAVE_EDGE_MARGIN: f64 = 0.05;
/// Noise above this becomes a sand pocket.
const SAND_THRESHOLD: f64 = 0.70;

/// The block row of the ground surface (the top solid block) in block column `bx`.
pub fn surface_block(seed: u64, size: WorldSize, bx: i64) -> i64 {
    let hb = size.height_blocks();
    let n = noise::fractal_1d(
        seed ^ SALT_HILLS,
        bx as f64,
        size.width_blocks() as f64,
        HILL_STEP,
        4,
    );
    let level = hb as f64 * GROUND_LEVEL + (n - 0.5) * 2.0 * HILL_BLOCKS;
    (level.round() as i64).clamp(4, hb - 12)
}

/// The height (world pixels from the top, y down) the ground averages out at: hills and valleys swing round this
/// line ([`surface_block`]). On the Spike 0 planet it's 614.4 px, about 614 px below the world's top edge (review
/// V-0012). Spike 1 M1 measures its gravity hold height and the edge of space from here.
pub fn average_ground_y(size: WorldSize) -> f64 {
    size.height_blocks() as f64 * GROUND_LEVEL * BLOCK_PX as f64
}

/// Build a whole planet strip from a seed: today's planet (the default [`PlanetRecipe`]: no sea).
pub fn generate(seed: u64, size: WorldSize) -> World {
    generate_with(seed, size, &PlanetRecipe::default())
}

/// Build a planet strip from a seed and a [`PlanetRecipe`] (Spike 1 M2: the sea level; Spike 2 adds the rest). The
/// default recipe makes exactly what [`generate`] always made, so [`GENERATOR_VERSION`] stays the same.
pub fn generate_with(seed: u64, size: WorldSize, recipe: &PlanetRecipe) -> World {
    let mut world = ground(seed, size);
    if let Some(level) = recipe.sea_level_px {
        add_sea(&mut world, level); // after the ground is made: see sea.rs
    }
    world
}

/// The planet's ground: hills, dirt, stone, caves, sand pockets and bedrock (steps 1–5 in the file header).
fn ground(seed: u64, size: WorldSize) -> World {
    let mut world = World::new_filled(size, seed, Material::Air);
    let (wb, hb) = (size.width_blocks(), size.height_blocks());
    let surfaces: Vec<i64> = (0..wb).map(|bx| surface_block(seed, size, bx)).collect();

    // Pass 1, block by block: dirt, stone, sand, caves, bedrock (caves get rounded edges, see `cave_edge`).
    let mut natural = NaturalBack::default();
    for bx in 0..wb {
        let surface = surfaces[bx as usize];
        let dirt_depth =
            3 + (noise::periodic_1d(seed ^ SALT_DIRT, bx as f64, wb as f64, 16.0) * 2.99) as i64;
        let bedrock_top = hb - 2 - i64::from(noise::hash01(seed ^ SALT_BEDROCK, bx, 0) < 0.4);
        // Background walls (G-0039): the block column's natural back wall, before any cave is carved (caves keep
        // their back wall). The top row is set per pixel column in pass 2, from the softened ground line.
        for _ in 0..BLOCK_PX {
            natural
                .dirt_end
                .push(((surface + dirt_depth + 1) * BLOCK_PX) as i32);
            natural.bedrock_top.push((bedrock_top * BLOCK_PX) as i32);
        }
        for by in surface..hb {
            if by >= bedrock_top {
                world.fill_block(bx, by, Material::Bedrock);
            } else if by <= surface + dirt_depth {
                world.fill_block(bx, by, Material::Dirt);
            } else {
                fill_underground(&mut world, seed, wb as f64, bx, by, surface, bedrock_top);
            }
        }
    }

    // Pass 2, pixel column by column: the softened ground line (rounded block corners, small fillets at the foot
    // of each step), with an 8 px band of grass following it.
    let heights = pixel_surface(&surfaces);
    for (x, &h) in heights.iter().enumerate() {
        let x = x as i64;
        let block_top = surfaces[(x / BLOCK_PX) as usize] * BLOCK_PX;
        for y in block_top.min(h)..block_top.max(h) {
            // Above the softened line: trim the corner. Below it (but above the blocks): fill the fillet.
            world.set(x, y, if y < h { Material::Air } else { Material::Dirt });
        }
        for y in h..h + BLOCK_PX {
            if world.get(x, y).is_solid() {
                world.set(x, y, Material::Grass);
            }
        }
    }
    // The natural back wall starts at the softened ground line, where the ground itself starts (G-0039).
    natural.top = heights.iter().map(|&h| h as i32).collect();
    world.set_natural_back(natural);
    world
}

/// The ground line in pixels for every pixel column (the y of the top solid pixel), from the block surface.
///
/// The blocky line is blurred over ±[`EDGE_RADIUS_PX`] pixels and mixed back with the original by
/// [`EDGE_SOFTNESS`]. Flat stretches stay exactly flat; only block corners round off. For a 1-block (8 px) step
/// the steepest pixel-to-pixel rise becomes 4 px (walkable with the 5 px step-up); 2-block steps still need a jump.
pub fn pixel_surface(surface_blocks: &[i64]) -> Vec<i64> {
    let width = surface_blocks.len() as i64 * BLOCK_PX;
    let orig =
        |x: i64| (surface_blocks[(x.rem_euclid(width) / BLOCK_PX) as usize] * BLOCK_PX) as f64;
    let r = EDGE_RADIUS_PX;
    (0..width)
        .map(|x| {
            let blur = (x - r..=x + r).map(orig).sum::<f64>() / (2 * r + 1) as f64;
            let o = orig(x);
            (o + (blur - o) * EDGE_SOFTNESS).round() as i64
        })
        .collect()
}

/// Fill one underground block (below the dirt): stone, a sand pocket, or cave air. Blocks right at a cave's edge
/// are decided pixel by pixel so cave walls have rounded corners instead of perfect steps.
///
/// Sand is written [`HELD`]: it holds like rock until something changes near it (Hearty, Q-0019; I-0067 option 2).
/// WHY here and not when the server starts: scenarios build their structures (their own loose sand included) on
/// top of the generated planet before the server starts, and only the planet's own sand should be held. The
/// server lets every held pixel go at once if its setting "generated sand is fixed until disturbed" is off.
fn fill_underground(
    world: &mut World,
    seed: u64,
    width_blocks: f64,
    bx: i64,
    by: i64,
    surface: i64,
    bedrock_top: i64,
) {
    let (x, y) = (bx as f64, by as f64);
    let rock = if noise::fractal_2d(seed ^ SALT_SAND, x, y, width_blocks, 12.0, 2) > SAND_THRESHOLD
    {
        Material::Sand as u8 | HELD
    } else {
        Material::Stone as u8
    };
    let cave_allowed = by > surface + 6 && by < bedrock_top - 3;
    if !cave_allowed {
        world.fill_block_cells(bx, by, rock);
        return;
    }
    let block_value = noise::fractal_2d(seed ^ SALT_CAVES, x, y, width_blocks, 24.0, 3);
    if (block_value - CAVE_THRESHOLD).abs() > CAVE_EDGE_MARGIN {
        // Clearly cave or clearly rock: the whole block.
        if block_value <= CAVE_THRESHOLD {
            world.fill_block_cells(bx, by, rock);
        }
        return;
    }
    // Near a cave's edge: decide each pixel by mixing the block's value with the smooth value at that pixel.
    for py in 0..BLOCK_PX {
        for px in 0..BLOCK_PX {
            let (fx, fy) = (
                x + (px as f64 + 0.5) / BLOCK_PX as f64 - 0.5,
                y + (py as f64 + 0.5) / BLOCK_PX as f64 - 0.5,
            );
            let smooth = noise::fractal_2d(seed ^ SALT_CAVES, fx, fy, width_blocks, 24.0, 3);
            let v = block_value + (smooth - block_value) * EDGE_SOFTNESS;
            if v <= CAVE_THRESHOLD {
                world.set_cell(bx * BLOCK_PX + px, by * BLOCK_PX + py, rock);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small world (32 × 8 chunks) so tests are quick; one test uses the full Spike 0 size.
    const SMALL: WorldSize = WorldSize {
        chunks_x: 32,
        chunks_y: 8,
    };

    #[test]
    fn same_seed_same_planet_different_seed_different_planet() {
        let a = generate(42, SMALL);
        let b = generate(42, SMALL);
        let c = generate(43, SMALL);
        assert_eq!(a.fingerprint(), b.fingerprint());
        assert_ne!(a.fingerprint(), c.fingerprint());
    }

    #[test]
    fn hills_are_smooth_everywhere_including_the_seam() {
        // The seam is just one more pair of neighbours: last column → column 0.
        for seed in [1, 7, 42, 9001] {
            let size = WorldSize::SPIKE0;
            let wb = size.width_blocks();
            for bx in 0..wb {
                let here = surface_block(seed, size, bx);
                let next = surface_block(seed, size, (bx + 1) % wb);
                assert!(
                    (here - next).abs() <= 4,
                    "seed {seed}: cliff of {} blocks at column {bx}",
                    here - next
                );
            }
        }
    }

    /// Spike 1 M0 (B): the average ground line is where seed 1's surface really averages out (within 4 blocks of the
    /// ±32-block hills: 597.6 px measured against the 614.4 px line), and about 614 px below the top edge on the
    /// Spike 0 planet (V-0012).
    #[test]
    fn the_average_ground_line_is_the_surfaces_average() {
        let size = WorldSize::SPIKE0;
        assert_eq!(average_ground_y(size), 614.4);
        let mean = (0..size.width_blocks())
            .map(|bx| surface_block(1, size, bx) as f64 * BLOCK_PX as f64)
            .sum::<f64>()
            / size.width_blocks() as f64;
        assert!(
            (mean - average_ground_y(size)).abs() < 32.0,
            "mean surface {mean}"
        );
    }

    #[test]
    fn layers_are_in_the_right_order() {
        let w = generate(5, SMALL);
        let width = SMALL.width_px();
        for x in (0..width).step_by(37) {
            assert_eq!(w.get(x, 0), Material::Air, "top row must be sky");
            assert_eq!(
                w.get(x, SMALL.height_px() - 1),
                Material::Bedrock,
                "bottom row must be bedrock"
            );
            let s = w.surface_y(x);
            assert_eq!(
                w.get(x, s),
                Material::Grass,
                "the surface is grass at x {x}"
            );
            assert_eq!(
                w.get(x, s + 8),
                Material::Dirt,
                "dirt under the grass at x {x}"
            );
        }
    }

    #[test]
    fn single_block_steps_can_be_walked_up_and_flat_ground_stays_flat() {
        let size = WorldSize::SPIKE0;
        for seed in [1, 7, 42] {
            let blocks: Vec<i64> = (0..size.width_blocks())
                .map(|bx| surface_block(seed, size, bx))
                .collect();
            let px = pixel_surface(&blocks);
            let n = px.len();
            for x in 0..n {
                let (bx, nbx) = (x / 8, ((x + 1) % n) / 8);
                let block_step = (blocks[bx] - blocks[nbx]).abs();
                let rise = (px[x] - px[(x + 1) % n]).abs();
                if block_step <= 1 {
                    assert!(
                        rise <= 5,
                        "seed {seed}: a 1-block step has a {rise} px rise at x {x}"
                    );
                }
            }
            // Flat stretches (3 equal blocks in a row) are untouched in the middle block.
            for bx in 1..blocks.len() - 1 {
                if blocks[bx - 1] == blocks[bx] && blocks[bx] == blocks[bx + 1] {
                    assert_eq!(
                        px[bx * 8 + 4],
                        blocks[bx] * 8,
                        "seed {seed}: flat ground must stay flat"
                    );
                }
            }
        }
    }

    #[test]
    fn the_generated_ground_follows_the_softened_line() {
        let w = generate(1, SMALL);
        let blocks: Vec<i64> = (0..SMALL.width_blocks())
            .map(|bx| surface_block(1, SMALL, bx))
            .collect();
        let px = pixel_surface(&blocks);
        for x in (0..SMALL.width_px()).step_by(13) {
            assert_eq!(w.surface_y(x), px[x as usize], "x {x}");
        }
    }

    #[test]
    fn the_full_spike0_planet_has_caves_and_sand() {
        let w = generate(1, WorldSize::SPIKE0);
        let (mut cave, mut sand) = (0, 0);
        let s = WorldSize::SPIKE0;
        for bx in (0..s.width_blocks()).step_by(3) {
            let surface = surface_block(1, s, bx);
            for by in (surface + 8)..(s.height_blocks() - 4) {
                match w.get(bx * 8, by * 8) {
                    Material::Air => cave += 1,
                    Material::Sand => sand += 1,
                    _ => {}
                }
            }
        }
        assert!(cave > 500 && sand > 200, "caves {cave}, sand {sand}");
    }

    /// Background walls (G-0039): behind the ground is its natural back wall (dirt behind the dirt band, stone below,
    /// bedrock at the bottom), caves keep theirs, and the sky has none. Changing nothing behind keeps the fingerprint.
    #[test]
    fn the_natural_back_wall_is_behind_the_ground_and_caves_but_not_the_sky() {
        let w = generate(1, WorldSize::SPIKE0);
        let mut cave_backed = 0;
        for x in (0..w.size().width_px()).step_by(41) {
            let s = w.surface_y(x);
            assert_eq!(w.back_cell(x, s - 1), 0, "nothing behind the sky at x {x}");
            assert_eq!(
                w.back(x, s + 2),
                Material::Dirt,
                "dirt behind the top at x {x}"
            );
            assert_eq!(w.back(x, w.size().height_px() - 1), Material::Bedrock);
            for y in (s + 80..w.size().height_px() - 40).step_by(8) {
                if w.get(x, y) == Material::Air {
                    assert_ne!(w.back_cell(x, y), 0, "a cave at ({x}, {y}) has a back wall");
                    cave_backed += 1;
                }
            }
        }
        assert!(cave_backed > 10, "caves checked: {cave_backed}");
        assert_eq!(w.back_counts(), w.count_back());
        assert_eq!(w.back_changed_chunks().count(), 0, "nothing stored");
    }

    /// The fingerprint of seed 1 on the small test world, made by generator version [`GENERATOR_VERSION`]. Saves
    /// (M6) keep only changed chunks and generate the rest again, so a change to generation silently changes every
    /// old save's untouched ground. This test catches that: if it fails, either undo the accidental change, or bump
    /// `GENERATOR_VERSION` and write the new fingerprint here (loading an old save then warns).
    /// Version 2 (M4 fixes, Q-0019): sand pockets are generated HELD (fixed until disturbed).
    const GENERATED_FINGERPRINT: (u32, u64) = (2, 0x9cb7_6e65_eb93_6f99);

    #[test]
    fn the_generator_version_matches_what_it_makes() {
        let now = generate(1, SMALL).fingerprint();
        assert_eq!(
            (GENERATOR_VERSION, now),
            GENERATED_FINGERPRINT,
            "generation changed: bump GENERATOR_VERSION and set GENERATED_FINGERPRINT to ({}, {now:#x})",
            GENERATOR_VERSION + 1
        );
    }
}
