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

use crate::{Server, Tuning};
use sa_net::SkyBlocksHold;
use sa_save::{SkyChunkSave, SkySection};
use sa_sim::{SkySimState, Support};
use sa_world::{BLOCK_PX, CHUNK, CHUNK_PX, MaterialTable, SKY_ROWS, World};
use std::collections::{BTreeMap, BTreeSet};

// Bridge run 3 (L1): one gravity number per sky row for the sand simulation (`sky/gravity.rs`).
mod gravity;
// Bridge run 3 (L3–L4): wreckage in orbit, loose rocks, the band's height (`sky/wreck.rs`).
mod wreck;

/// The sky's ceiling: the top pixel row anything can be stored in (102,400 px above y = 0, `sa_world`'s `sky.rs`).
pub(crate) const CEILING_Y: i64 = -SKY_ROWS * CHUNK_PX;

/// Does a block in row `by` hold itself up, whatever is under it? Bridge run 3 (L2, Hearty's Q-0029,
/// `sky.blocks_hold`): with the default "above the edge of space", sky blocks above that line do (in orbit, like
/// asteroids), and below it the normal crumble rule decides (support's band, `sa_sim`'s `support/band.rs`); with
/// "anywhere" ⚠ every sky block does (by < 0). Planet blocks never do.
pub(crate) fn holds_itself(by: i64, t: &Tuning) -> bool {
    by < sky_line(t).unwrap_or(0).min(0)
}

/// The edge of space as a block row, for support's band (`Support::set_sky_line`): `floor(edge y ÷ 8)`, or None
/// when `sky.blocks_hold` = anywhere (no band: every sky block holds itself).
pub(crate) fn sky_line(t: &Tuning) -> Option<i64> {
    match t.sky.blocks_hold {
        SkyBlocksHold::Anywhere => None,
        SkyBlocksHold::AboveEdgeOfSpace => {
            let edge_y = t.planet.ground_y_px - t.space.atmosphere_top_px;
            Some((edge_y / BLOCK_PX as f64).floor() as i64)
        }
    }
}

/// Support (what holds blocks up) counted for `world` with `t`'s sky line, so a world that already holds sky blocks
/// below the edge of space (sky-lab, a loaded save) gets its band while the server is made, not in its first tick
/// (`Support::with_sky_line` says why). With an untouched sky it's exactly the old `Support::new`.
pub(crate) fn support_for(world: &World, table: &MaterialTable, t: &Tuning) -> Support {
    let mut st = t.support;
    st.band_headroom_rows = t.sky.band_headroom_rows; // fix run 10c (E-0062): the band's headroom, as every tick
    Support::with_sky_line(world, table, &st, sky_line(t))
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

    /// Bridge run 3 (L2): add every stored sky chunk whose counter moved since last time to `out`, and remember its
    /// new counter. Break-off (`crumble.rs` `take_changed`) uses it so islands in support's band (the sky below the
    /// edge of space) break off as on the ground. Costs one look per stored sky chunk (none in an untouched sky).
    pub(crate) fn take_sky_changed(&mut self, world: &World, out: &mut BTreeSet<(i64, i64)>) {
        for (cx, cy, _) in world.sky_chunks() {
            let now = world.chunk_version(cx, cy);
            let seen = self.sky.entry((cy, cx)).or_insert(0);
            if *seen != now {
                *seen = now;
                out.insert((cx, cy));
            }
        }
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

    /// The `!sky` section for a save holding the sky chunks `chunks` (from [`Server::sky_chunks_since_start`]), and
    /// (bridge run 3, L1) the sky's simulation memory: its awake chunks, crumb chunks and the chunks each player holds
    /// sand up in. WHY only chunks that hold something: an all-air chunk has nothing that can move (it isn't saved
    /// either), so leaving it out changes nothing, and an emptied sky then writes no `!sky` at all.
    pub(crate) fn sky_to_save(&self, chunks: &[(i64, i64)]) -> SkySection {
        let sim = self.sim.sky_state();
        let keep = |list: &[(i64, i64)]| -> Vec<(u32, i32)> {
            (list.iter())
                .filter(|&&(cx, cy)| !all_air(self.world.chunk_cells(cx, cy)))
                .map(|&(cx, cy)| (cx as u32, cy as i32))
                .collect()
        };
        SkySection {
            chunks: chunks
                .iter()
                .map(|&(cx, cy)| SkyChunkSave {
                    cx: cx as u32,
                    cy: cy as i32,
                    cells: self.world.chunk_cells(cx, cy).to_vec(),
                })
                .collect(),
            awake: keep(&sim.awake),
            crumb_chunks: keep(&sim.crumb_chunks),
            held_by_player: (sim.held_by_player.iter())
                .map(|(id, list)| (*id, keep(list)))
                .filter(|(_, list)| !list.is_empty())
                .collect(),
        }
    }

    /// Put a save's sky simulation memory back (bridge run 3, L1): after the planet's (`Sim::set_state`, which
    /// forgets the sky's).
    pub(crate) fn sky_sim_from_save(&mut self, sky: &SkySection) {
        let back = |list: &[(u32, i32)]| -> Vec<(i64, i64)> {
            list.iter()
                .map(|&(cx, cy)| (cx as i64, cy as i64))
                .collect()
        };
        self.sim.set_sky_state(&SkySimState {
            awake: back(&sky.awake),
            crumb_chunks: back(&sky.crumb_chunks),
            held_by_player: (sky.held_by_player.iter())
                .map(|(id, list)| (*id, back(list)))
                .collect(),
        });
    }

    /// How many sky chunks are stored now (the harness's `SkyChunks` check, F3).
    pub fn sky_chunk_count(&self) -> usize {
        self.world.sky().len()
    }

    /// How many stored sky chunks the sand simulation will step next tick (F3's "sky chunks awake").
    pub fn sky_awake_count(&self) -> usize {
        self.sim
            .active_chunks()
            .into_iter()
            .filter(|&(cx, cy)| cy < 0 && self.world.sky().get(cx, cy).is_some())
            .count()
    }

    /// Is (cx, cy) a chunk the simulation can step: any planet chunk, or a sky chunk the world has stored? (A sky
    /// chunk woken but never stored is all air: the next step drops it unstepped, so counts leave it out.)
    pub(crate) fn steppable(&self, cx: i64, cy: i64) -> bool {
        cy >= 0 || self.world.sky().get(cx, cy).is_some()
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
