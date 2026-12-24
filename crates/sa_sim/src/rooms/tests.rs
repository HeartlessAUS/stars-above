//! Tests for `rooms.rs` (Spike 1 M3, D1 and D3's fill; plan G-0024): worked examples on the tiny ship and the boat,
//! the fill, and the required proptest comparing the incremental rooms with a full rebuild and with simple
//! independent versions written here (BFS flood fills, a naive adoption).
//!
//! Mutation-checked three ways (each must make the proptest or an example fail): skip the live rescan after a dig;
//! treat doors as open when finding rooms; drop "adopt the neighbour's room".

use super::*;
use proptest::prelude::*;
use std::collections::{BTreeSet, VecDeque};

/// A picture from layout letters, one 8 × 8 block per letter: H T W K = hull, D = doorway, anything else empty.
fn picture(rows: &[&str]) -> (i64, i64, Vec<u8>) {
    let (w, h) = (rows[0].len() as i64 * 8, rows.len() as i64 * 8);
    let mut kinds = vec![EMPTY; (w * h) as usize];
    for (by, row) in rows.iter().enumerate() {
        for (bx, letter) in row.chars().enumerate() {
            let k = match letter {
                'H' | 'T' | 'W' | 'K' => HULL,
                'D' => DOOR,
                _ => EMPTY,
            };
            for y in 0..8 {
                for x in 0..8 {
                    kinds[((by as i64 * 8 + y) * w + bx as i64 * 8 + x) as usize] = k;
                }
            }
        }
    }
    (w, h, kinds)
}

/// The M5 tiny ship (`ship.rs`): S (seat) and C (crate) are empty spots.
const TINY: [&str; 5] = ["HHHHHHH", "H..H..H", "H..H..H", "HS.HC.H", "HHHTHHH"];

/// The harbour boat (plan G-0024, E1): cabin with a doorway each side, two holds, a doorway atop the bulkhead.
const BOAT: [&str; 9] = [
    "......WWWWW......",
    "......D...D......",
    "......D...D......",
    "......D...D......",
    "WWWWWWWWWWWWWWWWW",
    "W.......D.......W",
    "W.......W.......W",
    "W.......W.......W",
    "WKKKKKKKKKKKKKKKW",
];

/// The block (bx, by)'s 64 pixels.
fn block(bx: i64, by: i64) -> Vec<(i64, i64)> {
    (0..64).map(|i| (bx * 8 + i % 8, by * 8 + i / 8)).collect()
}

#[test]
fn the_tiny_ship_has_a_cockpit_and_a_hold_of_384_px() {
    let (w, h, k) = picture(&TINY);
    let r = ShipRooms::build(w, h, &k);
    assert_eq!(r.count(), 2);
    assert_eq!((r.cells(1).len(), r.cells(2).len()), (384, 384));
    assert!(r.openings().is_empty(), "sealed");
    assert!(!r.breached(1) && !r.breached(2));
}

/// The boat: cabin 576 px (its doorways open it to the outside), bow and stern holds 1,344 px each (the bulkhead's
/// doorway joins them to each other, not to the outside).
#[test]
fn the_boat_has_a_cabin_and_two_holds() {
    let (w, h, k) = picture(&BOAT);
    let r = ShipRooms::build(w, h, &k);
    assert_eq!(
        r.count(),
        3,
        "rooms numbered by their first pixel: cabin, bow, stern"
    );
    let sizes: Vec<usize> = (1..=3).map(|i| r.cells(i).len()).collect();
    assert_eq!(sizes, vec![576, 1344, 1344]);
    assert!(r.breached(1) && !r.breached(2) && !r.breached(3));
    let to: BTreeSet<(u16, Side)> = r.openings().iter().map(|o| (o.room, o.to)).collect();
    let want = BTreeSet::from([(1, Side::Outside), (2, Side::Room(3)), (3, Side::Room(2))]);
    assert_eq!(to, want);
}

