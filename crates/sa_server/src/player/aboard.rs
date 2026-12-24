//! # Walking aboard a ship: the ship's own frame (Spike 1 M3 B3; outside review GP-05, F-04; spike 004)
//!
//! **What it's for.** Spike 004 showed that carrying a player along with a moving ship works while it slides but
//! fails when it rolls: the player's upright box meets the turning deck's pixel staircase and slips (up to 26 px/s).
//! So a player standing on a ship is simulated **in the ship's own frame**: its pixels are the ship's unturned cells,
//! x and y are measured from the middle of the ship's picture along its own axes, and the deck is always flat under
//! the feet however the ship moves. The controller (`player.rs`) runs unchanged on a [`ShipTerrain`]; only what it
//! collides with and which way "down" is change. This file holds the three pure pieces of that:
//!
//! 1. [`ShipTerrain`]: what the box meets aboard: the ship's own cells (any non-empty pixel is solid, as a piece's
//!    pixels are in the world), plus world rock and other pieces at the box's spot in the world (an upright box round
//!    the same middle: approximate at an angle, but a pier over the deck still stops you). No sand rules, no wrap.
//!    Run 4: the water in the ship's own rooms is swum in like any water ([`RoomWaterCells`], D5), and the world's
//!    water is pushed out of the body's space after the step (E-0018, `floating/aboard_tick.rs`).
//! 2. [`felt_acceleration`]: which way, and how hard, the player is pulled in the ship's frame (below).
//! 3. The handover's geometry ([`should_board`], [`has_left`]): when a player in the world becomes a player aboard, and
//!    back. The server side (transfers, the rules that need the world) is `floating/aboard_tick.rs`.
//!
//! **Felt acceleration** (plan G-0024 B3; u along the deck, v into it; g = the pull at the feet; k = `feel` ÷ 100):
//! ```text
//! felt = (1 − k) × (0, g)                                      the ship's own "down" (arcade)
//!      + k × [ turn_into_ship_frame( (0, g) − a_deck ) − 2ω × v ]  real gravity minus how the deck under you moves
//! a_deck = a_centre + α × r − ω² × r      (r = the feet from the ship's middle, in world axes)
//! ```
//! At k = 0 the ship is a little world with its own down. At k = 1 it's exact: speeding up throws you back, a roll
//! pulls you along the deck. The along-deck part goes into the player's `extra_accel` BEFORE the speed step (so ground
//! braking, 1,800 px/s², holds a standing player against it); the part into the deck replaces gravity
//! ([`crate::player::Terrain::gravity_px`]).
//!
//! WHY the −2ω × v term (Coriolis), which the plan's formula leaves out: without it a player moving across a spinning
//! deck at k = 1 wouldn't follow a free fall in the world (`at_full_feel_a_free_fall_aboard_is_a_free_fall_in_the_
//! world` checks exactly that). It is 0 for anyone standing still, so it changes nothing P8 measures.
//!
//! WHY y = 22 px below the box's top for "the feet": the deck is where the ship's motion is felt.

use crate::piece::{Bitmap, Pose};
use crate::place::Frame;
use crate::player::{PLAYER_H, PLAYER_W, Terrain, WorldTerrain, box_blocked};
use crate::ship::to_local;
use crate::tuning::Tuning;
use crate::water;
use crate::water_fall::{self, FallingContact};
use sa_world::{MaterialTable, World};

/// How a ship moves, as a player aboard feels it: its angle and spin now, and its (smoothed) accelerations.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ShipMotion {
    /// Turned clockwise by this (radians), like a piece's pose.
    pub(crate) angle: f64,
    /// Spin, radians/s clockwise.
    pub(crate) spin: f64,
    /// How fast its middle speeds up (px/s², world axes, y down).
    pub(crate) accel: (f64, f64),
    /// How fast its spin speeds up (radians/s²).
    pub(crate) spin_accel: f64,
}

/// World axes → ship axes (a direction) for a ship turned by `angle` (clockwise).
fn into_ship(angle: f64, (x, y): (f64, f64)) -> (f64, f64) {
    let (s, c) = angle.sin_cos();
    (x * c + y * s, -x * s + y * c)
}

/// Ship axes → world axes (a direction).
fn into_world(angle: f64, (u, v): (f64, f64)) -> (f64, f64) {
    let (s, c) = angle.sin_cos();
    (u * c - v * s, u * s + v * c)
}

/// The acceleration (px/s², ship axes: u along the deck, v into it) a player aboard a ship moving as `m` feels at
/// `at` (the feet, ship's pixels from its middle) while moving across the deck at `v_rel` (ship's px/s), with the
/// pull `g` (px/s², down) and `k` = how much of the ship's motion is felt (0–1). See the file header.
pub(crate) fn felt_acceleration(
    m: &ShipMotion,
    at: (f64, f64),
    v_rel: (f64, f64),
    g: f64,
    k: f64,
) -> (f64, f64) {
    let r = into_world(m.angle, at);
    // How the deck under the feet speeds up, in the world: the middle's, the spin speeding up (α × r) and the spin
    // pulling it round (−ω² r). With y down and clockwise +, "ω × r" is (−ω r.y, ω r.x) (`place.rs`).
    let a_deck = (
        m.accel.0 - m.spin_accel * r.1 - m.spin * m.spin * r.0,
        m.accel.1 + m.spin_accel * r.0 - m.spin * m.spin * r.1,
    );
    let real = into_ship(m.angle, (-a_deck.0, g - a_deck.1));
    // Coriolis, −2ω × v (see the file header); in 2D a turn commutes with "ω ×", so it reads the same in ship axes.
    let coriolis = (2.0 * m.spin * v_rel.1, -2.0 * m.spin * v_rel.0);
    let exact = (real.0 + coriolis.0, real.1 + coriolis.1);
    ((k * exact.0), (1.0 - k) * g + k * exact.1)
}

