//! # Falling water and the player's body (fix run 2, E-0007; plan G-0032)
//!
//! **What it's for.** Hearty's F9 report E-0007 (sea, tick 7,961): "currently, players can climb falling water, this
//! is to be removed as its not a mechanic we want. instead, enough falling water should ideally push you DOWN,
//! following gravity rules." Two rules live here, beside `water.rs` (the water-lite boundary, D-0017: only these water
//! files know how water works; `player.rs` decides when to use them):
//!
//! 1. **Falling water never holds you up.** The water beside your box counts as "being in water" (`water::wet_rows`:
//!    swimming, treading water, the exit jump) only if it is a **body** ([`column`]): **held up** (it rests on
//!    something: the pixel under it is ground, a piece, or held-up water; NOT if there's air under it within
//!    [`HELD_LOOK_PX`] or the simulation says it's falling right now, Spike 1's fall counters, `sa_sim`
//!    `water/falling.rs`; deeper than the look it counts as a sea) **and wide** (it reaches a wall or runs on
//!    [`BODY_PX`] px sideways; a 2–3 px stream doesn't). Narrow water that never reaches a body below is a stream:
//!    falling. A narrow ridge resting on a pool is neither (no push, no swim).
//! 2. **Falling water carries you down** ([`carried_down`]). Each tick, the falling water touching the box
//!    (falling water just above your head, and streams at least half your height down your sides) gives a share
//!    0 to 1, and your
//!    falling speed is pulled toward the player's top falling speed by `water.fall_push` × share × the planet's g (a
//!    drag toward the water's own fall, so it follows gravity: weaker on the Moon). 0 = off.
//!
//! ```text
//!   E-0007 before: water poured onto Hearty's head and ran down both sides in 2 px streams; those streams counted as
//!   "a body of water beside you", so holding jump swam up the waterfall (868 → 709 px in 3.5 s).
//!
//!        drops (falling)          ~  ~
//!        on your head (landed)   ~~~~~~
//!        stream down your side   ~|box|~   ◄─ falling: not "in water"; it carries you down instead
//!        stream below your feet  ~|   |~
//!                                 ~     ~   air under it, or the sim's fall counter ─► not held up
//!   A pool beside you            ~|box|~
//!                                ~|   |~   ◄─ held up: water down to the floor ─► swimming works as before
//!                                #########
//! ```
//!
//! WHY both tests: Spike 1's fall counters catch a continuous stream (each drop keeps a counter while it falls its
//! whole budget), but water creeping down a slot a pixel at a time keeps none, and Spike 0's water has none at all;
//! the air-under test catches those. Both only ever make water count LESS, so a pool, a sea or a flooded shaft (water
//! down to the floor) behaves exactly as before.
//!
//! The server copies the simulation's fall counters round each player's box into a [`FallingNear`] before the
//! player moves (like the piece mask), so the player's controller never reaches into the simulation itself.

use crate::player::{PLAYER_H, PLAYER_W};
use sa_sim::PixelMask;
use sa_sim::water::Falling;
use sa_world::{Behaviour, MaterialTable, World};

/// How far below the feet (px) the air-under test looks before deciding "deep water: a body". WHY 64: a stream
/// falling past you is broken into drops within a few px of your feet (falling water speeds up); 64 px is two
/// player heights, short enough to stay cheap (4 columns × 64 px per player per check).
pub(crate) const HELD_LOOK_PX: i64 = 64;

/// How far above the head (px) falling drops count as falling onto you: one tick of the fastest falling water
/// (600 px/s = 10 px a tick) would cover more, but the drops that will land next tick are the ones within 8 px.
pub(crate) const HEAD_LOOK_PX: i64 = 8;

