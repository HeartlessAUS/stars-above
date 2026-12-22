//! # Mining crumbs in a save: section `crumbs` (background walls part B, plan G-0039 step 11)
//!
//! **What it's for.** Every mined pixel drops a crumb; a block's worth near a player is pulled in and counted in that
//! player's **collected tally** (`sa_server` `collect.rs`). The crumbs themselves are ordinary world pixels (the
//! `chunks` section has them, the `sim` section which of them mining made). This section keeps what lives nowhere
//! else:
//!
//! ```text
//!   crumbs section:  players [(id, [(material, blocks, px)])]      each player's collected tally
//!                    pack_waits [(cell x, cell y, since tick)]     cells of mining crumbs waiting to pack
//! ```
//!
//! Crumbs being pulled towards a player when the game saves are counted into the tally first (the server finishes
//! every pull), so a save never holds pixels in flight.
//!
//! **Optional, version 1** (safe to ignore): an older build skips it with a warning and loses only the tallies and the
//! pack waits (no world pixel). **Written only when used**: a world where nobody collected anything and nothing waits
//! to pack writes no `crumbs` section, so every other save is byte for byte as before.

use serde::{Deserialize, Serialize};

/// Section `crumbs` (version 1). Empty = no section in the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CrumbsSection {
    /// Every player's collected tally, by player id.
    pub players: Vec<CollectedSave>,
    /// Block cells of mining crumbs ready to pack and waiting ("they settle after a while"): (top-left x, y, the tick
    /// the wait began).
    pub pack_waits: Vec<(i64, i64, u64)>,
}

impl CrumbsSection {
    /// Nothing to save (then the save has no `crumbs` section).
    pub fn is_empty(&self) -> bool {
        self.players.is_empty() && self.pack_waits.is_empty()
    }
}

/// One player's collected tally: (material byte, blocks' worth under its name, pixels of it), one row per material.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CollectedSave {
    pub id: u32,
    pub rows: Vec<(u8, u32, u64)>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SaveFile;
    use crate::format::tests::sample;

    #[test]
    fn the_crumbs_section_comes_back_exactly_and_is_optional() {
        let mut s = sample();
        s.crumbs = CrumbsSection {
            players: vec![CollectedSave {
                id: 1,
                rows: vec![(2, 3, 192)],
            }],
            pack_waits: vec![(104, 232, 600)],
        };
        let bytes = s.to_bytes().unwrap();
        let tags = crate::sections_in(&bytes).unwrap();
        assert_eq!(tags.last(), Some(&("crumbs".to_string(), 1)), "{tags:?}");
        let (read, warnings) = SaveFile::from_bytes(&bytes).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(read, s);
        // A newer version of an optional section is skipped with a warning, never refused.
        let newer = crate::with_section_version(&bytes, "crumbs", 2).unwrap();
        let (read, warnings) = SaveFile::from_bytes(&newer).unwrap();
        assert!(!warnings.is_empty());
        assert!(read.crumbs.is_empty());
    }

    /// Nobody collected anything: no section, so the save is what the writer before mining crumbs wrote.
    #[test]
    fn nothing_collected_writes_no_section() {
        let tags = crate::sections_in(&sample().to_bytes().unwrap()).unwrap();
        assert!(tags.iter().all(|(t, _)| t != "crumbs"), "{tags:?}");
    }
}
