//! # "May fade" marks only ever sit on crumbs (outside review WS-03)
//!
//! **The bug.** The simulation remembers which crumbs MINING made (only those may fade) as a set of pixel positions.
//! When something outside the simulation removed such a crumb (the vacuum, a dig, a player's feet), its mark stayed
//! on the now-empty pixel. Rubble or a poured crumb later written onto that pixel inherited the mark and faded away,
//! though rubble and poured crumbs must never fade ("nothing made or lost"). Stale marks were saved, too.
//!
//! **The rule these tests hold the simulation to:** a mark sits only on a loose pixel. Two parts keep it true:
//! 1. every crumb pass drops the marks on pixels that aren't loose any more (catches every writer, and old saves);
//! 2. a write from outside the simulation calls `Sim::pixel_written`, which drops the mark at once (a crumb written
//!    between two passes must not inherit it) and lets the crumb pass see a new crumb there.
//!
//! Run: `cargo test -p sa_sim --test fade_marks`.

use sa_sim::{Sim, SimTuning};
use sa_world::{LOOSE, Material, MaterialTable, World, WorldSize};

const DIRT: u8 = Material::Dirt as u8;
const STONE: u8 = Material::Stone as u8;

/// A 4 × 4-chunk world with a stone floor in its bottom 16 rows.
fn floor_world() -> World {
    let size = WorldSize {
        chunks_x: 4,
        chunks_y: 4,
    };
    let mut w = World::new_filled(size, 0, Material::Air);
    for y in 240..256 {
        for x in 0..256 {
            w.set(x, y, Material::Stone);
        }
    }
    w
}

fn fill(w: &mut World, (x0, x1): (i64, i64), (y0, y1): (i64, i64), cell: u8) {
    for y in y0..y1 {
        for x in x0..x1 {
            w.set_cell(x, y, cell);
        }
    }
}

/// Crumbs fade fast (half a second on average), so 20 s of crumb passes fades any marked crumb.
fn fast_fading() -> SimTuning {
    let t = SimTuning {
        crumb_fade_s: 0.5,
        ..SimTuning::default()
    };
    assert!(t.only_mining_crumbs_fade);
    t
}

/// Mining: a 2 × 2 nub at x 108..110, y 103..105 hangs off a block that is mined away, so it becomes 4 mining
/// crumbs, each marked "may fade" (as the crate's own crumb tests do it).
fn mine_a_nub(w: &mut World, sim: &mut Sim, t: &SimTuning) {
    fill(w, (100, 108), (100, 108), DIRT);
    fill(w, (108, 110), (103, 105), DIRT);
    let removed: Vec<(i64, i64)> = (100..108)
        .flat_map(|y| (100..108).map(move |x| (x, y)))
        .collect();
    for &(x, y) in &removed {
        w.set(x, y, Material::Air);
    }
    sim.loosen_strays(w, &MaterialTable::builtin(), t, &removed);
    assert_eq!(sim.fading_crumbs(), 4, "4 mining crumbs");
}

/// Vacuum the nub's 4 crumbs as the server's vacuum does: straight to air, telling the simulation each pixel changed.
fn vacuum_the_nub(w: &mut World, sim: &mut Sim) {
    for y in 103..105 {
        for x in 108..110 {
            w.set_cell(x, y, 0);
            sim.pixel_written(x, y, 0);
        }
    }
}

#[test]
fn a_crumb_pass_drops_marks_left_on_empty_pixels() {
    // Rule 1, on its own: the crumbs are removed WITHOUT telling the simulation (any writer that forgets, or a save
    // made before this fix): the next crumb pass drops the marks.
    let (mut w, t) = (floor_world(), fast_fading());
    let mut sim = Sim::new(w.size());
    mine_a_nub(&mut w, &mut sim, &t);
    fill(&mut w, (108, 110), (103, 105), 0);
    sim.crumb_pass(&mut w, &MaterialTable::builtin(), &t, &[], 30);
    assert_eq!(
        sim.fading_crumbs(),
        0,
        "marks left on pixels that hold no crumb"
    );
}

#[test]
fn rubble_written_where_vacuumed_mining_crumbs_were_never_fades() {
    // The review's probe: the vacuumed spots get rubble (crush.rs writes `cell | LOOSE` straight into the world)
    // before any crumb pass runs. It must stay: rubble never fades.
    let (mut w, t) = (floor_world(), fast_fading());
    let mut sim = Sim::new(w.size());
    mine_a_nub(&mut w, &mut sim, &t);
    vacuum_the_nub(&mut w, &mut sim);
    fill(&mut w, (108, 110), (105, 106), STONE); // a ledge for the rubble to rest on
    for x in 108..110 {
        w.set_cell(x, 104, STONE | LOOSE);
        sim.pixel_written(x, 104, STONE | LOOSE);
    }
    let table = MaterialTable::builtin();
    for tick in (30..=1200).step_by(30) {
        sim.crumb_pass(&mut w, &table, &t, &[], tick);
    }
    let rubble_left = (108..110)
        .filter(|&x| w.get_cell(x, 104) & 0x3f == STONE)
        .count();
    assert_eq!(
        rubble_left, 2,
        "rubble written onto a stale mark faded away"
    );
}

#[test]
fn a_crumb_written_in_place_is_seen_by_the_crumb_pass() {
    // A crumb written where it already rests (pour landing on the floor, crush rubble) never moves, so the simulation
    // never registered its chunk and it never packed. `pixel_written` registers it.
    let (mut w, t) = (floor_world(), fast_fading());
    let mut sim = Sim::new(w.size());
    for y in 232..240 {
        for x in 104..112 {
            w.set_cell(x, y, DIRT | LOOSE);
            sim.pixel_written(x, y, DIRT | LOOSE);
        }
    }
    sim.crumb_pass(&mut w, &MaterialTable::builtin(), &t, &[], 30);
    let firm = (232..240)
        .flat_map(|y| (104..112).map(move |x| (x, y)))
        .filter(|&(x, y)| w.get_cell(x, y) == DIRT)
        .count();
    assert_eq!(firm, 64, "a full cell of landed crumbs packs");
}