/// One hole in the bow hold's side (below the deck) = outside openings for the bow, which is now breached; the
/// stern too (through the bulkhead's doorway). With a solid bulkhead the stern stays sealed. The dug block joins the
/// bow hold.
#[test]
fn a_hole_is_an_outside_opening() {
    for solid in [false, true] {
        let mut rows = BOAT;
        if solid {
            rows[5] = "W.......W.......W";
        }
        let (w, h, k) = picture(&rows);
        let mut r = ShipRooms::build(w, h, &k);
        r.dig(&block(0, 6));
        assert_eq!(r.cells(2).len(), 1344 + 64, "the hole joined the bow hold");
        let outside: Vec<&Opening> = (r.openings().iter())
            .filter(|o| o.to == Side::Outside && o.room == 2)
            .collect();
        assert_eq!(outside.len(), 8, "one block's outer face");
        assert!(r.breached(2));
        assert_eq!(r.breached(3), !solid);
    }
}

/// A hole through a solid bulkhead = an internal opening; neither hold is breached.
#[test]
fn a_hole_through_the_bulkhead_is_an_internal_opening() {
    let mut rows = BOAT;
    rows[5] = "W.......W.......W";
    let (w, h, k) = picture(&rows);
    let mut r = ShipRooms::build(w, h, &k);
    r.dig(&block(8, 6));
    assert!(
        r.openings()
            .iter()
            .any(|o| o.room == 2 && o.to == Side::Room(3))
    );
    assert!(!r.breached(2) && !r.breached(3));
}

/// Fix run 10a (E-0059): the boat's cabin (walls: its roof; doorways each side) with the whole roof dug away from
/// outside is wall-less; dissolved, it has no pixels, the holds keep theirs and their numbers. With the roof whole, or
/// with one roof block left, it isn't wall-less; a hold with a hole in its side never is.
#[test]
fn a_cabin_without_its_roof_is_wall_less_and_dissolves() {
    let (w, h, k) = picture(&BOAT);
    let mut r = ShipRooms::build(w, h, &k);
    assert!(
        r.wall_less().is_empty(),
        "the whole boat: every room has walls"
    );
    r.dig_keeping_outside(&block(0, 6), true);
    for bx in [6, 7, 9, 10] {
        r.dig_keeping_outside(&block(bx, 0), true);
    }
    assert!(
        r.wall_less().is_empty(),
        "the middle roof block left over the cabin"
    );
    r.dig_keeping_outside(&block(8, 0), true);
    assert_eq!(r.wall_less(), vec![1], "the cabin: only the deck under it");
    r.dissolve(1);
    assert_eq!(r.count(), 3, "room numbers stay");
    let sizes: Vec<usize> = (1..=3).map(|i| r.cells(i).len()).collect();
    assert_eq!(sizes, vec![0, 1344 + 64, 1344]);
    assert_eq!(r.room_at(9 * 8, 2 * 8), 0, "the old cabin is outside space");
    assert!(r.wall_less().is_empty(), "a gone room isn't listed again");
}

/// Fix run 9 (E-0029, E-0056): keeping outside, a hole dug in from outside through a room's ROOF joins no room (the
/// cabin keeps its size and opens onto the hole); a hole in a side wall (the bow) or a bulkhead joins as before.
#[test]
fn a_hole_dug_in_from_outside_stays_outside() {
    let (w, h, k) = picture(&BOAT);
    let mut r = ShipRooms::build(w, h, &k);
    r.dig_keeping_outside(&block(8, 0), true);
    assert_eq!(
        r.cells(1).len(),
        576,
        "the roof hole stayed outside the cabin"
    );
    assert!(r.breached(1));
    let roof = (r.openings().iter()).filter(|o| o.to == Side::Outside && o.room == 1 && o.y == 8);
    assert!(roof.count() >= 8, "the cabin opens onto the hole");
    r.dig_keeping_outside(&block(0, 6), true);
    assert_eq!(
        r.cells(2).len(),
        1344 + 64,
        "a side-wall hole joins as before"
    );
    let mut rows = BOAT;
    rows[5] = "W.......W.......W";
    let (w, h, k) = picture(&rows);
    let mut r = ShipRooms::build(w, h, &k);
    let before = r.cells(2).len() + r.cells(3).len();
    r.dig_keeping_outside(&block(8, 6), true);
    assert_eq!(
        r.cells(2).len() + r.cells(3).len(),
        before + 64,
        "the bulkhead hole joined the holds"
    );
    assert!(!r.breached(2) && !r.breached(3));
}

