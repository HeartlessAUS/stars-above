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
//!   Spike 1 M3 (C0, plan G-0024; boats):                    W  planks: a block of the `crate` material (0.7: floats)
//!                                                           K  keel: a block of stone (2.6: ballast low down)
//!                                                           D  a door: an empty cell that counts as a WALL when a
//!                                                              ship's rooms are found, and is open to players and
//!                                                              water (`sa_sim` `rooms.rs`)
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

/// Spike 1 M3 run 5a (E1, plan G-0024): the harbour boat, 17 × 9 blocks (136 × 72 px). A scenario names it with
/// `layout: ["BOAT"]`. Planks (W, 0.7) on a full-width stone ballast keel (K, 2.6): 30 planks + 17 stone = 65.2 kg
/// against up to 105 blocks of water, so sealed it floats with its deck's top about 9 px above calm water. Its
/// bulkhead's BOTTOM cell is a doorway, so water in either hold finds its way into the other (measured: with the
/// doorway at the top, a flooded bow stuck 97% under with the stern hold dry and never sank), and water reaching the
/// cabin's doorways runs in: one hole below the waterline sinks it, bow first. WHY the keel runs the full width
/// (stone corners): with planks corners the half-flooded boat kept just enough lift to hang at the surface.
/// No seat and no thruster: it can't be boarded or driven.
///
/// ```text
///   ......WWWWW......    cabin roof
///   ......D...D......    cabin: 3 × 3 blocks, a doorway each side (3 blocks tall: the player is 22 px)
///   ......D...D......
///   ......D...D......
///   WWWWWWWWWWWWWWWWW    deck
///   W.......W.......W    bow hold | bulkhead | stern hold
///   W.......W.......W
///   W.......D.......W    the bulkhead's bottom cell: a doorway between the holds
///   KKKKKKKKKKKKKKKKK    stone ballast keel
/// ```
pub const BOAT: [&str; 9] = [
    "......WWWWW......",
    "......D...D......",
    "......D...D......",
    "......D...D......",
    "WWWWWWWWWWWWWWWWW",
    "W.......W.......W",
    "W.......W.......W",
    "W.......D.......W",
    "KKKKKKKKKKKKKKKKK",
];

/// Spike 1 M3 run 5a (E1): the harbour's sealed boat (`layout: ["BOAT_SEALED"]`): [`BOAT`] with walls instead of
/// doorways and a solid bulkhead, so no water can ever get in (the `sealed-stays-dry` script).
pub const BOAT_SEALED: [&str; 9] = [
    "......WWWWW......",
    "......W...W......",
    "......W...W......",
    "......W...W......",
    "WWWWWWWWWWWWWWWWW",
    "W.......W.......W",
    "W.......W.......W",
    "W.......W.......W",
    "KKKKKKKKKKKKKKKKK",
];

/// The built-in layouts a scenario can name with a one-row layout holding just the name (run 5a; plan G-0045 slice 2
/// adds the loose bodies `RAFT`, `RAFT_KEEL`, `HALF_BOAT_L` and `HALF_BOAT_R`).
fn built_in(rows: &[String]) -> Option<&'static [&'static str]> {
    match rows {
        [name] if name == "BOAT" => Some(&BOAT),
        [name] if name == "BOAT_SEALED" => Some(&BOAT_SEALED),
        [name] if name == "TINY_SHIP" => Some(&TINY_SHIP),
        [name] if name == "RAFT" => Some(&RAFT),
        [name] if name == "RAFT_KEEL" => Some(&RAFT_KEEL),
        [name] if name == "HALF_BOAT_L" => Some(&HALF_BOAT_L),
        [name] if name == "HALF_BOAT_R" => Some(&HALF_BOAT_R),
        _ => None,
    }
}

/// Plan G-0045 slice 2 (`raft-lab`): a hollow planks raft, 12 × 4 blocks (96 × 32 px), made as a LOOSE body (no seat:
/// not a ship), so it gets its rooms by its shape: two rooms either side of a bulkhead. 32 planks blocks = 22.4 kg
/// against 48 blocks its outline can push aside: sealed it floats about 47% under (15 of its 32 px). Holed on one
/// side, that room floods and it lists toward the hole; the other room keeps it afloat.
///
/// ```text
///   WWWWWWWWWWWW
///   W....WW....W    two rooms: 4 × 2 blocks each (512 px)
///   W....WW....W
///   WWWWWWWWWWWW
/// ```
pub const RAFT: [&str; 4] = [
    "WWWWWWWWWWWW",
    "W....WW....W",
    "W....WW....W",
    "WWWWWWWWWWWW",
];

