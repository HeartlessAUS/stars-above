//! Tests for room cargo on the server (plan G-0056 slice 1): grains straight above a roof hole fall into the hold and
//! lie on its floor; `cargo.model: today` keeps them out (the old way); a grain entering a full room swaps with one
//! pixel of its water (mutation check 3 of the plan: drop the swap and `room_water_never_overlaps_cargo` fails);
//! `FillCargo` pushes out water that no longer fits; a pixel dug from inside a room becomes cargo. Totals exact in
//! every one.

use super::*;
use crate::cargo_tuning::{CargoModel, DigInside};
use crate::ship::ShipPlan;

/// The tiny ship (`ship/layout.rs` TINY_SHIP: 56 × 40 px; its hold, room 2, is picture px 32..48 × 8..32) resting on
/// the flat test world's ground (from row 200, bedrock below, so it holds), top-left at world (100, 160), ticked 30
/// times. Returns (server, ship id).
fn parked_ship() -> (Server, u32) {
    let mut s = Server::new(crate::tests::flat_world());
    let plan = ShipPlan {
        top_left: (100, 160),
        with_crate: false,
        layout: Vec::new(),
    };
    let (id, _) = s.add_ship(&plan).unwrap();
    for _ in 0..30 {
        s.tick();
    }
    (s, id)
}

/// Open the hold's roof (block (4, 0): a hole that stays outside the room) and drop `n` grains of sand in the world
/// straight above it.
fn sand_over_the_hold(s: &mut Server, n: i64) {
    s.open_hole(0, 4, 0);
    let pose = s.crumble.pieces()[&s.ships()[0].id].pose;
    let (left, top) = (
        (pose.x - 28.0).round() as i64,
        (pose.y - 20.0).round() as i64,
    );
    for i in 0..n {
        s.world
            .set(left + 32 + i % 8, top - 40 + i / 8, Material::Sand);
    }
    let mut made = [0i64; MATERIAL_IDS];
    made[Material::Sand as usize] = n; // a tool's sand, on the ledger like a pour
    s.note_ledger(&made);
    s.sim.wake_around(left + 36, top - 40);
}

/// Every mismatch the conservation check finds (empty: nothing made or lost).
fn mismatches(s: &Server) -> Vec<String> {
    s.conservation()
        .mismatches
        .iter()
        .map(|m| format!("{m:?}"))
        .collect()
}

/// Fail-first (with `cargo.model: today` the sand stays on the hole, the E-0081 bug): sand poured over a hole in the
/// hold's roof falls in and lies on the hold's floor; none is left in the world; nothing made or lost.
#[test]
fn sand_over_a_roof_hole_falls_in_and_lies_on_the_floor() {
    for model in [CargoModel::RoomsTakeGrains, CargoModel::Today] {
        let (mut s, id) = parked_ship();
        s.tuning.cargo.model = model;
        sand_over_the_hold(&mut s, 64);
        for _ in 0..240 {
            s.tick();
        }
        let cargo = s.body_cargo(id);
        if model == CargoModel::Today {
            assert!(cargo.is_none(), "today: nothing enters");
            continue;
        }
        let c = cargo.expect("the hold holds cargo");
        assert_eq!(c.per_room, vec![0, 64], "all 64 in the hold");
        // On the floor: the hold's bottom row (picture y 31) is full under the hole's 8 columns.
        assert!((32..40).all(|x| c.cells[(31 * c.w + x) as usize] != 0));
        assert_eq!(s.cargo_misplaced(), 0);
        assert!(!c.awake, "asleep once still");
        assert_eq!(s.cargo_stats().entered, 64);
        assert!(mismatches(&s).is_empty(), "{:?}", mismatches(&s));
    }
}