/// D3: the fill holds exactly `count` pixels, deepest first, the same in two copies at any angle; tilted, its middle
/// moves to the low side.
#[test]
fn the_fill_is_exact_deepest_first_and_moves_to_the_low_side() {
    let (w, h, k) = picture(&TINY);
    let a = ShipRooms::build(w, h, &k);
    let b = ShipRooms::build(w, h, &k);
    for deg in [-40.0f64, -20.0, 0.0, 15.0, 45.0] {
        let t = deg.to_radians();
        let down = (
            (t.sin() * 256.0).round() as i32,
            (t.cos() * 256.0).round() as i32,
        );
        let f = a.fill(2, 100, down);
        assert_eq!(f.len(), 100);
        assert_eq!(f, b.fill(2, 100, down), "two copies agree at {deg}°");
        let depth = |&(x, y): &(i64, i64)| x * down.0 as i64 + y * down.1 as i64;
        let shallowest_in = f.iter().map(depth).min().unwrap();
        let rest = a.cells(2).iter().filter(|c| !f.contains(c));
        assert!(rest.map(depth).all(|d| d <= shallowest_in), "deepest first");
    }
    let mid_x = |f: &[(i64, i64)]| f.iter().map(|c| c.0 as f64).sum::<f64>() / f.len() as f64;
    let level = mid_x(&a.fill(2, 100, (0, 256)));
    let tilted = mid_x(&a.fill(2, 100, (165, 196))); // "down" leans 40° right: the water runs right
    assert!(tilted > level + 2.0, "level {level:.1}, tilted {tilted:.1}");
    assert_eq!(
        a.fill(2, 9999, (0, 256)).len(),
        384,
        "no more than the room"
    );
}

/// Run 4 (D6): the room map travels as runs and comes back exactly; a guest's room lists, built from the map, give
/// the same fill as the server's rooms at any angle, after a dig too; damaged runs are refused. And D4's surface is
/// the depth of the fill's shallowest pixel.
#[test]
fn a_guests_copy_of_the_room_map_fills_exactly_like_the_servers() {
    let (w, h, k) = picture(&TINY);
    let mut a = ShipRooms::build(w, h, &k);
    a.dig(&block(6, 2)); // a hole in the hold's right wall: a guest must lay water out in the hole's pixels too
    assert_eq!(a.cells(2).len(), 384 + 64);
    let runs = map_runs(a.room_map());
    assert!(runs.len() < 200, "{} runs", runs.len());
    let map = map_from_runs(&runs, (w * h) as usize).expect("adds up");
    assert_eq!(map, a.room_map());
    assert_eq!(map_from_runs(&runs, (w * h) as usize + 1), None);
    let lists = cells_of_map(w, &map);
    assert_eq!(lists.len(), a.count() as usize);
    for down in [(0, 256), (165, 196), (-88, 240), (256, 0)] {
        for (i, cells) in lists.iter().enumerate() {
            let room = i as u16 + 1;
            for n in [0, 1, 57, 300, 9999] {
                assert_eq!(fill_cells(cells, n, down), a.fill(room, n, down));
            }
        }
    }
    let f = a.fill(2, 100, (0, 256));
    let s = a.surface(2, 100, (0, 256)).unwrap();
    assert_eq!(
        s,
        f.iter().map(|&(x, y)| depth(x, y, (0, 256))).min().unwrap()
    );
    assert_eq!(a.surface(2, 0, (0, 256)), None);
}