/// How far sideways (px) water beside the box must reach, away from the box, to count as a body rather than a stream:
/// it reaches a wall (or a piece) first, or runs on this far. WHY 6: water pouring off a 10 px head splits into a
/// stream 2–3 px wide down each side (E-0007's report), and in a continuous stream the simulation's fall counters
/// don't stick (each drop waits on the one under it), so its width is what gives it away.
pub(crate) const BODY_PX: i64 = 6;

/// How many rows in a row of falling water down one side of the box make a stream that carries you down (half the
/// box's height; see `stream_rows`).
pub(crate) const STREAM_RUN: i64 = PLAYER_H / 2;

/// The margin (px) the window of fall counters reaches past the box on every side, so a box that moves 1–2 px in
/// the tick (and the exit jump's look 2 px down) is still inside it.
const MARGIN: i64 = 4;

/// Fix run 3 (I-0144): the three distances of the falling-water rule, from the `water.*` settings (`water.body_px`,
/// `water.held_look_px`, `water.head_look_px`). The default is the constants above, fix run 2's built-in numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FallRule {
    /// How wide (px) water must run sideways to be a body ([`BODY_PX`]).
    pub body_px: i64,
    /// How far below the feet the held-up test looks ([`HELD_LOOK_PX`]).
    pub held_look_px: i64,
    /// How far above the head falling drops count ([`HEAD_LOOK_PX`]).
    pub head_look_px: i64,
}

impl Default for FallRule {
    fn default() -> Self {
        FallRule {
            body_px: BODY_PX,
            held_look_px: HELD_LOOK_PX,
            head_look_px: HEAD_LOOK_PX,
        }
    }
}

impl FallRule {
    /// The rule as the world's settings say (each at least 1 px, so a zero can't switch a test off by accident).
    pub(crate) fn of(t: &crate::tuning::Tuning) -> FallRule {
        FallRule {
            body_px: t.water.body_px.max(1),
            held_look_px: t.water.held_look_px.max(1),
            head_look_px: t.water.head_look_px.max(1),
        }
    }
}

/// The simulation's fall counters round one player's box, copied before the player moves (see the file header).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FallingNear {
    /// The window's top-left pixel, its size, and the planet's width (x wraps).
    x0: i64,
    y0: i64,
    w: i64,
    h: i64,
    width: i64,
    /// One flag per window pixel, row by row: the simulation says this water pixel is falling.
    bits: Vec<bool>,
}

impl FallingNear {
    /// The fall counters round a box with its top-left pixel at `corner`: from the rule's head look above it to its
    /// held look below its feet, [`MARGIN`] px wider on each side. None when nothing in it is falling (the usual
    /// case: then nothing is copied).
    pub(crate) fn round_box(
        falling: &Falling,
        width: i64,
        corner: (i64, i64),
        rule: &FallRule,
    ) -> Option<FallingNear> {
        if falling.is_empty() {
            return None;
        }
        let (x0, y0) = (corner.0 - MARGIN, corner.1 - rule.head_look_px - MARGIN);
        let (w, h) = (
            PLAYER_W + 2 * MARGIN,
            rule.head_look_px + PLAYER_H + rule.held_look_px + 2 * MARGIN,
        );
        let bits: Vec<bool> = (y0..y0 + h)
            .flat_map(|y| (x0..x0 + w).map(move |x| (x, y)))
            .map(|(x, y)| falling.ticks_at(x, y, width) > 0)
            .collect();
        bits.iter().any(|&b| b).then_some(FallingNear {
            x0,
            y0,
            w,
            h,
            width,
            bits,
        })
    }

    /// Is the water pixel at (x, y) falling (outside the window: no)?
    pub(crate) fn at(&self, x: i64, y: i64) -> bool {
        let dx = (x - self.x0).rem_euclid(self.width);
        let dy = y - self.y0;
        dx < self.w && (0..self.h).contains(&dy) && self.bits[(dy * self.w + dx) as usize]
    }
}

