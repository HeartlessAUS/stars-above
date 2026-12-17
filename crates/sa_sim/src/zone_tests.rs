//! Tests for the simulation zone's reach (Spike 1 M1; outside review 2026-12-17, item P-01 / WS-01).
//!
//! **What they check.** The sim steps awake chunks bottom row first, so what is below moves out of the way before
//! what is above falls. With a zone, a far chunk that isn't due this tick is skipped; if a NEAR chunk sat directly
//! above it, its sand would see "solid below" (the far sand that didn't move) and slide sideways in mid-air. Making
//! the zone reach the whole column (near = within the radius in x, any height) means a falling column is never cut
//! by the zone's edge. The probe below is the reviewer's, rewritten to the code standard.

use crate::test_world::{count, fill};
use crate::{Sim, SimTuning, Zone};
use sa_world::{Material, MaterialTable, World, WorldSize};

const SAND: u8 = Material::Sand as u8;

/// An 8 × 160 px sand column in a 256 × 384 px world falls for 60 ticks onto a stone floor, with or without a zone.
/// The zone: one player high above the world (chunk row −1), radius 2 chunks, far chunks due every 4th tick; so with
/// a square zone chunk rows 0–1 are near and rows 2+ far, and the border cuts the column. Returns the most sand ever
/// outside the column's 8 px wide strip in mid-air (the "shed"), and the sand at the end.
fn shed(zone_on: bool) -> (usize, usize) {
    let size = WorldSize {
        chunks_x: 4,
        chunks_y: 6,
    };
    let mut w = World::new_filled(size, 0, Material::Air);
    fill(&mut w, 0, 368, 256, 384, Material::Stone as u8);
    fill(&mut w, 100, 40, 108, 200, SAND); // crosses chunk rows 0..3
    let mut sim = Sim::new(size);
    sim.wake_rect(0, 0, 256, 384);
    let (table, t) = (MaterialTable::builtin(), SimTuning::default());
    let mut worst = 0;
    for tick in 1..=60u64 {
        let zone = Zone {
            centres: vec![(1, -1)],
            radius: 2,
            far_due: tick % 4 == 0,
        };
        sim.set_zone(zone_on.then_some(zone));
        sim.step(&mut w, &table, &t, &[], tick);
        let all = count(&w, 0, 0, 256, 300, |c| c == SAND);
        let own = count(&w, 100, 0, 108, 300, |c| c == SAND);
        worst = worst.max(all - own);
    }
    (worst, count(&w, 0, 0, 256, 384, |c| c == SAND))
}

/// P-01: a zone's edge never makes a falling column shed sand sideways in mid-air (the reviewer measured 333 of
/// 1,280 px shed with a square zone), and no sand is made or lost either way.
#[test]
fn a_zone_edge_never_sheds_a_falling_column() {
    let (no_zone, total_a) = shed(false);
    let (zone, total_b) = shed(true);
    assert_eq!((total_a, total_b), (1280, 1280), "nothing made or lost");
    assert_eq!(no_zone, 0, "no zone: no shed");
    assert_eq!(zone, 0, "with the zone: worst mid-air shed {zone} px");
}

/// The zone reaches the whole column: a chunk far above or below a player, within the radius across, is near; one
/// further across is far (x wraps round the planet).
#[test]
fn the_zone_reaches_the_whole_column() {
    let z = Zone {
        centres: vec![(10, -22)],
        radius: 4,
        far_due: false,
    };
    assert!(z.near(10, 31, 128), "straight below, 53 rows down");
    assert!(z.near(14, 0, 128), "4 across");
    assert!(!z.near(15, -22, 128), "5 across");
    let edge = Zone {
        centres: vec![(126, -22)],
        radius: 4,
        far_due: false,
    };
    assert!(
        edge.near(2, 5, 128),
        "x wraps: chunk 2 is 4 away the short way"
    );
    assert!(!edge.near(3, 5, 128), "x wraps: chunk 3 is 5 away");
}
