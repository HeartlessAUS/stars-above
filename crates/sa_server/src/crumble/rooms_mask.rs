//! # Ships' rooms in the pieces' mask: water and sand see a hold as solid (Spike 1 M3, D2; plan G-0024)
//!
//! **What it's for.** A boat floats on the air in its holds. If world water could flow, splash, be pushed or be poured
//! into a hold, the hold would fill by itself and the boat would sink for no reason. So, with Spike 1's floating on,
//! every ship's ROOM pixels (`sa_sim::rooms`, decided when the ship is made) join the pieces' mask beside its hull
//! pixels:
//!
//! ```text
//!   the mask (Crumble::mask) = every piece's footprint  +  every ship's room pixels placed at the ship's pose
//!        ├── sand and water stepping, M2's leveller, waves, splashes, particles ──► a hold is solid: nothing enters
//!        ├── pushing aside (crumble.rs) ──► a ship moving down into water pushes the water out of its holds' space too
//!        ├── placing and pouring (edit.rs) ──► no world block or water can be put inside a hold
//!        └── the waterline (floating/waterline.rs) ──► a ship's inside is never read as "beside" it
//!   water gets into a room ONLY through D4's flooding rule (room water, `floating/room_water.rs`), never as world pixels
//! ```
//!
//! WHY in the one mask rather than a second "water mask": every system that must keep out of holds already reads this
//! mask, so one hook covers all of them (and the bridge's parallel work in the same files keeps working). The cost:
//! players in the WORLD's frame see rooms as solid too. That's fine because a player reaches a room by being aboard
//! (the ship's own frame, `player/aboard.rs`), where doorways are open and room water is swum in (D5).
//!
//! Spike 0 (`floating.model`): no room pixels in the mask, exactly as before M3.

use super::Crumble;
use crate::piece::{Bitmap, Pose, footprint};
use sa_world::MaterialTable;

/// One ship's room pixels: a picture the ship's size (non-zero = a room pixel) and where they are in the world now.
#[derive(Clone, Debug)]
pub(crate) struct RoomShape {
    cells: Bitmap,
    /// World pixels (x as the footprint gives it), at `pose`; empty while Spike 1's floating is off.
    footprint: Vec<(i64, i64)>,
    pose: Option<Pose>,
}

impl RoomShape {
    /// The room pixels in the world now (empty while Spike 1's floating is off).
    pub(crate) fn footprint(&self) -> &[(i64, i64)] {
        &self.footprint
    }

    /// The room pixels in the body's own picture (non-zero = a room pixel; plan G-0045 slice 2: chips read it).
    pub(crate) fn cells(&self) -> &Bitmap {
        &self.cells
    }
}

impl Crumble {
    /// Plan G-0045 slice 2: body `id`'s room pixels in the world now (None: no rooms), so the floating step can tell
    /// its own rooms from something it rests on (`floating/buoyancy.rs`).
    pub(crate) fn room_footprint(&self, id: u32) -> Option<&[(i64, i64)]> {
        self.rooms.get(&id).map(|r| r.footprint())
    }
}

impl Crumble {
    /// Run 4 (D4's `OpenHole`): give piece `id` a new picture with pixels cut out (a tool took them; the caller
    /// writes them in the ledger), reshaping its body and telling the clients, then rebuild the mask.
    pub(crate) fn cut_piece(
        &mut self,
        id: u32,
        bitmap: Bitmap,
        table: &MaterialTable,
        hold_px: u32,
    ) {
        self.reshape(id, bitmap, table, hold_px);
        self.rebuild_mask();
    }

    /// Give ship `id` its room pixels (`cells`: the ship's size, non-zero = in a room; from `sa_sim::rooms`), placed at
    /// once at the ship's pose (and so in the mask from the next rebuild).
    pub(crate) fn set_room_cells(&mut self, id: u32, cells: Bitmap) {
        let shape = RoomShape {
            cells,
            footprint: Vec::new(),
            pose: None,
        };
        self.rooms.insert(id, shape);
        self.update_room_footprints();
        self.rebuild_mask();
    }

    /// Ship `id`'s room pixels in its own picture (None: not a ship with rooms).
    pub(crate) fn room_cells(&self, id: u32) -> Option<&Bitmap> {
        self.rooms.get(&id).map(|r| &r.cells)
    }

    /// Place every ship's room pixels at the ship's pose, where the pose has changed (Spike 1), or take them all out
    /// (Spike 0). Rooms of a ship that's gone are dropped. Called before the mask is rebuilt.
    pub(crate) fn update_room_footprints(&mut self) {
        let pieces = &self.pieces;
        self.rooms.retain(|id, _| pieces.contains_key(id));
        for (id, r) in self.rooms.iter_mut() {
            let pose = self.pieces[id].pose;
            if !self.rooms_on {
                (r.footprint, r.pose) = (Vec::new(), None);
            } else if r.pose != Some(pose) {
                (r.footprint, r.pose) = (footprint(&r.cells, pose), Some(pose));
            }
        }
    }
}
