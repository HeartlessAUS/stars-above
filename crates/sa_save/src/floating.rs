//! # Ships' rooms and room water in a save: section `!floating` (Spike 1 M3 slice F2, plan G-0024)
//!
//! **What it's for.** Water inside a ship's hold isn't world pixels (`sa_server` `floating/room_water.rs`): it's a
//! whole number of water pixels per room, kept beside the ship. Without this section a save and load forgot it (the
//! `save-load-room-water` script measured 400 px before, 0 after). It also keeps each ship's rooms exactly as they
//! are now: doorways (which the ship's picture can't show) and holes dug into the hull (dug pixels join a room, which a
//! fresh look at the picture would not give back).
//!
//! ```text
//!   per ship (by piece id):
//!     kinds   the room grid as built: hull · empty · doorway per picture pixel, run-length coded
//!     rooms   the room map: which room each picture pixel is in (0 = none), run-length coded
//!     water   room water per room (pixels), the slosh lag's roll (radians), "changed" (wake the ship next tick)
//!     carry   flooding's part-pixels still on their way through each opening (room, side, pixels)
//! ```
//!
//! **Critical** (`!`): room water is matter, and the format's rule (`format/critical.rs`) puts matter an older build
//! must not drop in a critical section. An older build refuses such a save (keeping it aside) instead of loading it
//! dry and later saving over it.
//!
//! **Written only when it holds something** an older build would lose: room water (or water still flowing in or out),
//! or a room map that differs from what the ship's picture gives on its own (doorways, holes). A dry ship without
//! doorways writes no `!floating`, so those saves stay byte for byte as before and older builds still open them.
//!
//! Players standing aboard are in the `aboard` section (slice B) and, at their world spot, in `players`.

use serde::{Deserialize, Serialize};

/// Section `!floating` (version 2 since plan G-0045 slice 2; version 1 is still written whenever it's enough): every
/// body whose rooms or room water an older build would lose.
///
/// **Version 2** adds one thing to each entry: whether the body was made as a ship ([`ShipRoomsSave::made_as_ship`]).
/// Since G-0045 any enclosed body (a raft, a broken boat's half) can have rooms; a build before that would refuse such
/// an entry and drop the raft's water. So a save holding an entry that ISN'T a ship is written at version 2 (an older
/// build then stops with "made by a newer version" and keeps the save aside), and every other save is written at
/// version 1, byte for byte as before ([`FloatingSection::needs_v2`], `format.rs`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FloatingSection {
    pub ships: Vec<ShipRoomsSave>,
}

impl FloatingSection {
    /// Nothing to save (then the save has no `!floating` section).
    pub fn is_empty(&self) -> bool {
        self.ships.is_empty()
    }

    /// Plan G-0045 slice 2: does any entry belong to a body that wasn't made as a ship? Then the section must be written
    /// at version 2; otherwise version 1 says everything.
    pub fn needs_v2(&self) -> bool {
        self.ships.iter().any(|s| !s.made_as_ship)
    }
}

/// One body's rooms and room water (see the file header). Sizes in picture pixels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShipRoomsSave {
    /// The body's piece id.
    pub id: u32,
    /// The picture's size (must match the ship's piece when loading).
    pub w: i64,
    pub h: i64,
    /// The room grid's kind per pixel, row by row, as (kind, run length): `sa_sim::rooms` HULL / EMPTY / DOOR.
    pub kinds: Vec<(u8, u32)>,
    /// The room map per pixel, row by row, as (room id, run length): 0 = in no room.
    pub rooms: Vec<(u16, u32)>,
    /// Water pixels in each room (index = room id − 1).
    pub water: Vec<u32>,
    /// The roll the room water lies under (radians, clockwise +), lagging the ship's (`floating.slosh_lag_s`).
    pub lag_angle: f64,
    /// A count changed since the last tick: the ship is woken on the next one.
    pub changed: bool,
    /// Flooding's flow not yet a whole pixel: (room, side, pixels; + = into the room). Side 0 = the outside, n = room n.
    pub carry: Vec<(u16, u16, f64)>,
    /// Version 2 (plan G-0045 slice 2): the body was made as a ship (a version 1 entry always was). False: a body whose
    /// rooms were found by its shape (a raft).
    pub made_as_ship: bool,
}

impl Default for ShipRoomsSave {
    /// An empty entry for a ship (as every version 1 entry is).
    fn default() -> Self {
        ShipRoomsSave {
            id: 0,
            w: 0,
            h: 0,
            kinds: Vec::new(),
            rooms: Vec::new(),
            water: Vec::new(),
            lag_angle: 0.0,
            changed: false,
            carry: Vec::new(),
            made_as_ship: true,
        }
    }
}