/// M3 close-out (P1 speed): the fill that picks the deepest pixels out without sorting the whole room gives exactly
/// the full sort's list (same pixels, same order) on the boat's rooms, at many angles and water amounts, and on
/// messy random pixel sets (any order, duplicates too).
#[test]
fn the_fast_fill_matches_the_full_sort() {
    let (w, h, k) = picture(&TINY);
    let mut a = ShipRooms::build(w, h, &k);
    a.dig(&block(6, 2));
    let downs = [
        (0, 256),
        (165, 196),
        (-88, 240),
        (256, 0),
        (-256, 0),
        (0, -256),
        (181, -181),
    ];
    for down in downs {
        for room in 1..=a.count() {
            let cells = a.cells(room);
            for n in [0, 1, 2, 57, 300, 383, 384, 447, 448, 449, 9999] {
                assert_eq!(
                    fill_cells(cells, n, down),
                    fill_cells_by_full_sort(cells, n, down),
                    "room {room}, {n} px, down {down:?}"
                );
            }
        }
    }
    // A messy set: a pseudo-random walk of pixels, some repeated.
    let mut cells = Vec::new();
    let mut s: u64 = 12345;
    for _ in 0..700 {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        cells.push((((s >> 33) % 40) as i64 - 5, ((s >> 45) % 30) as i64 - 3));
    }
    for down in downs {
        for n in [0, 1, 5, 99, 350, 699, 700, 701] {
            assert_eq!(
                fill_cells(&cells, n, down),
                fill_cells_by_full_sort(&cells, n, down)
            );
        }
    }
}

/// M3 close-out (P1 speed): the surface picked straight out of the depths is the depth of the (old, full-sort)
/// fill's last pixel, for every room, angle and amount, and None for no water or no room.
#[test]
fn the_fast_surface_matches_the_fill() {
    let (w, h, k) = picture(&TINY);
    let mut a = ShipRooms::build(w, h, &k);
    a.dig(&block(6, 2));
    for down in [
        (0, 256),
        (165, 196),
        (-88, 240),
        (256, 0),
        (0, -256),
        (37, 253),
    ] {
        for room in 1..=a.count() {
            let cells = a.cells(room);
            for n in [0, 1, 2, 10, 57, 300, 384, 447, 448, 9999] {
                let old = fill_cells_by_full_sort(cells, n, down)
                    .last()
                    .map(|&(x, y)| depth(x, y, down))
                    .filter(|_| n > 0);
                assert_eq!(
                    surface_of(cells, n, down),
                    old,
                    "room {room}, {n} px, down {down:?}"
                );
            }
        }
    }
    assert_eq!(surface_of(&[], 5, (0, 256)), None);
}

// ---- The required proptest (plan G-0024 D1) and its simple independent versions ----

/// The rooms of a picture by a plain flood fill (doorways are walls): empty pixels joined to the outside aren't in
/// a room; the rest are numbered by their first pixel, row by row.
fn ref_rooms(w: i64, h: i64, kinds: &[u8]) -> Vec<u16> {
    let at = |x: i64, y: i64| -> u8 {
        if (0..w).contains(&x) && (0..h).contains(&y) {
            kinds[(y * w + x) as usize]
        } else {
            OUTSIDE
        }
    };
    let mut label = vec![u16::MAX; (w * h) as usize]; // MAX = not seen, 0 = outside
    let mut q: VecDeque<(i64, i64)> = VecDeque::new();
    for y in 0..h {
        for x in 0..w {
            let edge = x == 0 || y == 0 || x == w - 1 || y == h - 1;
            if edge && at(x, y) == EMPTY {
                label[(y * w + x) as usize] = 0;
                q.push_back((x, y));
            }
        }
    }
    flood(&mut label, &mut q, w, h, &|x, y| at(x, y) == EMPTY, 0);
    let mut next = 1;
    for y in 0..h {
        for x in 0..w {
            if at(x, y) == EMPTY && label[(y * w + x) as usize] == u16::MAX {
                label[(y * w + x) as usize] = next;
                q.push_back((x, y));
                flood(&mut label, &mut q, w, h, &|x, y| at(x, y) == EMPTY, next);
                next += 1;
            }
        }
    }
    label
        .iter()
        .map(|&l| if l == u16::MAX { 0 } else { l })
        .collect()
}