/// Mutation check 3 (plan G-0056): a hold full of water takes a grain; the grain's world cell gets one pixel of the
/// room's water back (the swap), so the room's water never lies on a grain's pixel and nothing is made or lost.
#[test]
fn a_grain_entering_a_full_room_swaps_with_its_water() {
    let (mut s, id) = parked_ship();
    sand_over_the_hold(&mut s, 8);
    s.fill_room(0, 2, 384);
    s.tick();
    assert_eq!(s.room_water(id)[1], 384, "full");
    for _ in 0..120 {
        s.tick();
        let water = s.room_water(id)[1];
        let grains = s.body_cargo(id).map_or(0, |c| c.per_room[1]);
        assert!(water + grains <= 384, "water {water} + grains {grains}");
        assert!(mismatches(&s).is_empty(), "{:?}", mismatches(&s));
    }
    let st = s.cargo_stats();
    assert_eq!(st.entered, 8);
    assert!(st.water_swapped >= 1, "{st:?}");
}

/// `FillCargo` into a hold holding 300 px of water: 200 sand go in, and the water that no longer fits (116) is taken
/// out through the ledger and counted; the totals add up.
#[test]
fn fill_cargo_pushes_out_water_that_no_longer_fits() {
    let (mut s, id) = parked_ship();
    s.fill_room(0, 2, 300);
    s.fill_cargo(0, 2, CargoGrain::Sand, 200);
    let c = s.body_cargo(id).unwrap();
    assert_eq!(c.per_room, vec![0, 200]);
    assert_eq!(s.room_water(id)[1], 184);
    assert_eq!(s.cargo_stats().water_pushed_out, 116);
    for _ in 0..60 {
        s.tick();
    }
    assert!(mismatches(&s).is_empty(), "{:?}", mismatches(&s));
    // The water lies only on free pixels: a full hold of grains and water, none on the same pixel.
    let (_, _, wet) = s.room_water_picture(id).unwrap();
    let c = s.body_cargo(id).unwrap();
    assert!(wet.iter().zip(&c.cells).all(|(w, g)| !(*w && *g != 0)));
}

/// A floor pixel dug from inside the hold (it joins the hold) drops its crumb into the hold's cargo, not nowhere; with
/// `cargo.dig_inside: as before` it finds no free world cell (a room pixel isn't free) and is gone, as before.
#[test]
fn a_pixel_dug_inside_a_room_becomes_cargo() {
    for dig in [DigInside::IntoTheRoom, DigInside::AsBefore] {
        let (mut s, id) = parked_ship();
        s.tuning.cargo.dig_inside = dig;
        s.cut_body(id, &[(40, 32)], true);
        let st = s.ship_dig_stats();
        match dig {
            DigInside::IntoTheRoom => {
                assert_eq!(s.body_cargo(id).unwrap().per_room, vec![0, 1]);
                assert_eq!(st.crumbs_no_room, 0);
            }
            DigInside::AsBefore => {
                assert!(s.body_cargo(id).is_none());
                assert_eq!(st.crumbs_no_room, 1, "gone, as before");
            }
        }
        s.tick();
        assert!(mismatches(&s).is_empty(), "{dig:?}: {:?}", mismatches(&s));
    }
}

/// A body that goes (here taken out by hand, as a dig to nothing or a settle does) puts its cargo back into the world
/// where it lay (slice 3: `room_cargo/release.rs`), every grain in its own free cell; with `cargo.pours_out` = never it
/// leaves on the ledger's exported line instead (slice 1's way). Either way the totals still add up.
#[test]
fn a_body_that_goes_puts_its_cargo_back_into_the_world() {
    use crate::cargo_tuning::PoursOut;
    for pours in [PoursOut::AnyOpening, PoursOut::Never] {
        let (mut s, id) = parked_ship();
        s.tuning.cargo.pours_out = pours;
        s.fill_cargo(0, 2, CargoGrain::DirtCrumbs, 50);
        s.tick();
        let dirt_before = s.world.count_materials()[Material::Dirt as usize];
        s.crumble.take_piece(id);
        s.ships_forget_piece(id);
        s.tick();
        let st = s.cargo_stats();
        assert_eq!(st.total_px, 0);
        if pours == PoursOut::Never {
            assert_eq!(st.left_with_body, 50);
            assert_eq!(s.conservation.exported.0[Material::Dirt as usize], -50);
        } else {
            assert_eq!(
                (st.released, st.released_no_room, st.left_with_body),
                (50, 0, 0)
            );
            assert_eq!(s.conservation.exported.0[Material::Dirt as usize], 0);
            assert_eq!(
                s.world.count_materials()[Material::Dirt as usize],
                dirt_before + 50
            );
        }
        // (Taking the piece by hand removes its hull pixels without a ledger line; only the hull may mismatch.)
        let off: Vec<String> = mismatches(&s)
            .into_iter()
            .filter(|m| !m.contains("Hull"))
            .collect();
        assert!(off.is_empty(), "{pours:?}: {off:?}");
    }
}

