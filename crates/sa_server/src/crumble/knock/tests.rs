//! Tests for `knock.rs`: what is knocked loose, what never is, and that nothing is made or lost on the way.

use crate::Server;
use crate::crumble::BodyKind;
use crate::piece::Bitmap;
use proptest::prelude::*;
use sa_world::{LOOSE, Material};

/// The ground's top row in `flat_world` (dirt below it, air above).
const GROUND: i64 = 200;

fn block(w: i64, h: i64, m: Material) -> Bitmap {
    let mut b = Bitmap::new(w, h);
    for (x, y) in (0..w).flat_map(|x| (0..h).map(move |y| (x, y))) {
        b.set(x, y, m as u8);
    }
    b
}

/// A flat world with a piece (`w` × `h` px of planks) lying on the ground at `x`, settled.
fn with_settled(x: i64, w: i64, h: i64) -> Server {
    let mut s = Server::new(crate::tests::flat_world());
    drop_and_settle(&mut s, (x, GROUND - h), w, h);
    s
}

/// Put a piece of planks down at `at` (its top-left) and wait until it has settled.
fn drop_and_settle(s: &mut Server, at: (i64, i64), w: i64, h: i64) {
    let id = add(s, at, block(w, h, Material::Crate));
    for _ in 0..120 {
        s.tick();
        if !s.crumble.pieces.contains_key(&id) {
            return;
        }
    }
    panic!("it never settled");
}

fn add(s: &mut Server, at: (i64, i64), b: Bitmap) -> u32 {
    let t = s.tuning;
    (s.crumble).add_body(b, at, BodyKind::Debris, &s.materials, &t, &s.world)
}

/// Throw a 24 px stone block (about 23 kg) from `at` at `v` px/s.
fn throw(s: &mut Server, at: (i64, i64), v: (f64, f64)) -> u32 {
    let id = add(s, at, block(24, 24, Material::Stone));
    (s.crumble.physics.as_mut().unwrap()).set_velocity_px(id, v);
    id
}

fn knocked(s: &Server) -> u64 {
    s.crumble_stats().knock.loosened
}

/// Every material's total but air's (the air a flying piece leaves behind isn't matter).
fn totals(s: &Server) -> Vec<u64> {
    s.material_totals()[1..].to_vec()
}

/// Is there still planks in the world's block (bx, by)?
fn planks_at(s: &Server, x: i64, y: i64) -> bool {
    s.world().get(x, y) == Material::Crate
}

/// The point of the slice: a settled 8 px block no longer stops a fast body: it is broken loose, thrown ahead, and the
/// body keeps nearly all its speed. With the rule off it stops dead (the old world). Nothing is made or lost.
#[test]
fn a_fast_body_knocks_a_settled_block_loose_and_hardly_slows() {
    let run = |on: bool| {
        let mut s = with_settled(400, 8, 8);
        assert_eq!(s.crumble_stats().knock.remembered, 1);
        s.tuning.bodies.knock_loose = on;
        let id = throw(&mut s, (350, GROUND - 26), (400.0, 0.0));
        let before = totals(&s);
        let mut events = Vec::new();
        for _ in 0..8 {
            s.tick();
            events.extend(s.crumble_stats().knock.event);
        }
        assert_eq!(totals(&s), before, "nothing made or lost");
        let v = s.crumble.pieces[&id].motion.vx;
        (v, planks_at(&s, 404, GROUND - 4), events)
    };
    let (v, still_there, events) = run(true);
    assert!(v > 350.0 && !still_there, "keeps its speed: {v}");
    assert_eq!(events.len(), 1, "{events:?}");
    let e = events[0];
    assert!(
        e.px == 64 && (e.kg - 0.7).abs() < 0.01 && e.speed > 390.0,
        "{e:?}"
    );
    let (v, still_there, events) = run(false);
    assert!(
        v < 40.0 && still_there && events.is_empty(),
        "stopped dead: {v}"
    );
}

