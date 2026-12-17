//! The player's body in sand (M3b plan, G-0013): what the sand round the player's box looks like, and the few
//! ways a player moves sand pixels. `player.rs` decides WHEN to use them; this file only knows pixels.
//!
//! - **Powder** here means loose powder: sand, gravel and crumbs (anything the material table says falls like
//!   sand). Fixed sand, dirt and rock are **firm**: your body can't push them.
//! - **Depth** ([`depth_up`]): how many rows of powder sit in one pixel column, counted from the feet row up. The
//!   column just outside the box on the side you're moving towards is what slows or stops you.
//! - **The surface round you** ([`surround_depth`]): the same depth, measured a little way out (past your own
//!   footprint heaps). Sinking stops when your feet are deep enough below it.
//! - **Every move swaps two pixel bytes** (powder with air or water), so the player never creates or destroys a
//!   single pixel of sand; the conservation checks in the scripts depend on that. Each swapped position is noted
//!   in `touched`, so the server can wake the sand simulation there and send the changed chunks.

use crate::player::{PLAYER_H, PLAYER_W};
use sa_sim::PixelMask;
use sa_world::{Behaviour, Material, MaterialTable, World};

/// How far up (px) a pushed-aside pixel may be lifted to find a free spot on top of the sand beside you.
const LIFT_LIMIT: i64 = 64;
/// How many columns out from the box a pushed-aside pixel may land (it picks the lowest spot, so footprint heaps
/// spread a little instead of standing as a thin tower).
const SPREAD_COLUMNS: i64 = 3;

/// Is this pixel byte loose powder (sand, gravel, crumbs): something your body can push?
pub(crate) fn is_powder(table: &MaterialTable, cell: u8) -> bool {
    table.kind(cell) == Behaviour::Powder
}

/// Is this pixel byte firm: solid, and not loose powder (rock, dirt, fixed sand)?
pub(crate) fn is_firm(table: &MaterialTable, cell: u8) -> bool {
    Material::from_u8(cell).is_solid() && !is_powder(table, cell)
}

/// Can a pushed pixel go here? Air or water (water simply swaps into the spot the sand left).
fn is_open(cell: u8) -> bool {
    !Material::from_u8(cell).is_solid()
}

/// How the sand sits round a player's box: rows of powder against each side (from the feet up) and rows of sand
/// over the head.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Burial {
    /// Depth of the sand against the left / right side of the box (px, from the feet up).
    pub left: i64,
    pub right: i64,
    /// Rows of sand directly over the head (px; counted up to 64).
    pub above: i64,
}

impl Burial {
    /// The shallower of the two sides: how deep you're held on BOTH sides (a pile on one side doesn't hold you).
    pub fn held(&self) -> i64 {
        self.left.min(self.right)
    }

    /// The depth on the side you're moving towards (−1 left, +1 right).
    pub fn ahead(&self, dir: f64) -> i64 {
        if dir < 0.0 { self.left } else { self.right }
    }
}

/// Measure the sand round the box whose top-left pixel is (x0, y0).
pub(crate) fn burial(world: &World, table: &MaterialTable, x0: i64, y0: i64) -> Burial {
    let feet = y0 + PLAYER_H - 1;
    Burial {
        left: depth_up(world, table, x0 - 1, feet, PLAYER_H),
        right: depth_up(world, table, x0 + PLAYER_W, feet, PLAYER_H),
        above: sand_above(world, table, x0, y0, 64),
    }
}

/// Rows of powder in column `x`, counted from row `feet` upward while they're powder (at most `max`).
pub(crate) fn depth_up(world: &World, table: &MaterialTable, x: i64, feet: i64, max: i64) -> i64 {
    (0..max)
        .take_while(|r| is_powder(table, world.get_cell(x, feet - r)))
        .count() as i64
}

/// How far beyond the box (px) [`surround_depth`] looks for the "real" sand surface: past your own footprint heaps,
/// and past the little slopes they slump into once the sand simulation has had a go at them (at 3 columns out, the
/// slumped heaps already counted and the feet stopped a pixel early; found by the sand-feet-sink script).
const SURROUND_PX: i64 = 12;