/// The save part of slice 2 (critical `!cargo`): a ship's cargo comes back from a save grain for grain, with its sleep
/// state; at the load the world's fingerprint and material totals equal the saved world's (the harness's
/// `SameAsSaved`), and 2 s later the grains lie exactly where the saved world's do. A world with no cargo writes no
/// `!cargo` section at all (its save byte for byte as before). (Not checked: the whole fingerprint 2 s on. Measured:
/// it parts after a load even with no cargo, the parked ship's physics carrying on a hair differently; not cargo's.)
#[test]
fn cargo_comes_back_from_a_save_exactly() {
    let (mut s, id) = parked_ship();
    assert!(s.snapshot(false).cargo.is_empty(), "no cargo: no section");
    s.fill_cargo(0, 2, CargoGrain::DirtCrumbs, 120);
    for _ in 0..20 {
        s.tick(); // some grains still settling (the grid awake)
    }
    let bytes = s.snapshot(false).to_bytes().unwrap();
    let (file, warnings) = sa_save::SaveFile::from_bytes(&bytes).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(file.cargo.bodies.len(), 1);
    let (mut back, warnings) = Server::restore(
        crate::tests::flat_world(),
        sa_world::MaterialTable::builtin(),
        &file,
    )
    .unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let (a, b) = (s.body_cargo(id).unwrap(), back.body_cargo(id).unwrap());
    assert_eq!(
        (&a.cells, &a.per_room, a.awake),
        (&b.cells, &b.per_room, b.awake)
    );
    assert_eq!(
        s.material_totals(),
        back.material_totals(),
        "cargo is in the totals"
    );
    assert_eq!(
        s.fingerprint(),
        back.fingerprint(),
        "the same world at the load"
    );
    for _ in 0..120 {
        s.tick();
        back.tick();
    }
    assert_eq!(
        s.body_cargo(id).unwrap().cells,
        back.body_cargo(id).unwrap().cells
    );
}

/// walk-on-tipped-keel's fix (`aboard_cargo.rs`): an aboard player's crumb push may put a crumb into a FREE pixel of
/// the hold, and only that: not a pixel a grain already lies on, not twice the same pixel, not a hull pixel, and not
/// when the hold's water would no longer fit beside one more grain (it would have to swap into the player's box).
/// With `cargo.model: today` there is no such destination at all.
#[test]
fn a_pushed_crumb_goes_only_into_a_free_room_pixel_with_room_for_its_water() {
    use crate::floating::aboard_cargo::RoomDrop;
    let (mut s, id) = parked_ship();
    let width = s.world.size().width_px();
    let piece = s.crumble.pieces()[&id].clone();
    let at = crate::floating::body_dig::Placement::of(piece.pose, &piece.bitmap);
    let hold: Vec<(i64, i64)> = s.floating.rooms[&id].cells(2).to_vec();
    let cell_of = |p: (i64, i64)| {
        let (x, y) = at.world_cell(p);
        (x.rem_euclid(width), y)
    };
    let crumb = Material::Dirt as u8 | LOOSE;
    // Free pixels: each once. A hull pixel never.
    {
        let mut drop = RoomDrop::of(id, &piece, &s.floating, &s.tuning, width).unwrap();
        assert!(drop.take(cell_of(hold[0]), crumb));
        assert!(!drop.take(cell_of(hold[0]), crumb), "booked already");
        assert!(!drop.take(cell_of((0, 0)), crumb), "the hull's corner");
    }
    // A pixel a grain lies on: no.
    s.fill_cargo(0, 2, CargoGrain::Sand, 1);
    let taken = (hold.iter().copied())
        .find(|&(x, y)| s.floating.cargo_grid(id).is_some_and(|g| g.get(x, y) != 0))
        .unwrap();
    let mut drop = RoomDrop::of(id, &piece, &s.floating, &s.tuning, width).unwrap();
    assert!(!drop.take(cell_of(taken), crumb), "a grain lies there");
    // A hold whose water exactly fills its free pixels: no.
    let free = hold.len() as u32 - 1;
    s.floating.water.entry(id).or_default().counts = vec![0, free];
    let mut drop = RoomDrop::of(id, &piece, &s.floating, &s.tuning, width).unwrap();
    let other = (hold.iter().copied()).find(|&p| p != taken).unwrap();
    assert!(
        !drop.take(cell_of(other), crumb),
        "its water would have to go"
    );
    // Cargo off: no destination.
    s.tuning.cargo.model = CargoModel::Today;
    assert!(RoomDrop::of(id, &piece, &s.floating, &s.tuning, width).is_none());
}

