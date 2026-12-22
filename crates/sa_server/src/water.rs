//! The player's body in water (water-lite plan G-0014, W1): how deep a body is, and pushing water aside.
//!
//! Part of the water-lite boundary (decision D-0017): this file and `sa_sim/src/motion/liquid.rs` are the only
//! places that know how water works, so full water (Spike 1) can replace them. `player.rs` decides WHEN to use these
//! functions; this file only knows pixels.
//!
//! - **Pushing water aside** ([`displace`], Archimedes in pixels): after the player moves, every water pixel inside
//!   the box goes to the nearest free spot outside it, up or down its own column (through water) or sideways along
//!   its row (through water), at most `displace_lift_px` away, never ahead of the body and never into another
//!   player's box. Jump into a pool and the water you push out piles up over you and spreads, so the level rises;
//!   swim up and the water flows round you into the space below; walk along the bottom and it goes behind you. The
//!   simulation treats the box as solid for water meanwhile, so the water stays out until you leave, then flows
//!   back into the gap (the level falls again). Lines round the box found to have no room are remembered for the
//!   rest of the push, so deep water (nowhere to go) stays cheap.
//! - **Every move is a swap** (water with air), so not one pixel of water is made or lost. Each swapped position is
//!   noted in `touched`, so the server can wake the simulation there and send the changed chunks.
//! - **Water flows past a body walking through it** (fix run 2, I-0135, `water.flows_past`, default on): moving
//!   sideways, the space the body just left behind it counts as right beside each water pixel, so the water it walks
//!   into closes in behind it at the same height. Before, with the surface a few px under the head, "up" was nearer
//!   and a runner carried a hat of water that ran off in front of them (held back, Hearty's words).
//! - **Falling water isn't a body** (fix run 2, E-0007, `water_fall.rs`): the depth rules below count only water
//!   beside the box that is held up and wide (or walled in); a stream pouring past you doesn't let you swim.
//! - **How deep you are** ([`submerged`], and row by row [`wet_rows_near`] for the player's surface rules: exit jump,
//!   treading water, X-0017): with water pushed out of the box, the water's depth is read from the
//!   columns just beside the box instead of inside it. Only a body of water counts there, not a thin stream or a
//!   drop on your head (review V-0007).

use crate::player::{PLAYER_H, PLAYER_W};
use crate::water_fall::{self, Nearby};
use sa_sim::PixelMask;
use sa_world::{Behaviour, MaterialTable, World};

/// Is this pixel byte a liquid (water)?
fn is_liquid(table: &MaterialTable, cell: u8) -> bool {
    table.kind(cell) == Behaviour::Liquid
}

/// How much of the box with its top-left pixel at (x0, y0) is in water, from 0.0 to 1.0.
///
/// `around` (push-water on): water is never left inside the box, so a row of the box counts as wet if there's water
/// in it, or a body of water just beside the box (left or right) on that row: at least 2 px thick, or 1 px held in
/// by a wall and reaching down to your feet row without a gap. In a flooded shaft no wider than you (rock on both
/// sides of a row), the row counts as wet when there's a real column of water over your head (both rows above the
/// box, all the way across). Otherwise (push-water off, the M3 behaviour): the share of the box's own pixels that
/// are water.
///
/// WHY not "water on your head = under water" everywhere: dropping back into a pool pushes water up over your
/// head for a moment. Counting that as fully under made holding jump at the surface launch you out again and again
/// (found by the swim-up script).
/// WHY thin water doesn't count: a 1 px stream beside you (a waterfall, air beyond it) counted as fully under, so
/// you could swim up a waterfall; and one drop on your head in a dry shaft did the same (review V-0007, finding 5).
/// A 1 px slot of water between you and a wall is a flooded channel, so that still counts.
/// (Fix run 3: only the tests use this pixels-only form now; the game always passes what it knows, `submerged_near`.)
#[cfg(test)]
pub(crate) fn submerged(
    world: &World,
    table: &MaterialTable,
    x0: i64,
    y0: i64,
    around: bool,
) -> f64 {
    submerged_near(world, table, x0, y0, around, &Nearby::default())
}

/// [`submerged`], knowing the fall counters and pieces round the box (fix run 2, E-0007: `water_fall.rs`).
pub(crate) fn submerged_near(
    world: &World,
    table: &MaterialTable,
    x0: i64,
    y0: i64,
    around: bool,
    near: &Nearby,
) -> f64 {
    if !around {
        // Push-water off (the M3 behaviour): the share of the box's own pixels that are water.
        let n = (y0..y0 + PLAYER_H)
            .flat_map(|y| (x0..x0 + PLAYER_W).map(move |x| (x, y)))
            .filter(|&(x, y)| is_liquid(table, world.get_cell(x, y)))
            .count();
        return n as f64 / (PLAYER_W * PLAYER_H) as f64;
    }
    let rows = wet_rows_near(world, table, x0, y0, around, near);
    rows.iter().filter(|&&w| w).count() as f64 / PLAYER_H as f64
}

