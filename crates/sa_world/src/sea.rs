//! # A sea at generation (Spike 1 M2, part A1; plan G-0023, idea I-0050 "planet recipe")
//!
//! **What it's for.** Today's generator makes no water at all (spike 002 counted 0 water pixels on seeds 1–10), so
//! there was nowhere big to test water that levels. A [`PlanetRecipe`] says how to build a planet beyond its seed;
//! its first (and so far only) number is the **sea level**. Spike 2's "procedural everything" adds the rest of the
//! recipe; the default recipe makes exactly today's planet (no sea), so every Spike 0 save and script is unchanged.
//!
//! **The sea rule** (no randomness, so every PC and every guest builds the same sea):
//!
//! ```text
//!   1. the sea's top row   = the average ground line − sea_level_px   (sea_level_px > 0 = a higher sea)
//!   2. "open to the sky"   = every air pixel the sky reaches through air (start at the top row; x wraps)
//!   3. every air pixel that is open to the sky AND at or below the sea's top row becomes water
//! ```
//!
//! So valleys below the line fill flat, and caves that open into them flood too; **sealed caves stay dry** (the sky
//! can't reach them), which also means the generated sea has no hidden air pockets under its surface and starts
//! perfectly still.
//!
//! **Keeping it quick** (guests build the same planet when they join, so this costs join time too). The sky is found
//! in two parts: in each column the air from the top down to the first solid pixel (a straight run, no searching),
//! then a flood fill only into the air the runs don't cover (an overhang or a cave mouth open to the side). On a
//! generated planet that second part finds almost nothing: caves start 6 blocks under the surface and hills never
//! step more than 4 blocks. The water is written a chunk at a time, not a pixel at a time.

use crate::chunk::CHUNK;
use crate::coords::CHUNK_PX;
use crate::generate::average_ground_y;
use crate::material::Material;
use crate::world::{World, WorldSize};

/// How to build a planet beyond its seed (idea I-0050's "planet recipe"; Spike 2 adds the rest). The default
/// recipe makes today's planet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlanetRecipe {
    /// The sea's level in pixels ABOVE the average ground line (negative = below it), or None for no sea (today's
    /// planets). Scenario setting `planet.sea_level_px`: −256 to +1,024 (⚠ high values flood most of the planet).
    pub sea_level_px: Option<i64>,
}

/// The y (world pixels, y down) of the sea's top row of water for a sea `sea_level_px` above the average ground
/// line. On the Spike 0 planet the line is at 614 px, so a sea level of 0 puts the top row at y 614.
pub fn sea_top_y(size: WorldSize, sea_level_px: i64) -> i64 {
    // WHY round a float here: the line is a fraction of the world's height (614.4 px on Spike 0); rounding an exact
    // product gives the same whole number on every PC.
    average_ground_y(size).round() as i64 - sea_level_px
}

/// Which air pixels the sky reaches (see the file header): per column, the run of air from the top, plus a bit set
/// of the few extra pixels found by flood fill.
struct SkyMap {
    width: i64,
    height: i64,
    /// Per column x: the first non-air y from the top (the column's straight run of sky is y in 0..run[x]).
    run: Vec<i64>,
    /// One bit per pixel (index y × width + x): sky the runs don't cover (overhangs, cave mouths).
    extra: Vec<u64>,
}

impl SkyMap {
    /// Find the sky in `world` (see the file header).
    fn of(world: &World) -> SkyMap {
        let size = world.size();
        let (width, height) = (size.width_px(), size.height_px());
        let run: Vec<i64> = (0..width)
            .map(|x| {
                (0..height)
                    .find(|&y| world.get_cell(x, y) != 0)
                    .unwrap_or(height)
            })
            .collect();
        let bits = ((width * height) as usize).div_ceil(64);
        let mut sky = SkyMap {
            width,
            height,
            run,
            extra: vec![0; bits],
        };
        let seeds = sky.side_openings(world);
        sky.flood(world, seeds);
        sky
    }

    /// Is (x, y) (x already inside the strip) sky?
    fn reaches(&self, x: i64, y: i64) -> bool {
        y < self.run[x as usize] || self.extra_has(x, y)
    }

    fn extra_has(&self, x: i64, y: i64) -> bool {
        let i = (y * self.width + x) as usize;
        self.extra[i / 64] & (1 << (i % 64)) != 0
    }

    fn extra_set(&mut self, x: i64, y: i64) {
        let i = (y * self.width + x) as usize;
        self.extra[i / 64] |= 1 << (i % 64);
    }

