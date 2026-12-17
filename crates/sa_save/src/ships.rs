//! # Ships in a save (M5, plan G-0019)
//!
//! **What it's for.** A ship and its crate are falling pieces that never settle (`keep_body`), so their pixels,
//! poses and physics bodies are already saved in the `pieces` section. This section adds what only a ship has:
//! which piece ids are ships (with their seat and thruster spots), which are loose crates, and who is riding which
//! ship. The rider's own record (position, speed…) is in `players` like everyone else's.
//!
//! ```text
//!  pieces section:  every piece, ship and crate included (pixels, pose, body, keep_body)
//!  ships section:   ships [(id, seat, thruster)]   crates [id]   riders [(player, ship)]
//! ```
//!
//! **Optional, version 1.** A save from before M5 has no `ships` section: it loads with no ships (it can't have any).
//! An older game reading a newer save skips this section with a warning (`format.rs`); the ship and crate are then
//! plain resting pieces, and a rider stands where the seat was.

use serde::{Deserialize, Serialize};

/// Section `ships` (version 1, M5): which pieces are ships and crates, and who rides what.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShipsSection {
    /// Every ship, by piece id.
    pub ships: Vec<ShipSave>,
    /// Every loose crate: its piece id, its ship, and where it started in the hold.
    pub crates: Vec<CrateSave>,
    /// Who is riding: (player id, the ship's piece id). That player's box is out of the world; their `players`
    /// record holds where the seat was.
    pub riders: Vec<(u32, u32)>,
    /// Each player's interact key as it was last tick (pressed or not), so a press held across the save isn't
    /// taken as a new one after loading: (player id, held).
    pub interact_held: Vec<(u32, bool)>,
    /// Riders whose thruster was firing (clients draw its flame until the next tick says otherwise).
    pub thrusting: Vec<u32>,
}

/// One ship: its piece id and where its seat and thruster are, in the ship's own frame (px from the centre of its
/// picture, y down).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShipSave {
    pub id: u32,
    pub seat: (f64, f64),
    pub thruster: (f64, f64),
}

/// One loose crate: its piece id, the ship whose hold it rides in, and where it started there (its middle, in the
/// ship's own frame).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CrateSave {
    pub id: u32,
    pub ship: u32,
    pub home: (f64, f64),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SaveFile;

    #[test]
    fn the_ships_section_comes_back_exactly_and_old_saves_have_none() {
        let mut s = crate::format::tests::sample();
        s.ships = ShipsSection {
            ships: vec![ShipSave {
                id: 1,
                seat: (-12.0, 0.0),
                thruster: (0.0, 20.0),
            }],
            crates: vec![CrateSave {
                id: 2,
                ship: 1,
                home: (8.0, 8.0),
            }],
            riders: vec![(0, 1)],
            interact_held: vec![(0, true)],
            thrusting: vec![0],
        };
        let (back, warnings) = SaveFile::from_bytes(&s.to_bytes().unwrap()).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(back, s);
        // A save without the section (every save before M5) reads with no ships.
        let old = crate::format::tests::sample();
        let (back, _) = SaveFile::from_bytes(&old.to_bytes().unwrap()).unwrap();
        assert_eq!(back.ships, ShipsSection::default());
    }
}
