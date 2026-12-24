//! Tests for room cargo's grid (plan G-0056 slice 1): examples of the sand rules in a ship's frame, the snapped down,
//! sleep, and the required proptest (random rooms, downs, entries and exits: grains are never made or lost, never
//! leave their room's pixels, and an asleep grid is one a full step wouldn't change).
//!
//! Mutation-checked three ways (each must make a test here fail; see the run's Built notes): skip the wake when down
//! changes (`snap_down`); let a grain step onto a pixel of no room (`free` not asking the room map); count a grain
//! that rolled a budget of 0 as resting (sleep then isn't sound at low gravity). The third mutation the plan names
//! (drop the water swap when a room's water no longer fits) is server-side: `sa_server` `floating/room_cargo.rs`'s
//! `a_grain_entering_a_full_room_swaps_with_its_water` covers it.

use super::*;
use proptest::prelude::*;

/// The rules at 1 g with sliding on, at tick `tick`.
fn earth(tick: u64) -> StepRules {
    StepRules {
        fall_mean: 3.5,
        slide: true,
        tick,
        sleep_ticks: 30,
    }
}

/// A `w` × `h` room map where every pixel is room 1 except the ones `hull` says (0).
fn one_room(w: i64, h: i64, hull: impl Fn(i64, i64) -> bool) -> Vec<u16> {
    (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| if hull(x, y) { 0 } else { 1 })
        .collect()
}

/// Step until asleep (at most `most` ticks); returns the ticks taken.
fn settle(g: &mut CargoGrid, room_of: &[u16], most: u64) -> u64 {
    for t in 0..most {
        g.step(room_of, &earth(t));
        if !g.is_awake() {
            return t + 1;
        }
    }
    most
}

const DIRT: u8 = sa_world::Material::Dirt as u8 | sa_world::LOOSE;
const SAND: u8 = sa_world::Material::Sand as u8;

/// A grain dropped at the top of an empty 8 × 16 room falls to its floor (the bottom row) and stays there; the grid
/// then sleeps.
#[test]
fn a_grain_falls_to_the_floor_and_the_grid_sleeps() {
    let room = one_room(8, 16, |_, _| false);
    let mut g = CargoGrid::new(8, 16);
    assert!(g.put(3, 0, DIRT));
    settle(&mut g, &room, 200);
    assert_eq!(g.get(3, 15), DIRT, "on the floor");
    assert_eq!(g.count(), 1);
    assert!(!g.is_awake(), "asleep once still");
}

/// Grains poured into one spot make a pile, not a column: with sliding on the pile spreads; with it off they stack
/// in one column (`cargo.slide` off).
#[test]
fn grains_pile_up_and_slide_off_unless_sliding_is_off() {
    let room = one_room(16, 16, |_, _| false);
    let column = |slide: bool| -> (u32, u32) {
        let mut g = CargoGrid::new(16, 16);
        for t in 0..300 {
            if t % 4 == 0 && t < 160 {
                g.put(8, 0, SAND);
            }
            g.step(&room, &StepRules { slide, ..earth(t) });
        }
        let col = (0..16).filter(|&y| g.get(8, y) != 0).count() as u32;
        (g.count(), col)
    };
    let (n, col) = column(true);
    assert_eq!(n, 40, "every grain went in");
    assert!(col <= 10, "a pile: {col} px tall");
    // Off: one straight column; once it reaches the top the rest can't go in (the entry spot is taken).
    assert_eq!(column(false), (16, 16));
}

/// A grain never moves onto a pixel of no room (hull) or of another room: a shelf of hull holds it up, and a wall
/// between two rooms keeps the pile on its side.
#[test]
fn grains_stay_on_their_rooms_pixels() {
    // Rows 0..8 are room 1 over a hull shelf at row 8 (x 0..6), the rest below is room 2.
    let mut room = vec![0u16; 8 * 16];
    for y in 0..16 {
        for x in 0..8 {
            room[(y * 8 + x) as usize] = match y {
                0..8 => 1,
                8 if x < 6 => 0,
                8 => 1,
                _ => 2,
            };
        }
    }
    let mut g = CargoGrid::new(8, 16);
    g.put(2, 0, DIRT);
    g.put(7, 0, DIRT);
    settle(&mut g, &room, 300);
    assert_eq!(g.get(2, 7), DIRT, "rests on the shelf");
    assert_eq!(
        g.get(7, 8),
        DIRT,
        "falls into room 1's gap, not on into room 2"
    );
    assert_eq!(g.misplaced(&room), 0);
    assert_eq!(g.per_room(&room, 2), vec![2, 0]);
}

