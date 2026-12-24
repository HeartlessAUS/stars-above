//! Tests for `apart.rs`: groups of pieces that can touch take their own substeps, and far ones never notice.

use super::*;
use crate::physics::PieceMotion;
use crate::piece::{Bitmap, Pose as PiecePose};
use sa_world::{Material, MaterialTable, World, WorldSize};

const DT: f64 = 1.0 / 60.0;

/// One test piece: (id, x, y, speed right, speed down).
type Start = (u32, f64, f64, f64, f64);

/// A 16 × 4-chunk world (1,024 × 256 px): air above row 192, stone below, with these 16 × 16 px stone pieces in it.
fn with_pieces(pieces: &[Start], apart: bool) -> Physics {
    let size = WorldSize {
        chunks_x: 16,
        chunks_y: 4,
    };
    let mut w = World::new_filled(size, 0, Material::Air);
    for (x, y) in (0..1024).flat_map(|x| (192..256).map(move |y| (x, y))) {
        w.set(x, y, Material::Stone);
    }
    let mut p = Physics::new(&w, &MaterialTable::builtin(), 32);
    let mut b = Bitmap::new(16, 16);
    for (x, y) in (0..16).flat_map(|x| (0..16).map(move |y| (x, y))) {
        b.set(x, y, Material::Stone as u8);
    }
    for &(id, x, y, vx, vy) in pieces {
        let pose = PiecePose { x, y, angle: 0.0 };
        p.add_piece(id, &b, pose, 32, 4.0);
        p.place_piece(id, pose, (vx, vy, 0.0));
    }
    p.set_max_substeps(4);
    p.set_substeps_by_reach(true);
    p.set_step_apart(apart);
    p
}

/// A motion's exact numbers, to compare bit for bit.
fn bits(m: PieceMotion) -> [u64; 3] {
    [m.vx, m.vy, m.spin].map(f64::to_bits)
}

/// Groups by reach: two pieces in each other's way are one group, a far one isn't in it, and only groups that need
/// more than one substep are listed.
#[test]
fn pieces_in_each_others_way_are_one_group() {
    let p = with_pieces(
        &[
            (1, 100.0, 170.0, 0.0, 600.0), // about to hit the ground
            (2, 118.0, 170.0, 0.0, 0.0),   // 2 px beside it
            (3, 600.0, 100.0, 0.0, 5.0),   // far away, slow
            (4, 800.0, 180.0, 0.0, 500.0), // far away, fast, 4 px above the ground: its own group
        ],
        true,
    );
    let groups = p.step_groups(DT, &|_| 900.0);
    let ids: Vec<Vec<u32>> = groups.iter().map(|g| g.pieces.clone()).collect();
    assert_eq!(ids, vec![vec![1, 2], vec![4]]);
    assert!(groups.iter().all(|g| (2..=4).contains(&g.n)), "{groups:?}");
}

/// A piece near the ground moves the same, bit for bit, whether or not a fast one lands 500 px away; with one count for
/// the whole world it doesn't (the bug).
#[test]
fn a_far_landing_leaves_a_near_piece_alone() {
    let near: Start = (1, 100.0, 150.0, 20.0, 60.0);
    let far: Start = (2, 600.0, 60.0, 0.0, 700.0);
    let run = |pieces: &[Start], apart: bool| {
        let mut p = with_pieces(pieces, apart);
        (0..120)
            .map(|_| {
                p.step(DT, 900.0);
                bits(p.piece_motion(1).unwrap())
            })
            .collect::<Vec<_>>()
    };
    assert!(run(&[near], true) == run(&[near, far], true), "apart");
    assert!(run(&[near], false) != run(&[near, far], false), "one count");
}

/// A measurement, not a pass mark (S1 finish, `crumbs-on-deck-lift` from tick 5,591): what is left once groups step
/// apart is Rapier's own. The same stack of three pieces, added in the same order with the same ids, places and speeds,
/// falls on the ground in a world where two far pieces were once added and removed, and in one where they weren't.
/// Rapier hands freed numbers out again (its handles), solves contacts in the order of those numbers, and rounds
/// differently: the stacks' speeds part in their last bits. Nothing of ours differs.
///
/// `cargo test --target-dir target/agent -p sa_server --lib rapier_solves -- --ignored --nocapture`
#[test]
#[ignore = "a measurement of the physics engine, not a rule of ours"]
fn rapier_solves_a_stack_in_the_order_of_its_own_numbers() {
    let stack = [(1, 176.0), (2, 159.0), (3, 142.0)];
    let run = |reused: bool| {
        let mut p = with_pieces(&[], true);
        let mut b = Bitmap::new(16, 16);
        for (x, y) in (0..16).flat_map(|x| (0..16).map(move |y| (x, y))) {
            b.set(x, y, Material::Stone as u8);
        }
        let at = |x: f64, y: f64| PiecePose { x, y, angle: 0.02 };
        if reused {
            for id in [8, 9] {
                p.add_piece(id, &b, at(600.0 + 40.0 * id as f64, 100.0), 32, 4.0);
            }
            p.step(DT, 900.0);
            p.remove_piece(8);
            p.remove_piece(9);
        } else {
            p.step(DT, 900.0);
        }
        for (id, y) in stack {
            p.add_piece(id, &b, at(100.0, y), 32, 4.0);
        }
        let numbers: Vec<u32> = (1..=3).map(|i| p.pieces[&i].into_raw_parts().0).collect();
        let moves: Vec<_> = (0..120)
            .map(|_| {
                p.step(DT, 900.0);
                [1, 2, 3].map(|id| bits(p.piece_motion(id).unwrap()))
            })
            .collect();
        (numbers, moves)
    };
    let (fresh, a) = run(false);
    let (reused, b) = run(true);
    let first = a.iter().zip(&b).position(|(x, y)| x != y);
    println!("Rapier's numbers {fresh:?} and {reused:?}: first difference after step {first:?}");
    assert_ne!(fresh, reused);
}