// ---- Fix run 21: sand and water sharing rooms, and bodies that settle or go with cargo. ----

/// A ship drawn in letters, resting on the flat test world's ground (row 200), its left side at world x `x`, ticked 30
/// times. Returns (server, ship id).
fn drawn_ship(rows: &[&str], x: i64) -> (Server, u32) {
    let mut s = Server::new(crate::tests::flat_world());
    let plan = ShipPlan {
        top_left: (x, 200 - rows.len() as i64 * 8),
        with_crate: false,
        layout: rows.iter().map(|r| r.to_string()).collect(),
    };
    let (id, _) = s.add_ship(&plan).unwrap();
    for _ in 0..30 {
        s.tick();
    }
    (s, id)
}

/// Every room of `id`: its water fits beside its grains (water + grains ≤ the room's pixels).
fn assert_water_fits(s: &Server, id: u32, when: &str) {
    let rooms = &s.floating.rooms[&id];
    let water = s.room_water(id);
    let grains = s.floating.cargo_per_room(id);
    for r in 0..rooms.count() as usize {
        let (w, g) = (
            water.get(r).copied().unwrap_or(0),
            grains.get(r).copied().unwrap_or(0),
        );
        let px = rooms.cells(r as u16 + 1).len() as u32;
        assert!(
            w + g <= px,
            "{when}: room {} holds {w} water and {g} grains in {px} px",
            r + 1
        );
    }
}

/// Put `px` more water in room index `ri` than fits (on the ledger, as a tool's): what a bug anywhere that over-fills a
/// room leaves behind.
fn over_fill(s: &mut Server, id: u32, ri: usize, px: u32) {
    s.floating.water.get_mut(&id).unwrap().counts[ri] += px;
    let mut made = [0i64; MATERIAL_IDS];
    made[Material::Water as usize] = px as i64;
    s.note_ledger(&made);
}

/// Sand crossing from a dry room into a full one below it: each grain swaps places with one pixel of the lower room's
/// water, which rises into the pixel the grain left, so no room ever holds more than fits. Fail-first: before fix run
/// 21 the grain took its pixel and the water stayed, so the lower room held up to 684 px in its 384.
#[test]
fn a_grain_crossing_into_a_full_room_swaps_with_its_water() {
    let decks = [
        "HHHHH", "H...H", "H...H", "HHHHH", "H...H", "H...H", "HHHHH",
    ];
    let (mut s, id) = drawn_ship(&decks, 104);
    s.fill_room(0, 2, 384);
    s.fill_cargo(0, 1, CargoGrain::Sand, 300);
    s.tick();
    s.open_hole(0, 2, 3); // the floor between the two rooms
    for t in 0..240 {
        s.tick();
        assert_water_fits(&s, id, &format!("tick {t}"));
        assert!(mismatches(&s).is_empty(), "{:?}", mismatches(&s));
    }
    let st = s.cargo_stats();
    assert!(st.between_rooms >= 100, "sand fell through: {st:?}");
    assert_eq!(s.room_water(id).iter().sum::<u32>(), 384, "none left");
    let laid = s.room_water_picture(id).unwrap().2;
    assert_eq!(laid.iter().filter(|w| **w).count(), 384, "all of it shows");
}

