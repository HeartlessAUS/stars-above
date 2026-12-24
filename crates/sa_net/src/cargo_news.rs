//! # Room cargo on the wire: what a guest is told about the grains in a body's rooms (plan G-0056, slice 4)
//!
//! **What it's for.** Room cargo (sand, gravel and crumbs lying inside a ship's rooms) lives in one grid per body on
//! the host's server: one byte per picture pixel, 0 where no grain lies, else the world cell byte (material + the
//! LOOSE flag). A guest has no server, so to draw the grains it is sent that grid, packed as RUNS of (byte, how many)
//! read row by row: a cabin floor of sand is a few dozen runs, not 9,800 bytes.
//!
//! ```text
//!   host: every ROOM_WATER_EVERY ticks, each body whose grains moved ─► RoomCargoNews { body, w, h, runs }
//!         a body emptied of grains ─► RoomCargoNews { runs: [] } (the guest forgets its cargo)
//!         a guest joins ─► every body holding grains, at once
//!   guest: cargo_from_runs(runs, w × h) ─► the grid again, byte for byte (a message that doesn't add up is ignored)
//! ```
//!
//! WHY the whole grid each time and not the pixels that changed: a late or lost-then-resent message is simply
//! replaced by the next whole one ("runs heal themselves"), and the guest never has to know what it had before.
//! WHY no water here: the room water news already says which room pixels the water can't use (`RoomWaterNews::covered`
//! includes the pixels cargo lies on), so a guest's water lies round the grains exactly as the host's does, even if
//! this message and that one ever arrived on different ticks.

use serde::{Deserialize, Serialize};

/// One body's room cargo as a guest is told it: the body's piece id, its picture's size, and its cargo grid as
/// (byte, how many) runs row by row ([`cargo_runs`]). Empty `runs`: the body holds no grains now.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomCargoNews {
    pub body: u32,
    pub w: u16,
    pub h: u16,
    pub runs: Vec<(u8, u32)>,
}

/// A cargo grid (one byte per picture pixel, row by row) as runs of (byte, how many). No grains at all: no runs.
pub fn cargo_runs(cells: &[u8]) -> Vec<(u8, u32)> {
    if cells.iter().all(|&c| c == 0) {
        return Vec::new();
    }
    let mut runs: Vec<(u8, u32)> = Vec::new();
    for &c in cells {
        match runs.last_mut() {
            Some((b, n)) if *b == c => *n += 1,
            _ => runs.push((c, 1)),
        }
    }
    runs
}

/// The most pixels (width × height) a body's picture may have in a message (fix run 21): 8192 × 2048, the same limit the
/// save files have for a piece (`sa_server` `crumble/snapshot.rs`), far above any ship that can be built.
/// WHY: a guest makes room for the whole picture before it reads the runs, and a message of a few bytes can claim a
/// picture of 65,535 × 65,535 pixels (4.3 GB). Both messages with a picture check it: this file's and `ShipRooms`.
pub const MAX_PICTURE_PX: usize = 8192 * 2048;

/// The pixel count of a `w` × `h` picture from a message, or None if it's above [`MAX_PICTURE_PX`]: broken or hostile,
/// ignore the message before unpacking anything.
pub fn picture_px(w: u16, h: u16) -> Option<usize> {
    Some(w as usize * h as usize).filter(|&px| px <= MAX_PICTURE_PX)
}

/// The grid back from its runs, `len` bytes long (None: the runs don't add up to `len` or `len` is above
/// [`MAX_PICTURE_PX`], so the message is broken and ignored; no runs: an empty grid).
pub fn cargo_from_runs(runs: &[(u8, u32)], len: usize) -> Option<Vec<u8>> {
    if len > MAX_PICTURE_PX {
        return None;
    }
    if runs.is_empty() {
        return Some(vec![0; len]);
    }
    let total: u64 = runs.iter().map(|&(_, n)| n as u64).sum();
    if total != len as u64 {
        return None;
    }
    let mut cells = Vec::with_capacity(len);
    for &(b, n) in runs {
        cells.extend(std::iter::repeat_n(b, n as usize));
    }
    Some(cells)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs come back as the same grid byte for byte; an empty grid sends no runs; runs that don't add up are
    /// refused.
    #[test]
    fn cargo_runs_round_trip_and_broken_runs_are_refused() {
        let mut cells = vec![0u8; 40 * 20];
        for x in 5..30 {
            cells[19 * 40 + x] = 0x83; // a row of loose sand on the floor (LOOSE | 3)
            cells[18 * 40 + x] = if x % 3 == 0 { 0x84 } else { 0 };
        }
        let runs = cargo_runs(&cells);
        assert!(
            runs.len() < 40,
            "a floor of sand is a few runs: {}",
            runs.len()
        );
        assert_eq!(cargo_from_runs(&runs, cells.len()), Some(cells.clone()));
        assert_eq!(cargo_runs(&[0; 64]), Vec::new(), "no grains: no runs");
        assert_eq!(cargo_from_runs(&[], 64), Some(vec![0; 64]));
        assert_eq!(cargo_from_runs(&runs, cells.len() + 1), None, "broken");
    }

    /// Fix run 21: a picture above the limit is refused before any memory is taken, though its runs add up; one at the
    /// limit is fine. (One pixel row over the limit: small enough that the old code, which unpacked it, could be
    /// shown failing without filling a PC's memory.)
    #[test]
    fn a_picture_above_the_limit_is_refused_before_unpacking() {
        let over = MAX_PICTURE_PX + 8192;
        assert_eq!(cargo_from_runs(&[(0x83, over as u32)], over), None);
        assert_eq!(cargo_from_runs(&[], over), None, "nor an empty one");
        assert_eq!(picture_px(u16::MAX, u16::MAX), None);
        assert_eq!(picture_px(8192, 2049), None);
        assert_eq!(picture_px(8192, 2048), Some(MAX_PICTURE_PX));
        assert_eq!(picture_px(0, 5), Some(0));
    }
}