/// The bitmap column and row of the top-left pixel of a box whose top-left is at (x, y) in the ship's pixels (from
/// the middle of its picture). WHY floor after the shift: the box covers whole pixels, like `player::box_blocked`.
fn box_cell(bitmap: &Bitmap, x: f64, y: f64) -> (i64, i64) {
    (
        (x + bitmap.w as f64 / 2.0).floor() as i64,
        (y + bitmap.h as f64 / 2.0).floor() as i64,
    )
}

/// Does a player box with its top-left at (x, y) (ship's pixels) cover any of the ship's own pixels?
pub(crate) fn hull_in_box(bitmap: &Bitmap, x: f64, y: f64) -> bool {
    let (bx, by) = box_cell(bitmap, x, y);
    (by..by + PLAYER_H).any(|r| (bx..bx + PLAYER_W).any(|c| bitmap.get(c, r) != 0))
}

/// Is the box at (x, y) standing on the ship's pixels: free of them, with some within 2 px under its feet?
pub(crate) fn stands_on_hull(bitmap: &Bitmap, x: f64, y: f64) -> bool {
    !hull_in_box(bitmap, x, y) && hull_in_box(bitmap, x, y + 2.0)
}

/// Is the whole box at (x, y) inside the ship's picture, free of its pixels (in a cabin or hold)?
pub(crate) fn inside_outline(bitmap: &Bitmap, x: f64, y: f64) -> bool {
    let (hw, hh) = (bitmap.w as f64 / 2.0, bitmap.h as f64 / 2.0);
    let (w, h) = (PLAYER_W as f64, PLAYER_H as f64);
    let inside = x >= -hw && x + w <= hw && y >= -hh && y + h <= hh;
    inside && !hull_in_box(bitmap, x, y)
}

/// Should a player in the world, whose box (turned into the ship's pixels) is at (x, y), come aboard? Their feet
/// stand on the ship, or they're inside its outline with room among its cells (plan B3).
pub(crate) fn should_board(bitmap: &Bitmap, x: f64, y: f64) -> bool {
    stands_on_hull(bitmap, x, y) || inside_outline(bitmap, x, y)
}

/// Fix run 7 (E-0032): is a player in the world, box at (x, y) in the ship's pixels, at an OPENING of one of its
/// rooms (a dug hole, a doorway, a broken hull), from any side? The box is free of the hull, within `reach` px of the
/// ship's picture, and grown by `reach` px it touches a room pixel (`rooms`: the ship's size, non-zero = in a room).
/// Returns how far (px) to lift the box to come aboard: a box just under the picture's bottom edge is lifted to
/// half a pixel inside it, so [`has_left`]'s "below its bottom" rule doesn't hand it straight back. None: not at an
/// opening.
///
/// WHY it's needed: in the world's frame a ship's room pixels are solid (they keep world water and sand out of its
/// holds, `crumble/rooms_mask.rs`), so a player swimming up into a hole in the keel, or along to a doorway, stops
/// at the room's edge and could never get further: boarding used to happen only by standing on the hull or being
/// wholly inside the outline. Aboard (the ship's own frame) rooms are open, so handing the player over at the
/// opening lets them carry on in. WHY "touches within `reach`": a closed hull is a whole block (8 px) thick, so
/// only a real opening lets a box get that close to a room from outside. `reach` 0 = off (before fix run 7).
pub(crate) fn at_room_opening(
    bitmap: &Bitmap,
    rooms: &Bitmap,
    x: f64,
    y: f64,
    reach: i64,
) -> Option<f64> {
    let r = reach as f64;
    if reach <= 0 || hull_in_box(bitmap, x, y) || has_left(bitmap, x, y - r, r, 0.0) {
        return None;
    }
    let (bx, by) = box_cell(bitmap, x, y);
    let rows = by - reach..by + PLAYER_H + reach;
    let touches = rows
        .into_iter()
        .any(|row| (bx - reach..bx + PLAYER_W + reach).any(|c| rooms.get(c, row) != 0));
    let lift = (y - (bitmap.h as f64 / 2.0 - 0.5)).max(0.0);
    (touches && !hull_in_box(bitmap, x, y - lift)).then_some(lift)
}

/// Has a player aboard, box at (x, y), left the ship? More than `margin` px past its sides, more than `reach` px
/// above its top, or below its bottom (plan B3). WHY the margin: someone standing at the very edge stays aboard, so
/// a player never flickers between the two places there.
pub(crate) fn has_left(bitmap: &Bitmap, x: f64, y: f64, margin: f64, reach: f64) -> bool {
    let (hw, hh) = (bitmap.w as f64 / 2.0, bitmap.h as f64 / 2.0);
    let (w, h) = (PLAYER_W as f64, PLAYER_H as f64);
    x + w < -hw - margin || x > hw + margin || y + h < -hh - reach || y > hh
}

/// Another piece near the ship, as the terrain sees it: its pose and pixels.
#[derive(Clone, Copy)]
pub(crate) struct Nearby<'a> {
    pub(crate) pose: Pose,
    pub(crate) bitmap: &'a Bitmap,
}