/// Which rows of the box with its top-left pixel at (x0, y0) are in water (index 0 = the top row, the last one =
/// the feet). The same rules as [`submerged`] (with push-water off: a row with any water in it); the player's
/// surface rules (exit jump, treading water) need to know about single rows, the feet especially. Knowing the fall
/// counters and pieces round the box (fix run 3 removed the pixels-only `wet_rows`: nothing used it once the aboard
/// rule passed what it knows too). Fix run 2 (E-0007, `water_fall.rs`): water
/// beside the box counts only where it is HELD UP (it rests on ground, a piece or held-up water, and the simulation
/// doesn't say it's falling). WHY: a stream pouring past you (off your head and down your sides) counted as a body
/// of water, so holding jump swam you up a waterfall.
pub(crate) fn wet_rows_near(
    world: &World,
    table: &MaterialTable,
    x0: i64,
    y0: i64,
    around: bool,
    near: &Nearby,
) -> [bool; PLAYER_H as usize] {
    let wet = |x: i64, y: i64| is_liquid(table, world.get_cell(x, y));
    let mut out = [false; PLAYER_H as usize];
    if !around {
        for (i, row) in out.iter_mut().enumerate() {
            let y = y0 + i as i64;
            *row = (x0..x0 + PLAYER_W).any(|x| wet(x, y));
        }
        return out;
    }
    let feet = y0 + PLAYER_H - 1;
    // Rows (index 0 = the top row of the box) with a body of water beside the box, on the side whose nearest
    // column is `near` and the one past it `far`. Walks up from the feet so "reaches down to the feet row without a
    // gap" is one running flag. Only a BODY of water counts (fix run 2, E-0007: `water_fall::body_rows`: held up, and
    // wide or walled in; a stream pouring past you isn't).
    let side = |near_x: i64, far_x: i64| {
        let out = (far_x - near_x).signum(); // away from the box
        let body = water_fall::body_rows(world, table, near, near_x, out, y0);
        let mut rows = [false; PLAYER_H as usize];
        let mut down_to_feet = true;
        for y in (y0..=feet).rev() {
            let i = (y - y0) as usize;
            let here = wet(near_x, y) && body[i];
            down_to_feet &= here;
            let thick = here && wet(far_x, y);
            let walled_in = down_to_feet && world.get(far_x, y).is_solid();
            rows[i] = thick || walled_in;
        }
        rows
    };
    let (left, right) = (side(x0 - 1, x0 - 2), side(x0 + PLAYER_W, x0 + PLAYER_W + 1));
    let water_overhead = (x0..x0 + PLAYER_W).all(|x| wet(x, y0 - 1) && wet(x, y0 - 2));
    let shaft = |y: i64| world.get(x0 - 1, y).is_solid() && world.get(x0 + PLAYER_W, y).is_solid();
    for (i, row) in out.iter_mut().enumerate() {
        let y = y0 + i as i64;
        *row = left[i]
            || right[i]
            || (x0..x0 + PLAYER_W).any(|x| wet(x, y))
            || (water_overhead && shaft(y));
    }
    out
}

/// A body pushing water out of its box this tick: where it is, how it moved, how far water may go, and who else is
/// about (see [`displace`]).
pub(crate) struct Body<'a> {
    /// The top-left pixel of the box.
    pub corner: (i64, i64),
    /// How the box moved this tick (pixels; only the signs matter): water is never pushed AHEAD of the body.
    pub moved: (i64, i64),
    /// How far (px) past the box a pushed water pixel may go (`displace_lift_px`).
    pub reach: i64,
    /// The top-left pixels of every OTHER player's box. Pushed water never lands inside one (they count as walls).
    pub others: &'a [(i64, i64)],
    /// Where the pieces are (None = no pieces). Their pixels count as walls too: a piece's pixels aren't in the
    /// world, so without this, pushed water landed INSIDE a resting piece (review V-0010, L5).
    pub pieces: Option<&'a PixelMask>,
    /// Fix run 2 (I-0135, `water.flows_past`): moving sideways, water flows past the body: the side BEHIND it (the
    /// space it just left) counts as if it were right beside each pixel, so water goes there at the same height
    /// before it goes up over the head. False = the water-lite rule (nearest room, up first).
    pub flows_past: bool,
    /// Fix run 3 (I-0144, `water.flows_past_px`): how many px nearer the space behind the moving body counts (fix run
    /// 2 built in the player's width, 10).
    pub flows_past_px: i64,
    /// Fix run 10a (E-0051/E-0065, `water.push_max_rise_px`; [`sea_ceiling`]): the highest world row a pushed water
    /// pixel may land on: the sea's surface round the box less the rise. None = no limit (the rule before 10a).
    pub sea_ceiling: Option<i64>,
}