/// How far below the sand surface round you your feet are (px): the sand depth, from the feet row up, in the
/// columns [`SURROUND_PX`] out on each side, the shallower of the two. Measuring past the heaps means your own
/// footprint doesn't count as "deeper sand".
pub(crate) fn surround_depth(world: &World, table: &MaterialTable, x0: i64, y0: i64) -> i64 {
    let feet = y0 + PLAYER_H - 1;
    let left = depth_up(world, table, x0 - SURROUND_PX, feet, PLAYER_H);
    let right = depth_up(
        world,
        table,
        x0 + PLAYER_W - 1 + SURROUND_PX,
        feet,
        PLAYER_H,
    );
    left.min(right)
}

/// Rows of sand over the head of the box at (x0, y0): counting up from the row just above it, while the row holds
/// some powder and nothing firm (at most `max`).
pub(crate) fn sand_above(world: &World, table: &MaterialTable, x0: i64, y0: i64, max: i64) -> i64 {
    (1..=max)
        .take_while(|r| {
            let row = (x0..x0 + PLAYER_W).map(|x| world.get_cell(x, y0 - r));
            let cells: Vec<u8> = row.collect();
            cells.iter().any(|&c| is_powder(table, c)) && !cells.iter().any(|&c| is_firm(table, c))
        })
        .count() as i64
}

/// Swap the pixels at `a` and `b`, and note both positions.
pub(crate) fn swap(world: &mut World, a: (i64, i64), b: (i64, i64), touched: &mut Vec<(i64, i64)>) {
    let (ca, cb) = (world.get_cell(a.0, a.1), world.get_cell(b.0, b.1));
    world.set_cell(a.0, a.1, cb);
    world.set_cell(b.0, b.1, ca);
    touched.push(a);
    touched.push(b);
}

/// Push the powder pixel at `from` aside, out of the box's way, onto the top of the sand beside the box: into one
/// of the first [`SPREAD_COLUMNS`] columns outside the box on `side` (−1 left, +1 right; `edge` is the first column
/// outside), at the lowest free spot at or above `from`'s row; on a tie, the column nearest the box. The lowest spot
/// wins, so heaps spread out. None = no room on this side (rock in the way, or a tower taller than 64 px).
fn best_spot(
    world: &World,
    table: &MaterialTable,
    pieces: Option<&PixelMask>,
    from: (i64, i64),
    edge: i64,
    side: i64,
) -> Option<(i64, i64)> {
    (0..SPREAD_COLUMNS)
        .filter_map(|k| {
            let x = edge + side * k;
            free_spot_above(world, table, pieces, x, from.1).map(|y| (x, y))
        })
        .max_by_key(|&(x, y)| (y, -(x - edge).abs())) // lowest; on a tie, nearest the box
}

/// The lowest open pixel in column `x` at or above row `y`, climbing only through powder (rock blocks it). A piece's
/// pixel blocks it too (review V-0010, L5): a piece's pixels aren't in the world, so they looked open, and pushed
/// sand landed inside a resting piece.
fn free_spot_above(
    world: &World,
    table: &MaterialTable,
    pieces: Option<&PixelMask>,
    x: i64,
    y: i64,
) -> Option<i64> {
    for r in 0..LIFT_LIMIT {
        if pieces.is_some_and(|m| m.contains(x, y - r)) {
            return None; // a piece: no room here, and no way up through it
        }
        let c = world.get_cell(x, y - r);
        if is_open(c) {
            return Some(y - r);
        }
        if !is_powder(table, c) {
            return None; // rock (or fixed sand): no way up through it
        }
    }
    None
}