/// A body dug down to nothing with an over-full room: the water that wasn't laid out leaves on the ledger's exported
/// line with a count, never without one. Fail-first: before fix run 21 the total ended 100 px short.
#[test]
fn an_over_full_body_dug_away_keeps_the_water_total() {
    let (mut s, id) = parked_ship();
    s.fill_room(0, 2, 384);
    over_fill(&mut s, id, 1, 100);
    let b = s.pieces()[&id].bitmap.clone();
    let every: Vec<(i64, i64)> = (0..b.h)
        .flat_map(|y| (0..b.w).map(move |x| (x, y)))
        .filter(|&(x, y)| b.get(x, y) != 0)
        .collect();
    s.cut_body(id, &every, false);
    assert!(mismatches(&s).is_empty(), "{:?}", mismatches(&s));
    let st = s.ship_dig_stats();
    assert_eq!(st.water_poured + st.water_no_room, 484, "{st:?}");
}

/// A hollow raft (`RAFT`: two rooms of 512 px, not a ship, so it settles) lying on the flat ground with its left side at
/// world x `x`, its rooms found, not settled yet. Returns (server, raft id). (Slice 2b: a raft with closed rooms stays a
/// body, so that rule is off here: these tests are about what settling does to a raft's cargo and water.)
fn lying_raft(x: i64) -> (Server, u32) {
    let mut s = Server::new(crate::tests::flat_world());
    s.tuning.bodies.rooms_stay_body = false;
    let id = s.add_loose_layout(&["RAFT".to_string()], (x, 168)).unwrap();
    s.tick();
    assert_eq!(s.ship_rooms(id).unwrap().count(), 2);
    (s, id)
}

/// The test tools' number for the first loose piece.
const RAFT: u32 = crate::floating::actions::LOOSE_FROM;

/// Tick until body `id` has settled into blocks (at most 5 s), and one tick more.
fn settle(s: &mut Server, id: u32) {
    for _ in 0..300 {
        s.tick();
        if !s.pieces().contains_key(&id) {
            s.tick();
            return;
        }
    }
    panic!("it never settled");
}

/// The same for a body that settles with its room water.
#[test]
fn an_over_full_body_that_settles_keeps_the_water_total() {
    let (mut s, id) = lying_raft(64);
    s.fill_room(RAFT, 1, 512);
    over_fill(&mut s, id, 0, 100);
    settle(&mut s, id);
    assert_eq!(s.floating.float_stats.rooms.wet_settled, 1);
    assert!(mismatches(&s).is_empty(), "{:?}", mismatches(&s));
}

/// A settling body slides onto the block grid (here 3 px) and its cargo goes with it: dry, with water round the sand,
/// and packed full. Every grain lands in the world, none is lost through the exported line, and none lands outside
/// the hull it lay in.
#[test]
fn a_settling_body_takes_its_cargo_along() {
    for (sand, water) in [(200, 0), (200, 100), (512, 0), (400, 112)] {
        for x in [64, 65, 67, 68, 69, 71] {
            let (mut s, id) = lying_raft(x);
            s.fill_cargo(RAFT, 1, CargoGrain::Sand, sand);
            s.fill_room(RAFT, 1, water);
            settle(&mut s, id);
            let what = format!("{sand} sand, {water} water, x {x}");
            let st = s.cargo_stats();
            assert_eq!(
                (st.released, st.released_no_room, st.left_with_body),
                (sand as u64, 0, 0),
                "{what}"
            );
            assert!(mismatches(&s).is_empty(), "{what}: {:?}", mismatches(&s));
            // The hull lies on the block grid now; the sand is in its left room, nowhere else.
            let left = (64..80)
                .find(|&wx| s.world.get(wx, 180) == Material::Crate)
                .expect("the settled hull");
            let count = |m: Material, x0: i64, x1: i64| {
                (150..200)
                    .flat_map(|y| (x0..x1).map(move |wx| (wx, y)))
                    .filter(|&(wx, y)| s.world.get(wx, y) == m)
                    .count() as u32
            };
            assert_eq!(count(Material::Sand, left + 8, left + 40), sand, "{what}");
            assert_eq!(count(Material::Sand, 0, 300), sand, "{what}: outside");
        }
    }
}