/// Plan G-0045 slice 2: a one-room raft with 8 stone blocks (2.6) in the middle of its bottom row. 20 planks (14 kg)
/// and 8 stone (20.8 kg) make 34.8 kg: sealed it floats 72.5% under (48 blocks of outline); with a hole its hull alone
/// pushes aside only 28 blocks, less than its weight, so it floods and sinks. (Numbers from `data/materials.ron`, one
/// block at density 1 = 1 kg, as BOAT's.)
pub const RAFT_KEEL: [&str; 4] = [
    "WWWWWWWWWWWW",
    "W..........W",
    "W..........W",
    "WWKKKKKKKKWW",
];

/// Plan G-0045 slice 2 (`boat-halves-keep-rooms`): one half of [`BOAT`]'s hull below the deck, cut at its bulkhead,
/// with no cabin, seat or thruster: a broken-boat half as a loose body (the plan's "two half-boat bodies made by a
/// scenario"). 15 planks + 9 stone = 33.9 kg against 45 blocks of outline: it floats 75% under; holed, its hull pushes
/// aside only 24 blocks, so it floods and sinks.
pub const HALF_BOAT_L: [&str; 5] = [
    "WWWWWWWWW",
    "W.......W",
    "W.......W",
    "W.......W",
    "KKKKKKKKK",
];

/// The other half of [`BOAT`] (see [`HALF_BOAT_L`]; cut at the same bulkhead, so it is the same shape).
pub const HALF_BOAT_R: [&str; 5] = HALF_BOAT_L;

/// A ship's shape worked out from its letters.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// The hull's pixels (every H and T block filled with hull).
    pub bitmap: Bitmap,
    /// Where the rider's box centre is, in the ship's frame (the picture's centre, (0, 0), when it has no seat).
    pub seat: (f64, f64),
    /// Where the thruster pushes from (the middle of the T block's bottom edge), in the ship's frame (the picture's
    /// centre when it has none).
    pub thruster: (f64, f64),
    /// The top-left pixel of the crate's cell in the picture (None: the layout has no C).
    pub crate_cell: Option<(i64, i64)>,
    /// Spike 1 M3 (C0): the top-left pixel of every door cell (`D`) in the picture, in reading order.
    pub doors: Vec<(i64, i64)>,
    /// Run 5a (E1): does the layout have a seat (S) and a thruster (T)? A boat has neither: it can't be boarded or
    /// driven.
    pub has_seat: bool,
    pub has_thruster: bool,
}

