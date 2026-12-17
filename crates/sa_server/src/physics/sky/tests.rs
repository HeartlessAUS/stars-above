//! Tests for the sky's physics terrain (Spike 1 bridge K6). Each fails on the code before K6, where a chunk row
//! above y = 0 never had a collider (pieces fell straight through a sky platform).

use super::super::{Physics, PiecePose};
use crate::piece::Bitmap;
use sa_world::{Material, MaterialTable, World, WorldSize};

/// A small world, 4 × 4 chunks (256 × 256 px), stone below row 192, and a stone platform 2 blocks thick whose top
/// is at y = −2,000, across x `x0..x1` (it may wrap round the seam).
fn world_with_platform(x0: i64, x1: i64) -> World {
    let mut w = World::new_filled(
        WorldSize {
            chunks_x: 4,
            chunks_y: 4,
        },
        0,
        Material::Air,
    );
    for y in 192..256 {
        for x in 0..256 {
            w.set(x, y, Material::Stone);
        }
    }
    add_platform(&mut w, x0, x1);
    w
}

/// The stone platform: rows −2,000..−1,984, x `x0..x1` (wrapping).
fn add_platform(w: &mut World, x0: i64, x1: i64) {
    for y in -2000..-1984 {
        for x in x0..x1 {
            w.set(x, y, Material::Stone);
        }
    }
}

/// A 16 × 16 px stone bitmap (2 × 2 blocks).
fn rock() -> Bitmap {
    let mut b = Bitmap::new(16, 16);
    for y in 0..16 {
        for x in 0..16 {
            b.set(x, y, Material::Stone as u8);
        }
    }
    b
}

fn fall(p: &mut Physics, ticks: u32) {
    for _ in 0..ticks {
        p.step(1.0 / 60.0, 900.0);
    }
}

/// Drop the rock at (x, −2,100) and let it fall for `ticks`.
fn drop_rock(p: &mut Physics, x: f64, ticks: u32) -> PiecePose {
    let at = PiecePose {
        x,
        y: -2100.0,
        angle: 0.0,
    };
    p.add_piece(1, &rock(), at, 32, 10.0);
    fall(p, ticks);
    p.piece_pose(1).unwrap().0
}

/// K6: a rock dropped onto a platform 2,000 px above y = 0 rests on it (centre 8 px above its top).
#[test]
fn a_rock_dropped_onto_a_sky_platform_rests_on_it() {
    let w = world_with_platform(64, 192);
    let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
    assert_eq!(
        p.stats.chunk_colliders,
        4 + 2,
        "the ground row and the platform's 2 chunks"
    );
    assert!(p.is_solid_block(10, -250) && !p.is_solid_block(10, -251));
    let pose = drop_rock(&mut p, 128.0, 300);
    assert!(
        (pose.y + 2008.0).abs() < 1.0,
        "resting on the platform (top −2,000): centre {}",
        pose.y
    );
}

/// K6: a platform built after the terrain was (as a player builds one) is found by the next sync (the sky's
/// change counters), and digging it away again lets the rock fall.
#[test]
fn a_sky_platform_built_later_holds_and_digging_it_drops_the_rock() {
    let mut w = world_with_platform(0, 0);
    let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
    assert_eq!(p.stats.chunk_colliders, 4, "no sky yet");
    add_platform(&mut w, 64, 192);
    assert!(
        p.sync_chunks(&w, [], |_, _| false) > 0,
        "the sky's new blocks"
    );
    let pose = drop_rock(&mut p, 128.0, 300);
    assert!((pose.y + 2008.0).abs() < 1.0, "centre {}", pose.y);
    for y in -2000..-1984 {
        for x in 64..192 {
            w.set(x, y, Material::Air);
        }
    }
    p.sync_chunks(&w, [], |_, _| false);
    assert_eq!(
        p.stats.chunk_colliders, 4,
        "the emptied sky chunks lost their colliders"
    );
    fall(&mut p, 240);
    assert!(p.piece_pose(1).unwrap().0.y > -1900.0, "it fell");
}

/// K6: a platform across the seam (x 192..320, wrapping round the 256 px planet) still holds a rock resting on its
/// far side after 100 seam moves: the sky's colliders move with the seam like the planet's.
#[test]
fn a_sky_platform_across_the_seam_holds_after_100_seam_moves() {
    let w = world_with_platform(192, 320);
    let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
    let rested = drop_rock(&mut p, 32.0, 300);
    assert!((rested.y + 2008.0).abs() < 1.0, "centre {}", rested.y);
    for k in 0..100 {
        p.move_seam((k % 4 + 1) % 4);
        fall(&mut p, 2);
    }
    let now = p.piece_pose(1).unwrap().0;
    assert!(
        (now.y - rested.y).abs() < 0.05 && (now.x - rested.x).abs() < 0.05,
        "{rested:?} → {now:?}"
    );
}

/// K6: ghost terrain (the seam window's last fallback) copies a column's sky chunks too.
#[test]
fn ghost_terrain_copies_sky_chunks() {
    let w = world_with_platform(0, 256);
    let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
    p.build_ghosts();
    // 4 ghost columns × (1 ground chunk + 1 platform chunk).
    assert_eq!(p.ghosts.len(), 8);
}
