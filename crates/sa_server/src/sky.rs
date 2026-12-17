//! # The sky on the server: what changed up there, for saves and joining guests (Spike 1 bridge K2–K4, G-0025)
//!
//! **What it's for.** Since the bridge the sky above the planet strip is stored world (`sa_world`'s `sky.rs`). Two
//! things need to know which sky chunks to write down or send: a save (the `!sky` section, `sa_save`'s `sky.rs`) and a
//! guest who joins late (it rebuilds the untouched world from the scenario, so it needs only what changed). Both use
//! the ONE "changed since the start" list, [`Server::changed_chunks`] (`save.rs`), which is the planet's changed chunks
//! and then this file's [`Server::sky_chunks_since_start`].
//!
//! ```text
//!   world built (scenario + its structures, some maybe in the sky) ──► Server::new notes every chunk's counter
//!        planet: a list by chunk index          sky: a map (cy, cx) → counter (an unstored chunk counts as 0)
//!   later: a sky chunk is "changed" if its counter moved, and it holds something or the scenario had it stored
//!        (a structure dug back to air must be saved; an empty chunk nobody built is the same as no chunk)
//! ```
//!
//! **Order rule:** sky chunks are listed top row first, then left to right (`World::sky_chunks`), never by slot,
//! so a save → load gives the same list.

use crate::Server;
use sa_save::{SkyChunkSave, SkySection};
use sa_world::{CHUNK, CHUNK_PX, SKY_ROWS, World};
use std::collections::BTreeMap;

/// The sky's ceiling: the top pixel row anything can be stored in (102,400 px above y = 0, `sa_world`'s `sky.rs`).
pub(crate) const CEILING_Y: i64 = -SKY_ROWS * CHUNK_PX;

/// Does a block in row `by` hold itself up, whatever is under it? Every sky block does (by < 0), until bridge run
/// 3's support band (L2, Hearty's Q-0029: above the edge of space they keep holding themselves; below it the normal
/// crumble rule takes over). WHY for now: support (what holds blocks up) only covers the planet strip, so a block
/// placed in the sky never crumbles; a piece that settles up there must behave the same, not turn to rubble.
pub(crate) fn holds_itself(by: i64) -> bool {
    by < 0
}

/// Every chunk's change counter when the world started (or, after a load, when the untouched world was generated
/// again): the planet's in chunk-list order (index cy × chunks_x + cx), and each stored sky chunk's by (cy, cx). An
/// unstored sky chunk counts as 0.
#[derive(Clone, Debug, Default)]
pub(crate) struct ChunkVersions {
    pub(crate) planet: Vec<u32>,
    pub(crate) sky: BTreeMap<(i64, i64), u32>,
}

impl ChunkVersions {
    /// The counters of `world` as it is now.
    pub(crate) fn of(world: &World) -> ChunkVersions {
        let size = world.size();
        let planet = (0..size.chunks_y as i64)
            .flat_map(|cy| (0..size.chunks_x as i64).map(move |cx| (cx, cy)))
            .map(|(cx, cy)| world.chunk_version(cx, cy))
            .collect();
        let sky = world
            .sky_chunks()
            .map(|(cx, cy, _)| ((cy, cx), world.chunk_version(cx, cy)))
            .collect();
        ChunkVersions { planet, sky }
    }
}

/// Is every byte plain air (what an unstored sky chunk reads as)?
fn all_air(cells: &[u8]) -> bool {
    cells.iter().all(|&c| c == 0)
}

impl Server {
    /// The sky chunks a save or a late joiner needs, as (cx, cy), top row first: those whose counter moved since the
    /// start (with `all`: every one), leaving out all-air chunks the start didn't have (they're the same world as no
    /// chunk at all). See the file header.
    pub(crate) fn sky_chunks_since_start(&self, all: bool) -> Vec<(i64, i64)> {
        self.world
            .sky_chunks()
            .filter(|&(cx, cy, cells)| {
                let base = self.base_versions.sky.get(&(cy, cx)).copied();
                let changed = self.world.chunk_version(cx, cy) != base.unwrap_or(0);
                (all || changed) && (base.is_some() || !all_air(cells))
            })
            .map(|(cx, cy, _)| (cx, cy))
            .collect()
    }

    /// The `!sky` section for a save holding the sky chunks `chunks` (from [`Server::sky_chunks_since_start`]). The
    /// sky's simulation lists stay empty until the sky's sand moves (bridge run 3, L1).
    pub(crate) fn sky_to_save(&self, chunks: &[(i64, i64)]) -> SkySection {
        SkySection {
            chunks: chunks
                .iter()
                .map(|&(cx, cy)| SkyChunkSave {
                    cx: cx as u32,
                    cy: cy as i32,
                    cells: self.world.chunk_cells(cx, cy).to_vec(),
                })
                .collect(),
            ..Default::default()
        }
    }

    /// How many sky chunks are stored now (the harness's `SkyChunks` check, F3).
    pub fn sky_chunk_count(&self) -> usize {
        self.world.sky().len()
    }
}

/// Lay a save's sky chunks over the generated world. A chunk outside the sky (a row at or below y = 0, above the
/// ceiling, a column outside the planet) or of the wrong size means a damaged save: an error, so a half-loaded world
/// is never played (the caller drops the world it was building).
pub(crate) fn lay_sky(world: &mut World, sky: &SkySection) -> Result<(), String> {
    let chunks_x = world.size().chunks_x;
    for c in &sky.chunks {
        let cy = c.cy as i64;
        let inside = cy < 0 && world.holds_row(cy * CHUNK_PX) && c.cx < chunks_x;
        if !inside || c.cells.len() != CHUNK * CHUNK {
            return Err(format!(
                "the save's sky chunk ({}, {}) is damaged",
                c.cx, c.cy
            ));
        }
        world.set_chunk_cells(c.cx as i64, cy, &c.cells);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