/// Run 4 (D5): the water inside a ship's rooms as a player aboard meets it: which pixels of the ship's picture hold
/// room water this tick (the shared integer fill, `sa_sim::rooms::fill_cells`, under the lagged roll), row by row.
/// WHY it's swum in but never pushed aside: room water is an amount per room laid out flat (plan G-0024's decision),
/// not pixels that move; a swimmer raising room water is on the plan's 'later' list.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct RoomWaterCells {
    pub(crate) w: i64,
    pub(crate) h: i64,
    pub(crate) wet: Vec<bool>,
}

impl RoomWaterCells {
    /// Does picture pixel (x, y) hold room water? (False outside the picture.)
    pub(crate) fn at(&self, x: i64, y: i64) -> bool {
        (0..self.w).contains(&x) && (0..self.h).contains(&y) && self.wet[(y * self.w + x) as usize]
    }

    /// The rows of a box whose top-left bitmap pixel is (bx, by) that touch room water, in the box or in the column
    /// just beside it on either side (index 0 = the top row), like the world's water rule with 'push water' on.
    pub(crate) fn rows(&self, bx: i64, by: i64) -> [bool; PLAYER_H as usize] {
        let mut out = [false; PLAYER_H as usize];
        for (i, row) in out.iter_mut().enumerate() {
            let y = by + i as i64;
            *row = (bx - 1..=bx + PLAYER_W).any(|x| self.at(x, y));
        }
        out
    }
}

/// The top-left of the upright world box round the same middle as the ship-frame box at (x, y) (ship `frame`, a
/// planet `width` px round). Run 4 (E-0018): shared by the terrain's world reads and the aboard water push.
pub(crate) fn world_box_corner(frame: &Frame, width: f64, x: f64, y: f64) -> (f64, f64) {
    let (hw, hh) = (PLAYER_W as f64 / 2.0, PLAYER_H as f64 / 2.0);
    let (mx, my) = frame.to_world((x + hw, y + hh));
    ((mx - hw).rem_euclid(width), my - hh)
}

/// What a player's box meets aboard a ship (see the file header). Positions are in the ship's own pixels.
pub(crate) struct ShipTerrain<'a> {
    /// The ship's own (unturned) pixels.
    pub(crate) bitmap: &'a Bitmap,
    /// Where the ship is this tick (to find the box's spot in the world).
    pub(crate) frame: Frame,
    /// The planet: rock round the ship, and its water.
    pub(crate) world: &'a World,
    /// Other pieces near the ship (never the ship itself).
    pub(crate) others: Vec<Nearby<'a>>,
    /// The felt pull into the deck this tick (px/s²): gravity in this frame.
    pub(crate) down: f64,
    /// Fix run 3 (E-0008): the world water rules' extra knowledge, as on the planet (`water_fall::Nearby`): the fall
    /// counters round the box's world spot and every piece's world pixels (this ship's hull among them, so water
    /// resting on its deck counts as held up).
    pub(crate) water_near: water_fall::Nearby<'a>,
    /// Run 4 (D5): the water in the ship's rooms this tick (None: none, or Spike 0), swum in with the usual rules.
    pub(crate) room_water: Option<&'a RoomWaterCells>,
    /// Fix run 7 (E-0037): the most px a tick a box is lifted out of the WORLD's ground (crumbs, sand) it finds itself
    /// in (`floating.aboard.unstick_px`). WHY: the world doesn't move with the ship, so a ship settling under water
    /// can carry a player's box into a heap of crumbs; lifting them out of it all at once was Hearty's "teleports you
    /// up" (30 px in a tick). Out of the ship's own hull it is still at once.
    pub(crate) unstick_px: i64,
    /// Fix run 11 (E-0072): lift a box out of the WORLD's ground along the world's up (on, default) rather than the
    /// ship's own up (off: before fix run 11; see `unstick_step`).
    pub(crate) unstick_world_up: bool,
    /// Fix run 15 (E-0084): the lift out of world ground stops short of the ship's own hull
    /// (`floating.aboard.unstick_not_into_hull`, on). Off: before fix run 15.
    pub(crate) unstick_not_into_hull: bool,
    /// Room cargo slice 2 (plan G-0056, `cargo.stand`): the grains lying in the ship's rooms, as ground under the
    /// feet (None: no cargo, or `walk through`). A box in a pile is lifted out of it gently (`unstick_px` a tick, along
    /// the ship's own up: the pile lies in the ship's frame), never at once, as for the world's crumbs.
    pub(crate) cargo: Option<&'a sa_sim::cargo::CargoGrid>,
}

impl ShipTerrain<'_> {
    /// The top-left of an upright world box round the same middle as the ship-frame box at (x, y).
    fn world_corner(&self, x: f64, y: f64) -> (f64, f64) {
        world_box_corner(&self.frame, self.world.size().width_px() as f64, x, y)
    }

    /// Run 4 (D5): the rows of the box at (x0, y0) (ship's pixels) touching room water (none without any).
    fn room_rows(&self, x0: i64, y0: i64) -> [bool; PLAYER_H as usize] {
        let Some(cells) = self.room_water else {
            return [false; PLAYER_H as usize];
        };
        let (bx, by) = box_cell(self.bitmap, x0 as f64, y0 as f64);
        cells.rows(bx, by)
    }

    /// Is world pixel (px, py) part of one of the other pieces?
    fn other_piece_at(&self, px: i64, py: i64) -> bool {
        let width = self.world.size().width_px() as f64;
        let centre = (px as f64 + 0.5, py as f64 + 0.5);
        self.others.iter().any(|o| {
            let (u, v) = to_local(o.pose, centre, width);
            let (bx, by) = (
                (u + o.bitmap.w as f64 / 2.0).floor() as i64,
                (v + o.bitmap.h as f64 / 2.0).floor() as i64,
            );
            o.bitmap.get(bx, by) != 0
        })
    }

    /// Does the upright world box round the ship-frame box at (x, y) meet world rock?
    fn rock_in_box(&self, x: f64, y: f64) -> bool {
        let (wx, wy) = self.world_corner(x, y);
        box_blocked(self.world, wx, wy)
    }

    /// Room cargo slice 2: does the box at (x, y) cover a grain of the ship's cargo? (False with no cargo.)
    fn cargo_in_box(&self, x: f64, y: f64) -> bool {
        let Some(g) = self.cargo else {
            return false;
        };
        let (bx, by) = box_cell(self.bitmap, x, y);
        (by..by + PLAYER_H).any(|r| (bx..bx + PLAYER_W).any(|c| g.get(c, r) != 0))
    }
}

