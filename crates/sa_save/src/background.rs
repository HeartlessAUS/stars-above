//! # Background walls in a save: section `!background` (plan G-0039)
//!
//! **What it's for.** Every world pixel has a back wall behind it (`sa_world` `background.rs`). The planet's natural
//! back wall is worked out from the seed, so a save never holds it; only back-wall chunks that DIFFER from the natural
//! one are saved (mined, built, a scenario's backed structure), the same rule as the `chunks` section's "changed since
//! generation".
//!
//! ```text
//!   chunks section:       planet chunks that changed               (front)
//!   !background section:  back-wall chunks that differ from natural (behind; planet and sky rows alike)
//! ```
//!
//! **Critical** (`!`): a built back wall holds up the blocks in front of it, so an older build that dropped it would
//! load a world whose structures then collapse. An older build refuses such a save (it's kept aside, never deleted).
//!
//! **Written only when used.** A world whose back walls nobody changed writes no `!background`, so every other
//! section is byte-identical to the writer before background walls and older builds still load the save.

use serde::{Deserialize, Serialize};

/// Section `!background` (version 1): the back-wall chunks that differ from the natural back wall, and ships' mined
/// back walls. Empty = no section in the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BackgroundSection {
    /// The chunks, top row first, then left to right.
    pub chunks: Vec<BackChunkSave>,
    /// Ships whose back wall was mined (a ship's back wall is its rooms; only the holes are news).
    pub ships: Vec<ShipBackSave>,
}

impl BackgroundSection {
    /// Nothing to save (then the save has no `!background` section).
    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty() && self.ships.is_empty()
    }
}

/// One ship's mined back wall: its piece id and the room pixels (its picture, px from the top-left) mined.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShipBackSave {
    pub ship: u32,
    pub holes: Vec<(u16, u16)>,
}

/// One chunk's back wall: 64 × 64 bytes, row by row (material id + the BUILT flag, exactly as in the world). `cy`
/// may be negative (a back wall built in the sky).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BackChunkSave {
    pub cx: u32,
    pub cy: i32,
    pub cells: Vec<u8>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SaveFile;
    use crate::format::tests::sample;

    fn back() -> BackgroundSection {
        BackgroundSection {
            chunks: vec![BackChunkSave {
                cx: 5,
                cy: 12,
                cells: (0..4096)
                    .map(|i| if i % 3 == 0 { 0x83 } else { 0 })
                    .collect(),
            }],
            ships: vec![ShipBackSave {
                ship: 4,
                holes: vec![(10, 40), (11, 40)],
            }],
        }
    }

    #[test]
    fn the_background_section_comes_back_exactly_and_is_critical() {
        let mut s = sample();
        s.background = back();
        let bytes = s.to_bytes().unwrap();
        let tags = crate::sections_in(&bytes).unwrap();
        assert_eq!(
            tags.last(),
            Some(&("!background".to_string(), 1)),
            "{tags:?}"
        );
        let (read, warnings) = SaveFile::from_bytes(&bytes).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(read, s);
        let newer = crate::with_section_version(&bytes, "!background", 2).unwrap();
        let Err(e) = SaveFile::from_bytes(&newer) else {
            panic!("a newer critical background section loaded");
        };
        assert!(e.from_a_newer_game(), "{e:?}");
    }

    /// Nobody changed a back wall: no section, so the save is what the writer before background walls wrote.
    #[test]
    fn unchanged_back_walls_write_no_section() {
        let tags = crate::sections_in(&sample().to_bytes().unwrap()).unwrap();
        assert!(tags.iter().all(|(t, _)| t != "!background"), "{tags:?}");
    }
}