/// Slow bumping leaves settled debris alone, and so does coming down on it (with `knock_from_above` on it doesn't).
#[test]
fn slow_bumps_and_landings_leave_settled_debris_alone() {
    let run = |at: (i64, i64), v: (f64, f64), from_above: bool| {
        let mut s = with_settled(400, 8, 8);
        s.tuning.bodies.knock_from_above = from_above;
        throw(&mut s, at, v);
        for _ in 0..30 {
            s.tick();
        }
        (knocked(&s), planks_at(&s, 404, GROUND - 4))
    };
    let beside = (374, GROUND - 25);
    assert_eq!(run(beside, (100.0, 0.0), false), (0, true), "a slow bump");
    assert_eq!(run(beside, (200.0, 0.0), false).0, 1, "a fast one");
    let above = (392, GROUND - 60);
    assert_eq!(run(above, (0.0, 300.0), false), (0, true), "landing on it");
    assert_eq!(run(above, (0.0, 300.0), true).0, 1, "with the setting on");
}

/// What changes a remembered piece into landscape, and what doesn't. Dug, filled, built on or packed over: it stops the
/// body like any ground. Crumbs, sand and water in and round it: still debris. More debris lying on it: still debris.
#[test]
fn changed_or_built_on_debris_is_landscape_but_loose_stuff_beside_it_is_not() {
    let run = |change: &dyn Fn(&mut Server)| {
        let mut s = with_settled(400, 16, 8);
        change(&mut s);
        let c = s.crumble_stats().knock.changed;
        throw(&mut s, (350, GROUND - 26), (400.0, 0.0));
        for _ in 0..8 {
            s.tick();
        }
        let k = s.crumble_stats().knock;
        (k.loosened, k.changed - c)
    };
    let set = |x: i64, y: i64, cell: u8| {
        move |s: &mut Server| {
            s.world.set_cell(x, y, cell);
        }
    };
    let (stone, sand, crumb) = (
        Material::Stone as u8,
        Material::Sand as u8,
        Material::Dirt as u8 | LOOSE,
    );
    let top = GROUND - 8;
    assert_eq!(run(&|_| {}), (1, 0), "as it settled");
    assert_eq!(run(&set(410, top + 3, 0)), (0, 1), "a pixel dug out");
    assert_eq!(run(&set(410, top + 3, stone)), (0, 1), "a pixel swapped");
    assert_eq!(run(&set(410, top - 1, stone)), (0, 1), "built on");
    assert_eq!(run(&set(416, top + 4, stone)), (0, 1), "built against");
    assert_eq!(run(&set(410, top - 1, crumb)), (1, 0), "a crumb on it");
    assert_eq!(run(&set(416, GROUND - 1, sand)), (1, 0), "sand beside it");
    let water = Material::Water as u8;
    assert_eq!(run(&set(416, GROUND - 1, water)), (1, 0), "water beside it");
    let pile = |s: &mut Server| drop_and_settle(s, (408, GROUND - 16), 8, 8);
    let (loosened, changed) = run(&pile);
    assert!(
        loosened >= 1 && changed == 0,
        "debris on debris: {loosened} {changed}"
    );
}

