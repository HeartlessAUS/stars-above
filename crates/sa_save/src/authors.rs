//! # Who made and touched things: section `authors` (server groundwork HS-0, row 2)
//!
//! **What it's for.** Every body remembers which player made it and who touched it last, and the ground remembers which
//! blocks a player placed (`sa_server/src/crumble/authors.rs` has the rules). This section keeps that over a save:
//!
//! ```text
//!   authors section:  bodies  [body id, made by, touched by + when + how]     only bodies somebody made or touched
//!                     placed  [row, first column, how many, who]              runs of placed blocks, side by side
//! ```
//!
//! **Optional, version 1:** an older build skips it with a warning and loses only the names, never a pixel. A save from
//! before it loads with everything made by "nobody". **Written only when used:** a world where nobody placed a block or
//! touched a body has no `authors` section, so its save is byte for byte as before.

use serde::{Deserialize, Serialize};

/// Section `authors` (version 1). Empty = no section in the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AuthorsSection {
    pub bodies: Vec<BodyAuthorSave>,
    pub placed: Vec<PlacedRun>,
}

/// One body's names. None = nobody.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BodyAuthorSave {
    /// The piece's id in the `pieces` section.
    pub id: u32,
    pub made_by: Option<u32>,
    pub touched: Option<TouchSave>,
}

/// Who touched a body last, at which planet tick, and how (0 dug, 1 steered, 2 knocked loose).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TouchSave {
    pub who: u32,
    pub tick: u64,
    pub how: u8,
}

/// `len` blocks side by side in row `by`, from column `bx` on, placed by `who`. A row above the ground is negative.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlacedRun {
    pub by: i64,
    pub bx: i64,
    pub len: u32,
    pub who: u32,
}

impl AuthorsSection {
    /// Nothing to save (then the save has no `authors` section).
    pub fn is_empty(&self) -> bool {
        self.bodies.is_empty() && self.placed.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SaveFile;
    use crate::format::tests::sample;

    /// The names come back exactly; a newer version of the section is skipped with a warning, never refused.
    #[test]
    fn the_authors_section_comes_back_exactly_and_is_optional() {
        let mut s = sample();
        s.authors = AuthorsSection {
            bodies: vec![BodyAuthorSave {
                id: 7,
                made_by: Some(3),
                touched: Some(TouchSave {
                    who: 1,
                    tick: 900,
                    how: 2,
                }),
            }],
            placed: vec![PlacedRun {
                by: -4,
                bx: 1020,
                len: 4,
                who: 3,
            }],
        };
        let bytes = s.to_bytes().unwrap();
        let tags = crate::sections_in(&bytes).unwrap();
        assert_eq!(tags.last(), Some(&("authors".to_string(), 1)), "{tags:?}");
        let (read, warnings) = SaveFile::from_bytes(&bytes).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(read, s);
        let newer = crate::with_section_version(&bytes, "authors", 2).unwrap();
        let (read, warnings) = SaveFile::from_bytes(&newer).unwrap();
        assert!(!warnings.is_empty());
        assert!(read.authors.is_empty());
    }

    /// Nobody made or touched anything: no section, so the save is what the writer before this section wrote.
    #[test]
    fn nobody_writes_no_section() {
        let tags = crate::sections_in(&sample().to_bytes().unwrap()).unwrap();
        assert!(tags.iter().all(|(t, _)| t != "authors"), "{tags:?}");
    }
}
