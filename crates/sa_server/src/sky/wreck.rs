//! # Wreckage in the sky (Spike 1 bridge run 3, L3–L4; plan G-0025)
//!
//! **What it's for.** Hearty's call (Q-0030): wreckage left in orbit keeps orbiting for ever, real and counted, toward
//! the 200-piece limit; F3 shows how many. No new physics does that (M1's ring maths keeps moving pieces in orbit;
//! run 2 let pieces settle in the sky). This file adds what's needed to SEE and TEST it:
//! - [`Server::orbiting_pieces`]: how many pieces are in orbit now (the harness's `OrbitingPieces`, F3);
//! - [`Server::add_rock`]: a loose rock made as one falling piece (sky-lab's rock that drops at start, scripts);
//! - [`Server::orbit_newest_rock`]: put the newest loose rock on an orbit (the script action `OrbitWreck`);
//! - [`Server::support_band_rows`]: how tall support's band is now (the harness's `SupportBand`, F3).
//!
//! ```text
//!   a piece above y = 0 ──► past the lost-above line? driftmail (M1)
//!                      └──► above the edge of space AND moving sideways faster than half the circular speed there?
//!                           ──► "orbiting" (counted here); else it falls, rests and settles (run 2)
//! ```
//!
//! WHY "half the circular speed": a piece on any orbit that stays above the edge of space moves sideways at least that
//! fast at the top of its path (an orbit 2,000 × 3,756 px up is at about 0.8 of circular speed there), while a piece
//! resting on a sky platform, or one thrown up and falling back, is far slower.

use crate::Server;
use crate::crumble::BodyKind;
use crate::piece::{Bitmap, Pose};

impl Server {
    /// How many pieces are orbiting now: above the edge of space and moving sideways faster than half the circular
    /// speed at their height (see the file header). Frozen pieces (lost above) don't count.
    pub fn orbiting_pieces(&self) -> usize {
        self.orbiting_ids().len()
    }

    /// The ids of the pieces orbiting now (see [`Server::orbiting_pieces`]; run 5b's piece budget reads them too).
    pub(crate) fn orbiting_ids(&self) -> std::collections::BTreeSet<u32> {
        let ring = self.tuning.ring();
        let edge = self.tuning.space.atmosphere_top_px;
        (self.crumble.pieces().values())
            .filter(|p| !p.is_frozen())
            .filter(|p| {
                let h = ring.height(p.pose.y);
                h > edge && p.velocity().0.abs() > 0.5 * ring.circular_vx(h).abs()
            })
            .map(|p| p.id)
            .collect()
    }

    /// Make a loose rock of `w` × `h` px of `cell` with its top-left at world pixel `top_left`, as one falling piece
    /// (debris: it settles back into pixels where it comes to rest). Its pixels are new, like a ship's, so the
    /// material totals go up by `w × h`. Returns its piece id.
    pub fn add_rock(&mut self, top_left: (i64, i64), w: i64, h: i64, cell: u8) -> u32 {
        let mut bitmap = Bitmap::new(w, h);
        bitmap.cells.fill(cell);
        self.crumble.add_body(
            bitmap,
            top_left,
            BodyKind::Debris,
            &self.materials,
            &self.tuning,
            &self.world,
        )
    }

    /// The script action `OrbitWreck(low, high)` (`sa_net` `SpaceCmd`): put the newest debris piece on the orbit
    /// whose lowest and highest points are these heights (px above the average ground), at its x, at its lowest
    /// point, moving right, level. Nothing happens if there's no debris piece or no such orbit.
    pub(crate) fn orbit_newest_rock(&mut self, low: f64, high: f64) {
        let ring = self.tuning.ring();
        let Some(l) = ring.orbit_through(low, high) else {
            return;
        };
        let newest = (self.crumble.pieces().values())
            .filter(|p| p.kind == BodyKind::Debris && !p.is_frozen())
            .map(|p| (p.id, p.pose.x))
            .next_back();
        let Some((id, x)) = newest else {
            return;
        };
        let to = Pose {
            x,
            y: ring.y_at(low),
            angle: 0.0,
        };
        self.crumble.place(id, to, (ring.vx_of(low, l), 0.0, 0.0));
    }

    /// How many block rows above y = 0 the support band covers now (0 = no band: support stops at y = 0).
    pub fn support_band_rows(&self) -> i64 {
        self.support.as_ref().map_or(0, |s| s.band_rows())
    }
}

#[cfg(test)]
mod tests;