/// Read a layout (rows of letters, see the file header). An empty layout means [`TINY_SHIP`]; a one-row layout
/// holding just a built-in's name (`"BOAT"`, `"BOAT_SEALED"`, `"TINY_SHIP"`) means that one. A layout may have at most
/// one S, one T and one C (run 5a: S and T are optional, GP-06: two of any is an error), and every row the same
/// length; otherwise the error says what's wrong.
pub fn read_layout(rows: &[String]) -> Result<Shape, String> {
    let rows: Vec<&str> = if rows.is_empty() {
        TINY_SHIP.to_vec()
    } else if let Some(named) = built_in(rows) {
        named.to_vec()
    } else {
        rows.iter().map(String::as_str).collect()
    };
    let w = rows[0].chars().count() as i64;
    if w == 0 || rows.iter().any(|r| r.chars().count() as i64 != w) {
        return Err("every row of a ship's layout must be the same length".into());
    }
    let h = rows.len() as i64;
    let mut bitmap = Bitmap::new(w * BLOCK_PX, h * BLOCK_PX);
    let (mut seat, mut thruster, mut crates, mut doors) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (by, row) in rows.iter().enumerate() {
        for (bx, letter) in row.chars().enumerate() {
            let (x0, y0) = (bx as i64 * BLOCK_PX, by as i64 * BLOCK_PX);
            match letter {
                'H' | 'T' => fill_block(&mut bitmap, x0, y0, Material::Hull),
                'W' => fill_block(&mut bitmap, x0, y0, Material::Crate), // Spike 1 M3: planks
                'K' => fill_block(&mut bitmap, x0, y0, Material::Stone), // Spike 1 M3: a stone keel
                'D' => doors.push((x0, y0)),                             // Spike 1 M3: a door
                'S' => seat.push((x0, y0)),
                'C' => crates.push((x0, y0)),
                '.' => {}
                other => {
                    return Err(format!(
                        "'{other}' isn't a ship layout letter (H T S C W K D .)"
                    ));
                }
            }
            if letter == 'T' {
                thruster.push((x0, y0));
            }
        }
    }
    if seat.len() > 1 || thruster.len() > 1 {
        // Run 5a (E1, GP-06): one seat and one thruster at most (a boat has neither); a second was an error before
        // too ("exactly one").
        return Err("a ship's layout can have at most one seat (S) and one thruster (T)".into());
    }
    if crates.len() > 1 {
        // Outside review GP-06: the ship keeps ONE crate; a second C was silently ignored before.
        return Err("a ship's layout can have at most one crate (C)".into());
    }
    let crate_cell = crates.first().copied();
    let centre = ((w * BLOCK_PX) as f64 / 2.0, (h * BLOCK_PX) as f64 / 2.0);
    // The rider's box: its left side 1 px inside the seat cell's left edge, its feet 1 px above the seat cell's floor.
    // WHY the 1 px gaps: a turned ship's footprint rounds to whole pixels, so a box flush against the hull would
    // touch it at some angles; the rider is never "inside" the hull. No seat: the picture's centre (never a real
    // seat's spot: a seat box's middle is 6 px into its block across, the centre's x a multiple of 4).
    let seat_box = seat.first().map_or(centre, |s| {
        (
            s.0 as f64 + 1.0 + PLAYER_W as f64 / 2.0,
            (s.1 + BLOCK_PX) as f64 - 1.0 - PLAYER_H as f64 / 2.0,
        )
    });
    let push = (thruster.first()).map_or(centre, |t| {
        (t.0 as f64 + BLOCK_PX as f64 / 2.0, (t.1 + BLOCK_PX) as f64)
    });
    Ok(Shape {
        bitmap,
        seat: (seat_box.0 - centre.0, seat_box.1 - centre.1),
        thruster: (push.0 - centre.0, push.1 - centre.1),
        crate_cell,
        doors,
        has_seat: !seat.is_empty(),
        has_thruster: !thruster.is_empty(),
    })
}

