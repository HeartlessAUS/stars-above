//! # sa_world: the world's DATA (what's where)
//!
//! Engine-free (no drawing code here; see `docs/architecture.md`). The pieces, smallest first:
//! - [`Material`] (material.rs): what one pixel is made of: air, grass, dirt, stone, sand, bedrock, water or gravel.
//!   One byte per pixel: the material id plus two flags (LOOSE crumb, FIXED powder) used by the sand simulation.
//! - [`MaterialTable`] (materials.rs): the numbers per material (moves as static/powder/liquid, density, mining
//!   speed, colour…), read from `data/materials.ron` so they can be modded; built-in defaults if the file breaks.
//! - **Pixels → blocks → chunks** (coords.rs): a block is 8×8 pixels; a chunk is 64×64 pixels (8×8 blocks).
//!   Chunks are the unit for "what changed", saving and sending over the network.
//! - **Wrap maths** (coords.rs): planets are flat strips that join up at the ends. Any x, however large or
//!   negative, maps into the strip with [`wrap_x`]. There's no wall at the seam, only maths.
//! - [`Chunk`] (chunk.rs) and [`World`] (world.rs): the storage. `y = 0` is the TOP of the planet strip and y grows
//!   downward to the unbreakable bedrock at the bottom, the same as rows in a picture. Above y = 0 is the **sky**
//!   ([`Sky`], sky.rs; Spike 1 bridge): ordinary chunks too, stored only once something is written up there, up to a
//!   ceiling ([`SKY_ROWS`]).
//! - [`generate`] (generate.rs): builds a planet strip from a seed (hills, dirt, stone, caves, sand pockets,
//!   bedrock). Same seed → same planet, always. [`generate_with`] takes a [`PlanetRecipe`] too (Spike 1 M2, sea.rs:
//!   a sea at a chosen level; the default recipe is today's planet).
//! - noise.rs: the small "smooth randomness" maths that generation uses, written here (≈60 lines) so every
//!   step can be explained and so it wraps around the strip perfectly.
//!
//! Saves (M6, crate `sa_save`) keep only the chunks that changed; the rest is generated again from the seed, which
//! is why generation carries a version number ([`GENERATOR_VERSION`]).

mod background; // background walls (G-0039): the layer behind every pixel
mod chunk;
mod coords;
mod generate;
mod material;
mod materials;
pub mod noise;
mod sea; // Spike 1 M2 (G-0023): a sea at generation
mod sky; // Spike 1 bridge K1 (G-0025): the sky as stored world, sparse
mod world;

pub use background::{BUILT, NaturalBack, is_built};
pub use chunk::{CHUNK, Chunk};
pub use coords::{BLOCK_PX, BLOCKS_PER_CHUNK, CHUNK_PX, shortest_dx, wrap_x};
pub use generate::{
    GENERATOR_VERSION, average_ground_y, generate, generate_with, pixel_surface, surface_block,
};
pub use material::{FIXED, HELD, ID_MASK, LOOSE, Material, is_fixed, is_held, is_loose};
pub use materials::{Behaviour, MaterialProps, MaterialTable};
pub use sea::{PlanetRecipe, add_sea, sea_top_y};
pub use sky::{SKY_ROWS, Sky};
pub use world::{MATERIAL_IDS, World, WorldSize}; // background walls (G-0039)