/// Only a piece that settled WHOLE and alone in its blocks is remembered: not one bigger than the line, not one that
/// shares a block with the ground's own pixels, not one the server takes back (it had cargo), and never the landscape.
#[test]
fn only_small_whole_pieces_are_remembered_and_the_landscape_never_is() {
    let remembered = |s: &Server| s.crumble_stats().knock.remembered;
    assert_eq!(remembered(&with_settled(400, 32, 32)), 1, "16 blocks");
    assert_eq!(remembered(&with_settled(400, 40, 32)), 0, "20 blocks");
    // A bump of the ground's own: planks pixels in the block the piece will settle into.
    let mut w = crate::tests::flat_world();
    for y in GROUND - 8..GROUND {
        w.set_cell(407, y, Material::Dirt as u8);
    }
    let mut s = Server::new(w);
    drop_and_settle(&mut s, (400, GROUND - 17), 7, 8);
    assert_eq!(remembered(&s), 0, "shares its block with the ground");
    // The same block made of planks, but built (it never was a piece): nothing to knock loose.
    let mut w = crate::tests::flat_world();
    w.fill_block(50, 24, Material::Crate);
    let mut s = Server::new(w);
    throw(&mut s, (350, GROUND - 26), (400.0, 0.0));
    for _ in 0..8 {
        s.tick();
    }
    assert!(planks_at(&s, 404, GROUND - 4) && knocked(&s) == 0);
}

/// A body that settles with cargo or room water in it isn't remembered (its load lies loose in the world by then, so it
/// must not come back as an empty one); the same hollow raft settling empty and dry is.
#[test]
fn a_body_that_settles_loaded_is_not_remembered() {
    for (sand, water, want) in [(0, 0, 1), (50, 0, 0), (0, 200, 0)] {
        let mut s = Server::new(crate::tests::flat_world());
        s.tuning.bodies.knock_max_blocks = 64; // the raft is bigger than 16 blocks
        s.tuning.bodies.rooms_stay_body = false; // (Spike 1 M4 slice 2b: or it never settles at all)
        let id = s
            .add_loose_layout(&["RAFT".to_string()], (64, 168))
            .unwrap();
        s.tick();
        // 100 = the first loose piece, as the test tools name it.
        s.fill_cargo(100, 1, sa_net::CargoGrain::Sand, sand);
        s.fill_room(100, 1, water);
        let mut ticks = 0;
        while s.pieces().contains_key(&id) {
            s.tick();
            ticks += 1;
            assert!(ticks < 300, "it never settled");
        }
        let k = s.crumble_stats().knock;
        assert_eq!(k.remembered, want, "{sand} px of sand, {water} of water");
    }
}

/// The memory's size: the oldest are forgotten first, and switching the rule off forgets them all.
#[test]
fn a_full_memory_forgets_the_oldest() {
    let mut s = Server::new(crate::tests::flat_world());
    s.tuning.bodies.knock_memory = 2;
    for x in [200, 300, 400] {
        drop_and_settle(&mut s, (x, GROUND - 8), 8, 8);
    }
    let k = s.crumble_stats().knock;
    assert_eq!((k.remembered, k.crowded_out), (2, 1));
    let blocks: Vec<i64> = s.crumble.knock.at.keys().map(|b| b.0).collect();
    assert_eq!(blocks, vec![300 / 8, 400 / 8], "x 200 was the oldest");
    s.tuning.bodies.knock_loose = false;
    s.tick();
    assert_eq!(s.crumble_stats().knock.remembered, 0);
}

/// A piece lying across the planet's wrap seam is remembered and knocked loose in one piece.
#[test]
fn a_piece_across_the_wrap_seam_comes_loose_whole() {
    let mut s = with_settled(-8, 16, 8);
    assert_eq!(s.crumble_stats().knock.remembered, 1);
    throw(&mut s, (-60, GROUND - 26), (400.0, 0.0));
    let before = totals(&s);
    for _ in 0..8 {
        s.tick();
    }
    let k = s.crumble_stats().knock;
    assert_eq!((k.loosened, k.loosened_px), (1, 128));
    assert_eq!(totals(&s), before);
}

