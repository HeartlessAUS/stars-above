//! # The sky in a save: section `!sky` (Spike 1 bridge K3, plan G-0025)
//!
//! **What it's for.** Since the bridge the sky above the planet strip is real world (Hearty's Q-0022): blocks built
//! up there, wreckage that settled, sand poured on a platform in orbit. The planet's chunks go in the required
//! `chunks` section, whose rows are `u32` (0 and down); sky rows are negative, so the sky's chunks get a section of
//! their own. `ChunkSave` and `chunks` are untouched.
//!
//! ```text
//!   chunks section:  planet chunks that changed (cx, cy ≥ 0)              ← unchanged since M6
//!   !sky section:    sky chunks that changed (cx, cy < 0), and (since bridge run 3) the sky's awake / crumb / held lists
//! ```
//!
//! **Critical** (its tag starts with `!`, `format/critical.rs`): sky chunks are matter, and the format's rule puts
//! matter an older build must not drop in a critical section. An older build refuses such a save (it's kept aside,
//! never deleted) instead of loading it without the sky and later saving over it.
//!
//! **Written only when the sky holds something.** An untouched sky writes no `!sky` at all, so every other section
//! is byte-identical to the writer before the bridge and older builds still load the save (Hearty's `run.cmd` build
//! can open worktree saves that never went up there).
//!
//! **Checked at load** (`sa_server`'s `save.rs`): every row must be in the sky and under the ceiling, every chunk
//! 4,096 bytes; a damaged save is an error, never half-loaded.

use serde::{Deserialize, Serialize};

/// Section `!sky` (version 1): the sky chunks that changed since the world was built, and (from bridge run 3, L1)
/// the sky's sand-simulation memory. Empty = no section in the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SkySection {
    /// The sky chunks, top row first, then left to right.
    pub chunks: Vec<SkyChunkSave>,
    /// Sky chunks awake for the next simulation step, as (cx, cy): sand or water still moving up there when the save
    /// was made (bridge run 3, L1; saves from run 2 have none). Only chunks that hold something are listed.
    pub awake: Vec<(u32, i32)>,
    /// Sky chunks holding crumbs, as (cx, cy) (filled since run 3).
    pub crumb_chunks: Vec<(u32, i32)>,
    /// Per player id: sky chunks where that player's box held sand up or water back, as (cx, cy) (filled since run 3).
    pub held_by_player: Vec<(u32, Vec<(u32, i32)>)>,
}

impl SkySection {
    /// Nothing to save: no sky chunk and no simulation memory up there (then the save has no `!sky` section).
    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
            && self.awake.is_empty()
            && self.crumb_chunks.is_empty()
            && self.held_by_player.is_empty()
    }
}

/// One sky chunk's pixels: 64 × 64 bytes, row by row (material id + flags, exactly as in the world). `cy` is negative
/// (−1 = the row just above y = 0).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SkyChunkSave {
    pub cx: u32,
    pub cy: i32,
    pub cells: Vec<u8>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SaveFile;
    use crate::format::tests::sample;

    fn sky() -> SkySection {
        SkySection {
            chunks: vec![SkyChunkSave {
                cx: 3,
                cy: -28,
                cells: (0..4096).map(|i| (i % 5) as u8).collect(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn the_sky_section_comes_back_exactly_and_is_critical() {
        let mut s = sample();
        s.sky = sky();
        // WHY no one aboard: M3's optional `aboard` section is written after `!sky`; this checks `!sky` is last of
        // the sections a sky-only save writes.
        s.aboard = Default::default();
        let bytes = s.to_bytes().unwrap();
        let tags = crate::sections_in(&bytes).unwrap();
        assert_eq!(tags.last(), Some(&("!sky".to_string(), 1)), "{tags:?}");
        let (back, warnings) = SaveFile::from_bytes(&bytes).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(back, s);
        // A newer version of a critical section stops the load (a newer build's sky must not be dropped).
        let newer = crate::with_section_version(&bytes, "!sky", 2).unwrap();
        let Err(e) = SaveFile::from_bytes(&newer) else {
            panic!("a newer critical sky section loaded");
        };
        assert!(e.from_a_newer_game(), "{e:?}");
    }

    /// An untouched sky writes no `!sky` section, so the save is exactly what the writer before the bridge wrote.
    #[test]
    fn an_empty_sky_writes_no_section() {
        let s = sample();
        assert!(s.sky.is_empty());
        let tags = crate::sections_in(&s.to_bytes().unwrap()).unwrap();
        assert!(tags.iter().all(|(t, _)| t != "!sky"), "{tags:?}");
    }

    /// The plan's number (G-0025, "Sky saves"): one stored sky chunk is at most 4,110 bytes of section before LZ4
    /// (4,096 cells, a 2-byte length, the two row/column numbers and the three empty lists).
    #[test]
    fn one_sky_chunk_is_at_most_4110_bytes_before_packing() {
        let one = postcard::to_allocvec(&sky()).unwrap();
        assert!(one.len() <= 4110, "{} bytes", one.len());
        let mut two = sky();
        two.chunks.push(two.chunks[0].clone());
        let both = postcard::to_allocvec(&two).unwrap();
        assert!(
            both.len() - one.len() <= 4110,
            "a second chunk adds {}",
            both.len() - one.len()
        );
    }
}
