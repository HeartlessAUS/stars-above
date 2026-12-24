//! # Crumbs pushed out of a player aboard may go into the ship's rooms, as cargo (room cargo, plan G-0056)
//!
//! **What it's for.** Fix run 15's crumb push (`aboard_crumbs.rs`) moves world crumbs out of an aboard player's body
//! into AIR beside or above the box, and never into a room: before room cargo a room was only for water. Inside a
//! cabin every pixel near the player is either hull or room (both in the pieces' mask), so a crumb inside the body had
//! nowhere to go: it stayed, and the controller's unstick lifted the player a hair at a time (detector #16).
//!
//! That is what walk-on-tipped-keel showed once room cargo was on (traced 23 Dec, tick 4239): the player dug into the
//! 8 px hull wall between the float-boat's rooms 2 and 3. Pixels dug next to a room joined it and their crumbs became
//! cargo; pixels deeper in the wall joined no room, so their crumbs went into the world, filling the dug slot
//! (4 px wide, 10 px deep). The player then stood with the slot's crumbs in the left column of their box, rows 12-21,
//! with room pixels and hull all round: pushed nowhere, they stayed 2,000 ticks, and the 0.25 px standing jitter added
//! up to 8.1 px of "lift".
//!
//! **The rule** (with room cargo on): a crumb the push can't put into air may go into a FREE room pixel of the ship the
//! player is aboard, on the same search path (up its column first, then beside the box on its own row), and becomes
//! cargo there (it then piles by the sand rules like any cargo):
//! ```text
//!   world cell (x, y) ──► the ship's picture pixel it lies on (exact: turned back and checked, else not a room)
//!     a room pixel, no grain on it, not covered by a body, not in any player's box,
//!     and the room's water still fits beside one more grain  ──► booked: the crumb's world cell becomes air,
//!                                                                the grain goes into the grid after the step
//! ```
//! WHY "the water still fits": a grain taking a pixel of a full room would have to swap with a water pixel, and the
//! only cell free for that water is the one the crumb left, inside the player's box. So a full room is no destination.
//! Nothing is made or lost: one world crumb out, one grain into the grid (`material_totals` counts both).
//!
//! `cargo.model: today` (or `floating.aboard.push_crumbs` off): no room is ever a destination, as before.

use super::FloatingState;
use super::aboard_crumbs::CrumbPush;
use super::body_dig::Placement;
use crate::Piece;
use crate::tuning::Tuning;
use sa_sim::cargo::CargoGrid;

/// Grains a push booked into one ship's rooms: the ship's id, and each grain's picture pixel (x, y) and cell byte.
pub(crate) type Booked = (u32, Vec<(i64, i64, u8)>);

/// The room pixels of one ship a push may put crumbs into this tick (see the file header), and the ones it booked.
pub(crate) struct RoomDrop<'a> {
    id: u32,
    at: Placement,
    width: i64,
    rooms: &'a sa_sim::rooms::ShipRooms,
    grid: Option<&'a CargoGrid>,
    space: Option<&'a super::room_space::RoomSpace>,
    /// Per room (index = room id − 1): how many more grains fit before its water would have to swap out.
    spare: Vec<i64>,
    /// Picture pixels booked by this push, with the grain going there.
    booked: Vec<(i64, i64, u8)>,
}

impl<'a> RoomDrop<'a> {
    /// The rooms of ship `id` (its piece `piece`) as push destinations; None with room cargo off or no rooms.
    pub(crate) fn of(
        id: u32,
        piece: &Piece,
        floating: &'a FloatingState,
        t: &Tuning,
        width: i64,
    ) -> Option<RoomDrop<'a>> {
        if !t.cargo.on() {
            return None;
        }
        let rooms = floating.rooms.get(&id)?;
        let grid = floating.cargo_grid(id);
        let space = floating.space.get(&id);
        let water = floating.water.get(&id);
        let spare = (1..=rooms.count())
            .map(|room| {
                let i = room as usize - 1;
                let free = match space.and_then(|s| s.free.get(i)) {
                    Some(f) => f.len() as i64,
                    None => {
                        let cells = rooms.cells(room);
                        let grains = (cells.iter())
                            .filter(|&&(x, y)| grid.is_some_and(|g| g.get(x, y) != 0))
                            .count();
                        (cells.len() - grains) as i64
                    }
                };
                let wet = water.and_then(|w| w.counts.get(i)).copied().unwrap_or(0);
                free - i64::from(wet)
            })
            .collect();
        Some(RoomDrop {
            id,
            at: Placement::of(piece.pose, &piece.bitmap),
            width,
            rooms,
            grid,
            space,
            spare,
            booked: Vec::new(),
        })
    }

    /// May the crumb `cell` go into the room pixel at world cell (x, y)? If so it is booked (true): the caller turns
    /// the crumb's world cell into air.
    pub(crate) fn take(&mut self, (x, y): (i64, i64), cell: u8) -> bool {
        let Some((px, py)) = self.at.picture_pixel((x, y), self.width) else {
            return false;
        };
        let room = self.rooms.room_at(px, py);
        if room == 0 {
            return false;
        }
        let i = room as usize - 1;
        let empty = self.grid.is_none_or(|g| g.get(px, py) == 0)
            && !self.booked.iter().any(|b| (b.0, b.1) == (px, py));
        // A body (a crate) lying in the room covers some pixels: those aren't free (room space knows which).
        let uncovered = self
            .space
            .is_none_or(|s| s.covered == 0 || s.free.get(i).is_some_and(|f| f.contains(&(px, py))));
        let fits = self.spare.get(i).is_some_and(|&n| n > 0);
        if !(empty && uncovered && fits) {
            return false;
        }
        self.spare[i] -= 1;
        self.booked.push((px, py, cell));
        true
    }

    /// The ship's id and the grains booked (picture pixel, cell), for [`FloatingState::take_pushed_cargo`].
    pub(crate) fn into_booked(self) -> Booked {
        (self.id, self.booked)
    }
}

/// What one aboard player's push did: the counts, and the grains it put into the ship's rooms (ship id, picture
/// pixels and cells; empty with room cargo off).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AboardPush {
    pub(crate) push: CrumbPush,
    pub(crate) into_rooms: Option<Booked>,
}

impl From<CrumbPush> for AboardPush {
    fn from(push: CrumbPush) -> AboardPush {
        AboardPush {
            push,
            into_rooms: None,
        }
    }
}

impl AboardPush {
    /// Count the push (`AboardStats`) and put its grains into the ship's cargo grid (`room_cargo.rs`
    /// `take_pushed_cargo`).
    pub(crate) fn note_in(self, floating: &mut FloatingState) {
        self.push.note_in(floating);
        if let Some((id, grains)) = self.into_rooms {
            floating.take_pushed_cargo(id, &grains);
        }
    }
}