/// Fill the 8 × 8 block with its top-left at (x0, y0) with material `m` (hull; Spike 1 M3: planks or stone too).
fn fill_block(b: &mut Bitmap, x0: i64, y0: i64, m: Material) {
    for y in y0..y0 + BLOCK_PX {
        for x in x0..x0 + BLOCK_PX {
            b.set(x, y, m as u8);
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
            read_layout(&rows(&["S.S", "HTH"]))
                .unwrap_err()
                .contains("at most one seat"),
            "run 5a (E1): two seats are an error"
        );
        assert!(
            read_layout(&rows(&["S.H", "TTH"]))
                .unwrap_err()
                .contains("one thruster"),
            "run 5a (E1): two thrusters are an error"
        );
        assert!(read_layout(&rows(&["S.", "TH"])).is_ok());
        assert!(
            read_layout(&rows(&["SCC", "THH"]))
                .unwrap_err()
                .contains("at most one crate"),
            "GP-06: a second C is an error, not ignored"
        );
    }

    /// Spike 1 M3 (C0): planks (W) and keel (K) blocks are their materials; a door (D) is an empty cell, listed.
    #[test]
    fn planks_keel_and_doors_read_as_their_materials_and_cells() {
        let rows: Vec<String> = ["WDW", "WSW", "KTK"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let s = read_layout(&rows).unwrap();
        assert_eq!(s.bitmap.get(0, 0), Material::Crate as u8);
        assert_eq!(s.bitmap.get(4, 20), Material::Stone as u8);
        assert_eq!(s.bitmap.get(12, 20), Material::Hull as u8, "T is hull");
        assert_eq!(s.bitmap.get(12, 4), 0, "a door is empty");
        assert_eq!(s.doors, vec![(8, 0)]);
        assert_eq!(s.bitmap.count(), 7 * 64);
    }

    /// Run 5a (E1): a layout without S and T is a ship nobody can board or drive (a boat): it reads, says so, and puts
    /// both spots at the picture's centre.
    #[test]
    fn a_boat_needs_no_seat_or_thruster() {
        let rows: Vec<String> = ["WWW", "W.W", "WKW"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let s = read_layout(&rows).unwrap();
        assert!(!s.has_seat && !s.has_thruster);
        assert_eq!((s.seat, s.thruster), ((0.0, 0.0), (0.0, 0.0)));
        let tiny = read_layout(&[]).unwrap();
        assert!(tiny.has_seat && tiny.has_thruster);
    }

    /// Run 5a (E1): the harbour boat's numbers, worked out from its letters and `data/materials.ron`'s densities (one
    /// block at density 1 = 1 kg): 30 planks blocks (21 kg) + 17 stone (44.2 kg) = 65.2 kg; its outline (hull + its
    /// three rooms) holds 105 blocks; rooms: bow hold and stern hold 21 blocks each (1,344 px), the cabin 9 (576 px);
    /// the bulkhead's bottom doorway joins the two holds as an internal opening. Sealed (`BOAT_SEALED`) it floats with
    /// 65.2 of its bottom 4 rows' 68 blocks under: the water 1.3 px below the deck's underside (9.3 px below its top),
    /// so the deck is ≥ 8 px clear of calm water (the plan's target).
    #[test]
    fn the_harbour_boat_has_the_planned_mass_rooms_and_draft() {
        use sa_sim::rooms::{DOOR, EMPTY, HULL, ShipRooms};
        // The kinds the server's rooms read (`floating/rooms.rs` `ship_kinds`): hull, doorway blocks, empty.
        let room_kinds = |b: &Bitmap, doors: &[(i64, i64)]| -> Vec<u8> {
            let mut k: Vec<u8> = b
                .cells
                .iter()
                .map(|&c| if c != 0 { HULL } else { EMPTY })
                .collect();
            for &(dx, dy) in doors {
                for y in dy..dy + BLOCK_PX {
                    for x in dx..dx + BLOCK_PX {
                        k[(y * b.w + x) as usize] = DOOR;
                    }
                }
            }
            k
        };
        let named = |n: &str| read_layout(&[n.to_string()]).unwrap();
        let boat = named("BOAT");
        let count = |m: Material| boat.bitmap.cells.iter().filter(|&&c| c == m as u8).count() / 64;
        assert_eq!((count(Material::Crate), count(Material::Stone)), (30, 17));
        let mass = 30.0 * 0.7 + 17.0 * 2.6;
        assert!((mass - 65.2f64).abs() < 1e-9);
        assert!(
            !boat.has_seat && !boat.has_thruster,
            "nobody can board or drive it"
        );
        let rooms = ShipRooms::build(
            boat.bitmap.w,
            boat.bitmap.h,
            &room_kinds(&boat.bitmap, &boat.doors),
        );
        let mut sizes: Vec<usize> = (1..=rooms.count()).map(|r| rooms.cells(r).len()).collect();
        sizes.sort_unstable();
        assert_eq!(sizes, vec![576, 1344, 1344], "cabin, bow hold, stern hold");
        let hull_and_rooms = boat.bitmap.count() / 64 + sizes.iter().sum::<usize>() / 64;
        assert_eq!(hull_and_rooms, 47 + 42 + 9);
        // The bottom 4 rows (hull + holds): 17 × 4 = 68 blocks, 32 px tall. Sealed draft: 65.2 ÷ 68 of 32 px.
        let draft = 65.2 / 68.0 * 32.0;
        let deck_top_above_water = 32.0 + 8.0 - draft;
        assert!(deck_top_above_water >= 8.0, "{deck_top_above_water:.1} px");
        let sealed = named("BOAT_SEALED");
        assert!(sealed.doors.is_empty());
        let sealed_rooms = ShipRooms::build(
            sealed.bitmap.w,
            sealed.bitmap.h,
            &room_kinds(&sealed.bitmap, &[]),
        );
        assert_eq!(sealed_rooms.count(), 3);
        assert!(
            (1..=3).all(|r| !sealed_rooms.breached(r)),
            "sealed: no room opens outside"
        );
    }
}