/// Fix run 10a (E-0051, E-0065): the highest world row water pushed out of the box with its top-left pixel at
/// `corner` may land on: the sea's surface round the box (the middle of 16 columns 4-96 px out on both sides,
/// `floating::sea_surface_near`) less `rise` px. None = no limit: `rise` below 0, no sea round the box (dry land),
/// or water narrower than the push reaches (`reach` px out on both sides has no open water: a pool; a quay on one
/// side of the harbour still leaves the sea on the other).
///
/// WHY: the push sends water up its column through the water to the first air. Deep under the sea that was the
/// surface straight above the player, and each pixel more went on top of the last: a pillar right over a swimmer or
/// a player standing on a sunk ship, up to the push's 64 px reach (Hearty's reports). Real water a body displaces
/// raises the whole surface round it a little; it never stands in a column. WHY not in a pool: a pool narrower than
/// the reach has nowhere wide to spread to, its mound levels out at once anyway, and getting out of a shallow pool
/// (`shallow-pool-exit`, `water-exit-jump`) was measured on the old push.
pub(crate) fn sea_ceiling(
    world: &World,
    table: &MaterialTable,
    pieces: Option<&PixelMask>,
    corner: (i64, i64),
    (rise, reach): (i64, i64),
) -> Option<i64> {
    if rise < 0 {
        return None;
    }
    let lut = sa_sim::water::liquid_lut(table);
    let none = PixelMask::new(world.size());
    let mask = pieces.unwrap_or(&none);
    let (x, y) = corner;
    let bounds = (x, y, x + PLAYER_W, y + PLAYER_H);
    let sea = crate::floating::sea_surface_open(world, &lut, mask, bounds)?;
    let open =
        |cx: i64| crate::floating::sea_top_at(world, &lut, mask, cx, y + PLAYER_H - 1).is_some();
    if !open(x - reach) && !open(x + PLAYER_W - 1 + reach) {
        return None; // a pool, not the sea
    }
    // Only a box that reaches down into the sea: water in a box above it (a waterfall onto a player on the beach)
    // isn't the sea's, and its old homes are right where they are.
    (y + PLAYER_H > sea).then_some(sea - rise)
}

/// Push every water pixel out of the `body`'s box, each to the nearest free spot outside it within `body.reach`
/// px (see the file header). Water is never pushed AHEAD of the body, only behind or beside it, and never into
/// another player's box. Returns how many pixels moved; both ends of every swap are added to `touched`. A pixel
/// with nowhere to go stays put.
///
/// WHY not ahead: without this rule, a body rising out of the water pushed the water entering its top rows up onto
/// its head, again every tick, and carried a "hat" of water up into the air with it (found by the swim-up script:
/// the swimmer rose 69 px out of a 56 px pool). Water flows round a moving body into the space it leaves.
/// WHY not into another box: it's dry in there (that player pushed their water out), so it looked like room; then
/// that player pushed it straight back, and two players standing close passed the same water to and fro for ever,
/// sending chunks every tick (review V-0007, finding 3).
pub(crate) fn displace(
    world: &mut World,
    table: &MaterialTable,
    body: &Body,
    touched: &mut Vec<(i64, i64)>,
) -> usize {
    let (x0, y0) = body.corner;
    let mut finder = RoomFinder::new(world, body);
    let mut count = 0;
    for y in y0..y0 + PLAYER_H {
        for x in x0..x0 + PLAYER_W {
            let cell = world.get_cell(x, y);
            if !is_liquid(table, cell) {
                continue;
            }
            // `move_cell` (Spike 1 M0): the room is always air inside the world, but if it ever weren't, the water
            // stays where it is instead of being lost. Fix run 10a: a pixel whose nearest room was above the sea's
            // ceiling goes onto the sea's surface beside the box instead ([`RoomFinder::surface_room`]).
            let room = finder.nearest_room(world, table, (x, y));
            let room = room.or_else(|| finder.surface_room(world, table));
            if let Some((tx, ty)) = room
                && world.move_cell((x, y), (tx, ty))
            {
                touched.push((x, y));
                touched.push((tx, ty));
                count += 1;
            }
        }
    }
    count
}

/// Finds room for the water pushed out of one body (see [`displace`]).
///
/// It remembers which lines (a column above or below the box, a row left or right of it) turned out to have no
/// room, so a box full of water with nowhere to put it (a sealed tank, or deeper than the reach) looks along each
/// line once per tick instead of once per water pixel: up to 220 pixels × 4 lines × the reach every tick, about
/// 1 ms per player at a reach of 512 (review V-0007, finding 7). WHY that's safe: the lines start outside the box,
/// and pushing water only ever fills air on them, so a line with no room can't gain any during the same push.
struct RoomFinder<'a> {
    body: &'a Body<'a>,
    width: i64,
    height: i64,
    /// The sky's ceiling, y (Spike 1 bridge K5: the sky is world, so water can be pushed up into it).
    top: i64,
    /// Lines with no room, per direction (up, down, left, right) and per column (up, down) or row (left, right).
    full: [[bool; PLAYER_H as usize]; 4],
    /// Fix run 10a: the ceiling has turned a room down during this push (a line it closed stays closed, so later
    /// pixels on that line never see the ceiling themselves; this remembers it for them).
    capped: bool,
    /// Fix run 10a: how far out (px) [`RoomFinder::surface_room`] looks next, left and right of the box. Columns
    /// nearer than this were full to the ceiling, and pushing only fills air, so they stay full for this push.
    spread: [i64; 2],
}