/// Push the whole row of pixels just under the box at (x0, y0) aside, so the box can sink one pixel. Each pixel
/// goes to whichever side has the lower free spot (on a tie, the side of the box it's under), so on a slope the
/// sand goes downhill instead of building a wall on the uphill side; on flat sand the two heaps stay even. Only if
/// that row holds powder and nothing firm. Never into a piece (`pieces`). Returns true if the row is now open (the
/// caller then moves the box down).
pub(crate) fn clear_row_below(
    world: &mut World,
    table: &MaterialTable,
    pieces: Option<&PixelMask>,
    x0: i64,
    y0: i64,
    touched: &mut Vec<(i64, i64)>,
) -> bool {
    let row = y0 + PLAYER_H;
    let cells: Vec<u8> = (x0..x0 + PLAYER_W)
        .map(|x| world.get_cell(x, row))
        .collect();
    if cells.iter().any(|&c| is_firm(table, c)) || !cells.iter().any(|&c| is_powder(table, c)) {
        return false;
    }
    let (left_edge, right_edge) = (x0 - 1, x0 + PLAYER_W);
    for (i, &c) in cells.iter().enumerate() {
        if !is_powder(table, c) {
            continue;
        }
        let from = (x0 + i as i64, row);
        let left = best_spot(world, table, pieces, from, left_edge, -1);
        let right = best_spot(world, table, pieces, from, right_edge, 1);
        let prefer_left = i < (PLAYER_W / 2) as usize;
        let to = match (left, right) {
            (Some(l), Some(r)) if l.1 > r.1 || (l.1 == r.1 && prefer_left) => Some(l),
            (Some(_), Some(r)) => Some(r),
            (l, r) => l.or(r),
        };
        match to {
            Some(to) => swap(world, from, to, touched),
            None => return false, // walled in: the box stays where it is (what was pushed already stays pushed)
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::flat_world;

    const SAND: u8 = Material::Sand as u8;

    fn sand_count(w: &World) -> usize {
        (0..260)
            .flat_map(|y| (0..300).map(move |x| (x, y)))
            .filter(|&(x, y)| w.get_cell(x, y) == SAND)
            .count()
    }

    #[test]
    fn depth_counts_powder_from_the_feet_up() {
        let mut w = flat_world();
        let table = MaterialTable::builtin();
        for y in 190..200 {
            w.set_cell(150, y, SAND); // 10 rows of sand on the ground at x 150
        }
        assert_eq!(depth_up(&w, &table, 150, 199, 22), 10);
        assert_eq!(depth_up(&w, &table, 150, 199, 4), 4, "capped");
        assert_eq!(depth_up(&w, &table, 151, 199, 22), 0);
        w.set_cell(150, 195, Material::Sand as u8 | sa_world::FIXED);
        assert_eq!(depth_up(&w, &table, 150, 199, 22), 4, "fixed sand is firm");
    }

    #[test]
    fn clearing_the_row_below_pushes_sand_aside_and_never_loses_any() {
        let mut w = flat_world();
        let table = MaterialTable::builtin();
        for y in 180..200 {
            for x in 80..140 {
                w.set_cell(x, y, SAND); // a sand bed, surface at row 180
            }
        }
        let before = sand_count(&w);
        let mut touched = Vec::new();
        // A box standing on the bed at x 100: its feet row is 179, so the row below is 180.
        assert!(clear_row_below(
            &mut w,
            &table,
            None,
            100,
            180 - PLAYER_H,
            &mut touched
        ));
        assert!(
            (100..110).all(|x| w.get_cell(x, 180) == 0),
            "the row under the feet is open"
        );
        assert_eq!(sand_count(&w), before, "sand is conserved");
        let heaped = |x0: i64, x1: i64| (x0..x1).filter(|&x| w.get_cell(x, 179) == SAND).count();
        assert!(
            heaped(97, 100) > 0 && heaped(110, 113) > 0,
            "small heaps either side"
        );
        assert_eq!(touched.len(), 20, "10 pixels moved, two positions each");
    }

    /// V-0010 L5: pieces resting on the sand either side of the box. The sand pushed from under the feet must never
    /// land inside them (their pixels aren't in the world, so they look like air); walled in, the box stays put.
    #[test]
    fn sand_pushed_from_under_the_feet_never_lands_inside_a_piece() {
        let mut w = flat_world();
        let table = MaterialTable::builtin();
        for y in 180..200 {
            for x in 80..140 {
                w.set_cell(x, y, SAND);
            }
        }
        let mut pieces = PixelMask::new(w.size());
        for y in 150..180 {
            for x in (85..100).chain(110..125) {
                pieces.insert(x, y); // two crates standing on the bed, touching the box's sides
            }
        }
        let mut touched = Vec::new();
        clear_row_below(
            &mut w,
            &table,
            Some(&pieces),
            100,
            180 - PLAYER_H,
            &mut touched,
        );
        let inside = (150..180)
            .flat_map(|y| (85..100).chain(110..125).map(move |x| (x, y)))
            .filter(|&(x, y)| w.get_cell(x, y) == SAND)
            .count();
        assert_eq!(inside, 0, "sand inside the crates");
    }

    #[test]
    fn a_row_with_rock_in_it_is_not_cleared() {
        let mut w = flat_world(); // dirt from row 200
        let table = MaterialTable::builtin();
        let mut touched = Vec::new();
        assert!(!clear_row_below(
            &mut w,
            &table,
            None,
            100,
            200 - PLAYER_H,
            &mut touched
        ));
        assert!(touched.is_empty());
    }
}