/// What the water rules can know besides the world's pixels: the fall counters round the box and where the pieces
/// are (their pixels aren't in the world, but water rests on them), and (fix run 3) the rule's distances. Default =
/// neither, and fix run 2's distances (the pixels alone).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Nearby<'a> {
    pub falling: Option<&'a FallingNear>,
    pub pieces: Option<&'a PixelMask>,
    pub rule: FallRule,
}

impl Nearby<'_> {
    fn falling_at(&self, x: i64, y: i64) -> bool {
        self.falling.is_some_and(|f| f.at(x, y))
    }

    fn piece_at(&self, x: i64, y: i64) -> bool {
        self.pieces.is_some_and(|m| m.contains(x, y))
    }
}

/// Is this pixel byte water (a liquid)?
fn is_liquid(table: &MaterialTable, cell: u8) -> bool {
    table.kind(cell) == Behaviour::Liquid
}

/// Does water at (x, y) − 1 rest on the cell at (x, y)? Ground, sand or a piece hold it; air doesn't. (Water is
/// asked about separately: it holds only if it is held itself.)
fn holds_water(world: &World, near: &Nearby, x: i64, y: i64) -> bool {
    world.get_cell(x, y) != 0 || near.piece_at(x, y)
}

/// What the water just under a box's feet in column `x` is: (held up, a stream). Walks down until something decides
/// it: ground or a piece (held, not a stream), air (not held), a pixel the simulation says is falling (not held, a
/// stream), or [`HELD_LOOK_PX`] of water (held: a body deeper than we look). "A stream" = no wide water ([`wide_at`])
/// anywhere on the way: a narrow column of water going down past the look or into air.
fn below_feet(
    world: &World,
    table: &MaterialTable,
    near: &Nearby,
    x: i64,
    dir: i64,
    from: i64,
) -> (bool, bool) {
    let mut met_body = false;
    for y in from..from + near.rule.held_look_px {
        let cell = world.get_cell(x, y);
        if !is_liquid(table, cell) {
            return (holds_water(world, near, x, y), false);
        }
        if near.falling_at(x, y) {
            return (false, true);
        }
        met_body |= wide_at(world, table, near, x, y, dir);
    }
    (true, !met_body)
}

/// Does the water at (x, y) reach sideways, in direction `dir` (−1 left, +1 right), to a wall or a piece, or run on
/// for [`BODY_PX`] px? (A body of water; a stream ends in air within a few px.)
fn wide_at(world: &World, table: &MaterialTable, near: &Nearby, x: i64, y: i64, dir: i64) -> bool {
    for k in 0..near.rule.body_px {
        let (px, cell) = (x + dir * k, world.get_cell(x + dir * k, y));
        if !is_liquid(table, cell) {
            return cell != 0 || near.piece_at(px, y);
        }
    }
    true
}

/// The water in one column just beside a box, row by row (index 0 = the box's top row; rows without water are
/// false in both).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Column {
    /// A BODY of water: held up and wide. This is what "in water" means beside the box (`water::wet_rows_near`).
    pub body: [bool; PLAYER_H as usize],
    /// FALLING water: not held up (air or a falling pixel under it), or a narrow stream that never reaches a body
    /// below (E-0007's streams down Hearty's sides). A narrow ridge resting on a pool is neither.
    pub falling: [bool; PLAYER_H as usize],
}

/// Column `x` beside a box with its top row at `y0`; `dir` points away from the box (see [`Column`]). Walks up from
/// under the feet carrying two facts about the cell under the current row: is it held up, and is it a stream.
pub(crate) fn column(
    world: &World,
    table: &MaterialTable,
    near: &Nearby,
    x: i64,
    dir: i64,
    y0: i64,
) -> Column {
    let feet = y0 + PLAYER_H - 1;
    let mut out = Column {
        body: [false; PLAYER_H as usize],
        falling: [false; PLAYER_H as usize],
    };
    let (mut held, mut stream) = if is_liquid(table, world.get_cell(x, feet + 1)) {
        below_feet(world, table, near, x, dir, feet + 1)
    } else {
        (holds_water(world, near, x, feet + 1), false)
    };
    for y in (y0..=feet).rev() {
        let i = (y - y0) as usize;
        if !is_liquid(table, world.get_cell(x, y)) {
            (held, stream) = (holds_water(world, near, x, y), false);
            continue;
        }
        held = held && !near.falling_at(x, y);
        let wide = wide_at(world, table, near, x, y, dir);
        stream = !wide && stream; // narrow water over a stream is the stream; anything wide is a body
        out.body[i] = held && wide;
        out.falling[i] = !held || stream;
    }
    out
}

