//! Tests for the shelter map: what shelters you, and the required property test (the map kept up to date by small
//! steps is always exactly the map read afresh, and both match a slow, separately written reading of the world).

use super::*;
use proptest::prelude::*;
use sa_world::LOOSE;

/// Four chunks round and three deep: small enough that random edits often meet, and that the seam is near everything.
const SMALL: WorldSize = WorldSize {
    chunks_x: 4,
    chunks_y: 3,
};

/// The default settings.
const REACH: ShelterReach = ShelterReach {
    wall_px: 96.0,
    roof_px: 256.0,
};

/// Air above a stone floor at row 150.
fn floor_world() -> World {
    let mut w = World::new_filled(SMALL, 1, Material::Air);
    fill(&mut w, 0, 150, SMALL.width_px(), 42, Material::Stone);
    w
}

fn fill(w: &mut World, x0: i64, y0: i64, wide: i64, tall: i64, m: Material) {
    for y in y0..y0 + tall {
        for x in x0..x0 + wide {
            w.set(x, y, m);
        }
    }
}

/// The highest solid row above `row` in column `x`, at most `up` px above it, read pixel by pixel straight from the
/// world (shares no code with the map).
fn slow_top(w: &World, x: i64, row: i64, up: i64) -> Option<i64> {
    (row - up..row).find(|&y| !matches!(w.get(x, y), Material::Air | Material::Water))
}

/// The open share at (x, y), the slow way: every column upwind one at a time, each 8 px group as tall as its tallest
/// column (shares no code with the map).
fn slow_share(w: &World, x: f64, y: f64, blows: f64, reach: ShelterReach) -> f64 {
    let (col, row, up) = (x.floor() as i64, y.floor() as i64, reach.roof_px as i64);
    if slow_top(w, col, row, up).is_some() {
        return 0.0;
    }
    let right = blows > 0.0;
    let mut share = 1.0f64;
    let mut c = col;
    for _ in 0..reach.wall_px as i64 + 24 {
        c += if right { -1 } else { 1 };
        let start = c.div_euclid(8) * 8;
        let (top, edge) = if start == col.div_euclid(8) * 8 {
            (slow_top(w, c, row, up), if right { c + 1 } else { c })
        } else {
            let tallest = (start..start + 8).filter_map(|k| slow_top(w, k, row, up));
            (tallest.min(), if right { start + 8 } else { start })
        };
        if let Some(top) = top {
            let reaches = (8.0 * (row - top) as f64).min(reach.wall_px);
            share = share.min((x - edge as f64).abs() / reaches);
        }
    }
    share
}

/// One random edit: a block of something (or of air: a dig) put anywhere, or a whole chunk replaced at once as a message
/// from the server does it.
#[derive(Clone, Debug)]
enum Edit {
    Block(i64, i64, i64, i64, u8),
    Chunk(i64, i64, u8),
}

/// What an edit writes: mostly air (digs) and solids, some water (which shelters nobody) and loose crumbs.
fn any_cell() -> impl Strategy<Value = u8> {
    prop_oneof![
        5 => Just(Material::Air as u8),
        3 => Just(Material::Stone as u8),
        1 => Just(Material::Water as u8),
        1 => Just(Material::Dirt as u8 | LOOSE),
    ]
}

/// Edits anywhere: x running past both ends of the strip (it wraps), y from well up in the sky down to the bottom.
fn any_edit() -> impl Strategy<Value = Edit> {
    let (w, h) = (SMALL.width_px(), SMALL.height_px());
    prop_oneof![
        3 => (-20..w + 20, -20..h - 1, 1i64..40, 1i64..90, any_cell())
            .prop_map(|(x, y, a, b, c)| Edit::Block(x, y, a, b, c)),
        3 => (-20..w + 20, -500i64..0, 1i64..40, 1i64..90, any_cell())
            .prop_map(|(x, y, a, b, c)| Edit::Block(x, y, a, b, c)),
        1 => (-1i64..5, -6i64..3, any_cell()).prop_map(|(x, y, c)| Edit::Chunk(x, y, c)),
    ]
}