/// I-0161 run 2 S3 (`meet.rs`): the capped water drag, what it took, and last tick's debt act on a piece stepping apart
/// exactly as in the big world: 700 px/s in water with the drag capped at 120 px/s loses 10/s × 120 ÷ 60 = 20 px/s to
/// it (not 117), pays its whole debt, and a slow piece far away is dragged by the plain rule.
#[test]
fn the_water_drag_cap_and_the_debts_act_in_a_group_of_its_own() {
    // At 700 px/s the fast one could reach the ground 11 px below it this tick, which is what makes it step apart; the
    // water and the debt slow it to 650 (10.8 px), so it stops just short.
    let start = [(1, 100.0, 173.0, 0.0, 700.0), (2, 600.0, 60.0, 60.0, 0.0)];
    let run = |apart: bool| {
        let mut p = with_pieces(&start, apart);
        let plan = crate::physics::float::FloatPlan {
            share: 1.0,
            drag_per_s: 10.0,
            drag_top: 120.0,
            ..Default::default()
        };
        p.set_float_plans([(1, plan.clone()), (2, plan)].into_iter().collect());
        let mass = p.piece_motion(1).unwrap().mass;
        let debt = crate::physics::Debt {
            impulse: (0.0, -30.0 * mass), // 30 px/s of its fall, for water it met last tick
            at: (100.0, 173.0),
        };
        p.owe(1, debt);
        p.step(DT, 0.0);
        let (a, b) = (p.piece_motion(1).unwrap(), p.piece_motion(2).unwrap());
        let taken = p.drag_taken(1);
        assert_eq!(p.drag_taken(2), (0.0, 0.0), "slower than the cap");
        assert!((p.stats.plough.paid.1 + 30.0 * mass).abs() < 1e-3 * mass);
        (p.stats.pieces_apart, a.vy, b.vx, taken.1 / mass)
    };
    let (apart, fast, slow, taken) = run(true);
    assert_eq!(
        apart, 1,
        "the fast one steps apart, the far slow one doesn't"
    );
    assert!((fast - 650.0).abs() < 1.0, "700 - 30 - 20: {fast}");
    assert!((taken + 20.0).abs() < 0.1, "what the drag took: {taken}");
    assert!((slow - 50.0).abs() < 0.5, "60 - 10: {slow}");
    let (none, whole, _, whole_taken) = run(false);
    assert_eq!(none, 0);
    assert!((fast - whole).abs() < 0.5 && (taken - whole_taken).abs() < 0.01);
}

/// Nothing gets through anything for being stepped apart: a fast piece stops on the ground, and one fired at a resting
/// piece knocks it on, their momentum kept.
#[test]
fn a_group_still_hits_the_ground_and_its_neighbours() {
    let mut p = with_pieces(&[(1, 100.0, 60.0, 0.0, 900.0)], true);
    for _ in 0..120 {
        p.step(DT, 900.0);
    }
    let y = p.piece_pose(1).unwrap().0.y;
    assert!((y - 184.0).abs() < 1.0, "on the ground at 184: {y}");

    let two = [(1, 100.0, 100.0, 600.0, 0.0), (2, 130.0, 100.0, 0.0, 0.0)];
    let mut p = with_pieces(&two, true);
    let mut most_apart = 0;
    for _ in 0..4 {
        p.step(DT, 0.0);
        most_apart = most_apart.max(p.stats.pieces_apart);
    }
    let vx = |id| p.piece_motion(id).unwrap().vx;
    let (a, b) = (vx(1), vx(2));
    assert_eq!(most_apart, 2, "both in one group");
    assert!(b > 250.0 && b >= a, "knocked on: {a} and {b}");
    assert!((a + b - 600.0).abs() < 10.0, "momentum kept: {a} + {b}");
}