/// For each row of a box with its top row at `y0`: is the water in column `x` (just beside the box; `dir` points
/// away from it) a body of water ([`Column::body`])?
pub(crate) fn body_rows(
    world: &World,
    table: &MaterialTable,
    near: &Nearby,
    x: i64,
    dir: i64,
    y0: i64,
) -> [bool; PLAYER_H as usize] {
    column(world, table, near, x, dir, y0).body
}

/// The falling water touching a box (see the file header, rule 2).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct FallingContact {
    /// Rows of the box with falling water just beside them ([`Column::falling`]; left and right counted
    /// separately, so 0–44).
    pub side_rows: i64,
    /// Columns of the box (0–10) with a falling drop within [`HEAD_LOOK_PX`] above the head.
    pub head_cols: i64,
}

impl FallingContact {
    /// How much falling water is on the box, 0 to 1: a head full of it is 1, and so are both sides full (one side's
    /// whole height is ½). WHY the head counts most: water landing on you pushes down; a stream running past your
    /// side only drags.
    pub(crate) fn share(&self) -> f64 {
        let head = self.head_cols as f64 / PLAYER_W as f64;
        let sides = self.side_rows as f64 / (2 * PLAYER_H) as f64;
        (head + sides).min(1.0)
    }

    /// Touching any falling water at all?
    pub(crate) fn any(&self) -> bool {
        self.side_rows > 0 || self.head_cols > 0
    }
}