/// Version 1 of `!floating` (before plan G-0045 slice 2): the same entries without `made_as_ship`. Still WRITTEN when
/// every entry is a ship (so those saves stay readable by older builds, byte for byte as before) and read, turned into
/// the current version.
pub mod v1 {
    use serde::{Deserialize, Serialize};

    /// `!floating` version 1.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct FloatingSection {
        pub ships: Vec<ShipRoomsSave>,
    }

    /// One ship's entry in version 1.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    pub struct ShipRoomsSave {
        pub id: u32,
        pub w: i64,
        pub h: i64,
        pub kinds: Vec<(u8, u32)>,
        pub rooms: Vec<(u16, u32)>,
        pub water: Vec<u32>,
        pub lag_angle: f64,
        pub changed: bool,
        pub carry: Vec<(u16, u16, f64)>,
    }

    impl From<FloatingSection> for super::FloatingSection {
        fn from(v: FloatingSection) -> Self {
            let ships = (v.ships.into_iter())
                .map(|s| super::ShipRoomsSave {
                    id: s.id,
                    w: s.w,
                    h: s.h,
                    kinds: s.kinds,
                    rooms: s.rooms,
                    water: s.water,
                    lag_angle: s.lag_angle,
                    changed: s.changed,
                    carry: s.carry,
                    made_as_ship: true,
                })
                .collect();
            super::FloatingSection { ships }
        }
    }

    impl From<&super::FloatingSection> for FloatingSection {
        /// The version 1 form of a section whose entries are all ships (`needs_v2` false).
        fn from(v: &super::FloatingSection) -> Self {
            let ships = (v.ships.iter())
                .map(|s| ShipRoomsSave {
                    id: s.id,
                    w: s.w,
                    h: s.h,
                    kinds: s.kinds.clone(),
                    rooms: s.rooms.clone(),
                    water: s.water.clone(),
                    lag_angle: s.lag_angle,
                    changed: s.changed,
                    carry: s.carry.clone(),
                })
                .collect();
            FloatingSection { ships }
        }
    }
}

/// Run-length code a row-by-row map: (value, how many in a row).
pub fn runs_of<T: Copy + PartialEq>(values: &[T]) -> Vec<(T, u32)> {
    let mut out: Vec<(T, u32)> = Vec::new();
    for &v in values {
        match out.last_mut() {
            Some((last, n)) if *last == v => *n += 1,
            _ => out.push((v, 1)),
        }
    }
    out
}

/// Undo [`runs_of`]: None if the runs don't add up to exactly `len` values (a damaged save).
pub fn from_runs<T: Copy>(runs: &[(T, u32)], len: usize) -> Option<Vec<T>> {
    let total: u64 = runs.iter().map(|r| r.1 as u64).sum();
    if total != len as u64 {
        return None;
    }
    let mut out = Vec::with_capacity(len);
    for &(v, n) in runs {
        out.extend(std::iter::repeat_n(v, n as usize));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SaveFile;

    /// A ship with two rooms, water in one and a part-pixel on its way in.
    pub(crate) fn sample() -> FloatingSection {
        FloatingSection {
            ships: vec![ShipRoomsSave {
                id: 3,
                w: 4,
                h: 2,
                kinds: runs_of(&[1u8, 0, 0, 1, 1, 2, 1, 1]),
                rooms: runs_of(&[0u16, 1, 2, 0, 0, 0, 0, 0]),
                water: vec![0, 1],
                lag_angle: -0.25,
                changed: true,
                carry: vec![(2, 0, 0.375)],
                made_as_ship: true,
            }],
        }
    }

    /// Runs come back exactly, and runs that don't add up are refused.
    #[test]
    fn run_length_coding_round_trips_and_checks_its_length() {
        let map = [0u16, 0, 1, 1, 1, 0, 2, 2];
        let runs = runs_of(&map);
        assert_eq!(runs, vec![(0, 2), (1, 3), (0, 1), (2, 2)]);
        assert_eq!(from_runs(&runs, 8).as_deref(), Some(&map[..]));
        assert_eq!(from_runs(&runs, 9), None);
        assert!(runs_of::<u8>(&[]).is_empty());
    }

    /// The section comes back exactly; a save without it has none.
    #[test]
    fn the_floating_section_comes_back_exactly_and_old_saves_have_none() {
        let mut s = crate::format::tests::sample();
        s.floating = sample();
        let (back, warnings) = SaveFile::from_bytes(&s.to_bytes().unwrap()).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(back, s);
        let old = crate::format::tests::sample();
        let (back, _) = SaveFile::from_bytes(&old.to_bytes().unwrap()).unwrap();
        assert!(back.floating.is_empty());
    }
}
