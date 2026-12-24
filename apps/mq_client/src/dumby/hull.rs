//! # dig_hull: where "dig the boat's hull below the waterline" should aim
//!
//! **What it's for.** The first model night (22-23 Dec) never sank a boat: it dug `dig_at 0 20` (straight under its
//! own feet: the quay or the deck, above the water) for 30 ticks and then reported "boat not sinking". A person who
//! wants to sink a boat aims at its side UNDER the water and keeps digging. `dig_hull` does exactly that for Dumby:
//! it finds the nearest hull pixel below the waterline that Dumby can reach, and the action (`action.rs`) holds dig
//! on it for `dev.dumby_dig_hull_ticks` (70 by default, a bit over a second).
//!
//! **What counts as a hull pixel to dig** (all of these):
//! - a solid pixel of a floating body (a ship, or a raft: anything the water holds up);
//! - its middle is at least [`BELOW_PX`] px under the waterline beside the body (so the hole lets water in);
//! - it touches the OUTSIDE: one of its four neighbours is off the picture, or empty and not inside a room (the sea);
//! - best of all, a room (a hold or the cabin) lies within [`ROOM_PX`] px of it in the picture, so the hole floods
//!   that room. A pixel with a room behind it always wins over one without; a raft has no rooms, so for a raft the
//!   nearest outside pixel under the water is taken.
//!
//! Among those, the one nearest the player's middle within reach ([`REACH_PX`]) is chosen. Nothing in reach: the
//! nearest one anywhere is handed back too, so the reply can say "walk closer: hull at dx … dy …".
//!
//! ```text
//!   deck ───────────────────────          ~ waterline ~~~~~~~~~~~~~~~~~~~~~~
//!   │ cabin │  hold   │         ◄── a hull pixel here (under water, room behind) is what dig_hull aims at
//!   └───────┴─────────┘
//! ```
//!
//! The target is kept in the BODY's own frame (px from the middle of its picture), so the aim follows the boat as it
//! bobs and tilts while the key is held. Engine-free (plain numbers in and out), so it's unit-tested below.

/// How far under the waterline (px) a pixel's middle must be to count.
pub const BELOW_PX: f64 = 4.0;
/// How near (px, in the picture) a room must be for a pixel to count as "a room behind it".
pub const ROOM_PX: i64 = 12;
/// How far (px) Dumby may aim: the game's reach (56 px) less 2 px, so a pixel right at the edge isn't missed.
pub const REACH_PX: f64 = sa_server::REACH_PX - 2.0;

/// One floating body, as the finder needs it.
pub struct Body<'a> {
    pub id: u32,
    /// The picture: `w` × `h` pixel bytes, row by row, 0 = empty.
    pub w: i64,
    pub h: i64,
    pub cells: &'a [u8],
    /// Which pixels of the picture are inside a room (same size), if the body has rooms.
    pub rooms: Option<&'a [bool]>,
    /// Where its middle is (world px) and its turn (radians, clockwise on screen).
    pub pose: (f64, f64, f64),
    /// The waterline beside it (world y, px, + = down).
    pub waterline: f64,
}

/// The pixel to dig.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub id: u32,
    /// In the body's own frame: px from the middle of its picture (y down).
    pub local: (f64, f64),
    /// From the player's middle, px (y down), when it was found.
    pub dx: f64,
    pub dy: f64,
    /// How far under the waterline its middle was (px).
    pub below: f64,
    /// A room lies just behind it (digging it should flood that room).
    pub room_behind: bool,
}

/// A point in a body's frame → world px (the game's own turn: `sa_server` ship `to_world`).
pub fn to_world(pose: (f64, f64, f64), (u, v): (f64, f64)) -> (f64, f64) {
    let (s, c) = pose.2.sin_cos();
    (pose.0 + u * c - v * s, pose.1 + u * s + v * c)
}

/// Find the hull pixel to dig. `Ok`: the best one within reach. `Err(Some)`: none in reach, but this is the nearest
/// (the reply tells Dumby where to walk). `Err(None)`: no floating body with a pixel under the water at all.
/// `wrap` turns a world dx into the short way round the planet.
pub fn find(
    centre: (f64, f64),
    bodies: &[Body],
    wrap: impl Fn(f64) -> f64,
) -> Result<Target, Option<Target>> {
    let mut best: Option<(bool, f64, Target)> = None; // (in reach, distance, target)
    for b in bodies {
        for t in candidates(b) {
            let (wx, wy) = to_world(b.pose, t.local);
            let (dx, dy) = (wrap(wx - centre.0), wy - centre.1);
            let d = dx.hypot(dy);
            let t = Target { dx, dy, ..t };
            let reach = d <= REACH_PX;
            // In reach beats out of reach; then a room behind beats none; then nearer beats further.
            let key = (reach, reach && t.room_behind, -d);
            let better = best
                .as_ref()
                .is_none_or(|(r, bd, bt)| key > (*r, *r && bt.room_behind, -*bd));
            if better {
                best = Some((reach, d, t));
            }
        }
    }
    match best {
        Some((true, _, t)) => Ok(t),
        Some((false, _, t)) => Err(Some(t)),
        None => Err(None),
    }
}