/// Breadth-first flood from the queue through pixels `ok` says yes to, labelling them `id`.
fn flood(
    label: &mut [u16],
    q: &mut VecDeque<(i64, i64)>,
    w: i64,
    h: i64,
    ok: &dyn Fn(i64, i64) -> bool,
    id: u16,
) {
    while let Some((x, y)) = q.pop_front() {
        for (dx, dy) in NEAR {
            let (nx, ny) = (x + dx, y + dy);
            if (0..w).contains(&nx) && (0..h).contains(&ny) {
                let i = (ny * w + nx) as usize;
                if ok(nx, ny) && label[i] == u16::MAX {
                    label[i] = id;
                    q.push_back((nx, ny));
                }
            }
        }
    }
}

/// Which rooms are breached, by a plain flood fill through every non-hull pixel from the edges.
fn ref_breached(w: i64, h: i64, kinds: &[u8], room_of: &[u16], rooms: u16) -> Vec<bool> {
    let open = |x: i64, y: i64| kinds[(y * w + x) as usize] != HULL;
    let mut seen = vec![u16::MAX; (w * h) as usize];
    let mut q = VecDeque::new();
    for y in 0..h {
        for x in 0..w {
            let edge = x == 0 || y == 0 || x == w - 1 || y == h - 1;
            if edge && open(x, y) {
                seen[(y * w + x) as usize] = 1;
                q.push_back((x, y));
            }
        }
    }
    flood(&mut seen, &mut q, w, h, &open, 1);
    (1..=rooms)
        .map(|r| (0..(w * h) as usize).any(|i| room_of[i] == r && seen[i] == 1))
        .collect()
}

/// The adoption, written the simple way: rounds over every pixel of the picture.
fn ref_adopt(w: i64, h: i64, room_of: &mut [u16], dug: &BTreeSet<(i64, i64)>) {
    let get = |r: &[u16], x: i64, y: i64| -> u16 {
        if (0..w).contains(&x) && (0..h).contains(&y) {
            r[(y * w + x) as usize]
        } else {
            0
        }
    };
    loop {
        let before = room_of.to_vec();
        for &(x, y) in dug {
            if get(&before, x, y) == 0 {
                let best = [(-1, 0), (1, 0), (0, -1), (0, 1)]
                    .iter()
                    .map(|(dx, dy)| get(&before, x + dx, y + dy))
                    .filter(|&r| r > 0)
                    .min();
                if let Some(b) = best {
                    room_of[(y * w + x) as usize] = b;
                }
            }
        }
        if room_of == before.as_slice() {
            return;
        }
    }
}

