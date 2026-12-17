//! Tests for the sky in the sand simulation (Spike 1 bridge L1, `sky.rs`). Each one failed before the sky joined the
//! simulation (sky chunks were never stepped: sand poured up there hung in the air for ever).

use crate::test_world::{count, fill, floor_world};
use crate::{Sim, SimTuning, SkySimState};
use sa_world::{Material, MaterialTable, World};

const SAND: u8 = Material::Sand as u8;
const WATER: u8 = Material::Water as u8;
const STONE: u8 = Material::Stone as u8;

/// The floor world (4 × 4 chunks) with a stone platform in the sky: rows −130..−120 (sky chunk rows −3 and −2),
/// x 40..200.
fn sky_world() -> World {
    let mut w = floor_world();
    fill(&mut w, 40, -130, 200, -120, STONE);
    w
}

/// Step every awake chunk until nothing moves (or `max` steps); the steps taken.
fn settle(sim: &mut Sim, w: &mut World, t: &SimTuning, max: u64) -> u64 {
    let table = MaterialTable::builtin();
    for tick in 1..=max {
        sim.step(w, &table, t, &[], tick);
        if sim.active_count() == 0 {
            return tick;
        }
    }
    max
}

/// Sand poured above a sky platform falls onto it, piles up and the simulation goes to sleep, with every pixel kept.
#[test]
fn sand_in_the_sky_falls_onto_a_platform_and_sleeps() {
    let mut w = sky_world();
    fill(&mut w, 100, -300, 116, -284, SAND); // 256 px, 170 px above the platform (sky row −5)
    let mut sim = Sim::new(w.size());
    sim.wake_rect(100, -300, 116, -284);
    let steps = settle(&mut sim, &mut w, &SimTuning::default(), 3000);
    assert!(steps < 3000, "never settled");
    assert_eq!(count(&w, 0, -400, 256, 256, |c| c == SAND), 256, "kept");
    assert_eq!(
        count(&w, 0, -150, 256, -130, |c| c == SAND),
        256,
        "it all rests on the platform (rows −150..−130)"
    );
    assert_eq!(w.count_materials(), w.material_counts(), "the counts agree");
}

/// Sand poured over the platform's edge falls past it, through sky rows into the planet strip, and lands on the floor.
#[test]
fn sand_falls_from_the_sky_down_onto_the_planet() {
    let mut w = sky_world();
    fill(&mut w, 220, -200, 228, -192, SAND); // beside the platform (it ends at x 200)
    let mut sim = Sim::new(w.size());
    sim.wake_rect(220, -200, 228, -192);
    let steps = settle(&mut sim, &mut w, &SimTuning::default(), 3000);
    assert!(steps < 3000, "never settled");
    assert_eq!(
        count(&w, 0, 200, 256, 240, |c| c == SAND),
        64,
        "every grain reached the floor"
    );
}

/// Water spilled on the platform flows along it and off its ends (the sky's water flows pixel by pixel), keeping
/// every pixel.
#[test]
fn water_in_the_sky_flows_and_sleeps() {
    let mut w = sky_world();
    fill(&mut w, 110, -160, 130, -140, WATER); // 400 px resting on the platform
    let mut sim = Sim::new(w.size());
    sim.wake_rect(110, -160, 130, -140);
    let steps = settle(&mut sim, &mut w, &SimTuning::default(), 8000);
    assert!(steps < 8000, "never settled");
    assert_eq!(count(&w, 0, -400, 256, 256, |c| c == WATER), 400);
    assert_eq!(
        count(&w, 0, -400, 256, -130, |c| c == WATER),
        0,
        "it all flowed off the platform"
    );
}

