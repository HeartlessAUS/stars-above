//! Tests of the whole water rule in a small world (`meet.rs`): bodies thrown into a pool, through the real server tick.
//! The rule's own small functions are tested in `meet.rs`.

use crate::crumble::BodyKind;
use crate::meet::WaterMeet;
use crate::piece::Bitmap;
use crate::{Server, tuning::Tuning};
use proptest::prelude::*;
use sa_world::Material;

/// The pool's surface (y), its left and right edges (x) and its floor: the flat world's ground, so it is 100 px deep.
const SURFACE: i64 = 100;
const POOL: (i64, i64) = (200, 700);
const FLOOR: i64 = 200;

/// A flat world with a walled pool of still water in it, and a square body of `size` px of `material`, its top left
/// corner at `at`, moving at `v` (px/s, y DOWN). Returns the server and the body's id.
fn thrown(
    material: Material,
    size: i64,
    at: (i64, i64),
    v: (f64, f64),
    tune: impl Fn(&mut Tuning),
) -> (Server, u32) {
    thrown_into((material, size), at, v, FLOOR, tune)
}

/// As [`thrown`], into a pool whose floor is at y `floor` (the ground's top, or dug deeper).
fn thrown_into(
    (material, size): (Material, i64),
    at: (i64, i64),
    v: (f64, f64),
    floor: i64,
    tune: impl Fn(&mut Tuning),
) -> (Server, u32) {
    let mut s = Server::new(crate::tests::flat_world());
    tune(&mut s.tuning);
    for y in SURFACE - 40..FLOOR {
        for x in (POOL.0 - 16..POOL.0).chain(POOL.1..POOL.1 + 16) {
            s.world.set(x, y, Material::Stone);
        }
    }
    for y in SURFACE..floor {
        for x in POOL.0..POOL.1 {
            s.world.set(x, y, Material::Water);
        }
    }
    let mut b = Bitmap::new(size, size);
    for (x, y) in (0..size).flat_map(|x| (0..size).map(move |y| (x, y))) {
        b.set(x, y, material as u8);
    }
    let t = s.tuning;
    let id = (s.crumble).add_body(b, at, BodyKind::Debris, &s.materials, &t, &s.world);
    if let Some(p) = s.crumble.physics.as_mut() {
        p.set_velocity_px(id, v);
    }
    (s, id)
}

/// The body's velocity now (px/s, y DOWN).
fn speed(s: &Server, id: u32) -> (f64, f64) {
    let m = (s.crumble.physics.as_ref()).and_then(|p| p.piece_motion(id));
    m.map_or((0.0, 0.0), |m| (m.vx, m.vy))
}

/// Everything slow is exactly as it was: a planks block set down on the water at its floating depth bobs and drifts by
/// the very same bits with the new rule and the old one, and nothing is billed. With the meet speed at 5 px/s the bob
/// reaches it and the two part (so the test would notice).
#[test]
fn floating_bobbing_and_drifting_are_bit_for_bit_as_before() {
    let run = |meet: WaterMeet, from: f64| {
        let tune = move |t: &mut Tuning| {
            t.floating.water_meet = meet;
            t.floating.meet_speed = from;
        };
        // A few px too high and drifting at 60 px/s: it drops in, bobs and drifts.
        let (mut s, id) = thrown(Material::Crate, 16, (400, SURFACE - 14), (60.0, 0.0), tune);
        let mut seen = Vec::new();
        let mut top = 0.0f64;
        for _ in 0..240 {
            s.tick();
            let v = speed(&s, id);
            top = top.max(v.0.hypot(v.1));
            seen.push((v.0.to_bits(), v.1.to_bits()));
        }
        (seen, top, s.crumble_stats().plough.water_px)
    };
    let (new, top, met) = run(WaterMeet::MassMet, 120.0);
    let (old, _, _) = run(WaterMeet::Today, 120.0);
    assert!((30.0..120.0).contains(&top), "it moves, slowly: {top}");
    assert!(new == old, "the same bits");
    assert_eq!(met, 0);
    let (low, _, met) = run(WaterMeet::MassMet, 5.0);
    assert!(low != old && met > 0, "the bob reaches 5 px/s");
}

/// Hearty's rule: a stone block ploughs on through water that stops a planks block of the same size; with the old rule
/// the two are slowed alike.
#[test]
fn a_heavy_block_ploughs_on_and_a_light_one_stops() {
    let kept = |material: Material, meet: WaterMeet| {
        let tune = move |t: &mut Tuning| t.floating.water_meet = meet;
        let (mut s, id) = thrown(material, 16, (260, SURFACE + 20), (500.0, 0.0), tune);
        for _ in 0..10 {
            s.tick();
        }
        speed(&s, id).0
    };
    let (stone, planks) = (
        kept(Material::Stone, WaterMeet::MassMet),
        kept(Material::Crate, WaterMeet::MassMet),
    );
    assert!(stone >= 1.5 * planks, "stone {stone}, planks {planks}");
    println!("mass met, 10 ticks after 500 px/s: stone {stone:.0}, planks {planks:.0} px/s");
    let (stone, planks) = (
        kept(Material::Stone, WaterMeet::Today),
        kept(Material::Crate, WaterMeet::Today),
    );
    println!("today: stone {stone:.0}, planks {planks:.0} px/s");
    assert!(stone < 1.5 * planks, "before: {stone} and {planks}");
}