    /// Air pixels beside a column's run that aren't in their own column's run: where the sky leaks sideways (a
    /// deeper column next to a shallower one never counts: its run covers that air already).
    fn side_openings(&self, world: &World) -> Vec<(i64, i64)> {
        let mut seeds = Vec::new();
        for x in 0..self.width {
            for nx in [x - 1, x + 1] {
                let nx = nx.rem_euclid(self.width);
                for y in self.run[nx as usize]..self.run[x as usize] {
                    if world.get_cell(nx, y) == 0 {
                        seeds.push((nx, y));
                    }
                }
            }
        }
        seeds
    }

    /// Flood fill through air from `seeds`, marking every pixel no run covers. x wraps; y stops at the world's edges.
    fn flood(&mut self, world: &World, mut stack: Vec<(i64, i64)>) {
        while let Some((x, y)) = stack.pop() {
            if self.reaches(x, y) {
                continue;
            }
            self.extra_set(x, y);
            for (nx, ny) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                let nx = nx.rem_euclid(self.width);
                if (0..self.height).contains(&ny)
                    && world.get_cell(nx, ny) == 0
                    && !self.reaches(nx, ny)
                {
                    stack.push((nx, ny));
                }
            }
        }
    }
}

/// Fill the sea into `world` (the rule in the file header): every air pixel the sky reaches, at or below the sea's
/// top row, becomes water. Returns how many pixels became water. Writes whole chunks at a time (see the header).
pub fn add_sea(world: &mut World, sea_level_px: i64) -> u64 {
    let size = world.size();
    let top = sea_top_y(size, sea_level_px).max(0);
    if top >= size.height_px() {
        return 0;
    }
    let sky = SkyMap::of(world);
    let mut made = 0;
    for cy in top / CHUNK_PX..size.chunks_y as i64 {
        for cx in 0..size.chunks_x as i64 {
            made += fill_chunk(world, &sky, cx, cy, top);
        }
    }
    made
}

