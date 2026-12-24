//! # Room cargo in a save: section `!cargo` (plan G-0056 "sand and crumbs inside ships", the save part of slice 2)
//!
//! **What it's for.** Grains that fell into a body's rooms lie in a grid of their own (`sa_sim` `cargo.rs`), not in the
//! world, so neither `chunks` nor `!floating` holds them. Without this section a save forgot every grain in every
//! cabin: a load made matter vanish. This section keeps each body's grid exactly, grain for grain:
//!
//! ```text
//!   !cargo section:  bodies [ { id, w, h, cells as runs (byte, count), down, still_ticks, awake } … ]
//!                    one entry per body holding at least one grain; bodies in id order
//! ```
//!
//! **Critical** (`!`, version 1): cargo is matter, like room water (`!floating` is critical for that reason). A build
//! from before room cargo refuses such a save (it's kept aside, never deleted) rather than load it and lose the sand.
//! **Written only when used**: a world where no body holds a grain writes no `!cargo`, so its save is byte for byte
//! as before and older builds still load it. A save from before room cargo loads with no cargo.

use serde::{Deserialize, Serialize};

/// Section `!cargo` (version 1). Empty = no section in the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CargoSection {
    /// Every body holding grains, in id order.
    pub bodies: Vec<BodyCargoSave>,
}

impl CargoSection {
    /// Nothing to save (then the save has no `!cargo` section).
    pub fn is_empty(&self) -> bool {
        self.bodies.is_empty()
    }
}

/// One body's cargo grid: its piece id, its picture's size (px), every pixel's byte (0 = empty, else the grain's
/// world cell byte) as runs `(byte, how many)` row by row, which way "down" points for its grains (an index into
/// `sa_sim::cargo::DOWNS`), and its sleep state (ticks in a row nothing could move, and awake or not), so a loaded
/// world carries on exactly as the saved one would have.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BodyCargoSave {
    pub id: u32,
    pub w: u32,
    pub h: u32,
    pub cells: Vec<(u8, u32)>,
    pub down: u8,
    pub still_ticks: u32,
    pub awake: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SaveFile;
    use crate::format::tests::sample;

    fn cargo() -> CargoSection {
        CargoSection {
            bodies: vec![BodyCargoSave {
                id: 4,
                w: 3,
                h: 2,
                cells: vec![(0, 3), (0x44, 2), (4, 1)],
                down: 2,
                still_ticks: 7,
                awake: true,
            }],
        }
    }

    /// The section comes back exactly as the last section, and it is critical: a newer version of it makes this build
    /// refuse the save (as a build from before room cargo refuses this one).
    #[test]
    fn the_cargo_section_comes_back_exactly_and_is_critical() {
        let mut s = sample();
        s.cargo = cargo();
        let bytes = s.to_bytes().unwrap();
        let tags = crate::sections_in(&bytes).unwrap();
        assert_eq!(tags.last(), Some(&("!cargo".to_string(), 1)), "{tags:?}");
        let (read, warnings) = SaveFile::from_bytes(&bytes).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(read, s);
        let newer = crate::with_section_version(&bytes, "!cargo", 2).unwrap();
        let Err(e) = SaveFile::from_bytes(&newer) else {
            panic!("a newer critical cargo section loaded");
        };
        assert!(e.from_a_newer_game(), "{e:?}");
    }

    /// No body holds a grain: no section, so the save is what the writer before room cargo wrote.
    #[test]
    fn no_cargo_writes_no_section() {
        let tags = crate::sections_in(&sample().to_bytes().unwrap()).unwrap();
        assert!(tags.iter().all(|(t, _)| t != "!cargo"), "{tags:?}");
    }
}
