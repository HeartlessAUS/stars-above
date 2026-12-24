//! # A scenario's loose pieces in a save: section `loose` (fix run 16, issue E-0079)
//!
//! **What it's for.** A scenario can drop loose pieces in at the start (the harbour's planks and stone blocks, the
//! raft lab's rafts: `sa_server` `floating/loose.rs`). The server remembers their ids in the order the scenario
//! listed them, and three things use that list: a script's `Piece(n)`, the test bench's `ship: 100+` tools, and the
//! flight log, which calls such a body "loose" rather than "debris". The pieces themselves (ids, pictures, poses) were
//! always in the `pieces` section; only the LIST was lost, so after a load a raft was "debris" in the log and
//! `ship: 100` found nothing. This section keeps the list:
//!
//! ```text
//!   loose section:  pieces [id, id, …]      the scenario's loose pieces, in its order (a settled one keeps its place)
//! ```
//!
//! **Optional, version 1** (safe to ignore): an older build skips it with a warning and loses only the names (the
//! bodies stay). A save from before it loads with an empty list, as every load did before. **Written only when
//! used**: a world whose scenario dropped no loose pieces writes no `loose` section, so its save is byte for byte as
//! before.

use serde::{Deserialize, Serialize};

/// Section `loose` (version 1). Empty = no section in the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LooseSection {
    /// The scenario's loose pieces' ids, in the order it listed them (`Server::loose_pieces`).
    pub pieces: Vec<u32>,
}

impl LooseSection {
    /// Nothing to save (then the save has no `loose` section).
    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SaveFile;
    use crate::format::tests::sample;

    /// The list comes back exactly, in its order, as the last section; a newer version of it is skipped with a
    /// warning (optional), never refused.
    #[test]
    fn the_loose_section_comes_back_exactly_and_is_optional() {
        let mut s = sample();
        s.loose = LooseSection {
            pieces: vec![7, 3, 12],
        };
        let bytes = s.to_bytes().unwrap();
        let tags = crate::sections_in(&bytes).unwrap();
        assert_eq!(tags.last(), Some(&("loose".to_string(), 1)), "{tags:?}");
        let (read, warnings) = SaveFile::from_bytes(&bytes).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(read, s);
        let newer = crate::with_section_version(&bytes, "loose", 2).unwrap();
        let (read, warnings) = SaveFile::from_bytes(&newer).unwrap();
        assert!(!warnings.is_empty());
        assert!(read.loose.is_empty());
    }

    /// A scenario with no loose pieces: no section, so the save is what the writer before this section wrote.
    #[test]
    fn no_loose_pieces_writes_no_section() {
        let tags = crate::sections_in(&sample().to_bytes().unwrap()).unwrap();
        assert!(tags.iter().all(|(t, _)| t != "loose"), "{tags:?}");
    }
}