/// With the piece limit reached nothing more is broken loose (counted), and the body that hits it is noted as blocked
/// by settled debris (detector #33's fact).
#[test]
fn a_full_piece_limit_refuses_and_the_stop_is_noted() {
    let mut s = with_settled(400, 8, 8);
    s.tuning.max_pieces = 1;
    s.tuning.max_permanent_pieces = 0;
    throw(&mut s, (350, GROUND - 26), (400.0, 0.0));
    let mut blocked = Vec::new();
    for _ in 0..8 {
        s.tick();
        blocked.extend(s.crumble_stats().knock.blocked);
    }
    let k = s.crumble_stats().knock;
    assert!(k.loosened == 0 && k.refused > 0, "{k:?}");
    // 125 px/s, not 0: it is hit low, so it tips over the block it couldn't knock away.
    assert!(
        blocked.iter().any(|b| b.from > 390.0 && b.to < 150.0),
        "{blocked:?}"
    );
}

/// Throw bodies into a row of settled debris on bumpy ground and check every tick: each material's count exact, and
/// every firm pixel of the ground as it was at the start (nothing of the landscape ever comes loose). Returns how many
/// pieces were knocked loose, or the first broken rule.
fn landscape_stays(
    bumps: &[i64],
    debris: &[(i64, i64, i64)],
    throws: &[(f64, f64)],
) -> Result<u64, String> {
    let mut w = crate::tests::flat_world();
    for (i, &h) in bumps.iter().enumerate() {
        for by in 0..h {
            w.fill_block(40 + 7 * i as i64, 24 - by, Material::Dirt); // before the server, so its physics knows them
        }
    }
    let mut s = Server::new(w);
    let ground = |s: &Server| -> Vec<(i64, i64)> {
        (GROUND - 40..GROUND + 16)
            .flat_map(|y| (240..760).map(move |x| (x, y)))
            .filter(|&(x, y)| s.world().get_cell(x, y) == Material::Dirt as u8)
            .collect()
    };
    let start = ground(&s);
    for &(x, w, h) in debris {
        add(&mut s, (x, GROUND - 60 - h), block(w, h, Material::Crate));
        for _ in 0..70 {
            s.tick();
        }
    }
    for &(vx, vy) in throws {
        // Low, so it meets what lies on the ground; clear of the debris on either side (x 280 to 730).
        let from = if vx > 0.0 { 250 } else { 740 };
        throw(&mut s, (from, GROUND - 30), (vx, vy));
        let total = totals(&s);
        for tick in 0..60 {
            s.tick();
            if totals(&s) != total {
                return Err(format!("tick {tick}: a pixel was made or lost"));
            }
            if let Some(p) =
                (start.iter()).find(|&&(x, y)| s.world().get_cell(x, y) != Material::Dirt as u8)
            {
                return Err(format!("tick {tick}: the ground's own pixel {p:?} is gone"));
            }
        }
    }
    Ok(knocked(&s))
}

/// The proptest's world really knocks debris loose (so its checks aren't empty).
#[test]
fn the_proptest_world_really_knocks_debris_loose() {
    let debris = [(320, 8, 8), (420, 16, 8), (500, 16, 16)];
    let n = landscape_stays(&[1, 0, 2], &debris, &[(500.0, 60.0), (-500.0, 60.0)]).unwrap();
    assert!(n >= 1, "{n} knocked loose");
}

/// A piece's side (px): whole blocks three times out of four.
fn side() -> impl Strategy<Value = i64> {
    prop_oneof![3 => (1i64..4).prop_map(|b| b * 8), 1 => 6i64..30]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 16, ..ProptestConfig::default() })]
    #[test]
    fn knocking_never_takes_the_landscape_and_never_makes_or_loses_a_pixel(
        bumps in proptest::collection::vec(0i64..3, 0..6),
        // Mostly whole blocks: a piece with half-empty edge blocks usually crumbles when it settles, so isn't remembered.
        debris in proptest::collection::vec((280i64..700, side(), side()), 2..6),
        throws in proptest::collection::vec((prop_oneof![-800.0f64..-300.0, 300.0f64..800.0], -100.0f64..100.0), 1..4),
    ) {
        let r = landscape_stays(&bumps, &debris, &throws);
        prop_assert!(r.is_ok(), "{:?}", r);
    }
}
