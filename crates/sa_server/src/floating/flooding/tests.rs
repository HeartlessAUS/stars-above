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

/// "Down" for a roll of `deg` (as `room_down.rs` `down_of`).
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
                surfaces: None,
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
            surfaces: None,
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
            surfaces: None,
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

/// Fix run 21 (fail-first): a wreck lying full of water on the bottom of a pool, far from the player. The sea presses on its
/// hole for ever (the opening always has a flow RATE), but its full hold takes nothing in, so no water moves: it stops
/// counting as flooding `zone.flooding_near_ticks` after its last pixel. Before, the rate alone renewed it every
/// tick, and the sea round every sunk boat stepped at full speed for ever.
#[test]
fn a_full_sunken_wreck_far_away_stops_being_kept_near() {
    let mut w = crate::tests::flat_world(); // ground from row 200
    for x in 640..820 {
        for y in 110..200 {
            let wall = !(648..812).contains(&x);
            w.set(
                x,
                y,
                if wall {
                    Material::Stone
                } else {
                    Material::Water
                },
            );
        }
    }
    for x in 700..756 {
        for y in 160..200 {
            w.set(x, y, Material::Air); // the ship's place on the bottom
        }
    }
    let mut s = Server::new(w);
    s.tuning.floating.model = sa_net::FloatingModel::Spike1;
    let plan = crate::ship::ShipPlan {
        top_left: (700, 160),
        with_crate: false,
        layout: Vec::new(),
    };
    let (ship, _) = s.add_ship(&plan).unwrap();
    s.add_player(0, 100.0, 170.0);
    s.tuning.zone.radius_tiles = 0; // (see the test above)
    s.tick();
    s.open_hole(0, 6, 2); // the hold's outer wall, 20 px down
    let mut kept = 0;
    let mut flowing = 0;
    for t in 0..900 {
        s.tick();
        let st = s.flood_stats();
        if t >= 600 {
            kept += st.kept_near;
            flowing += st.openings_flowing;
        }
    }
    let (water, sizes) = (s.room_water(ship), s.room_sizes(ship));
    assert_eq!(water[1], sizes[1], "the hold is full");
    assert!(flowing > 0, "the sea still presses on the hole");
    assert_eq!(kept, 0, "but nothing moves, so nothing keeps its sea near");
    assert!(
        s.flood_stats().kept_near_ticks > 60,
        "it was while it filled"
    );
}

/// Fix run 18 (E-0100): a ship that moved water to or from the world within `zone.flooding_near_ticks`, outside
/// every player's zone, becomes a zone centre (the sea round it steps every tick, so its hole refills as fast as near a
/// player). Not when it's inside a player's zone already, not with the setting at 0, not once the hold has run out;
/// and the tick's own zone counts it in `FloodStats::kept_near`.
#[test]
fn a_far_flooding_ship_joins_the_zone_until_its_hold_runs_out() {
    let mut s = Server::new(crate::tests::flat_world());
    s.tuning.floating.model = sa_net::FloatingModel::Spike1;
    let plan = crate::ship::ShipPlan {
        top_left: (700, 160),
        with_crate: false,
        layout: Vec::new(),
    };
    let (ship, _) = s.add_ship(&plan).unwrap();
    s.add_player(0, 100.0, 100.0);
    // WHY radius 0 (set directly, the F5 row's least is 1 tile): the test world is only 16 chunks round, so a 1-tile
    // zone (8 chunks each way) would reach the ship from anywhere.
    s.tuning.zone.radius_tiles = 0;
    let centres = |s: &Server| s.sim_zone().expect("far chunks every 4th tick").centres;
    assert_eq!(centres(&s).len(), 1, "not flooding: only the player");
    s.floating.flood.flowed_at.insert(ship, s.tick);
    let (x0, _, x1, _) = s.pieces()[&ship].bounds();
    let with_ship = centres(&s);
    assert_eq!(with_ship.len(), 2, "flooding far away: the ship too");
    assert_eq!(
        with_ship[1].0,
        ((x0 + x1) / 2).div_euclid(64),
        "at the ship"
    );
    assert!(s.sim_zone_noted().is_some());
    assert_eq!(s.flood_stats().kept_near, 1, "counted");
    s.tuning.zone.flooding_near_ticks = 0;
    assert_eq!(centres(&s).len(), 1, "setting 0: as before");
    s.tuning.zone.flooding_near_ticks = 60;
    s.tick += 59;
    assert_eq!(centres(&s).len(), 2, "59 ticks after its last flow: still");
    s.tick += 1;
    assert_eq!(centres(&s).len(), 1, "60 ticks after: no longer");
    s.tick -= 60;
    s.tuning.zone.radius_tiles = 8; // the player's zone now reaches round the whole world
    assert_eq!(
        centres(&s).len(),
        1,
        "inside the player's zone: adds nothing"
    );
}

/// I-0161 run 2 S1 finish: a waterline side with no surface at all (`i64::MAX`: a body of water whose pixels are all
/// roofed over has no highest surface) panicked with "attempt to add with overflow" when room water was put out or
/// taken in beside the ship (`upturned-ship-keel-replay`). There is no water at that height: no spot, no pixel moved.
#[test]
fn a_side_without_a_surface_gives_no_water_and_no_panic() {
    let mut s = Server::new(crate::tests::flat_world());
    let wl = flat(i64::MAX as f64);
    let lead = OpeningFlow {
        room: 1,
        to: Side::Outside,
        rate: -1.0,
        x: 0,
        y: 0,
        out: (0, 1),
    };
    let under_ground = Pose {
        x: 300.0,
        y: 5_000.0,
        angle: 0.0,
    };
    assert!(!s.put_water_outside(1, under_ground, &lead, &wl), "put");
    assert!(!s.take_water_beside(&wl, 100.0), "take");
}