/// Down snaps: a boat rolling 20° keeps the picture's own down (no wake: an asleep pile stays asleep); past 45° it
/// changes to the nearest picture direction and wakes; the sand then runs to that side.
#[test]
fn down_snaps_only_past_the_tip_angle() {
    let room = one_room(16, 16, |_, _| false);
    let mut g = CargoGrid::new(16, 16);
    g.put(8, 0, SAND);
    settle(&mut g, &room, 200);
    assert!(!g.is_awake());
    assert!(!g.snap_down(20f64.to_radians(), 45.0), "a small roll");
    assert!(!g.is_awake(), "still asleep");
    assert!(g.snap_down(60f64.to_radians(), 45.0), "past the tip angle");
    assert_eq!(
        g.down(),
        (1, 0),
        "rolled clockwise: the picture's +x is down now"
    );
    assert!(g.is_awake());
    settle(&mut g, &room, 200);
    assert_eq!(g.get(15, 15), SAND, "ran to the new low side");
    // Coming back needs the same 45°: at 50° (40° from the new down) it stays.
    assert!(!g.snap_down(50f64.to_radians(), 45.0));
    assert!(g.snap_down(-170f64.to_radians(), 45.0));
    assert_eq!(g.down(), (0, -1), "upside down");
}

/// Grains fall through the room at the world's speed: 3.5 px a tick on average at 1 g (fall_px 4).
#[test]
fn grains_fall_as_fast_as_the_worlds_sand() {
    let room = one_room(1, 200, |_, _| false);
    let mut g = CargoGrid::new(1, 200);
    g.put(0, 0, DIRT);
    for t in 0..20 {
        g.step(&room, &earth(t));
    }
    let y = (0..200).find(|&y| g.get(0, y) != 0).unwrap();
    assert!((60..=80).contains(&y), "fell {y} px in 20 ticks");
}

/// At low gravity a grain that rolls a fall budget of 0 is waiting, not resting: the grid doesn't sleep with it in
/// mid-air.
#[test]
fn a_waiting_grain_keeps_the_grid_awake() {
    let room = one_room(1, 64, |_, _| false);
    let mut g = CargoGrid::new(1, 64);
    g.put(0, 0, DIRT);
    let moon = |t| StepRules {
        fall_mean: 0.02,
        sleep_ticks: 1,
        ..earth(t)
    };
    for t in 0..50 {
        g.step(&room, &moon(t));
    }
    let y = (0..64).find(|&y| g.get(0, y) != 0).unwrap();
    assert!(y < 63, "not on the floor yet: {y}");
    assert!(g.is_awake(), "waiting, not asleep");
}

/// The free cells of a room are its cells less the grains, in the same order; with no cargo exactly the same list
/// (so room water lies exactly as before when there is no cargo).
#[test]
fn free_cells_skip_the_grains_and_equal_the_room_with_none() {
    let cells: Vec<(i64, i64)> = (0..4).flat_map(|y| (0..4).map(move |x| (x, y))).collect();
    let mut g = CargoGrid::new(4, 4);
    assert_eq!(g.free_of(&cells), cells);
    g.put(1, 3, SAND);
    let free = g.free_of(&cells);
    assert_eq!(free.len(), 15);
    assert!(!free.contains(&(1, 3)));
    let mut totals = [0u64; 64];
    g.add_totals(&mut totals);
    assert_eq!(totals[sa_world::Material::Sand as usize], 1);
}

// ---- The required proptest (plan G-0056: random rooms, downs, entries and exits) ----

/// One random thing that happens to a grid.
#[derive(Clone, Debug)]
enum Op {
    /// A grain enters at (x, y) (only if that is a room pixel: the server's rule).
    Put(i64, i64, u8),
    /// The grain at (x, y) leaves.
    Take(i64, i64),
    /// A step at this tick with this average fall.
    Step(u64, f64),
    /// The body rolls to this angle (degrees).
    Roll(f64),
}

fn op(w: i64, h: i64) -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => (0..w, 0..h, prop_oneof![Just(DIRT), Just(SAND)]).prop_map(|(x, y, c)| Op::Put(x, y, c)),
        1 => (0..w, 0..h).prop_map(|(x, y)| Op::Take(x, y)),
        6 => (0u64..10_000, prop_oneof![Just(0.06), Just(0.5), Just(3.5), Just(9.5)])
            .prop_map(|(t, f)| Op::Step(t, f)),
        1 => (-200.0f64..200.0).prop_map(Op::Roll),
    ]
}