/// Every pixel of one body that counts (see the file's header), in its own frame.
fn candidates(b: &Body) -> Vec<Target> {
    let (w, h) = (b.w, b.h);
    if w <= 0 || h <= 0 || b.cells.len() != (w * h) as usize {
        return Vec::new();
    }
    let rooms = b.rooms.filter(|r| r.len() == b.cells.len());
    let solid = |x: i64, y: i64| {
        (0..w).contains(&x) && (0..h).contains(&y) && b.cells[(y * w + x) as usize] != 0
    };
    let room = |x: i64, y: i64| {
        (0..w).contains(&x) && (0..h).contains(&y) && rooms.is_some_and(|r| r[(y * w + x) as usize])
    };
    let outside = |x: i64, y: i64| !solid(x, y) && !room(x, y);
    let mut out = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if !solid(x, y) {
                continue;
            }
            let local = (
                x as f64 + 0.5 - w as f64 / 2.0,
                y as f64 + 0.5 - h as f64 / 2.0,
            );
            let below = to_world(b.pose, local).1 - b.waterline;
            if below < BELOW_PX {
                continue;
            }
            if ![(1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .any(|(ox, oy)| outside(x + ox, y + oy))
            {
                continue;
            }
            let room_behind = rooms.is_some()
                && (-ROOM_PX..=ROOM_PX)
                    .any(|oy| (-ROOM_PX..=ROOM_PX).any(|ox| room(x + ox, y + oy)));
            out.push(Target {
                id: b.id,
                local,
                dx: 0.0,
                dy: 0.0,
                below,
                room_behind,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A little boat: 40 × 20 px, walls 2 px thick, one hold inside (x 2..38, y 2..18) open at the top (a deck gap is
    /// not needed: the room mask says where the room is). Its middle at (100, 100), level, so the picture spans
    /// x 80..120, y 90..110.
    fn boat() -> (Vec<u8>, Vec<bool>) {
        let (w, h) = (40, 20);
        let mut cells = vec![1u8; w * h];
        let mut rooms = vec![false; w * h];
        for y in 2..18 {
            for x in 2..38 {
                cells[y * w + x] = 0;
                rooms[y * w + x] = true;
            }
        }
        (cells, rooms)
    }

    fn body<'a>(cells: &'a [u8], rooms: Option<&'a [bool]>, waterline: f64) -> Body<'a> {
        Body {
            id: 1,
            w: 40,
            h: 20,
            cells,
            rooms,
            pose: (100.0, 100.0, 0.0),
            waterline,
        }
    }

    #[test]
    fn it_aims_at_the_hull_under_the_water_with_a_room_behind() {
        let (cells, rooms) = boat();
        let b = body(&cells, Some(&rooms), 100.0); // the water reaches the boat's middle
        // The player stands on the quay just left of the boat, level with its deck.
        let t = find((70.0, 85.0), &[b], |d| d).expect("in reach");
        let (wx, wy) = to_world((100.0, 100.0, 0.0), t.local);
        assert!(wy >= 100.0 + BELOW_PX, "under the waterline: y {wy}");
        assert!(
            wx < 82.0,
            "the boat's left wall (the side facing the player): x {wx}"
        );
        assert!(t.room_behind);
        assert_eq!((t.dx, t.dy), (wx - 70.0, wy - 85.0));
    }

    #[test]
    fn nothing_above_the_waterline_counts() {
        let (cells, rooms) = boat();
        let b = body(&cells, Some(&rooms), 200.0); // the water is far below the boat (it's on land)
        assert_eq!(find((70.0, 85.0), &[b], |d| d), Err(None));
    }

    #[test]
    fn out_of_reach_says_where_the_nearest_is() {
        let (cells, rooms) = boat();
        let b = body(&cells, Some(&rooms), 100.0);
        let far = find((-200.0, 85.0), &[b], |d| d).expect_err("out of reach");
        let t = far.expect("the nearest is named");
        assert!(t.dx > 200.0);
    }

    #[test]
    fn a_raft_without_rooms_still_gets_its_underside() {
        let cells = vec![1u8; 40 * 8];
        let raft = Body {
            id: 7,
            w: 40,
            h: 8,
            cells: &cells,
            rooms: None,
            pose: (100.0, 100.0, 0.0),
            waterline: 98.0,
        };
        let t = find((100.0, 70.0), &[raft], |d| d).expect("in reach");
        assert_eq!(t.id, 7);
        assert!(!t.room_behind);
        assert!(t.below >= BELOW_PX);
    }

    #[test]
    fn a_tilted_boat_is_aimed_in_its_own_frame() {
        let (cells, rooms) = boat();
        let mut b = body(&cells, Some(&rooms), 100.0);
        b.pose.2 = 0.2; // tilted about 11°
        let t = find((70.0, 85.0), &[b], |d| d).expect("in reach");
        let (_, wy) = to_world((100.0, 100.0, 0.2), t.local);
        assert!(wy - 100.0 >= BELOW_PX);
        assert!(t.dx.hypot(t.dy) <= REACH_PX);
    }
}
