//! # Loose crates: they ride in a ship's hold (M5-2, plan G-0019)
//!
//! **What it's for.** The crate is a 1-block piece that never settles (body kind `Crate`), loose in a ship's hold,
//! with continuous collision on (F5 Ship "crate CCD") so it can't slip through the hull's 1-block walls however fast
//! it goes. Rapier does all the tumbling; this file only remembers which ship each crate belongs to, and holds the
//! one safety net.
//!
//! ```text
//!  after each physics step:  is the crate's middle still inside its ship's picture (its rectangle)?
//!     yes ──► nothing to do (the normal case: every script checks the net never fires). A crate pressed a few
//!             px into a wall by a hard landing still counts as inside: Rapier pushes it back out next step.
//!     no  ──► it was thrown out through the hull (only a crash at top speed with the ship tumbling does this):
//!             put it back where it started in the hold, moving with the ship; count it (`crates_put_back`)
//! ```
//!
//! WHY a safety net and not more physics: continuous collision follows a body's straight-line path; a ship that
//! hits the ground at top speed and spins sweeps its walls round faster than Rapier's substeps can follow, and the
//! light crate can end up outside. Like the lost-piece net (`crumble.rs`, review V-0010 H1) it should never fire in
//! ordinary flying, and the harness's `CratesPutBack` check says so.
//!
//! fix-crate-jam: until then it also fired after hard, tilted landings at 60–300 px/s, where Rapier's continuous
//! collision held the HULL back at the ground and the crate went on into the floor. Now a held-back hull carries its
//! crates with it (`physics/cargo.rs`), and the net didn't fire in any of 375 + 375 + 360 test landings.

use super::to_local;
use crate::piece::Pose;
use crate::{Piece, Server};

/// A loose crate: its piece id, the ship whose hold it rides in, and where it started there (its middle, in the
/// ship's own frame: px from the centre of the ship's picture, y down).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crate {
    pub id: u32,
    pub ship: u32,
    pub home: (f64, f64),
}

/// Is world point `p` inside `outer`, in a hollow of its picture (inside its rectangle, on an empty pixel)? For a
/// crate's middle and its ship: in the hold (or the cockpit), not outside the hull and not stuck in it.
pub fn in_hollow(outer: &Piece, p: (f64, f64), width: f64) -> bool {
    picture_pixel(outer, p, width).is_some_and(|(lx, ly)| outer.bitmap.get(lx, ly) == 0)
}

/// The pixel of `outer`'s picture under world point `p`, or None when `p` is outside the picture's rectangle.
fn picture_pixel(outer: &Piece, p: (f64, f64), width: f64) -> Option<(i64, i64)> {
    let (u, v) = to_local(outer.pose, p, width);
    let lx = (u + outer.bitmap.w as f64 / 2.0).floor() as i64;
    let ly = (v + outer.bitmap.h as f64 / 2.0).floor() as i64;
    let inside = (0..outer.bitmap.w).contains(&lx) && (0..outer.bitmap.h).contains(&ly);
    inside.then_some((lx, ly))
}

impl Server {
    /// After the physics step: every crate thrown out of its ship goes back in its hold (see the file header).
    pub(crate) fn ships_keep_crates(&mut self) {
        let width = self.world.size().width_px() as f64;
        let mut back = Vec::new();
        for c in self.ships.crates.values() {
            let pieces = self.crumble.pieces();
            let (Some(ship), Some(cr)) = (pieces.get(&c.ship), pieces.get(&c.id)) else {
                continue;
            };
            if picture_pixel(ship, (cr.pose.x, cr.pose.y), width).is_none() {
                let (x, y) = super::to_world(ship.pose, c.home);
                let pose = Pose {
                    x: x.rem_euclid(width),
                    y,
                    angle: ship.pose.angle,
                };
                back.push((c.id, pose, ship.velocity()));
            }
        }
        for (id, pose, vel) in back {
            self.crumble.place(id, pose, vel);
            self.ships.stats.crates_put_back += 1;
        }
    }
}
