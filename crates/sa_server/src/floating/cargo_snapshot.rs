//! # Room cargo in a save (plan G-0056, the save part of slice 2)
//!
//! **What it's for.** The grains lying in bodies' rooms (`room_cargo.rs`) are matter that lives in no world chunk, so
//! a save must hold them or a load makes them vanish. This file turns every body's cargo grid into the save's
//! critical `!cargo` section (`sa_save` `cargo.rs`) and back:
//!
//! ```text
//!   save:  every body holding a grain ──► { id, w, h, cells as runs, down, still_ticks, awake }   (none: no section)
//!   load:  after the bodies, their rooms and room water are back (`floating_from_save`):
//!          each entry ──► the body must exist, its picture be the same size, every grain lie on one of its room
//!                         pixels ──► its grid, exactly as saved; otherwise left out with a warning (never half-loaded)
//! ```
//!
//! WHY the sleep state and "down" are saved too: a loaded world must carry on exactly as the saved one would have
//! (the harness's `SameAsSaved`), and a grid that woke at load would step where the saved one slept. Fix run 21: a grid
//! loaded asleep is put on the list for one look (`put_cargo_grid`), because the save doesn't keep that list.

use crate::Server;
use sa_save::{BodyCargoSave, CargoSection, from_runs, runs_of};
use sa_sim::cargo::CargoGrid;

impl Server {
    /// The save's `!cargo` section: every body holding at least one grain, in id order (empty: none, then the section
    /// isn't written and the save is byte for byte as before room cargo).
    pub(crate) fn cargo_to_save(&self) -> CargoSection {
        let bodies = (self.floating.cargo_grids())
            .filter(|(_, g)| g.count() > 0)
            .map(|(&id, g)| {
                let (w, h) = g.size();
                let (down, still_ticks) = g.saved_state();
                BodyCargoSave {
                    id,
                    w: w as u32,
                    h: h as u32,
                    cells: runs_of(g.cells()),
                    down,
                    still_ticks,
                    awake: g.is_awake(),
                }
            })
            .collect();
        CargoSection { bodies }
    }

    /// Put the saved cargo back (after `floating_from_save`: the rooms must be back first). An entry that doesn't fit
    /// is left out with a warning (see the file header).
    pub(crate) fn cargo_from_save(&mut self, save: &CargoSection, warnings: &mut Vec<String>) {
        for b in &save.bodies {
            match self.body_cargo_from_save(b) {
                Ok(grid) => self.floating.put_cargo_grid(b.id, grid),
                Err(why) => warnings.push(format!(
                    "the save's room cargo for body {} was left out ({why})",
                    b.id
                )),
            }
        }
        // The settings at the save carry on: no "a setting changed, wake every grid" at the first tick after a load.
        self.floating.cargo_settings_seen(self.tuning.cargo);
    }

    /// One saved body's grid, or why not.
    fn body_cargo_from_save(&self, b: &BodyCargoSave) -> Result<CargoGrid, String> {
        let piece = (self.crumble.pieces().get(&b.id)).ok_or("no such body in the save")?;
        if (piece.bitmap.w, piece.bitmap.h) != (b.w as i64, b.h as i64) {
            return Err("its picture is a different size".into());
        }
        let rooms = (self.floating.rooms.get(&b.id)).ok_or("it has no rooms")?;
        let cells = from_runs(&b.cells, (b.w * b.h) as usize).ok_or("its cells don't add up")?;
        let grid = CargoGrid::from_saved(
            b.w as i64,
            b.h as i64,
            cells,
            b.down,
            b.still_ticks,
            b.awake,
        )
        .ok_or("its grid doesn't fit")?;
        if grid.misplaced(rooms.room_map()) > 0 {
            return Err("a grain lies outside its rooms".into());
        }
        Ok(grid)
    }
}
