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
//!             Remember where its middle is in the ship (fix run 17).
//!     no  ──► fix run 17 (E-0095): how did it get out? Walk the ship's picture from where its middle last was
//!             inside to where it is now:
//!               crossed HULL ──► it was thrown out through the hull (only a crash at top speed with the ship
//!                                tumbling does this): put it back where it started in the hold, moving with the
//!                                ship; count it (`crates_put_back`) and log why
//!               no hull     ──► it left through an opening (a hole in the floor, an open hatch): let it go; from now
//!                                on it is a loose crate, no longer the ship's (count `crates_let_go`, log it)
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
//!
//! Fix run 17 (E-0095): before it, ANY crate whose middle left the rectangle was put back, so a crate could never fall
//! out of a ship through a hole in its hold (it was put back 3 to 14 times in `hold-bodies-open-bottom-flies`).
//! `floating.crate_net_hull_only` off (⚠) gives that back.

use super::to_local;
use crate::piece::{Bitmap, Pose};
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

/// Fix run 17: is world point `p` on one of `piece`'s own pixels (inside its rectangle, on a pixel that isn't empty)?
/// Room space (`floating/room_space.rs`) asks it for each room pixel's middle to find the pixels a body covers.
pub(crate) fn in_picture(piece: &Piece, p: (f64, f64), width: f64) -> bool {
    picture_pixel(piece, p, width).is_some_and(|(lx, ly)| piece.bitmap.get(lx, ly) != 0)
}

/// The pixel of `outer`'s picture under world point `p`, or None when `p` is outside the picture's rectangle.
fn picture_pixel(outer: &Piece, p: (f64, f64), width: f64) -> Option<(i64, i64)> {
    let (u, v) = to_local(outer.pose, p, width);
    let lx = (u + outer.bitmap.w as f64 / 2.0).floor() as i64;
    let ly = (v + outer.bitmap.h as f64 / 2.0).floor() as i64;
    let inside = (0..outer.bitmap.w).contains(&lx) && (0..outer.bitmap.h).contains(&ly);
    inside.then_some((lx, ly))
}

/// Fix run 17 (E-0095): does the straight line from `from` to `to` (both in `ship`'s own frame, px from the centre of
/// its picture) cross a hull pixel of its picture? Looked at every quarter pixel. WHY: a crate that tunnelled out
/// through a wall crossed hull between two physics steps; one that fell out of a hole crossed only empty pixels
/// (the hole) and then the outside.
pub(crate) fn crosses_hull(ship: &Bitmap, from: (f64, f64), to: (f64, f64)) -> bool {
    let (w, h) = (ship.w as f64, ship.h as f64);
    let steps = ((to.0 - from.0).hypot(to.1 - from.1) * 4.0).ceil().max(1.0) as i64;
    (0..=steps).any(|i| {
        let t = i as f64 / steps as f64;
        let (u, v) = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
        let (lx, ly) = ((u + w / 2.0).floor() as i64, (v + h / 2.0).floor() as i64);
        ship.get(lx, ly) != 0 // outside the picture reads 0: not hull
    })
}

/// What the safety net decided for one crate this tick.
enum NetCall {
    /// Inside its ship: its middle there now (the ship's frame).
    Inside(u32, (f64, f64)),
    /// Out through the hull: back to its home, with this pose and speed.
    PutBack(u32, Pose, (f64, f64, f64)),
    /// Out through an opening: it is no longer the ship's.
    LetGo(u32),
}

impl Server {
    /// After the physics step: every crate thrown out of its ship through the hull goes back in its hold; one that
    /// fell out through an opening is let go (see the file header).
    pub(crate) fn ships_keep_crates(&mut self) {
        let width = self.world.size().width_px() as f64;
        let hull_only = self.tuning.floating.crate_net_hull_only;
        let mut calls = Vec::new();
        for c in self.ships.crates.values() {
            if self.ships.crates_left.contains(&c.id) {
                continue; // let go earlier: a loose crate now
            }
            let pieces = self.crumble.pieces();
            let (Some(ship), Some(cr)) = (pieces.get(&c.ship), pieces.get(&c.id)) else {
                continue;
            };
            let mid = (cr.pose.x, cr.pose.y);
            let local = to_local(ship.pose, mid, width);
            if picture_pixel(ship, mid, width).is_some() {
                calls.push(NetCall::Inside(c.id, local));
                continue;
            }
            // Out of the rectangle. Fix run 17: through the hull, or through an opening? (With no last spot, e.g.
            // just after a load, it wasn't seen leaving: let it go.)
            let last = self.ships.crate_last.get(&c.id).copied();
            let tunnelled = last.is_some_and(|from| crosses_hull(&ship.bitmap, from, local));
            if hull_only && !tunnelled {
                calls.push(NetCall::LetGo(c.id));
                continue;
            }
            let (x, y) = super::to_world(ship.pose, c.home);
            let pose = Pose {
                x: x.rem_euclid(width),
                y,
                angle: ship.pose.angle,
            };
            calls.push(NetCall::PutBack(c.id, pose, ship.velocity()));
        }
        for call in calls {
            self.apply_net_call(call, hull_only);
        }
    }

    /// Carry out one of the safety net's calls, logging the rare ones.
    fn apply_net_call(&mut self, call: NetCall, hull_only: bool) {
        match call {
            NetCall::Inside(id, at) => {
                self.ships.crate_last.insert(id, at);
            }
            NetCall::PutBack(id, pose, vel) => {
                self.crumble.place(id, pose, vel);
                self.ships.stats.crates_put_back += 1;
                let why = if hull_only {
                    "it crossed the hull (thrown through a wall)"
                } else {
                    "its middle left the ship (floating.crate_net_hull_only is off)"
                };
                eprintln!("crate {id}: put back in its hold: {why}");
            }
            NetCall::LetGo(id) => {
                self.ships.crates_left.insert(id);
                self.ships.crate_last.remove(&id);
                self.ships.stats.crates_let_go += 1;
                eprintln!(
                    "crate {id}: fell out of its ship through an opening; it's a loose crate now"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 24 × 24 ship picture: a box of 1-px-thick hull with an 8-px hole in its floor.
    fn holed_ship() -> Bitmap {
        let mut b = Bitmap::new(24, 24);
        for i in 0..24 {
            for (x, y) in [(i, 0), (i, 23), (0, i), (23, i)] {
                b.set(x, y, 1);
            }
        }
        for x in 8..16 {
            b.set(x, 23, 0);
        }
        b
    }

    /// Down through the floor's hole: no hull crossed; down through the floor beside it, or out through a wall: hull.
    #[test]
    fn a_crate_through_a_hole_crosses_no_hull() {
        let ship = holed_ship();
        // The frame's middle is the picture's centre: the floor row is v = 11.5, the hole is u −4..4.
        assert!(
            !crosses_hull(&ship, (0.0, 8.0), (0.0, 14.0)),
            "through the hole"
        );
        assert!(
            crosses_hull(&ship, (-8.0, 8.0), (-8.0, 14.0)),
            "through the floor"
        );
        assert!(
            crosses_hull(&ship, (8.0, 0.0), (14.0, 0.0)),
            "through the right wall"
        );
        assert!(
            !crosses_hull(&ship, (0.0, 0.0), (0.0, 0.0)),
            "not moving, inside"
        );
    }
}