impl<'a> RoomFinder<'a> {
    fn new(world: &World, body: &'a Body<'a>) -> RoomFinder<'a> {
        RoomFinder {
            body,
            width: world.size().width_px(),
            height: world.size().height_px(),
            top: world.top_px(),
            full: [[false; PLAYER_H as usize]; 4],
            capped: false,
            spread: [1, 1],
        }
    }

    /// Is (x, y) inside another player's box?
    fn in_other_box(&self, x: i64, y: i64) -> bool {
        self.body.others.iter().any(|&(ox, oy)| {
            (x - ox).rem_euclid(self.width) < PLAYER_W && y >= oy && y < oy + PLAYER_H
        })
    }

    /// The nearest free (air) pixel outside the box for the water pixel at `at`: looking up and down its column
    /// from the box's edge, and left and right along its row from the box's sides, through water only, at most
    /// `reach` px past the box, never in the direction the box moved, never into another player's box. Ties go up
    /// first (water piles on top), then down, left, right. None = nowhere close enough.
    fn nearest_room(
        &mut self,
        world: &World,
        table: &MaterialTable,
        at: (i64, i64),
    ) -> Option<(i64, i64)> {
        let ((x0, y0), (x, y), moved) = (self.body.corner, at, self.body.moved);
        // (start, step, line) for each direction: the first pixel past the box's edge, which way to keep going,
        // and which column (up, down) or row (left, right) of the box this line belongs to.
        let directions = [
            ((x, y0 - 1), (0, -1), x - x0),       // up
            ((x, y0 + PLAYER_H), (0, 1), x - x0), // down
            ((x0 - 1, y), (-1, 0), y - y0),       // left
            ((x0 + PLAYER_W, y), (1, 0), y - y0), // right
        ];
        let mut best: Option<((i64, i64), i64)> = None;
        for (dir, ((sx, sy), (dx, dy), line)) in directions.into_iter().enumerate() {
            let ahead = (dx != 0 && dx == moved.0.signum()) || (dy != 0 && dy == moved.1.signum());
            if ahead || self.full[dir][line as usize] {
                continue; // never push water in front of the moving body; or already known to have no room
            }
            // Sideways, never as far as the world is wide: in a world narrower than the reach, the look would come
            // round the planet and find the box's own (dry) inside.
            let most = if dx != 0 {
                self.body.reach.min(self.width - PLAYER_W)
            } else {
                self.body.reach
            };
            // Fix run 2 (I-0135): flowing past a body moving sideways, the space behind it is as near as the pixel's
            // own spot (the box's width taken off the distance), so water closes in behind instead of going up.
            let behind = self.body.flows_past && dx != 0 && dx == -moved.0.signum();
            let discount = if behind { self.body.flows_past_px } else { 0 };
            // Distance from the water pixel to the first spot this way (less the discount behind a moving body).
            let first = (sx - x).abs() + (sy - y).abs() - discount;
            let mut no_room = true;
            for k in 0..most.max(0) {
                if best.is_some_and(|(_, d)| first + k >= d) {
                    no_room = false; // can't beat the nearest spot found so far: stop looking this way
                    break;
                }
                let (px, py) = (sx + dx * k, sy + dy * k);
                let in_piece = self.body.pieces.is_some_and(|m| m.contains(px, py));
                if py < self.top || py >= self.height || self.in_other_box(px, py) || in_piece {
                    break; // never past the sky's ceiling or the bottom of the world (the pixel would be lost); a
                    // player or a piece is a wall
                }
                let c = world.get_cell(px, py);
                if c == 0 {
                    let on_water = is_liquid(table, world.get_cell(px, py + 1));
                    if on_water && self.body.sea_ceiling.is_some_and(|ceiling| py < ceiling) {
                        // Fix run 10a: air on top of water above the sea's surface + the rise is no home (the pixel
                        // would stand there on the last one, a pillar); nor is anything further this way, which is
                        // only higher or the same row.
                        self.capped = true;
                        break;
                    }
                    best = Some(((px, py), first + k));
                    no_room = false;
                    break;
                }
                if !is_liquid(table, c) {
                    break; // a wall, the floor, sand: no room this way
                }
            }
            if no_room {
                self.full[dir][line as usize] = true;
            }
        }
        best.map(|(p, _)| p)
    }

    /// Fix run 10a (E-0051/E-0065): a home on the sea's surface beside the box, for a pixel with no nearer room once
    /// the ceiling has turned a room down during this push (None otherwise, or none found): the nearest
    /// column out from either side of the box (at most `reach` px; the side behind a body moving sideways first)
    /// whose water's top leaves an air spot at or under the ceiling. So the sea round the body rises a pixel at a
    /// time, as real water a body sinks into does, instead of a column standing on it.
    fn surface_room(&mut self, world: &World, table: &MaterialTable) -> Option<(i64, i64)> {
        let ceiling = self.body.sea_ceiling.filter(|_| self.capped)?;
        let (x0, _) = self.body.corner;
        let order = if self.body.moved.0 < 0 {
            [1, 0]
        } else {
            [0, 1]
        }; // 0 = left; moving left, right is behind
        let most = self.body.reach.min(self.width / 2);
        while self.spread.iter().any(|&d| d <= most) {
            for side in order {
                let d = self.spread[side];
                if d > most {
                    continue;
                }
                let x = if side == 0 {
                    x0 - d
                } else {
                    x0 + PLAYER_W - 1 + d
                };
                if let Some(y) = self.surface_spot(world, table, x, ceiling) {
                    return Some((x, y));
                }
                self.spread[side] += 1;
            }
        }
        None
    }

    /// The air spot on top of the water in column `x`, read down from row `ceiling` (at most `reach` px): None if
    /// the column is already full to the ceiling, or what's under the air isn't water (ground, a piece), or the way
    /// down is blocked by a piece or another player's box.
    fn surface_spot(
        &self,
        world: &World,
        table: &MaterialTable,
        x: i64,
        ceiling: i64,
    ) -> Option<i64> {
        let piece = |y: i64| self.body.pieces.is_some_and(|m| m.contains(x, y));
        let free = |y: i64| {
            y >= self.top
                && y < self.height - 1
                && world.get_cell(x, y) == 0
                && !piece(y)
                && !self.in_other_box(x, y)
        };
        if !free(ceiling) {
            return None;
        }
        let mut y = ceiling;
        while y < ceiling + self.body.reach && free(y + 1) {
            y += 1;
        }
        (is_liquid(table, world.get_cell(x, y + 1)) && !piece(y + 1)).then_some(y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_world::{Material, WorldSize};

    const WATER: u8 = Material::Water as u8;

    /// A 2×2-chunk world: air, a stone floor from row 100 down, and water from `top` to the floor between x 20..100.
    fn pool(top: i64) -> World {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 2,
                chunks_y: 2,
            },
            0,
            Material::Air,
        );
        for y in 100..128 {
            for x in 0..128 {
                w.set(x, y, Material::Stone);
            }
        }
        for y in top..100 {
            for x in 0..20 {
                w.set(x, y, Material::Stone);
            }
            for x in 100..128 {
                w.set(x, y, Material::Stone);
            }
            for x in 20..100 {
                w.set_cell(x, y, WATER);
            }
        }
        w
    }

    fn water_count(w: &World) -> usize {
        (0..128)
            .flat_map(|y| (0..128).map(move |x| (x, y)))
            .filter(|&(x, y)| w.get_cell(x, y) == WATER)
            .count()
    }

    fn water_in_box(w: &World, x0: i64, y0: i64) -> usize {
        (y0..y0 + PLAYER_H)
            .flat_map(|y| (x0..x0 + PLAYER_W).map(move |x| (x, y)))
            .filter(|&(x, y)| w.get_cell(x, y) == WATER)
            .count()
    }

    /// Push the water out of the box at (x0, y0) that moved by `moved`, with a 64 px reach and no other players.
    fn push(
        w: &mut World,
        table: &MaterialTable,
        (x0, y0): (i64, i64),
        moved: (i64, i64),
        touched: &mut Vec<(i64, i64)>,
    ) -> usize {
        let body = Body {
            corner: (x0, y0),
            moved,
            reach: 64,
            others: &[],
            pieces: None,
            flows_past: true,
            flows_past_px: PLAYER_W,
            sea_ceiling: None,
        };
        displace(w, table, &body, touched)
    }

    /// I-0135 (fix run 2): a box walking right into a pool 18 px deep (its head 4 px above the surface, as in the
    /// shallow-pool scenario). The column it has just entered holds water; the column it just left is dry. With
    /// `flows_past` the water goes behind it at the same height (the surface stays level); with the water-lite rule
    /// its top rows went up over the head (5 px up beats 10 px across), a hat that ran off in front of a running player.
    #[test]
    fn water_flows_past_a_box_walking_through_it() {
        let table = MaterialTable::builtin();
        for flows_past in [true, false] {
            let mut w = pool(82); // 18 px deep: rows 82..100
            let (x0, y0) = (50, 78); // box rows 78..100, columns 50..60; it just moved 1 px right
            dry_box(&mut w, x0 - 1, y0); // the space it was in (columns 49..59) was dry
            for y in 82..100 {
                w.set_cell(x0 + PLAYER_W - 1, y, WATER); // the column it walked into still holds the pool's water
            }
            let before = water_count(&w);
            let body = Body {
                corner: (x0, y0),
                moved: (1, 0),
                reach: 64,
                others: &[],
                pieces: None,
                flows_past,
                flows_past_px: PLAYER_W,
                sea_ceiling: None,
            };
            assert_eq!(displace(&mut w, &table, &body, &mut Vec::new()), 18);
            assert_eq!(water_count(&w), before, "nothing made or lost");
            let behind = (82..100)
                .filter(|&y| w.get_cell(x0 - 1, y) == WATER)
                .count();
            let over_head = (60..y0).filter(|&y| w.get_cell(x0 + 9, y) == WATER).count();
            if flows_past {
                assert_eq!(
                    (behind, over_head),
                    (18, 0),
                    "behind it, at the same height"
                );
            } else {
                assert!(over_head > 0, "the old rule put the top rows over the head");
            }
        }
    }

    /// V-0010 L5: a piece resting just over the pool (its pixels aren't in the world, so they look like air). Water
    /// pushed out of a box jumping in must go round the piece, never into it.
    #[test]
    fn pushed_water_never_lands_inside_a_piece() {
        let table = MaterialTable::builtin();
        let mut w = pool(80);
        let before = water_count(&w);
        let mut piece = PixelMask::new(w.size());
        for y in 70..80 {
            for x in 40..70 {
                piece.insert(x, y); // a 30 × 10 slab lying on the water over the box
            }
        }
        let (x0, y0) = (50, 78);
        let body = Body {
            corner: (x0, y0),
            moved: (0, 3),
            reach: 64,
            others: &[],
            pieces: Some(&piece),
            flows_past: true,
            flows_past_px: PLAYER_W,
            sea_ceiling: None,
        };
        displace(&mut w, &table, &body, &mut Vec::new());
        let inside = (70..80)
            .flat_map(|y| (40..70).map(move |x| (x, y)))
            .filter(|&(x, y)| w.get_cell(x, y) == WATER)
            .count();
        assert_eq!(inside, 0, "water inside the piece");
        assert_eq!(water_count(&w), before, "nothing made or lost");
    }

    #[test]
    fn a_box_jumping_into_a_pool_pushes_its_water_up_and_nothing_is_lost() {
        let table = MaterialTable::builtin();
        let mut w = pool(80); // 20 px deep
        let before = water_count(&w);
        let (x0, y0) = (50, 78); // box bottom at 100 (the floor): 20 of its 22 rows in water
        let mut touched = Vec::new();
        let moved = push(&mut w, &table, (x0, y0), (0, 3), &mut touched); // falling in
        assert_eq!(moved, 200, "every water pixel in the box (10 × 20)");
        assert_eq!(water_in_box(&w, x0, y0), 0, "the box is dry");
        assert_eq!(water_count(&w), before, "nothing made or lost");
        assert_eq!(touched.len(), 400, "both ends of every swap");
        // It went up its own columns, over the box (the simulation spreads it from there).
        assert_eq!(w.get_cell(55, y0 - 1), WATER);
    }

    #[test]
    fn deep_under_water_the_water_goes_round_the_box_instead() {
        let table = MaterialTable::builtin();
        let mut w = pool(0); // water from the very top of the world to the floor: no surface within reach
        // A box that has just swum up 3 px: the 3 rows under it are air, its top 3 rows are in water.
        let (x0, y0) = (50, 60);
        for y in y0..y0 + PLAYER_H {
            for x in x0..x0 + PLAYER_W {
                w.set_cell(x, y, if y < y0 + 3 { WATER } else { 0 });
            }
        }
        for y in y0 + PLAYER_H..y0 + PLAYER_H + 3 {
            for x in x0..x0 + PLAYER_W {
                w.set_cell(x, y, 0);
            }
        }
        let before = water_count(&w);
        let mut touched = Vec::new();
        assert_eq!(push(&mut w, &table, (x0, y0), (0, -3), &mut touched), 30);
        assert_eq!(water_count(&w), before);
        assert_eq!(water_in_box(&w, x0, y0), 0);
        let below = (y0 + PLAYER_H..y0 + PLAYER_H + 3)
            .flat_map(|y| (x0..x0 + PLAYER_W).map(move |x| (x, y)))
            .filter(|&(x, y)| w.get_cell(x, y) == WATER)
            .count();
        assert_eq!(below, 30, "into the space it just left");
    }

    #[test]
    fn water_with_nowhere_close_enough_stays() {
        let table = MaterialTable::builtin();
        let mut w = pool(0); // full to the top of the strip: no air anywhere near…
        lid(&mut w); // …once the sky above is closed (Spike 1 bridge K5: the sky is open air, so water can go up)
        let mut touched = Vec::new();
        assert_eq!(push(&mut w, &table, (50, 60), (0, 0), &mut touched), 0);
        assert!(touched.is_empty());
        assert_eq!(
            water_in_box(&w, 50, 60),
            220,
            "never pushed through the lid"
        );
    }

    /// A stone row just above y = 0, right round the planet (since the bridge the sky is world: open air unless
    /// something closes it).
    fn lid(w: &mut World) {
        for x in 0..w.size().width_px() {
            w.set(x, -1, Material::Stone);
        }
    }

    /// Spike 1 bridge K5: with the sky open (no lid), water in a box full to the top of the strip is pushed up into
    /// the sky's air (before the bridge the top of the world was a wall). Nothing is made or lost.
    #[test]
    fn water_full_to_the_top_of_the_strip_goes_up_into_the_sky() {
        let table = MaterialTable::builtin();
        let mut w = pool(0);
        let before = water_count(&w);
        let mut touched = Vec::new();
        assert!(push(&mut w, &table, (50, 60), (0, 0), &mut touched) > 0);
        let in_sky = (-64..0)
            .flat_map(|y| (0..128).map(move |x| (x, y)))
            .filter(|&(x, y)| w.get_cell(x, y) == WATER)
            .count();
        assert!(in_sky > 0, "some went up into the sky");
        assert_eq!(water_count(&w) + in_sky, before, "nothing made or lost");
    }

    #[test]
    fn depth_is_read_beside_the_box_when_the_water_is_pushed_out() {
        let table = MaterialTable::builtin();
        let mut w = pool(89); // 11 px deep
        let (x0, y0) = (50, 78);
        let inside = submerged(&w, &table, x0, y0, false);
        assert!((inside - 0.5).abs() < 1e-9, "11 of 22 rows: {inside}");
        let mut touched = Vec::new();
        push(&mut w, &table, (x0, y0), (0, 0), &mut touched);
        assert_eq!(
            submerged(&w, &table, x0, y0, false),
            0.0,
            "nothing left inside"
        );
        let around = submerged(&w, &table, x0, y0, true);
        assert!(
            around >= 0.5,
            "still about half under, read beside the box: {around}"
        );
        // A splash on your head while the water round you is lower: no deeper than before.
        w.set_cell(x0 + 3, y0 - 1, WATER);
        assert_eq!(submerged(&w, &table, x0, y0, true), around);
    }

    #[test]
    fn a_thin_stream_beside_you_is_not_being_in_water() {
        // V-0007 finding 5: a dry box standing beside a 1 px column of water (a thin waterfall, air beyond it)
        // counted as fully under water, so you could swim up a waterfall.
        let table = MaterialTable::builtin();
        let mut w = pool(100); // no water at all: the floor is at row 100
        let (x0, y0) = (50, 78);
        for y in 40..100 {
            w.set_cell(x0 - 1, y, WATER); // touching your side, from high above down to the floor
        }
        assert_eq!(submerged(&w, &table, x0, y0, true), 0.0);
        // Two pixels thick it's still a stream if air is beyond it (fix run 2, E-0007: a waterfall's stream down
        // your side); held in by a wall beyond it, it's a flooded channel, a body of water: then it counts.
        for y in 40..100 {
            w.set_cell(x0 - 2, y, WATER);
        }
        assert_eq!(submerged(&w, &table, x0, y0, true), 0.0);
        for y in 40..100 {
            w.set(x0 - 3, y, Material::Stone);
        }
        assert_eq!(submerged(&w, &table, x0, y0, true), 1.0);
    }

    #[test]
    fn a_one_pixel_slot_of_water_against_a_wall_counts_if_it_reaches_your_feet() {
        // Standing in a flooded channel just 1 px wider than you: that thin water is held in by the wall and goes
        // down to your feet, so you are in water (only the rows it covers).
        let table = MaterialTable::builtin();
        let mut w = pool(100);
        let (x0, y0) = (50, 78);
        for y in 40..100 {
            w.set(x0 - 2, y, Material::Stone);
        }
        for y in 89..100 {
            w.set_cell(x0 - 1, y, WATER); // the bottom 11 rows of the slot
        }
        let half = submerged(&w, &table, x0, y0, true);
        assert!((half - 0.5).abs() < 1e-9, "11 of 22 rows: {half}");
        w.set_cell(x0 - 1, 95, 0); // a gap: the water above it doesn't reach your feet
        let low = submerged(&w, &table, x0, y0, true);
        assert!(
            (low - 4.0 / 22.0).abs() < 1e-9,
            "only the 4 rows under the gap: {low}"
        );
    }

    #[test]
    fn a_drop_on_your_head_in_a_dry_shaft_is_not_being_in_water() {
        // V-0007 finding 5: in a dry shaft as narrow as you, one drop of water on your head counted as fully under.
        let table = MaterialTable::builtin();
        let mut w = pool(100);
        let (x0, y0) = (50, 78);
        for y in 40..100 {
            w.set(x0 - 1, y, Material::Stone);
            w.set(x0 + PLAYER_W, y, Material::Stone);
        }
        w.set_cell(x0 + 3, y0 - 1, WATER);
        assert_eq!(submerged(&w, &table, x0, y0, true), 0.0);
    }

    #[test]
    fn in_a_flooded_shaft_as_narrow_as_you_water_overhead_counts() {
        let table = MaterialTable::builtin();
        let mut w = pool(40);
        let (x0, y0) = (50, 60);
        for y in 40..100 {
            w.set(x0 - 1, y, Material::Stone);
            w.set(x0 + PLAYER_W, y, Material::Stone);
        }
        let mut touched = Vec::new();
        push(&mut w, &table, (x0, y0), (0, 0), &mut touched);
        assert_eq!(water_in_box(&w, x0, y0), 0, "pushed up the shaft");
        assert_eq!(submerged(&w, &table, x0, y0, true), 1.0);
    }

    #[test]
    fn a_rising_body_never_pushes_water_up_ahead_of_itself() {
        let table = MaterialTable::builtin();
        let mut w = pool(40); // surface at 40
        // A box swimming up, 11 px under the surface: it has just risen 2 px, so its top 2 rows are in water and the
        // 2 rows under it are air. Up to the surface (11 px) is nearer than down (22 px), but up is ahead.
        let (x0, y0) = (50, 51);
        for y in y0 + 2..y0 + PLAYER_H + 2 {
            for x in x0..x0 + PLAYER_W {
                w.set_cell(x, y, 0);
            }
        }
        let mut touched = Vec::new();
        assert_eq!(push(&mut w, &table, (x0, y0), (0, -2), &mut touched), 20);
        assert!(
            (20..100).all(|x| w.get_cell(x, 39) == 0),
            "nothing pushed up over the surface"
        );
        assert_eq!(water_in_box(&w, x0, y0), 0);
        let below = (y0 + PLAYER_H..y0 + PLAYER_H + 2)
            .flat_map(|y| (x0..x0 + PLAYER_W).map(move |x| (x, y)))
            .filter(|&(x, y)| w.get_cell(x, y) == WATER)
            .count();
        assert_eq!(below, 20, "it flowed round, into the space below");
    }

    /// Empty a box's pixels (as if that player had already pushed its water out).
    fn dry_box(w: &mut World, x0: i64, y0: i64) {
        for y in y0..y0 + PLAYER_H {
            for x in x0..x0 + PLAYER_W {
                w.set_cell(x, y, 0);
            }
        }
    }

    #[test]
    fn pushed_water_never_lands_inside_another_players_box() {
        // V-0007 finding 3: player B stands 2 px to the right of A, dry inside. For A's lower water, B's box was the
        // nearest "room" (3 px away, against 20 up to the surface), so B got it, pushed it back, and so on for ever.
        let table = MaterialTable::builtin();
        let (a, b) = ((50, 78), (62, 78));
        let setup = || {
            let mut w = pool(80);
            dry_box(&mut w, b.0, b.1);
            w
        };
        // Without telling A about B, A's water lands in B's box (the old bug)...
        let mut w = setup();
        push(&mut w, &table, a, (0, 0), &mut Vec::new());
        assert!(water_in_box(&w, b.0, b.1) > 0, "the test needs this setup");
        // ...with B counted as a wall, it goes up to the surface instead.
        let mut w = setup();
        let before = water_count(&w);
        let body = Body {
            corner: a,
            moved: (0, 0),
            reach: 64,
            others: &[b],
            pieces: None,
            flows_past: true,
            flows_past_px: PLAYER_W,
            sea_ceiling: None,
        };
        displace(&mut w, &table, &body, &mut Vec::new());
        assert_eq!(water_in_box(&w, b.0, b.1), 0, "B stays dry");
        assert_eq!(water_in_box(&w, a.0, a.1), 0, "A is dry too");
        assert_eq!(water_count(&w), before, "nothing made or lost");
    }

    #[test]
    fn in_a_world_narrower_than_the_reach_the_sideways_look_never_comes_round_into_the_box() {
        // V-0007 finding 7: a world 64 px wide, full of water, with a box that's dry except for 5 px of one row.
        // Looking left 64 px went right round the planet into the box's own dry right half.
        let table = MaterialTable::builtin();
        let size = WorldSize {
            chunks_x: 1,
            chunks_y: 2,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for y in 0..128 {
            for x in 0..64 {
                if y < 100 {
                    w.set_cell(x, y, WATER);
                } else {
                    w.set(x, y, Material::Stone); // the floor
                }
            }
        }
        let (x0, y0) = (20, 40);
        dry_box(&mut w, x0, y0);
        lid(&mut w); // the sky closed (Spike 1 bridge K5), so this stays a sideways test
        for x in x0..x0 + 5 {
            w.set_cell(x, 50, WATER);
        }
        let mut touched = Vec::new();
        assert_eq!(
            push(&mut w, &table, (x0, y0), (0, 0), &mut touched),
            0,
            "nowhere to go"
        );
        assert_eq!(water_in_box(&w, x0, y0), 5, "so it stays where it was");
    }

    /// Fix run 10a (E-0051/E-0065): a box 20 px under the surface of a pool 80 px wide sinks a pixel. Without a
    /// ceiling its water goes up its own columns through the water onto the surface right above it, each pixel on top
    /// of the last: a block standing 20 px above the pool (Hearty's pillars). With the ceiling `sea_ceiling` reads
    /// (the surface less 3 px) none of it is higher than 3 px above the surface; the rest spreads along the surface
    /// beside the box; nothing is made or lost and the box is dry.
    #[test]
    fn water_pushed_deep_under_the_sea_never_stands_above_it() {
        let table = MaterialTable::builtin();
        let highest = |w: &World| {
            (0..128)
                .flat_map(|y| (0..128).map(move |x| (x, y)))
                .filter(|&(x, y)| w.get_cell(x, y) == WATER)
                .map(|(_, y)| y)
                .min()
        };
        let mut w = pool(40);
        push(&mut w, &table, (55, 60), (0, 1), &mut Vec::new());
        assert!(
            highest(&w).is_some_and(|y| y < 30),
            "fail-first: without a ceiling the water stands above the pool: top row {:?}",
            highest(&w)
        );
        let mut w = pool(40);
        let before = water_count(&w);
        let ceiling = sea_ceiling(&w, &table, None, (55, 60), (3, 30));
        assert_eq!(ceiling, Some(37), "the pool's surface (row 40) less 3 px");
        let body = Body {
            corner: (55, 60),
            moved: (0, 1),
            reach: 64,
            others: &[],
            pieces: None,
            flows_past: true,
            flows_past_px: PLAYER_W,
            sea_ceiling: ceiling,
        };
        displace(&mut w, &table, &body, &mut Vec::new());
        assert_eq!(highest(&w), Some(37), "never above the surface + 3 px");
        assert_eq!(water_in_box(&w, 55, 60), 0, "the box is dry");
        assert_eq!(water_count(&w), before, "nothing made or lost");
        let beside = (20..55)
            .chain(65..100)
            .filter(|&x| w.get_cell(x, 39) == WATER);
        assert!(beside.count() > 20, "the surface beside the box rose");
        assert_eq!(
            sea_ceiling(&w, &table, None, (55, 60), (-1, 40)),
            None,
            "-1 = off: the old rule"
        );
        assert_eq!(
            sea_ceiling(&w, &table, None, (55, 60), (3, 70)),
            None,
            "water narrower than the reach on both sides (a pool): the old rule"
        );
        assert_eq!(
            sea_ceiling(&pool(40), &table, None, (25, 60), (3, 50)),
            Some(37),
            "a wall 50 px out on one side, open water on the other: the sea"
        );
    }
}