/// The falling rows down one side of the box that count as a stream pouring past it: all of them if some run of
/// them is at least [`STREAM_RUN`] rows long, else none. WHY: a treading swimmer's own pushed-aside water slides
/// down their sides a few pixels at a time (1–9 rows, measured), and counting those made them bob 3 px.
fn stream_rows(falling: &[bool]) -> i64 {
    let (mut run, mut longest) = (0, 0);
    for &f in falling {
        run = if f { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    if longest >= STREAM_RUN {
        falling.iter().filter(|&&f| f).count() as i64
    } else {
        0
    }
}

/// The falling water touching the box with its top-left pixel at (x0, y0): beside it ([`Column::falling`], only
/// streams: [`stream_rows`]) and on
/// its head (columns with a drop the simulation says is falling, within [`HEAD_LOOK_PX`] above it; Spike 0's water
/// has no counters, so no head part there).
pub(crate) fn falling_contact(
    world: &World,
    table: &MaterialTable,
    near: &Nearby,
    x0: i64,
    y0: i64,
) -> FallingContact {
    let side_rows = [(x0 - 1, -1), (x0 + PLAYER_W, 1)]
        .iter()
        .map(|&(x, dir)| column(world, table, near, x, dir, y0).falling)
        .map(|rows| stream_rows(&rows))
        .sum();
    let head_cols = (x0..x0 + PLAYER_W)
        .filter(|&x| (1..=near.rule.head_look_px).any(|k| near.falling_at(x, y0 - k)))
        .count() as i64;
    FallingContact {
        side_rows,
        head_cols,
    }
}

/// The player's vertical speed `vy` (px/s, down +) after falling water touching them with `share` (0–1) carries them
/// down for one tick of `dt` s: pulled toward `top` (the top falling speed) by `push` (per second, `water.fall_push`)
/// × share × `g` (the planet's gravity where they are, as a multiple of 1 g), never past `top`, and never slowed: a
/// player already falling faster than `top` keeps their speed. 0 share or 0 push = unchanged.
pub(crate) fn carried_down(vy: f64, share: f64, push: f64, g: f64, top: f64, dt: f64) -> f64 {
    if share <= 0.0 || push <= 0.0 || vy >= top {
        return vy;
    }
    let k = (push * share * g.max(0.0) * dt).clamp(0.0, 1.0);
    vy + (top - vy) * k
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_world::{Material, WorldSize};

    const WATER: u8 = Material::Water as u8;

    /// A 2 × 2 chunk world of air with a stone floor from row 100 down.
    fn floor() -> World {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 2,
                chunks_y: 2,
            },
            0,
            Material::Air,
        );
        for y in 100..128 {
            for x in 0..128 {
                w.set(x, y, Material::Stone);
            }
        }
        w
    }

    /// Water from x0 to x1 (exclusive), rows `top` to `bottom` (exclusive).
    fn water_at(w: &mut World, (x0, x1): (i64, i64), top: i64, bottom: i64) {
        for y in top..bottom {
            for x in x0..x1 {
                w.set_cell(x, y, WATER);
            }
        }
    }

    fn count(rows: &[bool]) -> usize {
        rows.iter().filter(|&&r| r).count()
    }

    /// A pool standing on the floor is a body on every row it fills; a 2 px stream with air under it is falling.
    #[test]
    fn a_pool_on_the_floor_is_a_body_and_a_stream_over_air_is_falling() {
        let (table, near) = (MaterialTable::builtin(), Nearby::default());
        let mut w = floor();
        water_at(&mut w, (30, 41), 80, 100); // a pool left of x 41, on the floor: rows 80..100
        water_at(&mut w, (60, 62), 60, 90); // a stream ending in mid-air at 90 (air 90..100)
        let y0 = 78; // box rows 78..100
        let pool = column(&w, &table, &near, 40, -1, y0);
        assert_eq!((count(&pool.body), count(&pool.falling)), (20, 0));
        let stream = column(&w, &table, &near, 60, 1, y0);
        assert_eq!((count(&stream.body), count(&stream.falling)), (0, 12));
    }

    /// A narrow column of water running on past the look is a stream (falling), however far down it goes; a wide
    /// one (a sea) is a body; and a narrow ridge resting on a pool (water piled up beside a swimmer) is neither.
    #[test]
    fn a_long_narrow_stream_falls_a_sea_is_a_body_and_a_ridge_on_a_pool_is_neither() {
        let (table, near) = (MaterialTable::builtin(), Nearby::default());
        let size = WorldSize {
            chunks_x: 2,
            chunks_y: 4,
        };
        let deep = 10 + 22 + HELD_LOOK_PX + 5; // air below that
        let mut w = World::new_filled(size, 0, Material::Air);
        water_at(&mut w, (30, 32), 10, deep);
        let stream = column(&w, &table, &near, 30, 1, 10);
        assert_eq!((count(&stream.body), count(&stream.falling)), (0, 22));
        let mut sea = World::new_filled(size, 0, Material::Air);
        water_at(&mut sea, (0, 128), 10, deep);
        let body = column(&sea, &table, &near, 30, 1, 10);
        assert_eq!((count(&body.body), count(&body.falling)), (22, 0));
        let mut w = floor();
        water_at(&mut w, (0, 64), 70, 100); // a pool
        water_at(&mut w, (40, 42), 66, 70); // a 2 px ridge on it, beside a box at x 42..52
        let ridge = column(&w, &table, &near, 41, -1, 60);
        assert_eq!((count(&ridge.body), count(&ridge.falling)), (12, 0));
    }

    /// The simulation's fall counter makes water fall, however it ends below; a piece under water holds it up.
    #[test]
    fn a_fall_counter_breaks_support_and_a_piece_gives_it() {
        let table = MaterialTable::builtin();
        let mut w = floor();
        water_at(&mut w, (30, 41), 80, 100);
        let mut falling = Falling::new(w.size());
        // Mark (40, 95) as falling through the public API: a step's bookkeeping says it fell its whole budget.
        falling.fell(40, 94, 128, 1, 1, false);
        let window = FallingNear::round_box(&falling, 128, (41, 78), &FallRule::default())
            .expect("one falling pixel");
        let near = Nearby {
            falling: Some(&window),
            ..Nearby::default()
        };
        // Rows 80..96 sit on (or are) the falling pixel: falling; rows 96..100 sit on the floor: a body.
        let c = column(&w, &table, &near, 40, -1, 78);
        assert_eq!((count(&c.body), count(&c.falling)), (4, 16));
        // Water over air, resting on a piece: a body.
        let mut w2 = World::new_filled(w.size(), 0, Material::Air);
        water_at(&mut w2, (31, 41), 80, 90);
        let mut piece = PixelMask::new(w2.size());
        for x in 31..41 {
            piece.insert(x, 90);
        }
        let near = Nearby {
            pieces: Some(&piece),
            ..Nearby::default()
        };
        let c = column(&w2, &table, &near, 40, -1, 78);
        assert_eq!((count(&c.body), count(&c.falling)), (10, 0));
    }

    /// The contact counts falling side water and falling drops over the head; a pool beside you counts nothing.
    #[test]
    fn falling_contact_counts_streams_and_drops_but_not_a_pool() {
        let table = MaterialTable::builtin();
        let mut w = floor();
        let (x0, y0) = (50, 60); // box rows 60..82, air under it down to the floor at 100
        water_at(&mut w, (x0 - 2, x0), 60, 90); // a 2 px stream down the left side, ending in mid-air
        water_at(&mut w, (x0 + PLAYER_W, x0 + PLAYER_W + 8), 70, 100); // a pool on the right, on the floor
        let c = falling_contact(&w, &table, &Nearby::default(), x0, y0);
        assert_eq!(
            c,
            FallingContact {
                side_rows: 22,
                head_cols: 0
            }
        );
        assert!((c.share() - 0.5).abs() < 1e-9);
        // Drops falling onto the head (counters) count as head columns.
        let mut falling = Falling::new(w.size());
        for x in x0..x0 + 4 {
            w.set_cell(x, y0 - 3, WATER);
            falling.fell(x, y0 - 4, 128, 1, 1, false);
        }
        let window = FallingNear::round_box(&falling, 128, (x0, y0), &FallRule::default()).unwrap();
        let near = Nearby {
            falling: Some(&window),
            ..Nearby::default()
        };
        assert_eq!(falling_contact(&w, &table, &near, x0, y0).head_cols, 4);
    }

    /// Fix run 3 (I-0146, from the nightly review): a window round a box near x = 0 reaches across the planet's wrap
    /// seam both ways (`FallingNear::at` wraps with `rem_euclid`), so a stream just left of the seam still counts.
    #[test]
    fn the_window_reads_falling_water_across_the_wrap_seam() {
        let w = floor(); // 128 px round
        let mut falling = Falling::new(w.size());
        falling.fell(126, 59, 128, 1, 1, false); // (126, 60): 2 px left of the seam
        falling.fell(1, 59, 128, 1, 1, false); // (1, 60): just right of it
        let rule = FallRule::default();
        let left_of_seam = FallingNear::round_box(&falling, 128, (124, 50), &rule).unwrap();
        assert!(left_of_seam.at(126, 60) && left_of_seam.at(1, 60));
        let right_of_seam = FallingNear::round_box(&falling, 128, (0, 50), &rule).unwrap();
        assert!(right_of_seam.at(1, 60), "inside, right of the seam");
        assert!(right_of_seam.at(126, 60), "-2 wraps round to 126");
        assert!(!right_of_seam.at(60, 60), "far away: outside the window");
    }

    /// Fix run 3 (I-0146): a window reaching above the world's top (y < 0, the sky) or below its bottom row neither
    /// panics nor invents falling water there.
    #[test]
    fn a_window_past_the_top_or_bottom_of_the_world_is_safe() {
        let w = floor(); // 128 px tall
        let mut falling = Falling::new(w.size());
        falling.fell(40, 99, 128, 1, 1, false); // (40, 100)
        let rule = FallRule::default();
        let high = FallingNear::round_box(&falling, 128, (36, -20), &rule);
        assert!(
            high.is_none_or(|n| !n.at(40, -5)),
            "nothing falls in the sky"
        );
        let low = FallingNear::round_box(&falling, 128, (36, 90), &rule).unwrap();
        assert!(low.at(40, 100));
        assert!(
            !low.at(40, 130) && !low.at(40, 200),
            "below the world: nothing"
        );
    }

    /// Fix run 3 (I-0146): a 1 px air gap across a pool (for one tick, before the water above drops into it). The
    /// water under the gap is a body; the water above it has air under it, so for that tick it is falling, not a
    /// body: a swimmer whose box spans the gap feels it for a tick (the sim fills the gap the next tick). Pinned so a
    /// change to that rule is a decision, not an accident.
    #[test]
    fn a_one_pixel_gap_in_a_pool_makes_the_water_above_it_fall_for_that_tick() {
        let (table, near) = (MaterialTable::builtin(), Nearby::default());
        let mut w = floor();
        water_at(&mut w, (30, 41), 80, 100);
        for x in 30..41 {
            w.set_cell(x, 90, 0); // the gap: row 90 is air
        }
        let c = column(&w, &table, &near, 40, -1, 78); // box rows 78..100
        assert_eq!((count(&c.body), count(&c.falling)), (9, 10), "{c:?}");
    }

    /// Fix run 3 (I-0144): `water.body_px` is the rule's width. A 2 px stream down a wall-less shaft is falling with
    /// the default (6 px); with the ⚠ setting at 2 it counts as a body again (the old climb).
    #[test]
    fn body_px_decides_how_wide_a_body_is() {
        let table = MaterialTable::builtin();
        let mut w = floor();
        water_at(&mut w, (60, 62), 60, 100); // 2 px wide, resting on the floor
        let near = Nearby::default();
        assert_eq!(count(&column(&w, &table, &near, 60, 1, 78).body), 0);
        let narrow = Nearby {
            rule: FallRule {
                body_px: 2,
                ..FallRule::default()
            },
            ..Nearby::default()
        };
        assert_eq!(count(&column(&w, &table, &narrow, 60, 1, 78).body), 22);
    }

    /// The push follows gravity: none at 0, weaker on the Moon, never past the top speed, never slows a fast fall.
    #[test]
    fn carried_down_follows_gravity_and_never_passes_the_top_speed() {
        let dt = 1.0 / 60.0;
        assert_eq!(carried_down(-120.0, 0.0, 15.0, 1.0, 500.0, dt), -120.0);
        assert_eq!(carried_down(-120.0, 1.0, 0.0, 1.0, 500.0, dt), -120.0);
        let earth = carried_down(-120.0, 1.0, 15.0, 1.0, 500.0, dt);
        let moon = carried_down(-120.0, 1.0, 15.0, 0.165, 500.0, dt);
        assert!(
            earth > 0.0,
            "a full waterfall turns a swim up into sinking: {earth}"
        );
        assert!(moon > -120.0 && moon < earth, "weaker on the Moon: {moon}");
        assert_eq!(carried_down(600.0, 1.0, 15.0, 1.0, 500.0, dt), 600.0);
        assert!(carried_down(-120.0, 1.0, 1e6, 1.0, 500.0, dt) <= 500.0);
    }
}