/// Throw a body and check every tick: no water or stone made or lost, the ledger balanced, the water never billing it
/// for more than it has, and (while nothing solid touches it) never thrown back. Returns what was met.
fn dives_cleanly(
    material: Material,
    size: i64,
    at: (i64, i64),
    v: (f64, f64),
) -> Result<u64, String> {
    let (mut s, id) = thrown(material, size, at, v, |_| {});
    let at_floor = |s: &Server| s.crumble.pieces()[&id].bounds().3 >= FLOOR - TOUCH;
    for tick in 0..40 {
        let (before, touched) = (speed(&s, id), at_floor(&s));
        s.tick();
        if let Some(m) = s.conservation().mismatches.first() {
            return Err(format!("tick {tick}: {} made or lost", m.material.name()));
        }
        let plough = s.crumble_stats().plough;
        if plough.ledger.err > 1e-6 {
            let err = plough.ledger.err;
            return Err(format!("tick {tick}: ledger off by {err}"));
        }
        let now = speed(&s, id);
        let mass = (s.crumble.physics.as_ref()).and_then(|p| p.piece_motion(id));
        let has = mass.map_or(0.0, |m| m.mass) * now.0;
        if plough.ledger.owed.0 > has.max(0.0) + 1e-6 {
            let owed = plough.ledger.owed.0;
            return Err(format!("tick {tick}: owes {owed}, but it has {has}"));
        }
        // Sideways nothing but water slows it here: it starts far from the pool's walls, and these ticks it was clear of
        // the floor. (A tilted block that lands on a corner does tip back over it: the next test.)
        let clear = !touched && !at_floor(&s);
        if clear && before.0 > 1.0 && now.0 < -1.0 {
            return Err(format!("tick {tick}: thrown back, {before:?} to {now:?}"));
        }
    }
    Ok(s.crumble_stats().plough.water_px)
}

/// How near the floor (px) a body may touch it within a tick at the end of a dive.
const TOUCH: i64 = 4;

/// Fix run 22: the random dive that looked like water throwing a block back. It is the FLOOR: the block comes down tilted
/// 15°, lands on its leading corner and tips back over it (10 px/s one way, 20 the other, within the tick), as a real one
/// would. In a pool deep enough never to land, the same dive is only ever slowed, to a standstill.
#[test]
fn a_slanted_dive_is_only_slowed_by_the_water_and_tips_back_off_the_floor() {
    let v = (624.0 * 1.13f64.cos(), 624.0 * 1.13f64.sin());
    let block = (Material::Stone, 22);
    let dive = |floor: i64| {
        let at = (280, SURFACE - 22 - 4);
        let (mut s, id) = thrown_into(block, at, v, floor, |_| {});
        let mut seen = Vec::new();
        for _ in 0..90 {
            s.tick();
            let low = s.crumble.pieces().get(&id).map_or(floor, |p| p.bounds().3);
            seen.push((speed(&s, id).0, low));
        }
        seen
    };
    let shallow = dive(FLOOR);
    let turned = (shallow.windows(2)).position(|w| w[0].0 > 1.0 && w[1].0 < -1.0);
    let turned = turned.expect("this dive does turn round");
    assert!(
        shallow[turned].1 >= FLOOR - TOUCH,
        "it turned at the floor: {:?}",
        &shallow[turned..turned + 2]
    );
    let deep = dive(400);
    let slowest = deep.iter().map(|s| s.0).fold(f64::MAX, f64::min);
    let lowest = deep.iter().map(|s| s.1).max().unwrap_or(0);
    assert!(lowest < 400 - TOUCH, "it never lands: {lowest}");
    assert!(slowest > -1.0, "the water alone never turns it: {slowest}");
}

/// The proptest's world really does what it says: a stone block dropped in at an angle meets hundreds of water pixels.
#[test]
fn the_dive_world_really_dives() {
    let met = dives_cleanly(Material::Stone, 16, (300, SURFACE - 30), (300.0, 400.0)).unwrap();
    assert!(met > 200, "met {met}");
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 12, ..ProptestConfig::default() })]
    #[test]
    fn dives_keep_the_water_and_the_momentum(
        heavy in any::<bool>(),
        size in 6i64..28,
        x in 280i64..380,
        up in 4i64..60,
        speed in 100.0f64..900.0,
        angle in 0.1f64..1.4,
    ) {
        let material = if heavy { Material::Stone } else { Material::Crate };
        let v = (speed * angle.cos(), speed * angle.sin());
        let r = dives_cleanly(material, size, (x, SURFACE - size - up), v);
        prop_assert!(r.is_ok(), "{:?}", r);
    }
}