/// The sea's pixels in chunk (cx, cy): a copy of its cells with the sea filled in, written back only if anything
/// changed. Returns how many became water.
fn fill_chunk(world: &mut World, sky: &SkyMap, cx: i64, cy: i64, top: i64) -> u64 {
    let mut cells = world.chunk_cells(cx, cy).to_vec();
    let water = Material::Water as u8;
    let mut made = 0;
    for (i, cell) in cells.iter_mut().enumerate() {
        let (x, y) = (
            cx * CHUNK_PX + (i % CHUNK) as i64,
            cy * CHUNK_PX + (i / CHUNK) as i64,
        );
        if *cell == 0 && y >= top && sky.reaches(x, y) {
            *cell = water;
            made += 1;
        }
    }
    if made > 0 {
        world.set_chunk_cells(cx, cy, &cells);
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generate::{generate, generate_with};

    /// A small world (32 × 8 chunks), like the generator's own tests.
    const SMALL: WorldSize = WorldSize {
        chunks_x: 32,
        chunks_y: 8,
    };

    const WATER: u8 = Material::Water as u8;

    /// The default recipe (no sea) makes exactly today's planet: the generator's version and fingerprint test
    /// (`the_generator_version_matches_what_it_makes`) keeps covering it.
    #[test]
    fn the_default_recipe_is_todays_planet() {
        let today = generate(1, SMALL);
        let recipe = generate_with(1, SMALL, &PlanetRecipe::default());
        assert_eq!(recipe.fingerprint(), today.fingerprint());
        assert_eq!(recipe.material_counts()[Material::Water as usize], 0);
    }

    /// The same seed and recipe give the same sea, pixel for pixel; another sea level gives another world.
    #[test]
    fn the_same_recipe_makes_the_same_sea() {
        let r = PlanetRecipe {
            sea_level_px: Some(40),
        };
        let a = generate_with(3, SMALL, &r);
        let b = generate_with(3, SMALL, &r);
        assert_eq!(a.fingerprint(), b.fingerprint());
        let c = generate_with(
            3,
            SMALL,
            &PlanetRecipe {
                sea_level_px: Some(0),
            },
        );
        assert_ne!(a.fingerprint(), c.fingerprint());
        assert!(a.material_counts()[Material::Water as usize] > 0);
    }

    /// The `sea` scenario's planet (seed 1, the normal size, sea 40 px up) holds exactly 351,880 px of water. The
    /// script `sea-starts-asleep` checks the same number in the running game, so the two pin each other: a change
    /// to the sea rule changes both, on purpose.
    #[test]
    fn the_sea_scenarios_water_is_pinned() {
        let w = generate_with(
            1,
            WorldSize::SPIKE0,
            &PlanetRecipe {
                sea_level_px: Some(40),
            },
        );
        assert_eq!(w.material_counts()[Material::Water as usize], 351_880);
    }

    /// On a real generated planet the sea's surface is flat: in every column whose ground is below the line, the
    /// top water pixel sits exactly on the sea's top row; columns whose ground is higher hold no water above it.
    #[test]
    fn the_sea_surface_is_flat_at_the_line() {
        let level = 60;
        let w = generate_with(
            1,
            SMALL,
            &PlanetRecipe {
                sea_level_px: Some(level),
            },
        );
        let top = sea_top_y(SMALL, level);
        let (mut wet, mut dry) = (0, 0);
        for x in 0..SMALL.width_px() {
            let first_water = (0..SMALL.height_px()).find(|&y| w.get_cell(x, y) == WATER);
            let ground = w.surface_y(x);
            if ground > top {
                assert_eq!(first_water, Some(top), "column {x}: ground at {ground}");
                wet += 1;
            } else {
                assert!(
                    first_water.is_none_or(|y| y > ground),
                    "column {x}: no water above the ground when the ground is above the sea"
                );
                dry += 1;
            }
        }
        assert!(wet > 50 && dry > 50, "a real coast: {wet} wet, {dry} dry");
    }

    /// A stone world with sky above row 100, and a sealed air pocket below the sea line: the pocket stays dry
    /// (the sky can't reach it), while a shaft open to the sky floods up to the line.
    fn sealed_and_open() -> World {
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 4,
        };
        let mut w = World::new_filled(size, 0, Material::Stone);
        for y in 0..100 {
            for x in 0..size.width_px() {
                w.set(x, y, Material::Air);
            }
        }
        for y in 100..200 {
            for x in 40..50 {
                w.set(x, y, Material::Air); // a shaft open to the sky
            }
        }
        for y in 150..180 {
            for x in 100..140 {
                w.set(x, y, Material::Air); // a sealed cave
            }
        }
        w
    }

    #[test]
    fn a_sealed_cave_stays_dry() {
        let mut w = sealed_and_open();
        // The line: the average ground of a 4-chunk-tall world is 76.8 → 77; 77 - (-50) = y 127.
        let made = add_sea(&mut w, -50);
        assert_eq!(sea_top_y(w.size(), -50), 127);
        let count = |w: &World, x0: i64, y0: i64, x1: i64, y1: i64| {
            (y0..y1)
                .flat_map(|y| (x0..x1).map(move |x| (x, y)))
                .filter(|&(x, y)| w.get_cell(x, y) == WATER)
                .count()
        };
        assert_eq!(
            count(&w, 40, 127, 50, 200),
            10 * 73,
            "the shaft floods from the line down"
        );
        assert_eq!(count(&w, 40, 0, 50, 127), 0, "nothing above the line");
        assert_eq!(
            count(&w, 100, 150, 140, 180),
            0,
            "the sealed cave stays dry"
        );
        assert_eq!(made, 10 * 73);
        assert_eq!(
            w.material_counts(),
            w.count_materials(),
            "counts kept right"
        );
    }

    /// The sky reaches round corners too, and across the wrap seam: a shaft at the right end of the strip opens into
    /// a tunnel that runs across x = 0 under a stone ceiling. The tunnel past the seam floods (found by the flood
    /// fill, not the column runs), and its water is level with the shaft's.
    #[test]
    fn the_fill_crosses_the_seam_and_goes_round_corners() {
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 4,
        };
        let width = size.width_px();
        let mut w = World::new_filled(size, 0, Material::Stone);
        for y in 0..100 {
            for x in 0..width {
                w.set(x, y, Material::Air);
            }
        }
        for y in 100..200 {
            for x in width - 8..width {
                w.set(x, y, Material::Air); // the shaft, at the right end of the strip
            }
        }
        for y in 180..200 {
            for x in 0..20 {
                w.set(x, y, Material::Air); // the tunnel's far end, past the seam, under 80 px of stone
            }
        }
        add_sea(&mut w, -50); // top row y 127
        assert_eq!(
            w.get_cell(10, 190),
            WATER,
            "past the seam, round the corner"
        );
        assert_eq!(
            w.get_cell(10, 180),
            WATER,
            "the tunnel fills to its ceiling"
        );
        assert_eq!(w.get_cell(width - 4, 127), WATER, "the shaft's surface");
        assert_eq!(w.get_cell(width - 4, 126), 0, "air above the line");
    }

    /// Not a check: how long a sea adds to generating the Spike 0 planet (plan A1: aim ≤ +100 ms). Run with
    /// `cargo test -p sa_world --release -- --ignored --nocapture sea_generation_time`.
    #[test]
    #[ignore]
    fn sea_generation_time() {
        let size = WorldSize::SPIKE0;
        for (name, level) in [("no sea", None), ("sea", Some(40)), ("sea-wrap", Some(330))] {
            let started = std::time::Instant::now();
            let w = generate_with(
                1,
                size,
                &PlanetRecipe {
                    sea_level_px: level,
                },
            );
            println!(
                "{name}: {:.1} ms, {} water px",
                started.elapsed().as_secs_f64() * 1000.0,
                w.material_counts()[Material::Water as usize]
            );
        }
    }
}
