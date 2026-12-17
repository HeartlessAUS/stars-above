//! # `Sim::player_gone` (outside review WS-04): sand on a box that leaves falls, and the box's memory is dropped
//!
//! The server-level test is `sa_server/tests/player_leaves.rs`; this one checks the simulation's half on its own:
//! after `player_gone`, nothing hovers where the box was and no "held by player" entry stays behind (it used to be
//! saved with the world for good).
//!
//! Run: `cargo test -p sa_sim --test player_gone`.

use sa_sim::{Obstacle, Sim, SimTuning};
use sa_world::{Material, MaterialTable, World, WorldSize};

const SAND: u8 = Material::Sand as u8;

#[test]
fn sand_resting_on_a_box_falls_once_the_player_is_gone() {
    let size = WorldSize {
        chunks_x: 4,
        chunks_y: 4,
    };
    let mut w = World::new_filled(size, 0, Material::Air);
    for x in 0..size.width_px() {
        for y in 240..256 {
            w.set(x, y, Material::Stone); // the floor
        }
    }
    for y in 150..158 {
        for x in 121..129 {
            w.set_cell(x, y, SAND);
        }
    }
    let me = Obstacle {
        id: 3,
        x: 120,
        y: 218,
        w: 10,
        h: 22,
    };
    let (table, t) = (MaterialTable::builtin(), SimTuning::default());
    let mut sim = Sim::new(size);
    sim.wake_rect(0, 0, 256, 256);
    for tick in 1..400 {
        sim.step(&mut w, &table, &t, &[me], tick);
    }
    let on_head = (120..130)
        .flat_map(|x| (200..218).map(move |y| (x, y)))
        .filter(|&(x, y)| w.get_cell(x, y) == SAND)
        .count();
    assert!(on_head > 0, "the test needs sand resting on the box");
    sim.player_gone(3, Some(me), 1);
    for tick in 400..1000 {
        sim.step(&mut w, &table, &t, &[], tick);
    }
    let hovering = (110..140)
        .flat_map(|x| (150..239).map(move |y| (x, y)))
        .filter(|&(x, y)| w.get_cell(x, y) == SAND && w.get_cell(x, y + 1) == 0)
        .count();
    assert_eq!(hovering, 0, "{on_head} grains rested on the box");
    assert!(
        sim.state().held_by_player.iter().all(|(id, _)| *id != 3),
        "the departed player's entry is gone"
    );
}
