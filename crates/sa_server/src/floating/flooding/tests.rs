//! Tests for `flooding.rs` (Spike 1 M3 run 4, D4): the leak rule on its own, and on a small hull with holes,
//! including the run 4 spec's leak symmetry test at a 20° roll (design gap 8(1): the inside level comes from the same
//! lagged fill that sets the weight).

use super::*;
use crate::floating::waterline::Side as WSide;
use sa_sim::rooms::{DOOR, EMPTY, ShipRooms};

/// A picture from block letters (8 × 8 px each): H = hull, D = doorway, anything else empty.
fn picture(rows: &[&str]) -> (i64, i64, Vec<u8>) {
    let (w, h) = (rows[0].len() as i64 * 8, rows.len() as i64 * 8);
    let mut kinds = vec![EMPTY; (w * h) as usize];
    for (by, row) in rows.iter().enumerate() {
        for (bx, letter) in row.chars().enumerate() {
            let k = match letter {
                'H' => HULL,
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

/// The block (bx, by)'s 64 pixels.
fn block(bx: i64, by: i64) -> Vec<(i64, i64)> {
    (0..64).map(|i| (bx * 8 + i % 8, by * 8 + i / 8)).collect()
}

/// A flat waterline at world y `level` on both sides of a ship at x 0..200.
fn flat(level: f64) -> Waterline {
    Waterline {
        left: Some(WSide { x: -1, y: level }),
        right: Some(WSide { x: 200, y: level }),
    }
}

/// "Down" for a roll of `deg` (as `ShipWater::down`).
fn down_at(deg: f64) -> (i32, i32) {
    let (s, c) = deg.to_radians().sin_cos();
    ((s * 256.0).round() as i32, (c * 256.0).round() as i32)
}

/// A 5 × 4-block box with one room (24 × 16 px) and a hole in each side wall at block row 2 (the room's lower
/// half): symmetric left and right.
fn holed_box() -> ShipRooms {
    let (w, h, k) = picture(&["HHHHH", "H...H", "H...H", "HHHHH"]);
    let mut r = ShipRooms::build(w, h, &k);
    r.dig(&block(0, 2));
    r.dig(&block(4, 2));
    r
}

/// The leak rule alone: equal heads (and anything inside the dead band) don't flow; the water runs from the higher
/// side, faster the deeper; nothing flows out of a dry room or in from a dry outside.
#[test]
fn the_leak_rule_runs_from_the_higher_side_and_equal_levels_do_nothing() {
    let (k, g) = (0.05, ONE_G_PX);
    assert_eq!(leak_rate(10.0, 10.0, k, g), 0.0);
    assert_eq!(leak_rate(10.0, 9.5, k, g), 0.0, "inside the dead band");
    let in_4 = leak_rate(4.0, 0.0, k, g);
    let in_16 = leak_rate(16.0, 0.0, k, g);
    assert!(
        in_4 > 0.0 && (in_16 / in_4 - 2.0).abs() < 1e-9,
        "√ of the head"
    );
    assert!(
        leak_rate(0.0, 9.0, k, g) < 0.0,
        "out of a full room into the air"
    );
    assert_eq!(leak_rate(0.0, 0.0, k, g), 0.0);
    assert!(
        (leak_rate(16.0, 0.0, k, g / 4.0) - in_16 / 2.0).abs() < 1e-12,
        "a quarter g"
    );
    assert_eq!(leak_rate(5.0, 0.0, 0.0, g), 0.0, "leak speed 0");
}

/// A sealed room (no openings) never flows, at any roll, however high the water outside or inside.
#[test]
fn a_sealed_room_never_changes() {
    let (w, h, k) = picture(&["HHHHH", "H...H", "H...H", "HHHHH"]);
    let rooms = ShipRooms::build(w, h, &k);
    assert!(rooms.openings().is_empty());
    for deg in [-170.0, -20.0, 0.0, 33.0, 180.0] {
        for (count, level) in [(0, -500.0), (300, 500.0), (384, -500.0)] {
            let input = FloodInput {
                rooms: &rooms,
                counts: &[count],
                down: down_at(deg),
                pose: Pose {
                    x: 100.0,
                    y: 100.0,
                    angle: f64::to_radians(deg),
                },
                waterline: &flat(level),
                g: ONE_G_PX,
                k: 0.05,
                wet_outside: &|_, _, _| true,
            };
            assert!(opening_flows(&input).is_empty());
        }
    }
}

/// The run 4 spec's leak symmetry test: the holed box rolled +20° and −20° in the same flat sea, with the same water
/// inside, flows the same amount, mirrored (the left hole at +20° does what the right hole does at −20°). And starting
/// dry, water flowing in by the rule (the inside level read from the fill, as the weight's) comes to rest at the
/// outside level and STAYS there: no trading in and out.
#[test]
fn leaks_are_symmetric_at_a_20_degree_roll_and_settle_at_the_outside_level() {
    let rooms = holed_box();
    let input = |deg: f64, counts: &[u32]| -> Vec<OpeningFlow> {
        opening_flows(&FloodInput {
            rooms: &rooms,
            counts,
            down: down_at(deg),
            pose: Pose {
                x: 100.0,
                y: 100.0,
                angle: deg.to_radians(),
            },
            waterline: &flat(104.0),
            g: ONE_G_PX,
            k: 0.05,
            wet_outside: &|_, _, _| true,
        })
    };
    for count in [0, 60, 200] {
        let (a, b) = (input(20.0, &[count]), input(-20.0, &[count]));
        let total = |f: &[OpeningFlow]| f.iter().map(|o| o.rate).sum::<f64>();
        assert!(!a.is_empty(), "the holes are under water at {count}");
        assert!(
            (total(&a) - total(&b)).abs() < 1e-9,
            "{count}: {} vs {}",
            total(&a),
            total(&b)
        );
        let left = |f: &[OpeningFlow]| f.iter().filter(|o| o.x < 20).map(|o| o.rate).sum::<f64>();
        let right = |f: &[OpeningFlow]| f.iter().filter(|o| o.x >= 20).map(|o| o.rate).sum::<f64>();
        assert!((left(&a) - right(&b)).abs() < 1e-9, "mirrored at {count}");
    }
    // Fill from dry by the rule itself, at 20°: it stops, and stays stopped.
    let mut count = 0u32;
    let mut carry = 0.0;
    let mut still = 0;
    for _ in 0..4000 {
        let rate: f64 = input(20.0, &[count]).iter().map(|o| o.rate).sum();
        carry += rate;
        let n = carry.trunc();
        carry -= n;
        count = (count as i64 + n as i64).clamp(0, rooms.cells(1).len() as i64) as u32;
        still = if n == 0.0 { still + 1 } else { 0 };
    }
    assert!(
        still > 1000,
        "it settled (still for {still} steps) at {count}"
    );
    assert!(count > 0 && count < rooms.cells(1).len() as u32, "{count}");
    assert!(
        input(20.0, &[count]).is_empty(),
        "and nothing flows at rest"
    );
}

/// A doorway leading outside is an opening too: water outside above a doorway's sill comes in through it, but only
/// if water actually reaches it (a doorway under the sea's level with no water against it, as on a deck dipping a
/// pixel, lets nothing in).
#[test]
fn water_comes_in_through_a_doorway_under_the_waterline() {
    let (w, h, k) = picture(&["HHHHH", "D...H", "H...H", "HHHHH"]);
    let rooms = ShipRooms::build(w, h, &k);
    let flows = |wet: bool| {
        opening_flows(&FloodInput {
            rooms: &rooms,
            counts: &[0],
            down: (0, 256),
            pose: Pose {
                x: 100.0,
                y: 100.0,
                angle: 0.0,
            },
            waterline: &flat(80.0), // above the whole box (it spans y 84..116)
            g: ONE_G_PX,
            k: 0.05,
            wet_outside: &move |_, _, _| wet,
        })
    };
    let wet = flows(true);
    assert!(!wet.is_empty() && wet.iter().all(|f| f.rate > 0.0));
    assert!(
        wet.iter().all(|f| f.out == (-1, 0)),
        "out through the doorway, left"
    );
    assert!(flows(false).is_empty(), "no water against the doorway");
}