/// A random small ship: each pixel hull (60%), empty (30%) or a doorway (10%), with a solid hull rim so most of it
/// is enclosed.
fn any_ship() -> impl Strategy<Value = (i64, i64, Vec<u8>)> {
    (6i64..28, 6i64..28).prop_flat_map(|(w, h)| {
        prop::collection::vec(0u8..10, (w * h) as usize).prop_map(move |v| {
            let kinds = (v.iter().enumerate())
                .map(|(i, &n)| {
                    let (x, y) = (i as i64 % w, i as i64 / w);
                    let rim = x == 0 || y == 0 || x == w - 1 || y == h - 1;
                    match n {
                        _ if rim && n < 8 => HULL,
                        0..=5 => HULL,
                        6..=8 => EMPTY,
                        _ => DOOR,
                    }
                })
                .collect();
            (w, h, kinds)
        })
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// Random digs (small rectangles) on random small ships: after every step the live connectivity equals a fresh
    /// build, the room map equals the simple adoption from the simple first rooms, and `breached` equals a simple
    /// flood fill. Rooms never vanish.
    #[test]
    fn rooms_stay_equal_to_a_full_rebuild(
        (w, h, kinds) in any_ship(),
        digs in prop::collection::vec((0i64..28, 0i64..28, 1i64..5, 1i64..5), 1..12),
    ) {
        let mut r = ShipRooms::build(w, h, &kinds);
        let mut kinds = kinds;
        let mut want = ref_rooms(w, h, &kinds);
        prop_assert_eq!(r.room_map(), want.as_slice(), "rooms when made (doorways are walls)");
        let rooms = r.count();
        for (x0, y0, dw, dh) in digs {
            let px: Vec<(i64, i64)> = (y0..y0 + dh)
                .flat_map(|y| (x0..x0 + dw).map(move |x| (x, y)))
                .filter(|&(x, y)| x < w && y < h)
                .collect();
            let dug: BTreeSet<(i64, i64)> = (px.iter().copied())
                .filter(|&(x, y)| kinds[(y * w + x) as usize] == HULL)
                .collect();
            for &(x, y) in &dug {
                kinds[(y * w + x) as usize] = EMPTY;
            }
            r.dig(&px);
            ref_adopt(w, h, &mut want, &dug);
            prop_assert_eq!(r.room_map(), want.as_slice(), "room map after a dig");
            let fresh = Regions::build(RoomRule { doors_open: true }, &ShipGrid::new(w, h, &kinds));
            prop_assert_eq!(r.live.canonical(), fresh.canonical(), "live connectivity");
            let br: Vec<bool> = (1..=rooms).map(|i| r.breached(i)).collect();
            prop_assert_eq!(br, ref_breached(w, h, &kinds, &want, rooms));
            prop_assert_eq!(r.count(), rooms, "rooms never vanish");
            let rebuilt = ShipRooms { room_of: want.clone(), ..ShipRooms::build(w, h, &kinds) };
            let mut rebuilt = rebuilt;
            rebuilt.refresh();
            prop_assert_eq!(r.openings(), rebuilt.openings(), "openings = from scratch");
            // M3 F2 (saves): the rooms as a save keeps them (kinds + room map) come back exactly.
            let saved = ShipRooms::from_saved(w, h, &r.kinds(), r.room_map()).expect("a save fits");
            prop_assert_eq!(saved.room_map(), r.room_map(), "saved room map");
            prop_assert_eq!(saved.openings(), r.openings(), "saved openings");
            prop_assert_eq!(saved.count(), r.count(), "saved rooms");
            let saved_br: Vec<bool> = (1..=rooms).map(|i| saved.breached(i)).collect();
            let live_br: Vec<bool> = (1..=rooms).map(|i| r.breached(i)).collect();
            prop_assert_eq!(saved_br, live_br, "saved breaches");
        }
    }
}

/// Fix run 17 (E-0096): the covered runs round-trip: a room's free pixels are its pixels the runs don't cover, in the
/// room's own order; long runs and touching runs are handled; no runs = the whole room.
#[test]
fn covered_runs_leave_exactly_the_free_pixels() {
    let w = 10i64;
    let cells: Vec<(i64, i64)> = (0..4).flat_map(|y| (0..w).map(move |x| (x, y))).collect();
    let mut covered = vec![false; 40];
    for i in [3, 4, 5, 13, 14, 15, 39] {
        covered[i] = true;
    }
    let runs = covered_runs(&covered);
    assert_eq!(runs, vec![(3, 3), (13, 3), (39, 1)]);
    let free = free_cells_of(&cells, &runs, w);
    let want: Vec<(i64, i64)> = (cells.iter().copied())
        .filter(|&(x, y)| !covered[(y * w + x) as usize])
        .collect();
    assert_eq!(free, want);
    assert_eq!(
        free_cells_of(&cells, &[], w),
        cells,
        "nothing covered: the whole room"
    );
}