/// Fix run 21: sand put back into the world deep under water (a sunk body that goes): each grain takes its own cell and the
/// water pixel that was there rises to the top of the pool, so the pool stands higher and nothing is lost. Before, a
/// grain only ever went into air, and with none within 2 px it was taken out of the world on the ledger.
#[test]
fn cargo_released_under_water_swaps_with_it() {
    let mut w = crate::tests::flat_world();
    for x in 292..368 {
        for y in 160..200 {
            // A pool with walls a block thick on the ground, its water's top at row 170.
            let m = match (x, y) {
                (..301 | 359.., _) => Material::Stone,
                (_, 170..) => Material::Water,
                _ => Material::Air,
            };
            w.set(x, y, m);
        }
    }
    let mut s = Server::new(w);
    s.tick();
    let mut made = [0i64; MATERIAL_IDS];
    made[Material::Sand as usize] = 58 * 5;
    s.note_ledger(&made); // the grains below come from nowhere: a tool's
    let grains: Vec<_> = (0..58 * 5)
        .map(|i| ((301 + i % 58, 185 + i / 58), Material::Sand as u8))
        .collect();
    s.cargo_place(&grains);
    for &((x, y), _) in &grains {
        assert_eq!(s.world.get(x, y), Material::Sand, "its own cell {x} {y}");
    }
    assert!((301..359).all(|x| s.world.get(x, 165) == Material::Water));
    assert!((301..359).all(|x| s.world.get(x, 164) == Material::Air));
    let st = s.cargo_stats();
    assert_eq!((st.released, st.released_into_water), (290, 290));
    assert_eq!((st.released_no_room, st.left_with_body), (0, 0));
    assert!(mismatches(&s).is_empty(), "{:?}", mismatches(&s));
}

/// Sand held at a hole the ground blocks falls asleep and is looked at again every `cargo.sleep_ticks`. That must go on
/// after a load: clear the ground under the hole in the saved world and in the loaded one, and the sand drains in both,
/// alike. Fail-first: before fix run 21 the loaded world's sand hung over the open hole.
#[test]
fn sand_held_at_a_blocked_hole_drains_after_a_load_too() {
    let (mut s, id) = parked_ship();
    s.open_hole(0, 4, 4); // the hold's floor: straight onto the ground
    s.fill_cargo(0, 2, CargoGrain::Sand, 100);
    for _ in 0..200 {
        s.tick();
    }
    assert!(
        !s.body_cargo(id).unwrap().awake,
        "asleep on the blocked hole"
    );
    let bytes = s.snapshot(false).to_bytes().unwrap();
    let (file, _) = sa_save::SaveFile::from_bytes(&bytes).unwrap();
    let (mut back, warnings) = Server::restore(
        crate::tests::flat_world(),
        sa_world::MaterialTable::builtin(),
        &file,
    )
    .unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let held = s.body_cargo(id).unwrap().per_room[1];
    let mut after = Vec::new();
    for w in [&mut s, &mut back] {
        for x in 132..140 {
            for y in 200..216 {
                w.write_pixel(x, y, Material::Air);
            }
        }
        for _ in 0..90 {
            w.tick();
        }
        after.push(w.body_cargo(id).map_or(0, |c| c.per_room[1]));
    }
    assert!(after[0] < held, "the saved world's sand drains: {after:?}");
    assert_eq!(after[0], after[1], "and so does the loaded world's");
    assert!(back.cargo_stats().poured_out > 0);
}