impl Terrain for ShipTerrain<'_> {
    fn blocked(&self, x: f64, y: f64) -> bool {
        hull_in_box(self.bitmap, x, y)
            || self.cargo_in_box(x, y)
            || self.rock_in_box(x, y)
            || self.in_piece(x, y)
    }

    fn ground_blocked(&self, x: f64, y: f64) -> bool {
        hull_in_box(self.bitmap, x, y) || self.cargo_in_box(x, y) || self.rock_in_box(x, y)
    }

    fn unstick_limit_px(&self, x: f64, y: f64) -> i64 {
        if hull_in_box(self.bitmap, x, y) {
            return crate::player::terrain::UNSTICK_MAX_PX;
        }
        if !self.unstick_not_into_hull {
            return self.unstick_px;
        }
        // Fix run 15 (E-0084): out of world crumbs, never up INTO the ship's own hull (a cabin roof over your head):
        // the next tick would find the box in the hull and lift it out at once, up through the roof (29 px in
        // Hearty's harbour recording). Stop at the last step that keeps the box clear of the hull.
        let (sx, sy) = self.unstick_step(x, y);
        (0..self.unstick_px.max(0))
            .take_while(|&i| {
                let n = (i + 1) as f64;
                !hull_in_box(self.bitmap, x + sx * n, y + sy * n)
            })
            .count() as i64
    }

    /// Fix run 11 (E-0072): out of the ship's own hull, straight up in its frame (its deck is under you); out of the
    /// WORLD's ground, the world's up turned into the ship's axes (`floating.aboard.unstick_world_up`). WHY: the box
    /// meets world ground as an upright box in the world, and on a boat lying at 57° on the harbour slope the ship's
    /// own up runs along inside the hill: the old unstick carried Hearty 3 px a tick through it, for ever.
    fn unstick_step(&self, x: f64, y: f64) -> (f64, f64) {
        if !self.unstick_world_up || hull_in_box(self.bitmap, x, y) {
            return (0.0, -1.0);
        }
        // Room cargo slice 2: a pile in a room lies in the ship's frame, so its surface is up the ship's way.
        if self.cargo_in_box(x, y) && !self.rock_in_box(x, y) {
            return (0.0, -1.0);
        }
        into_ship(self.frame.pose.angle, (0.0, -1.0))
    }

    fn in_piece(&self, x: f64, y: f64) -> bool {
        if self.others.is_empty() {
            return false;
        }
        let (wx, wy) = self.world_corner(x, y);
        let (x0, y0) = (wx.floor() as i64, wy.floor() as i64);
        (y0..y0 + PLAYER_H).any(|py| (x0..x0 + PLAYER_W).any(|px| self.other_piece_at(px, py)))
    }

    fn piece_at(&self, x: i64, y: i64) -> bool {
        let (wx, wy) = self.frame.to_world((x as f64 + 0.5, y as f64 + 0.5));
        self.other_piece_at(wx.floor() as i64, wy.floor() as i64)
    }

    fn firm_at(&self, _table: &MaterialTable, x: i64, y: i64) -> bool {
        let (bx, by) = (x + self.bitmap.w / 2, y + self.bitmap.h / 2);
        self.bitmap.get(bx, by) != 0 || self.piece_at(x, y)
    }

    /// Water round the box: the world's, at the upright box's spot, and (run 4, D5) the ship's room water in its own
    /// frame: a row is wet if either says so.
    /// Fix run 3 (E-0008): with the fall counters and the pieces, as on the planet, so falling water beside you is
    /// never a body you can swim up (E-0007's rule now holds aboard too).
    fn wet_rows(
        &self,
        table: &MaterialTable,
        x0: i64,
        y0: i64,
        around: bool,
    ) -> [bool; PLAYER_H as usize] {
        let (wx, wy) = self.world_corner(x0 as f64, y0 as f64);
        let mut rows = water::wet_rows_near(
            self.world,
            table,
            wx.floor() as i64,
            wy.floor() as i64,
            around,
            &self.water_near,
        );
        for (row, room) in rows.iter_mut().zip(self.room_rows(x0, y0)) {
            *row |= room;
        }
        rows
    }

    fn submerged(&self, table: &MaterialTable, x0: i64, y0: i64, around: bool) -> f64 {
        let (wx, wy) = self.world_corner(x0 as f64, y0 as f64);
        let world = water::submerged_near(
            self.world,
            table,
            wx.floor() as i64,
            wy.floor() as i64,
            around,
            &self.water_near,
        );
        // Run 4 (D5): the share of the box's rows in room water counts too (whichever is deeper).
        let room = self.room_rows(x0, y0).iter().filter(|&&w| w).count() as f64 / PLAYER_H as f64;
        world.max(room)
    }

    /// Fix run 3 (E-0008): the falling water touching the upright box at the same spot in the world, so it carries
    /// a player on a deck down as it does on the planet (`water.fall_push`).
    fn falling_contact(&self, table: &MaterialTable, x0: i64, y0: i64) -> FallingContact {
        let (wx, wy) = self.world_corner(x0 as f64, y0 as f64);
        let (x, y) = (wx.floor() as i64, wy.floor() as i64);
        water_fall::falling_contact(self.world, table, &self.water_near, x, y)
    }

    fn wraps(&self) -> Option<i64> {
        None // a ship's own frame doesn't wrap
    }

    fn world(&self) -> Option<&World> {
        None // no sand rules aboard (they change the world's pixels)
    }

    fn world_mut(&mut self) -> Option<WorldTerrain<'_>> {
        None
    }

    fn gravity_px(&self, _t: &Tuning, _y: f64) -> f64 {
        self.down
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ship::to_world;

    const G: f64 = 900.0;

    fn close(a: (f64, f64), b: (f64, f64), tol: f64) -> bool {
        (a.0 - b.0).abs() <= tol && (a.1 - b.1).abs() <= tol
    }

    /// Felt acceleration at 0 / 50 / 100% for a still ship, one speeding up and one rolling (plan B3's unit tests).
    #[test]
    fn felt_acceleration_at_0_50_and_100_percent() {
        let feet = (6.0, -20.0);
        // A still, level ship: everyone feels plain gravity, into the deck.
        let still = ShipMotion::default();
        for k in [0.0, 0.5, 1.0] {
            assert!(close(
                felt_acceleration(&still, feet, (0.0, 0.0), G, k),
                (0.0, G),
                1e-9
            ));
        }
        // Speeding up to the right at 300 px/s²: at k you're pushed back (left) by k × 300.
        let speeding = ShipMotion {
            accel: (300.0, 0.0),
            ..still
        };
        for (k, back) in [(0.0, 0.0), (0.5, -150.0), (1.0, -300.0)] {
            let f = felt_acceleration(&speeding, feet, (0.0, 0.0), G, k);
            assert!(close(f, (back, G), 1e-9), "k {k}: {f:?}");
        }
        // Rolled 20° clockwise and not turning: real gravity points g sin 20° = 307.8 px/s² back along the deck.
        let tilted = ShipMotion {
            angle: 20f64.to_radians(),
            ..still
        };
        let (s, c) = 20f64.to_radians().sin_cos();
        for k in [0.0, 0.5, 1.0] {
            let f = felt_acceleration(&tilted, feet, (0.0, 0.0), G, k);
            let want = (k * G * s, (1.0 - k) * G + k * G * c);
            assert!(close(f, want, 1e-9), "k {k}: {f:?} vs {want:?}");
        }
        // Rolling (level now, spinning at 1 rad/s and speeding up the spin at 3 rad/s²), standing 20 px above the
        // middle: the deck under you is swung forward by α × r and pulled in by ω² r.
        let rolling = ShipMotion {
            spin: 1.0,
            spin_accel: 3.0,
            ..still
        };
        let f = felt_acceleration(&rolling, (0.0, -20.0), (0.0, 0.0), G, 1.0);
        // a_deck = (−α r.y − ω² r.x, α r.x − ω² r.y) = (60, 20): felt = (−60, 900 − 20).
        assert!(close(f, (-60.0, G - 20.0), 1e-9), "{f:?}");
    }

    /// At k = 1 the ship's frame is exact: a player falling freely in the world, seen from a ship that slides,
    /// speeds up, turns and speeds its turn up, accelerates in the ship's frame by exactly the felt acceleration
    /// (worked out by differencing their position in the ship's frame; Coriolis included).
    #[test]
    fn at_full_feel_a_free_fall_aboard_is_a_free_fall_in_the_world() {
        // The ship: its middle c(t) and angle θ(t), both speeding up.
        let c = |t: f64| {
            (
                100.0 + 80.0 * t + 0.5 * 250.0 * t * t,
                50.0 - 30.0 * t + 0.5 * -120.0 * t * t,
            )
        };
        let theta = |t: f64| 0.3 + 0.9 * t + 0.5 * 2.5 * t * t;
        // The player: falling freely in the world.
        let x = |t: f64| (130.0 + 40.0 * t, 20.0 - 60.0 * t + 0.5 * G * t * t);
        // Where the player is in the ship's frame at time t.
        let p = |t: f64| {
            let pose = Pose {
                x: c(t).0,
                y: c(t).1,
                angle: theta(t),
            };
            to_local(pose, x(t), 1e9)
        };
        let (t, h) = (0.7, 1e-3);
        let (p0, pm, pp) = (p(t), p(t - h), p(t + h));
        let v = ((pp.0 - pm.0) / (2.0 * h), (pp.1 - pm.1) / (2.0 * h));
        let a = (
            (pp.0 - 2.0 * p0.0 + pm.0) / (h * h),
            (pp.1 - 2.0 * p0.1 + pm.1) / (h * h),
        );
        let m = ShipMotion {
            angle: theta(t),
            spin: 0.9 + 2.5 * t,
            accel: (250.0, -120.0),
            spin_accel: 2.5,
        };
        let felt = felt_acceleration(&m, p0, v, G, 1.0);
        assert!(close(felt, a, 0.05), "felt {felt:?} vs the real {a:?}");
        // And the round trip of the ship's own `to_world` agrees (the test's frame maths is the game's).
        let pose = Pose {
            x: c(t).0,
            y: c(t).1,
            angle: theta(t),
        };
        assert!(close(to_world(pose, p0), x(t), 1e-9));
    }

    /// A 3 × 2 block test ship: a hull ring round a 1-block room, and a roof row.
    fn ship() -> Bitmap {
        let mut b = Bitmap::new(24, 32);
        for y in 0..32 {
            for x in 0..24 {
                let wall = !(4..20).contains(&x) || !(4..28).contains(&y);
                if wall {
                    b.set(x, y, 7);
                }
            }
        }
        b
    }

    /// The handover's geometry: standing on the roof (or within 2 px above it) boards; inside the room boards;
    /// beside the ship doesn't; leaving needs more than the margin past a side, the reach above, or below the bottom.
    #[test]
    fn boarding_and_leaving_follow_the_outline() {
        let b = ship(); // 24 × 32: local x −12..12, y −16..16; the roof's top row is y = −16
        let roof = -16.0 - PLAYER_H as f64;
        assert!(stands_on_hull(&b, -5.0, roof), "standing on the roof");
        assert!(should_board(&b, -5.0, roof - 1.0), "a pixel above it");
        assert!(!should_board(&b, -5.0, roof - 3.0), "3 px above: not yet");
        assert!(
            !should_board(&b, -5.0, roof + 1.0),
            "inside the roof: never"
        );
        assert!(!should_board(&b, -30.0, roof), "beside the ship");
        // The room is 16 × 24 px (local −8..8, −12..12): too short for a 22 px box? It's 24 tall: room.
        assert!(inside_outline(&b, -5.0, -12.0), "inside the room");
        // Leaving: the box's right edge 4 px past the left side is still aboard; 5 px past has left.
        assert!(!has_left(&b, -12.0 - 4.0 - 10.0, roof, 4.0, 48.0));
        assert!(has_left(&b, -12.0 - 4.5 - 10.0, roof, 4.0, 48.0));
        assert!(
            !has_left(&b, -5.0, roof - 48.0, 4.0, 48.0),
            "a jump 48 px up"
        );
        assert!(has_left(&b, -5.0, roof - 49.0, 4.0, 48.0), "49 px up");
        assert!(has_left(&b, -5.0, 16.5, 4.0, 48.0), "below the bottom");
    }

    /// Fix run 7 (E-0032): a box under a hole in the floor, reaching up into it, is at the room's opening (comes
    /// aboard, lifted no more than the reach); the same box under a sealed floor, beside a wall, too far below, or
    /// with the reach at 0 (off) isn't.
    #[test]
    fn a_box_at_a_hole_in_the_floor_is_at_a_room_opening() {
        let sealed = ship(); // hull ring 4 px thick round the room: picture rows/cols 4..28 × 4..20
        let mut rooms = Bitmap::new(24, 32);
        for y in 4..28 {
            for x in 4..20 {
                rooms.set(x, y, 1);
            }
        }
        let mut holed = sealed.clone();
        for y in 28..32 {
            for x in 6..18 {
                holed.set(x, y, 0); // a 12 px hole through the floor
            }
        }
        // Picture row r = local y + 16; column c = local x + 12. A box with its top in row 29 (local 13), cols 7..17.
        let opening =
            |b: &Bitmap, x: f64, y: f64, reach: i64| at_room_opening(b, &rooms, x, y, reach);
        assert_eq!(opening(&holed, -5.0, 13.0, 2), Some(0.0), "up in the hole");
        assert_eq!(opening(&holed, -5.0, 15.0, 2), None, "3 px lower: not yet");
        assert_eq!(opening(&holed, -5.0, 13.0, 0), None, "reach 0 = off");
        assert_eq!(
            opening(&sealed, -5.0, 16.0, 2),
            None,
            "under a sealed floor"
        );
        assert_eq!(opening(&sealed, -22.0, -10.0, 2), None, "beside a wall");
        // When the room reaches down to the picture's bottom edge (a hole dug through the floor joins the room), a
        // box stopped just under it is lifted half a pixel inside, so it doesn't count as having left at once.
        let mut deep_rooms = rooms.clone();
        for y in 28..32 {
            for x in 6..18 {
                deep_rooms.set(x, y, 1);
            }
        }
        let lift = at_room_opening(&holed, &deep_rooms, -5.0, 16.4, 2).expect("at the opening");
        assert!((lift - 0.9).abs() < 1e-9, "{lift}");
        assert!(!has_left(&holed, -5.0, 16.4 - lift, 4.0, 48.0));
        // Fix run 9 (E-0046/E-0052, Hearty's 2.3 and 2.5 px handover reports): stopped almost the full reach (2 px)
        // under the edge, the lift is nearly reach + 0.5 = 2.5 px, by design: more than the deck's 2 px, so detector
        // #5 now excuses the part past 2 px (`AboardStats::handover_check_max_px`).
        let most = at_room_opening(&holed, &deep_rooms, -5.0, 17.9, 2).expect("at the opening");
        assert!((most - 2.4).abs() < 1e-9, "{most}");
        assert_eq!(
            at_room_opening(&holed, &deep_rooms, -5.0, 18.5, 2),
            None,
            "too far below"
        );
        // From the side: the whole left wall of the room cut away (24 px tall: the 22 px box fits through); a box
        // that has come into the gap up to the room's edge is at the opening, with no lift.
        let mut side = sealed.clone();
        for y in 4..28 {
            for x in 0..4 {
                side.set(x, y, 0);
            }
        }
        assert_eq!(
            at_room_opening(&side, &rooms, -18.0, -12.0, 2),
            Some(0.0),
            "in the side hole"
        );
        assert_eq!(
            at_room_opening(&sealed, &rooms, -23.0, -12.0, 2),
            None,
            "beside the sealed wall"
        );
    }

    /// A 24 × 64 test ship with one tall room (local x −8..8, y −28..28) whose lower half (picture rows 32..60) holds
    /// room water, standing still in an empty sky.
    fn half_full_room() -> (Bitmap, RoomWaterCells) {
        let mut b = Bitmap::new(24, 64);
        let mut wet = vec![false; 24 * 64];
        for y in 0..64 {
            for x in 0..24 {
                let room = (4..20).contains(&x) && (4..60).contains(&y);
                if !room {
                    b.set(x, y, 7);
                } else if y >= 32 {
                    wet[(y * 24 + x) as usize] = true;
                }
            }
        }
        (b, RoomWaterCells { w: 24, h: 64, wet })
    }

    /// Run 4 (D5, plan G-0024): in a half-full room the player meets the room water as water: a box down in it is
    /// under water, a box above it isn't, and holding jump from the floor swims up to the surface and keeps the head
    /// out there (treading water), never reaching the ceiling. Fail-first: before run 4 the terrain read only the
    /// world's water, so the same box was dry everywhere (checked by the `None` case).
    #[test]
    fn a_player_swims_at_the_surface_of_a_half_full_room() {
        use crate::player::Player;
        use crate::water_fall::{FallRule, Nearby as WaterNearby};
        use sa_net::PlayerInput;
        let (b, cells) = half_full_room();
        let world = World::new_filled(
            sa_world::WorldSize {
                chunks_x: 8,
                chunks_y: 4,
            },
            0,
            sa_world::Material::Air,
        );
        let t = Tuning::default();
        let table = MaterialTable::builtin();
        let frame = Frame {
            pose: Pose {
                x: 200.0,
                y: 100.0,
                angle: 0.0,
            },
            ..Frame::default()
        };
        let terrain = |room_water| ShipTerrain {
            bitmap: &b,
            frame,
            world: &world,
            others: Vec::new(),
            down: 900.0,
            water_near: WaterNearby {
                rule: FallRule::of(&t),
                ..WaterNearby::default()
            },
            room_water,
            unstick_px: 3,
            unstick_world_up: true,
            unstick_not_into_hull: true, // fix run 15 (the default)
            cargo: None,
        };
        // Local y = picture row − 32: a box from row 38 down to the floor (row 59) is wholly under water.
        let deep = terrain(Some(&cells));
        assert_eq!(deep.submerged(&table, -5, 6, true), 1.0);
        assert!(
            deep.submerged(&table, -5, -20, true) < 0.5,
            "above the water"
        );
        assert_eq!(
            terrain(None).submerged(&table, -5, 6, true),
            0.0,
            "without room water: dry"
        );
        // Holding jump from the floor: up to the surface (row 32 = local 0), head out, below the ceiling (local −28).
        let mut p = Player::new(0, -5.0, 6.0);
        let mut on = terrain(Some(&cells));
        let jump = PlayerInput {
            jump: true,
            ..Default::default()
        };
        let mut highest = f64::MAX;
        for _ in 0..240 {
            p.step_on(&mut on, &table, &jump, &t, 1.0 / 60.0, &[]);
            highest = highest.min(p.y);
        }
        assert!(highest > -28.0, "never at the ceiling: {highest}");
        assert!(
            p.y < 0.0 && p.y + PLAYER_H as f64 > 0.0,
            "at the surface: top {}",
            p.y
        );
    }

    /// Fix run 7 (E-0037): a ship that settles can carry a player's box into the WORLD's crumbs or sand (they don't
    /// move with it). The unstick then lifts them out at most `unstick_px` a tick (gradual), not all 34 px at once
    /// (Hearty's "crumbs under water teleports you up"); at 256 (before fix run 7) it's at once.
    #[test]
    fn a_box_carried_into_crumbs_aboard_rises_out_gradually() {
        use crate::player::Player;
        use crate::water_fall::{FallRule, Nearby as WaterNearby};
        use sa_net::PlayerInput;
        let b = ship(); // 24 × 32: the roof's top row is local y −16
        let mut world = World::new_filled(
            sa_world::WorldSize {
                chunks_x: 8,
                chunks_y: 4,
            },
            0,
            sa_world::Material::Air,
        );
        // Ship at (200, 100), level: a box standing on its roof (local (−5, −38)) is at world (195, 62)..(205, 84).
        // Sand fills world rows 50..84 there: the box is 34 px deep in it (free from local y −72 up).
        for y in 50..84 {
            for x in 185..215 {
                world.set(x, y, sa_world::Material::Sand);
            }
        }
        let t = Tuning::default();
        let table = MaterialTable::builtin();
        let frame = Frame {
            pose: Pose {
                x: 200.0,
                y: 100.0,
                angle: 0.0,
            },
            ..Frame::default()
        };
        let rise_in_one_tick = |unstick_px: i64| {
            let mut terrain = ShipTerrain {
                bitmap: &b,
                frame,
                world: &world,
                others: Vec::new(),
                down: 900.0,
                water_near: WaterNearby {
                    rule: FallRule::of(&t),
                    ..WaterNearby::default()
                },
                room_water: None,
                unstick_px,
                unstick_world_up: true,
                unstick_not_into_hull: true, // fix run 15 (the default)
                cargo: None,
            };
            let mut p = Player::new(0, -5.0, -38.0);
            p.step_on(
                &mut terrain,
                &table,
                &PlayerInput::default(),
                &t,
                1.0 / 60.0,
                &[],
            );
            -38.0 - p.y
        };
        let gradual = rise_in_one_tick(3);
        assert!(
            (0.0..=3.5).contains(&gradual),
            "rose {gradual} px in a tick"
        );
        let at_once = rise_in_one_tick(256);
        assert!(at_once >= 33.0, "before fix run 7: {at_once} px at once");
    }

    /// Fix run 15 (E-0084): standing in a cabin with 2 px of headroom, crumbs 3 px deep at the feet. The lift out of
    /// them stops before the head goes into the roof (`unstick_not_into_hull`, on); off (before fix run 15) it rose
    /// the full 3 px into the roof, and the next tick's lift out of the hull threw the player up through it.
    #[test]
    fn the_lift_out_of_crumbs_stops_at_a_cabin_roof() {
        use crate::player::Player;
        use crate::water_fall::{FallRule, Nearby as WaterNearby};
        use sa_net::PlayerInput;
        let b = ship(); // the room: local x −8..8, y −12..12; its roof's lowest row is local y −13
        let mut world = World::new_filled(
            sa_world::WorldSize {
                chunks_x: 8,
                chunks_y: 4,
            },
            0,
            sa_world::Material::Air,
        );
        // Ship at (200, 100), level: a box standing on the room's floor (local (−5, −10)) is at world rows 90..112.
        for y in 109..112 {
            for x in 195..205 {
                world.set_cell(x, y, sa_world::Material::Dirt as u8 | sa_world::LOOSE);
            }
        }
        let t = Tuning::default();
        let table = MaterialTable::builtin();
        let frame = Frame {
            pose: Pose {
                x: 200.0,
                y: 100.0,
                angle: 0.0,
            },
            ..Frame::default()
        };
        let after_one_tick = |guard: bool| {
            let mut terrain = ShipTerrain {
                bitmap: &b,
                frame,
                world: &world,
                others: Vec::new(),
                down: 900.0,
                water_near: WaterNearby {
                    rule: FallRule::of(&t),
                    ..WaterNearby::default()
                },
                room_water: None,
                unstick_px: 3,
                unstick_world_up: true,
                unstick_not_into_hull: guard,
                cargo: None,
            };
            let mut p = Player::new(0, -5.0, -10.0);
            p.step_on(
                &mut terrain,
                &table,
                &PlayerInput::default(),
                &t,
                1.0 / 60.0,
                &[],
            );
            (p.y, hull_in_box(&b, p.x, p.y))
        };
        let (y, in_roof) = after_one_tick(true);
        assert!(!in_roof && y >= -12.0, "stopped under the roof: top {y}");
        let (y, in_roof) = after_one_tick(false);
        assert!(in_roof, "before fix run 15: into the roof, top {y}");
    }

    /// Fix run 11 (E-0072): aboard a ship turned 57° (Hearty's sunk boat on the harbour slope), a box in the WORLD's
    /// ground is lifted out along the world's up: its world x stays put and its world y goes up. With
    /// `unstick_world_up` off (before fix run 11) it went along the ship's own up, mostly sideways (on the harbour
    /// slope that ran inside the hill for ever).
    #[test]
    fn a_box_in_world_ground_aboard_a_tilted_ship_rises_the_world_way_up() {
        use crate::player::Player;
        use crate::water_fall::{FallRule, Nearby as WaterNearby};
        use sa_net::PlayerInput;
        let b = ship();
        let mut world = World::new_filled(
            sa_world::WorldSize {
                chunks_x: 8,
                chunks_y: 4,
            },
            0,
            sa_world::Material::Air,
        );
        let frame = Frame {
            pose: Pose {
                x: 200.0,
                y: 150.0,
                angle: 1.0,
            },
            ..Frame::default()
        };
        // The box at ship-frame (-5, -60): find its upright world box and bury it in a flat 30 px layer of rock.
        let (bx, by) = world_box_corner(&frame, world.size().width_px() as f64, -5.0, -60.0);
        for y in (by as i64 - 8)..(by as i64 + 30) {
            for x in 0..world.size().width_px() {
                world.set(x, y, sa_world::Material::Bedrock);
            }
        }
        let t = Tuning::default();
        let table = MaterialTable::builtin();
        let moved = |world_up: bool| {
            let mut terrain = ShipTerrain {
                bitmap: &b,
                frame,
                world: &world,
                others: Vec::new(),
                down: 900.0,
                water_near: WaterNearby {
                    rule: FallRule::of(&t),
                    ..WaterNearby::default()
                },
                room_water: None,
                unstick_px: 256,
                unstick_world_up: world_up,
                unstick_not_into_hull: true, // fix run 15 (the default)
                cargo: None,
            };
            let mut p = Player::new(0, -5.0, -60.0);
            let input = PlayerInput::default();
            p.step_on(&mut terrain, &table, &input, &t, 0.0, &[]);
            let now = world_box_corner(&frame, world.size().width_px() as f64, p.x, p.y);
            (now.0 - bx, now.1 - by)
        };
        let (dx, dy) = moved(true);
        assert!(
            dx.abs() < 0.01 && dy <= -8.0,
            "world up: moved ({dx:.2}, {dy:.2})"
        );
        let (dx, dy) = moved(false);
        assert!(
            dx > 5.0,
            "ship up (before fix run 11): moved ({dx:.2}, {dy:.2})"
        );
    }
}
