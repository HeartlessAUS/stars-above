//! # A ship's shape: rows of letters → its pixel picture, seat and thruster (M5, plan G-0019)
//!
//! **What it's for.** A ship is drawn as text, one letter per 8 × 8 block, so its shape is easy to read and change
//! (a scenario can give its own `layout`). This file turns the letters into the ship's pixel picture (hull pixels),
//! the seat's spot, the thruster's spot and where the crate starts. Hearty's plan: "a few blocks: floor, two walls,
//! roof, an open hold inside, a seat, one thruster under the floor".
//!
//! ```text
//!   the built-in tiny ship (7 × 5 blocks, 56 × 40 px):     letters:
//!     HHHHHHH                                               H  hull block (64 metal pixels)
//!     H..H..H     cockpit (left) | hold (right)             T  the thruster: a hull block; it pushes up from the
//!     H..H..H                                                  middle of its bottom edge
//!     HS.HC.H     S = the seat, C = where the crate starts  S  the seat: an empty cell; the rider sits at its left
//!     HHHTHHH     T = the thruster, under the floor            side with their feet on its floor
//!                                                           C  where the crate starts: an empty cell
//!                                                           .  empty
//! ```
//!
//! WHY a wall between cockpit and hold: the rider isn't a physics body while riding (their box is out of the world),
//! so without it the crate would slide straight through where the rider is drawn.
//!
//! Spots are measured in the ship's own frame: px from the centre of its picture, y down (the frame the server turns
//! with the ship's angle, like every piece's pose).

use crate::piece::Bitmap;
use crate::player::{PLAYER_H, PLAYER_W};
use sa_world::{BLOCK_PX, Material};

/// The built-in ship, used when a scenario gives no `layout` (see the file header).
pub const TINY_SHIP: [&str; 5] = ["HHHHHHH", "H..H..H", "H..H..H", "HS.HC.H", "HHHTHHH"];

/// A ship's shape worked out from its letters.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// The hull's pixels (every H and T block filled with hull).
    pub bitmap: Bitmap,
    /// Where the rider's box centre is, in the ship's frame.
    pub seat: (f64, f64),
    /// Where the thruster pushes from (the middle of the T block's bottom edge), in the ship's frame.
    pub thruster: (f64, f64),
    /// The top-left pixel of the crate's cell in the picture (None: the layout has no C).
    pub crate_cell: Option<(i64, i64)>,
}

/// Read a layout (rows of letters, see the file header). An empty layout means [`TINY_SHIP`]. A layout needs exactly
/// one S and one T, and every row the same length; otherwise the error says what's wrong.
pub fn read_layout(rows: &[String]) -> Result<Shape, String> {
    let rows: Vec<&str> = if rows.is_empty() {
        TINY_SHIP.to_vec()
    } else {
        rows.iter().map(String::as_str).collect()
    };
    let w = rows[0].chars().count() as i64;
    if w == 0 || rows.iter().any(|r| r.chars().count() as i64 != w) {
        return Err("every row of a ship's layout must be the same length".into());
    }
    let h = rows.len() as i64;
    let mut bitmap = Bitmap::new(w * BLOCK_PX, h * BLOCK_PX);
    let (mut seat, mut thruster, mut crate_cell) = (Vec::new(), Vec::new(), None);
    for (by, row) in rows.iter().enumerate() {
        for (bx, letter) in row.chars().enumerate() {
            let (x0, y0) = (bx as i64 * BLOCK_PX, by as i64 * BLOCK_PX);
            match letter {
                'H' | 'T' => fill_block(&mut bitmap, x0, y0),
                'S' => seat.push((x0, y0)),
                'C' => crate_cell = Some((x0, y0)),
                '.' => {}
                other => return Err(format!("'{other}' isn't a ship layout letter (H T S C .)")),
            }
            if letter == 'T' {
                thruster.push((x0, y0));
            }
        }
    }
    let ([s], [t]) = (seat.as_slice(), thruster.as_slice()) else {
        return Err("a ship's layout needs exactly one seat (S) and one thruster (T)".into());
    };
    let centre = ((w * BLOCK_PX) as f64 / 2.0, (h * BLOCK_PX) as f64 / 2.0);
    // The rider's box: its left side 1 px inside the seat cell's left edge, its feet 1 px above the seat cell's floor.
    // WHY the 1 px gaps: a turned ship's footprint rounds to whole pixels, so a box flush against the hull would
    // touch it at some angles; the rider is never "inside" the hull.
    let seat_box = (
        s.0 as f64 + 1.0 + PLAYER_W as f64 / 2.0,
        (s.1 + BLOCK_PX) as f64 - 1.0 - PLAYER_H as f64 / 2.0,
    );
    let push = (t.0 as f64 + BLOCK_PX as f64 / 2.0, (t.1 + BLOCK_PX) as f64);
    Ok(Shape {
        bitmap,
        seat: (seat_box.0 - centre.0, seat_box.1 - centre.1),
        thruster: (push.0 - centre.0, push.1 - centre.1),
        crate_cell,
    })
}

/// Fill the 8 × 8 block with its top-left at (x0, y0) with hull.
fn fill_block(b: &mut Bitmap, x0: i64, y0: i64) {
    for y in y0..y0 + BLOCK_PX {
        for x in x0..x0 + BLOCK_PX {
            b.set(x, y, Material::Hull as u8);
        }
    }
}

/// The loose crate's picture: one block of crate planks.
pub fn crate_bitmap() -> Bitmap {
    let mut b = Bitmap::new(BLOCK_PX, BLOCK_PX);
    for y in 0..BLOCK_PX {
        for x in 0..BLOCK_PX {
            b.set(x, y, Material::Crate as u8);
        }
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tiny_ship_has_its_seat_thruster_and_crate_where_the_letters_say() {
        let s = read_layout(&[]).unwrap();
        assert_eq!((s.bitmap.w, s.bitmap.h), (56, 40));
        // Every H and T block is 64 hull pixels; the empty cells (cockpit, hold, S, C) have none.
        let hull = TINY_SHIP
            .iter()
            .flat_map(|r| r.chars())
            .filter(|c| "HT".contains(*c))
            .count();
        assert_eq!(s.bitmap.count(), hull * 64);
        assert_eq!(
            s.seat,
            (-14.0, 0.0),
            "box from x 9 to 19, feet 1 px above the floor at y 32"
        );
        assert_eq!(s.thruster, (0.0, 20.0), "the middle of the bottom edge");
        assert_eq!(s.crate_cell, Some((32, 24)));
    }

    #[test]
    fn a_bad_layout_says_what_is_wrong() {
        let rows = |r: &[&str]| r.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(
            read_layout(&rows(&["HH", "H"]))
                .unwrap_err()
                .contains("same length")
        );
        assert!(read_layout(&rows(&["HXH"])).unwrap_err().contains("'X'"));
        assert!(
            read_layout(&rows(&["H.H", "HHH"]))
                .unwrap_err()
                .contains("exactly one seat")
        );
        assert!(read_layout(&rows(&["S.", "TH"])).is_ok());
    }
}