/// A small random picture's room map (rooms 0..=2 in random blobs) and a list of things that happen to it.
fn case() -> impl Strategy<Value = (i64, i64, Vec<u16>, Vec<Op>, bool, u32)> {
    (3i64..10, 3i64..10).prop_flat_map(|(w, h)| {
        (
            Just(w),
            Just(h),
            proptest::collection::vec(
                prop_oneof![1 => Just(0u16), 3 => Just(1u16), 2 => Just(2u16)],
                (w * h) as usize,
            ),
            proptest::collection::vec(op(w, h), 1..60),
            any::<bool>(),
            1u32..5,
        )
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// After every random step: each material's grains = the entries less the exits (nothing made or lost); no grain
    /// on a pixel of no room, and each grain still in the room it entered; the count agrees with the cells; and an
    /// asleep grid is one a full step wouldn't change (forced awake, nothing could move).
    #[test]
    fn grains_are_never_made_lost_or_misplaced_and_sleep_is_sound(
        (w, h, room_of, ops, slide, sleep) in case()
    ) {
        let mut g = CargoGrid::new(w, h);
        let mut want = [0i64; 64];
        let mut want_rooms = [0i64; 3];
        let mut angle = 0.0;
        for o in ops {
            match o {
                Op::Put(x, y, c) => {
                    let r = room_of[(y * w + x) as usize];
                    if r > 0 && g.put(x, y, c) {
                        want[(c & ID_MASK) as usize] += 1;
                        want_rooms[r as usize] += 1;
                    }
                }
                Op::Take(x, y) => {
                    let c = g.take(x, y);
                    if c != 0 {
                        want[(c & ID_MASK) as usize] -= 1;
                        want_rooms[room_of[(y * w + x) as usize] as usize] -= 1;
                    }
                }
                Op::Step(t, f) => {
                    g.step(&room_of, &StepRules { fall_mean: f, slide, tick: t, sleep_ticks: sleep });
                }
                Op::Roll(deg) => {
                    angle = deg.to_radians();
                    g.snap_down(angle, 45.0);
                }
            }
            let mut got = [0u64; 64];
            g.add_totals(&mut got);
            for m in 0..64 {
                prop_assert_eq!(got[m] as i64, want[m], "material {}", m);
            }
            prop_assert_eq!(g.misplaced(&room_of), 0);
            let per = g.per_room(&room_of, 2);
            prop_assert_eq!((per[0] as i64, per[1] as i64), (want_rooms[1], want_rooms[2]));
            prop_assert_eq!(g.count() as usize, g.cells().iter().filter(|c| **c != 0).count());
            if !g.is_awake() {
                let mut forced = g.clone();
                forced.wake();
                let r = forced.step(&room_of, &StepRules { fall_mean: 3.5, slide, tick: 7, sleep_ticks: sleep });
                prop_assert_eq!(r.could_move, 0, "asleep but a grain could move (angle {})", angle);
                prop_assert_eq!(forced.cells(), g.cells());
            }
        }
    }

    /// Slices 2 and 3 (`step_with`): the same, with a random [`Around`]: some pixels of no room are openings (the
    /// world takes a grain there, or refuses it), some room pixels are a player's box (solid to grains), and grains
    /// may cross between rooms. After every step: grains = entries − takes − the ones that left (nothing made or
    /// lost), none on a pixel of no room or in a box, and an asleep grid is one a full step wouldn't change.
    #[test]
    fn with_openings_boxes_and_crossings_nothing_is_made_or_lost(
        (w, h, room_of, ops, slide, sleep) in case(),
        accept in any::<bool>(),
        between in any::<bool>(),
        slides in any::<bool>(),
        box_x in 0i64..10,
    ) {
        let solid_col = box_x;
        let mut g = CargoGrid::new(w, h);
        let mut want = [0i64; 64];
        let mut around = TestAround { accept, between, slides, solid_col, left: [0; 64] };
        for o in ops {
            match o {
                Op::Put(x, y, c) => {
                    let r = room_of[(y * w + x) as usize];
                    if r > 0 && !around.solid(x, y) && g.put(x, y, c) {
                        want[(c & ID_MASK) as usize] += 1;
                    }
                }
                Op::Take(x, y) => {
                    let c = g.take(x, y);
                    if c != 0 {
                        want[(c & ID_MASK) as usize] -= 1;
                    }
                }
                Op::Step(t, f) => {
                    g.step_with(&room_of, &StepRules { fall_mean: f, slide, tick: t, sleep_ticks: sleep }, &mut around);
                }
                Op::Roll(deg) => {
                    g.snap_down(deg.to_radians(), 45.0);
                }
            }
            let mut got = [0u64; 64];
            g.add_totals(&mut got);
            for m in 0..64 {
                prop_assert_eq!(got[m] as i64 + around.left[m] as i64, want[m], "material {}", m);
            }
            prop_assert_eq!(g.misplaced(&room_of), 0);
            prop_assert!((0..h).all(|y| g.get(solid_col, y) == 0), "a grain in the box");
            if !g.is_awake() {
                let mut forced = g.clone();
                forced.wake();
                let mut copy = TestAround { left: [0; 64], ..around };
                let r = forced.step_with(&room_of, &StepRules { fall_mean: 3.5, slide, tick: 7, sleep_ticks: sleep }, &mut copy);
                prop_assert_eq!(r.could_move, 0, "asleep but a grain could move");
                prop_assert_eq!(forced.cells(), g.cells());
            }
        }
    }
}

/// The proptest's surroundings: every pixel of no room in an even column is an opening (beyond the picture too);
/// the world takes grains there if `accept`; column `solid_col` is a player's box; `between` lets grains cross rooms;
/// `slides` lets a diagonal slide leave (as when tipped).
#[derive(Clone, Copy)]
struct TestAround {
    accept: bool,
    between: bool,
    slides: bool,
    solid_col: i64,
    left: [u64; 64],
}

impl Around for TestAround {
    fn solid(&self, x: i64, _y: i64) -> bool {
        x == self.solid_col
    }
    fn between_rooms(&self) -> bool {
        self.between
    }
    fn slides_out(&self) -> bool {
        self.slides
    }
    fn opening(&self, (x, _): (i64, i64)) -> bool {
        x.rem_euclid(2) == 0 && x != self.solid_col
    }
    fn leave(&mut self, _from: (i64, i64), _to: (i64, i64), cell: u8) -> bool {
        if self.accept {
            self.left[(cell & ID_MASK) as usize] += 1;
        }
        self.accept
    }
}

/// Slice 3: a hole in a room's floor (an opening the world takes grains through) empties a column of sand straight
/// down out of the room; with the world refusing (the cell below taken) the sand rests on the hole and the grid
/// still sleeps.
#[test]
fn sand_falls_out_through_a_hole_in_the_floor() {
    // An 8 × 8 room; the row below it (y = 8, beyond the picture) is the world.
    let room = one_room(8, 8, |_, _| false);
    struct Hole {
        accept: bool,
        out: u32,
    }
    impl Around for Hole {
        fn opening(&self, (x, y): (i64, i64)) -> bool {
            y == 8 && (3..5).contains(&x) // the hole: 2 px wide under columns 3 and 4
        }
        fn leave(&mut self, _: (i64, i64), _: (i64, i64), _: u8) -> bool {
            self.out += self.accept as u32;
            self.accept
        }
    }
    for accept in [true, false] {
        let mut g = CargoGrid::new(8, 8);
        for y in 0..4 {
            g.put(3, y, SAND);
        }
        let mut hole = Hole { accept, out: 0 };
        for t in 0..200 {
            g.step_with(&room, &earth(t), &mut hole);
        }
        if accept {
            assert_eq!((g.count(), hole.out), (0, 4), "all four fell out");
        } else {
            assert_eq!(g.count(), 4, "held on the hole");
            assert!(!g.is_awake(), "refused grains rest: the grid sleeps");
        }
    }
}

/// Slice 4 (the cargo soak): a grid whose grains rest on a hole the world refuses is looked at again with ONE step
/// (`look_again`): nothing moves, so it is asleep again after that step (a full `wake` would step it 30 times). When
/// the world takes grains again on a look, it stays awake and they all fall out.
#[test]
fn a_look_again_is_one_step_unless_something_moves() {
    let room = one_room(8, 8, |_, _| false);
    struct Hole {
        accept: bool,
    }
    impl Around for Hole {
        fn opening(&self, (x, y): (i64, i64)) -> bool {
            y == 8 && (3..5).contains(&x)
        }
        fn leave(&mut self, _: (i64, i64), _: (i64, i64), _: u8) -> bool {
            self.accept
        }
    }
    let mut g = CargoGrid::new(8, 8);
    for y in 0..4 {
        g.put(3, y, SAND);
    }
    let mut hole = Hole { accept: false };
    let mut t = 0;
    while g.is_awake() && t < 200 {
        g.step_with(&room, &earth(t), &mut hole);
        t += 1;
    }
    assert!(!g.is_awake(), "held on the hole, asleep");
    g.look_again();
    let r = g.step_with(&room, &earth(t), &mut hole);
    assert_eq!(r.stepped, 1, "one step");
    assert!(
        r.refused >= 1,
        "grains over the hole refused: {}",
        r.refused
    );
    assert!(!g.is_awake(), "nothing moved: asleep again after one step");
    hole.accept = true;
    g.look_again();
    let r = g.step_with(&room, &earth(t + 1), &mut hole);
    assert!(
        r.left >= 1,
        "the world made room: grains over the hole fell out"
    );
    assert!(g.is_awake(), "something moved: it stays awake");
    let resting_beside = g.count();
    for k in 0..200 {
        g.step_with(&room, &earth(t + 2 + k), &mut hole);
    }
    assert!(
        g.count() < resting_beside.max(1),
        "more fell out once awake"
    );
}

/// Slice 3: a doorway beside a room's floor (an opening the grains can only reach by sliding): upright it holds a pile
/// like a sill (nothing leaves); with slides allowed (tipped) the sand runs out of it down to the floor row.
#[test]
fn a_doorway_holds_sand_upright_and_lets_it_slide_out_when_tipped() {
    // A 6 × 6 room in columns 1..7 of an 8 × 6 picture; column 0 is the doorway (no room, an opening), column 7 hull.
    let room: Vec<u16> = (0..6)
        .flat_map(|_| (0..8).map(|x| u16::from((1..7).contains(&x))))
        .collect();
    struct Door {
        slides: bool,
        out: u32,
    }
    impl Around for Door {
        fn opening(&self, (x, _): (i64, i64)) -> bool {
            x == 0
        }
        fn slides_out(&self) -> bool {
            self.slides
        }
        fn leave(&mut self, _: (i64, i64), _: (i64, i64), _: u8) -> bool {
            self.out += 1;
            true
        }
    }
    for slides in [false, true] {
        let mut g = CargoGrid::new(8, 6);
        for y in 0..6 {
            g.put(1, y, SAND); // a column of sand against the doorway
        }
        let mut door = Door { slides, out: 0 };
        for t in 0..300 {
            g.step_with(&room, &earth(t), &mut door);
        }
        assert_eq!(g.count() + door.out, 6, "nothing made or lost");
        if slides {
            assert!(door.out > 0, "tipped: some ran out of the doorway");
        } else {
            assert_eq!(door.out, 0, "upright: the doorway holds it like a sill");
        }
    }
}

/// Slice 2: a player's box is solid to grains, so sand poured on it rests on their head (here a box column 3..5
/// from row 4 down), and none lies inside it; with no box it falls to the floor.
#[test]
fn sand_rests_on_a_players_head() {
    let room = one_room(8, 16, |_, _| false);
    struct Box;
    impl Around for Box {
        fn solid(&self, x: i64, y: i64) -> bool {
            (3..5).contains(&x) && y >= 4
        }
    }
    let mut g = CargoGrid::new(8, 16);
    g.put(3, 0, SAND);
    for t in 0..100 {
        g.step_with(
            &room,
            &StepRules {
                slide: false,
                ..earth(t)
            },
            &mut Box,
        );
    }
    assert_eq!(g.get(3, 3), SAND, "on the head");
    let mut free = CargoGrid::new(8, 16);
    free.put(3, 0, SAND);
    for t in 0..100 {
        free.step(
            &room,
            &StepRules {
                slide: false,
                ..earth(t)
            },
        );
    }
    assert_eq!(free.get(3, 15), SAND, "no box: the floor");
}

/// Slice 3: two rooms touching directly (a dug wall between them): with crossing allowed a grain falls from the
/// upper room into the lower one; without it (slice 1) it stays on the upper room's bottom row.
#[test]
fn grains_cross_between_rooms_that_touch() {
    let room: Vec<u16> = (0..16)
        .flat_map(|y| (0..4).map(move |_| if y < 8 { 1 } else { 2 }))
        .collect();
    struct Open;
    impl Around for Open {
        fn between_rooms(&self) -> bool {
            true
        }
    }
    let mut g = CargoGrid::new(4, 16);
    g.put(1, 0, SAND);
    let mut r = StepResult::default();
    for t in 0..100 {
        let s = g.step_with(&room, &earth(t), &mut Open);
        r.crossed += s.crossed;
    }
    assert_eq!((g.get(1, 15), r.crossed), (SAND, 1), "into the lower room");
    let mut kept = CargoGrid::new(4, 16);
    kept.put(1, 0, SAND);
    settle(&mut kept, &room, 100);
    assert_eq!(kept.get(1, 7), SAND, "slice 1: stays in its room");
}
