//! # Each ship's rooms, kept by the server (Spike 1 M3, D1; plan G-0024)
//!
//! **What it's for.** When a ship is made (a scenario, a template, a save), its rooms are found once from its picture
//! and its doorways (`sa_sim::rooms::ShipRooms`: the region engine's second Rule) and kept here by ship id. They
//! feed: the pieces' mask (`crumble/rooms_mask.rs`: water keeps out of holds), buoyancy (`floating/buoyancy.rs`: a
//! ship pushes aside the water of its hull AND its rooms), and room water (D3, `floating/room_water.rs`).
//!
//! ```text
//!   ship picture (non-zero = hull) + doorway blocks (layout letter D) ──► kinds: HULL · EMPTY · DOOR per pixel
//!        ──► ShipRooms::build ──► kept in FloatingState.rooms[ship id]
//!                             └─► its room pixels as a picture ──► Crumble::set_room_cells (the mask)
//! ```
//!
//! A ship loaded from a save gets its rooms found again from its picture; its doorways aren't in the frozen ships
//! section, so a loaded ship's doorways count as plain empty space until slice F's own `!floating` save section
//! keeps them (a doorway-free ship, such as the M5 tiny ship, loads exactly).

use crate::Server;
use crate::piece::Bitmap;
use sa_sim::rooms::{DOOR, EMPTY, HULL, ShipRooms};
use sa_world::BLOCK_PX;

/// The kinds `ShipRooms` reads (row by row): hull where the picture has a pixel, a doorway in each doorway block
/// (top-left corners, ship px), empty elsewhere.
pub(crate) fn ship_kinds(bitmap: &Bitmap, doors: &[(i64, i64)]) -> Vec<u8> {
    let mut kinds: Vec<u8> = (bitmap.cells.iter())
        .map(|&c| if c != 0 { HULL } else { EMPTY })
        .collect();
    for &(dx, dy) in doors {
        for y in dy..dy + BLOCK_PX {
            for x in dx..dx + BLOCK_PX {
                if (0..bitmap.w).contains(&x) && (0..bitmap.h).contains(&y) {
                    kinds[(y * bitmap.w + x) as usize] = DOOR;
                }
            }
        }
    }
    kinds
}

impl Server {
    /// Find ship `id`'s rooms from its picture and doorways and keep them (see the file header).
    pub(crate) fn register_rooms(&mut self, id: u32, bitmap: &Bitmap, doors: &[(i64, i64)]) {
        let rooms = ShipRooms::build(bitmap.w, bitmap.h, &ship_kinds(bitmap, doors));
        let mut cells = Bitmap::new(bitmap.w, bitmap.h);
        for y in 0..bitmap.h {
            for x in 0..bitmap.w {
                if rooms.room_at(x, y) > 0 {
                    cells.set(x, y, 1);
                }
            }
        }
        self.crumble.set_room_cells(id, cells);
        self.floating.rooms.insert(id, rooms);
    }

    /// Ship `id`'s rooms (None: not a ship).
    pub fn ship_rooms(&self, id: u32) -> Option<&ShipRooms> {
        self.floating.rooms.get(&id)
    }
}

#[cfg(test)]
mod tests {
    use crate::Server;
    use crate::ship::ShipPlan;
    use sa_world::{Material, World, WorldSize};

    /// The tiny ship made on a flat floor gets its two rooms of 384 px, and they are in the pieces' mask (Spike 1):
    /// the middle of its hold is masked although no hull pixel is there. Fail-first: before D2 the hold's middle wasn't
    /// in the mask, so a block could be placed there.
    #[test]
    fn a_new_ship_keeps_its_rooms_and_they_are_in_the_mask() {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 4,
                chunks_y: 4,
            },
            0,
            Material::Air,
        );
        for y in 200..256 {
            for x in 0..256 {
                w.set(x, y, Material::Stone);
            }
        }
        let mut s = Server::new(w);
        let plan = ShipPlan {
            top_left: (64, 160),
            with_crate: false,
            layout: Vec::new(),
        };
        let (id, _) = s.add_ship(&plan).unwrap();
        let rooms = s.ship_rooms(id).unwrap();
        assert_eq!(rooms.count(), 2);
        assert_eq!((rooms.cells(1).len(), rooms.cells(2).len()), (384, 384));
        // The hold: blocks 4..6 across, 1..4 down (`ship-pad`'s picture): its middle at ship px (40, 20).
        assert!(
            s.crumble.mask().contains(64 + 40, 160 + 20),
            "the hold is in the mask"
        );
    }
}
