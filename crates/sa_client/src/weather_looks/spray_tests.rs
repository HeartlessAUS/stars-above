//! Tests for a wide ship's extra splash (`spray.rs`): a wide hull going into deep water throws it on both sides, a block
//! and a ship landing on a wet floor throw none, and the drops come down again.

use super::super::tests::{TOP, world};
use super::*;

/// A body `wide` px across, half in the water of the test world's pool (x 500 to 560, 10 px deep), going down fast.
fn dive(wide: f64) -> Dive {
    Dive {
        middle: (530.0, TOP as f64),
        half: (wide / 2.0, 15.0),
        speed: 400.0,
    }
}

/// How many drops `d` throws in one tick, left and right of its middle.
fn thrown(w: &World, d: &Dive) -> (usize, usize) {
    let mut spray = Spray::default();
    spray.throw(w, d, 1.0);
    let left = spray.drops.iter().filter(|p| p.x < d.middle.0).count();
    (left, spray.drops.len() - left)
}

#[test]
fn a_wide_hull_throws_drops_on_both_sides_and_a_block_none() {
    let w = world();
    let (left, right) = thrown(&w, &dive(40.0));
    assert!(left > 3 && right > 3, "{left} left, {right} right");
    for block in [8.0, 16.0, BLOCK_WIDE_PX] {
        assert_eq!(thrown(&w, &dive(block)), (0, 0), "{block} px wide");
    }
    let mut none = Spray::default();
    none.throw(&w, &dive(40.0), 0.0);
    assert!(none.drops.is_empty(), "switched off");
}

/// Found in this run's own pictures: a ship sliding over a pool's bank threw spray out of a puddle 1 px deep.
#[test]
fn a_wet_floor_is_no_sea() {
    let mut w = world();
    for x in 500..560 {
        for y in TOP + 3..TOP + 10 {
            w.set(x, y, Material::Stone); // only 3 px of water left
        }
    }
    assert_eq!(thrown(&w, &dive(40.0)), (0, 0));
}

/// In the game: ship-ram-water's ship dropped into its pool throws drops, never more than the limit, all gone again soon.
#[test]
fn a_ships_spray_goes_up_and_is_gone_again() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
    let mut s = Session::start(dir, "ship-ram-water").0;
    let place = sa_net::SpaceCmd::PlaceShip(120.0, 330.0, -100.0);
    s.debug(sa_net::DebugCmd::Space(place));
    let (mut spray, mut most) = (Spray::default(), 0);
    for _ in 0..240 {
        s.step(sa_net::PlayerInput::default());
        spray.step(&s, 1, 1.0);
        most = most.max(spray.drops.len());
    }
    assert!((100..=MOST).contains(&most), "{most} at once");
    assert!(spray.drops.is_empty(), "{} still up", spray.drops.len());
}