fn apply(w: &mut World, e: &Edit) {
    match *e {
        Edit::Block(x, y, wide, tall, c) => {
            for py in y..(y + tall).min(w.size().height_px()) {
                for px in x..x + wide {
                    w.set_cell(px, py, c);
                }
            }
        }
        Edit::Chunk(cx, cy, c) => {
            w.set_chunk_cells(cx, cy, &vec![c; (CHUNK_PX * CHUNK_PX) as usize]);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// REQUIRED (the plan's rule for every incremental algorithm): after each of a random run of digs and builds, on
    /// the planet and in the sky, the map that only read what changed is the map made from scratch, bit for bit; and it
    /// gives the slow reading's answers, for random roof reaches, both wind directions and both sides of the seam.
    #[test]
    fn the_map_kept_up_to_date_is_always_a_fresh_one(
        edits in prop::collection::vec((any_edit(), any::<bool>()), 1..14),
        spots in prop::collection::vec((-40.0f64..300.0, -450.0f64..190.0, any::<bool>()), 8),
        roof_px in 0.0f64..400.0,
    ) {
        let mut w = floor_world();
        let mut map = ShelterMap::of(&w);
        for (e, look) in &edits {
            apply(&mut w, e);
            // Sometimes several edits pile up before the map looks (the wind may not have blown for a while).
            if *look {
                map.update(&w);
                prop_assert!(map == ShelterMap::of(&w), "after {:?}", e);
            }
        }
        map.update(&w);
        prop_assert!(map == ShelterMap::of(&w), "at the end");
        prop_assert_eq!(map.update(&w), ShelterWork::default(), "nothing left to do");
        let reach = ShelterReach { wall_px: 60.0, roof_px };
        // The random spots, and the same heights right beside the seam.
        for (k, &(x, y, right)) in spots.iter().enumerate() {
            let blows = if right { 1.0 } else { -1.0 };
            for x in [x, k as f64 * 1.7, SMALL.width_px() as f64 - 0.5 - k as f64 * 1.7] {
                let (got, want) = (map.open_share(x, y, blows, reach), slow_share(&w, x, y, blows, reach));
                prop_assert!((got - want).abs() < 1e-9, "({}, {}) blowing {}: {} not {}", x, y, blows, got, want);
            }
        }
    }
}

/// The two quick comparisons agree with the game's own "is it solid" for every material with every flag.
#[test]
fn solid_means_what_the_material_says() {
    for m in Material::ALL {
        for flags in [0, LOOSE, sa_world::FIXED, sa_world::HELD] {
            assert_eq!(is_solid(m as u8 | flags), m.is_solid(), "{m:?} {flags:#x}");
        }
    }
}

/// A cave, a room and the space under a platform get no wind; water overhead is no roof.
#[test]
fn under_a_roof_there_is_no_wind() {
    let mut w = floor_world();
    fill(&mut w, 100, 160, 20, 10, Material::Air); // a cave in the floor
    fill(&mut w, 40, 100, 24, 8, Material::Stone); // a platform
    fill(&mut w, 200, 90, 24, 8, Material::Water);
    let map = ShelterMap::of(&w);
    let share = |x: f64, y: f64| map.open_share(x, y, 1.0, REACH);
    assert_eq!(share(110.0, 165.0), 0.0, "in the cave");
    assert_eq!(share(50.0, 140.0), 0.0, "under the platform");
    assert_eq!(share(50.0, 95.0), 1.0, "on top of it");
    assert_eq!(share(210.0, 140.0), 1.0, "under falling water");
}

/// A platform in orbit (or just further up than the roof reach) leaves the ground windy, and doesn't hide a nearer
/// roof under it either; at the reach exactly it still counts.
#[test]
fn a_roof_too_far_up_does_not_count() {
    let mut w = floor_world();
    fill(&mut w, 60, -5_000, 40, 8, Material::Stone);
    let mut map = ShelterMap::of(&w);
    let share = |map: &ShelterMap, y: f64| map.open_share(80.0, y, 1.0, REACH);
    assert_eq!(share(&map, 140.0), 1.0, "a station far overhead");
    assert_eq!(share(&map, -4_900.0), 0.0, "right under the station");
    fill(&mut w, 60, 100, 40, 8, Material::Stone);
    map.update(&w);
    assert_eq!(
        share(&map, 140.0),
        0.0,
        "a roof under the station is a roof"
    );
    let mut w = floor_world();
    fill(&mut w, 60, -108, 40, 1, Material::Stone);
    let map = ShelterMap::of(&w);
    assert_eq!(share(&map, 148.0), 0.0, "256 px up");
    assert_eq!(share(&map, 149.0), 1.0, "257 px up");
    let none = ShelterReach {
        roof_px: 0.0,
        ..REACH
    };
    assert_eq!(map.open_share(80.0, 148.0, 1.0, none), 1.0, "no reach");
}

/// Behind a wall: none right behind it, half at half its reach, all of it past that; nothing on its windward side or
/// above it. A low bump only shelters a little way.
#[test]
fn a_wall_shelters_what_is_downwind_of_it() {
    let mut w = floor_world();
    fill(&mut w, 80, 126, 8, 24, Material::Stone); // 3 blocks tall
    let map = ShelterMap::of(&w);
    let share = |x: f64, y: f64, blows: f64| map.open_share(x, y, blows, REACH);
    assert_eq!(share(88.0, 139.0, 1.0), 0.0, "right behind it");
    assert!((share(88.0 + 48.0, 139.0, 1.0) - 0.5).abs() < 1e-12);
    assert_eq!(share(88.0 + 97.0, 139.0, 1.0), 1.0, "past its reach");
    assert_eq!(share(79.0, 139.0, 1.0), 1.0, "its windward side");
    assert_eq!(share(79.0, 139.0, -1.0), 1.0 / 96.0, "the wind turned");
    assert_eq!(share(100.0, 120.0, 1.0), 1.0, "above its top");
    // Looking 2 px under a bump's top: it reaches 16 px, not 96.
    let mut w = floor_world();
    fill(&mut w, 80, 142, 8, 8, Material::Stone);
    let map = ShelterMap::of(&w);
    assert!((map.open_share(96.0, 144.0, 1.0, REACH) - 0.5).abs() < 1e-12);
    assert_eq!(map.open_share(105.0, 144.0, 1.0, REACH), 1.0);
}

/// The planet is round: a wall at its last block shelters its first, and the other way about.
#[test]
fn shelter_reaches_across_the_seam() {
    let mut w = floor_world();
    fill(&mut w, 248, 126, 8, 24, Material::Stone);
    let map = ShelterMap::of(&w);
    assert!((map.open_share(24.0, 139.0, 1.0, REACH) - 0.25).abs() < 1e-12);
    assert_eq!(
        map.open_share(24.0, 139.0, 1.0, REACH),
        map.open_share(24.0 + 256.0, 139.0, 1.0, REACH)
    );
    let mut w = floor_world();
    fill(&mut w, 0, 126, 8, 24, Material::Stone);
    let map = ShelterMap::of(&w);
    assert!((map.open_share(232.0, 139.0, -1.0, REACH) - 0.25).abs() < 1e-12);
}

/// The work is small and exact: nothing changed = nothing read; a dig reads its own chunk and counts its own columns;
/// water moving is read but moves nothing; a new sky chunk is picked up.
#[test]
fn only_changed_chunks_are_read() {
    let mut w = floor_world();
    let mut map = ShelterMap::of(&w);
    assert_eq!(map.update(&w), ShelterWork::default());
    let mut look = |w: &World| {
        let work = map.update(w);
        (work.chunks, work.columns)
    };
    fill(&mut w, 10, 150, 8, 8, Material::Air);
    assert_eq!(look(&w), (1, 8));
    fill(&mut w, 10, 150, 8, 8, Material::Water);
    assert_eq!(look(&w), (1, 0));
    fill(&mut w, 60, 100, 8, 8, Material::Stone); // across a chunk border
    assert_eq!(look(&w), (2, 8));
    fill(&mut w, 70, -300, 8, 8, Material::Stone);
    assert_eq!(look(&w), (1, 8));
    assert_eq!(look(&w), (0, 0));
}