/// A row's gravity is its own: with sky row −5 at a quarter of the planet's gravity, sand there falls about a quarter
/// as far in the same steps as sand on the planet (the planet's chunks still use the planet's g exactly).
#[test]
fn sky_sand_falls_at_its_rows_gravity() {
    let fall = |sky: bool| -> f64 {
        let mut w = floor_world();
        let y0 = if sky { -300 } else { 20 };
        fill(&mut w, 100, y0, 132, y0 + 1, SAND); // one row of 32 grains
        let mut sim = Sim::new(w.size());
        sim.set_sky_gravity(1, vec![0.25; 8]);
        sim.wake_rect(100, y0, 132, y0 + 1);
        let table = MaterialTable::builtin();
        for tick in 1..=12 {
            sim.step(&mut w, &table, &SimTuning::default(), &[], tick);
        }
        let below: i64 = (0..256)
            .flat_map(|x| (y0..y0 + 200).map(move |y| (x, y)))
            .filter(|&(x, y)| w.get_cell(x, y) == SAND)
            .map(|(_, y)| y - y0)
            .sum();
        below as f64 / 32.0
    };
    let (sky, planet) = (fall(true), fall(false));
    assert!(
        (planet - 42.0).abs() < 2.0,
        "the planet: 3.5 px a step, fell {planet:.1}"
    );
    assert!(
        (sky / planet - 0.25).abs() < 0.08,
        "the sky row at 0.25 g: {sky:.1} vs {planet:.1}"
    );
}

/// A sky chunk the world hasn't stored is all air: waking it costs nothing (the step drops it unstepped).
#[test]
fn waking_an_unstored_sky_chunk_steps_nothing() {
    let mut w = floor_world();
    let mut sim = Sim::new(w.size());
    sim.wake_rect(0, -2000, 256, -1800);
    assert!(sim.active_count() > 0, "woken");
    sim.step(
        &mut w,
        &MaterialTable::builtin(),
        &SimTuning::default(),
        &[],
        1,
    );
    assert_eq!(sim.stats.active_chunks, 0, "nothing stepped");
    assert_eq!(sim.active_count(), 0, "and it's asleep again");
    assert!(w.sky().is_empty(), "nothing was stored");
}

/// Saves (the plan's P10): sand mid-fall in the sky, copied through `state` + `sky_state` into a fresh simulation on a
/// copy of the world, carries on exactly as the original (same pixels after 600 more steps).
#[test]
fn a_restored_sky_carries_on_exactly() {
    let mut w = sky_world();
    fill(&mut w, 100, -400, 130, -360, SAND);
    fill(&mut w, 60, -170, 70, -150, SAND | sa_world::LOOSE);
    let table = MaterialTable::builtin();
    let t = SimTuning::default();
    let mut a = Sim::new(w.size());
    a.set_sky_gravity(7, vec![0.6; 10]);
    a.wake_rect(60, -400, 130, -150);
    a.add_crumb(65, -155);
    for tick in 1..=10 {
        a.step(&mut w, &table, &t, &[], tick);
    }
    let sky = a.sky_state();
    assert!(!sky.awake.is_empty(), "still falling when copied: {sky:?}");
    assert!(
        !sky.crumb_chunks.is_empty(),
        "the crumb chunk is remembered"
    );
    assert!(a.state().awake.is_empty(), "nothing awake on the planet");
    let mut w2 = w.clone();
    let mut b = Sim::new(w.size());
    b.set_sky_gravity(7, vec![0.6; 10]);
    b.set_state(&a.state());
    b.set_sky_state(&sky);
    assert_eq!((b.state(), b.sky_state()), (a.state(), a.sky_state()));
    for tick in 11..=610 {
        a.step(&mut w, &table, &t, &[], tick);
        b.step(&mut w2, &table, &t, &[], tick);
    }
    assert_eq!(w.fingerprint(), w2.fingerprint());
    assert_eq!(a.sky_state(), b.sky_state());
}

/// Sky lists from a damaged save (rows at or below y = 0, above the ceiling) are ignored; `set_state` forgets the sky.
#[test]
fn a_damaged_sky_state_is_ignored_and_set_state_forgets_the_sky() {
    let w = floor_world();
    let mut s = Sim::new(w.size());
    s.set_sky_state(&SkySimState {
        awake: vec![(1, -1), (1, 0), (1, 3), (2, -1_000_000)],
        crumb_chunks: vec![(0, -5)],
        held_by_player: vec![(4, vec![(3, -2), (3, 2)]), (5, vec![(0, 9)])],
    });
    assert_eq!(
        s.sky_state(),
        SkySimState {
            awake: vec![(1, -1)],
            crumb_chunks: vec![(0, -5)],
            held_by_player: vec![(4, vec![(3, -2)])],
        }
    );
    s.set_state(&s.state());
    assert_eq!(s.sky_state(), SkySimState::default(), "forgotten");
}
