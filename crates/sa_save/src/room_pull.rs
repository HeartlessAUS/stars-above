//! # The pull inside moving ships in a save: section `room_pull` (Spike 1 M3, ship tests S4)
//!
//! **What it's for.** The water and the sand in a ship's rooms lie along the pull they feel: gravity less the ship's own
//! speeding up or slowing down, smoothed over a quarter of a second (`sa_server` `floating/room_down.rs`). A save made
//! while a ship brakes needs that smoothed pull, or its water would settle level for a moment after the load where the
//! saved game threw it forward. (The roll the water lies under is in `!floating`; the water and sand themselves are in
//! `!floating` and `!cargo`.)
//!
//! ```text
//!   room_pull section:  bodies [(id, accel x y, pull x y)]      every body with water or sand in its rooms
//! ```
//!
//! **Optional, version 1** (safe to ignore): an older build skips it with a warning and works the pull out afresh, off
//! for well under a second. A save from before it loads the same way. **Written only when used**: a world with nothing
//! in any ship's rooms writes no `room_pull` section, so its save is byte for byte as before.

use serde::{Deserialize, Serialize};

/// Section `room_pull` (version 1). Empty = no section in the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RoomPullSection {
    pub bodies: Vec<RoomPullSave>,
}

/// One body's motion as the things in its rooms feel it (px/s², smoothed).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RoomPullSave {
    /// The body's piece id.
    pub id: u32,
    /// The change of its speed, in the world (y down).
    pub accel: (f64, f64),
    /// The pull inside it, along its picture's own axes (y down).
    pub pull: (f64, f64),
}

impl RoomPullSection {
    /// Nothing to save (then the save has no `room_pull` section).
    pub fn is_empty(&self) -> bool {
        self.bodies.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SaveFile;
    use crate::format::tests::sample;

    /// The pulls come back exactly, as the last section; a newer version is skipped with a warning (optional), never
    /// refused; nothing in any room writes no section.
    #[test]
    fn the_room_pull_section_comes_back_exactly_and_is_optional() {
        let mut s = sample();
        let tags = crate::sections_in(&s.to_bytes().unwrap()).unwrap();
        assert!(tags.iter().all(|(t, _)| t != "room_pull"), "{tags:?}");
        s.room_pull.bodies.push(RoomPullSave {
            id: 7,
            accel: (-2700.0, 0.5),
            pull: (2650.25, 900.0),
        });
        let bytes = s.to_bytes().unwrap();
        let tags = crate::sections_in(&bytes).unwrap();
        assert_eq!(tags.last(), Some(&("room_pull".to_string(), 1)), "{tags:?}");
        let (read, warnings) = SaveFile::from_bytes(&bytes).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(read, s);
        let newer = crate::with_section_version(&bytes, "room_pull", 2).unwrap();
        let (read, warnings) = SaveFile::from_bytes(&newer).unwrap();
        assert!(!warnings.is_empty());
        assert!(read.room_pull.is_empty());
    }
}
