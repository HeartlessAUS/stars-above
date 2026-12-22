//! Digging and placing.
//!
//! - **Reach:** you can only affect the world within [`REACH_PX`] of your centre. Pointing further away acts at
//!   the furthest point in that direction ([`aim_point`]).
//! - **Digging** has two modes (switch live in the debug panel, F5):
//!   - **Block** (default, Hearty's experiment): mines the block under the cursor a few pixels per tick, so a block
//!     takes time. Near a block's edge the neighbour joins in, and near a corner all four around it: up to 4 blocks
//!     at once ([`mining_cells`]). Which pixels go first is the *order*: nearest open air (erodes from the exposed side),
//!     from the centre, or from the cursor. While it works, a few random pixels just outside the cell are chipped
//!     too (the *fringe*), so mining leaves natural-looking noise instead of perfect squares. Neighbouring blocks
//!     are only nicked, never removed.
//!   - **Circle** (the original): an instant round bite (radius [`DIG_RADIUS_PX`]) every few ticks.
//!
//!   Bedrock never breaks. Each material mines at its own speed (`mining_speed` in data/materials.ron: stone is
//!   slower than dirt, sand faster).
//! - **Placing** fills the 8×8 block cell at the aim point, if the whole cell is empty (air or water) and no player
//!   is in it. Blocks snap to the grid (decision D-0014); digging doesn't. Placed sand and gravel fall like loose
//!   sand, unless the switch `placed_sand_falls` is off: then they're marked FIXED and stay put (Q-0014 C).
//!   **Water in the cell** (Spike 1 M0, A2): it used to be overwritten (lost). Now, with `place_into_liquid` = push
//!   aside (default), it's moved to the nearest free spots first (the search a sinking piece uses), and with no room
//!   for all of it the block isn't placed; with refused, a block never goes where there's water.
//!
//! Every pixel a tool makes or removes is also written in the [`Edits`] ledger (Spike 1 M0, `conservation.rs`), so
//! the server can prove every tick that nothing else made or lost a pixel.
//!
//! **Test bench tools** (M3b plan section 4; each player picks them in the F5 "Tools" tab, sent with their input):
//! - **Pour** (instead of Block): while "place" is held, the selected material streams from the cursor, `pour_rate`
//!   pixels a second at random spots within `pour_radius_px`. Only into air, never inside a player.
//! - **Vacuum** (instead of Dig): while "dig" is held, removes only things that flow (sand, gravel, water, loose
//!   crumbs) within `vacuum_radius_px`, nearest first, `vacuum_rate` pixels a second. Never rock, so it can't wreck
//!   a test bench.
//!
//! Every pixel removed and every block placed is listed in [`Edits`], so the server can wake the sand simulation
//! there and look for crumbs (stray pixels) next to the removed ones.

use crate::conservation::Ledger;
use crate::player::{PLAYER_H, PLAYER_W, Player};
use crate::tuning::Tuning;
use sa_net::{MiningMode, MiningOrder, PlaceIntoLiquid, PlaceTool, PlayerInput, RemoveTool};
use sa_world::{
    BLOCK_PX, Behaviour, FIXED, ID_MASK, LOOSE, Material, MaterialTable, World, is_held, is_loose,
    noise::hash01, shortest_dx,
};
use std::collections::BTreeSet;

/// How far you can reach, in pixels (7 blocks).
pub const REACH_PX: f64 = 56.0;
/// Radius of each dig "bite", in pixels.
pub const DIG_RADIUS_PX: f64 = 3.5;
/// Ticks between dig bites / block placements while the button is held.
const DIG_EVERY: u32 = 3;
const PLACE_EVERY: u32 = 8;

/// The point the player acts on: the aim, pulled in to within reach. Works across the wrap seam.
pub fn aim_point(centre: (f64, f64), aim: (f64, f64), width: f64) -> (f64, f64) {
    let dx = shortest_dx(centre.0, aim.0, width);
    let dy = aim.1 - centre.1;
    let dist = (dx * dx + dy * dy).sqrt();
    let k = if dist > REACH_PX {
        REACH_PX / dist
    } else {
        1.0
    };
    ((centre.0 + dx * k).rem_euclid(width), centre.1 + dy * k)
}

/// What one player's digging and placing changed this tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edits {
    /// Chunks that changed (to send to clients).
    pub chunks: BTreeSet<(i64, i64)>,
    /// Every pixel removed (where crumbs may have been cut loose).
    pub removed: Vec<(i64, i64)>,
    /// Every block cell filled (bx, by).
    pub placed: Vec<(i64, i64)>,
    /// Every pixel the Pour tool put down (it falls or flows from there).
    pub poured: Vec<(i64, i64)>,
    /// Every pixel the Vacuum tool took. Kept apart from `removed` on purpose: the vacuum never cuts rock, so it
    /// doesn't need the crumb check.
    pub vacuumed: Vec<(i64, i64)>,
    /// Both ends of every liquid pixel a placed block pushed out of its cell (Spike 1 M0), to wake the simulation.
    pub moved: Vec<(i64, i64)>,
    /// What these tools made (+) and removed (−), per material (Spike 1 M0: the server's "nothing made or lost"
    /// ledger, `conservation.rs`).
    pub ledger: Ledger,
    // ---- Background walls (G-0039, `background.rs`). Appended. ----
    /// Every back-wall pixel mined (it is gone: nothing behind it any more).
    pub back_removed: Vec<(i64, i64)>,
    /// Every back-wall pixel built (BUILT).
    pub back_placed: Vec<(i64, i64)>,
    /// What these tools made (+) and removed (−) of the BACK walls, per material: its own ledger, because back walls
    /// are counted apart from the world in front (they never move, so only tools change their totals).
    pub back_ledger: Ledger,
    // ---- Mining crumbs (G-0039 part B, `collect.rs`). Appended. ----
    /// Every crumb mining dropped (`mining.drops_crumbs`): front pixels left where they were cut as LOOSE crumbs
    /// (also in `removed`), and back-wall crumbs put in front of the mined back wall.
    pub dropped: Vec<(i64, i64)>,
    /// Of `dropped`, how many came from back walls.
    pub back_dropped: u32,
    /// Back-wall pixels mined behind water whose crumb found no free spot (gone, as before part B).
    pub back_no_room: u32,
    // ---- Crumbs rumble (idea I-0162, `rumble.rs`). Appended. ----
    /// Where this player mined this tick (the aim point, pulled in to reach), if they held the mining tool (front
    /// dig, not the vacuum; or mining a back wall): the crumbs round it rumble.
    pub mining_at: Option<(f64, f64)>,
}

impl Edits {
    /// Remove one pixel (make it air), if it changes anything, and note it.
    fn remove(&mut self, world: &mut World, x: i64, y: i64) {
        let old = world.get_cell(x, y);
        if world.set(x, y, Material::Air) {
            self.ledger.changed(old, 0);
            self.chunks.insert(world.chunk_of(x, y));
            self.removed.push((x, y));
        }
    }

    /// Mine one pixel. With `drops` (`mining.drops_crumbs`, G-0039 part B) it stays where it was cut as a LOOSE crumb
    /// of its own material (any FIXED/held flag cleared, so it falls), noted as removed (mined) and dropped; the
    /// material doesn't change, so the ledger has nothing to say. Without, it is removed as before.
    fn mine(&mut self, world: &mut World, x: i64, y: i64, drops: bool) {
        if !drops {
            return self.remove(world, x, y);
        }
        let crumb = (world.get_cell(x, y) & ID_MASK) | LOOSE;
        if world.set_cell(x, y, crumb) {
            self.chunks.insert(world.chunk_of(x, y));
            self.removed.push((x, y));
            self.dropped.push((x, y));
        }
    }
}

/// Can mining take pixel byte `cell`? Breakable, and, when mining drops crumbs, not already a loose crumb (a crumb is
/// a pixel already mined: it falls, packs or is collected; mining it again would cut the same pixel for ever).
fn minable(cell: u8, t: &Tuning) -> bool {
    Material::from_u8(cell).is_breakable() && !(t.mining.drops_crumbs && is_loose(cell))
}

/// Apply a player's dig/place for this tick, with the built-in materials (the tests' shorthand). Returns the chunks
/// that changed. The OLD mining (`mining.drops_crumbs` off): these tests are about which pixels go and how fast;
/// mining crumbs (part B) have their own tests below.
#[cfg(test)]
pub fn act(
    world: &mut World,
    p: &mut Player,
    input: &PlayerInput,
    boxes: &[(f64, f64)],
    t: &Tuning,
    tick: u64,
) -> BTreeSet<(i64, i64)> {
    let old = Tuning {
        mining: crate::collect::MiningTuning {
            drops_crumbs: false,
        },
        ..*t
    };
    act_with(
        world,
        &MaterialTable::builtin(),
        p,
        input,
        boxes,
        &old,
        tick,
    )
    .chunks
}

/// Apply a player's dig/place for this tick. `boxes` are every player's top-left (placing can't trap anyone).
/// `tick` seeds the random fringe chips (repeatable). `table` gives each material's mining speed and says which
/// materials are powders.
pub fn act_with(
    world: &mut World,
    table: &MaterialTable,
    p: &mut Player,
    input: &PlayerInput,
    boxes: &[(f64, f64)],
    t: &Tuning,
    tick: u64,
) -> Edits {
    let mut edits = Edits::default();
    p.dig_wait = p.dig_wait.saturating_sub(1);
    p.place_wait = p.place_wait.saturating_sub(1);
    let width = world.size().width_px() as f64;
    let (ax, ay) = aim_point(p.centre(), (input.aim_x, input.aim_y), width);

    if !input.dig {
        p.mining_cell = None;
        p.mining_budget = 0.0;
        p.vacuum_budget = 0.0;
    }
    if !input.place {
        p.pour_budget = 0.0;
    }
    if input.dig && input.remove_tool != RemoveTool::Vacuum {
        edits.mining_at = Some((ax, ay)); // I-0162: the crumbs round it rumble (`rumble.rs`)
    }
    if input.dig && input.remove_tool == RemoveTool::Vacuum {
        vacuum(world, table, p, (ax, ay), t, &mut edits);
    } else if input.dig && t.mining_mode == MiningMode::Block {
        mine_block(world, table, p, (ax, ay), t, tick, &mut edits);
    } else if input.dig && p.dig_wait == 0 {
        p.dig_wait = DIG_EVERY;
        let r = DIG_RADIUS_PX.ceil() as i64;
        for dy in -r..=r {
            for dx in -r..=r {
                if (dx * dx + dy * dy) as f64 > DIG_RADIUS_PX * DIG_RADIUS_PX {
                    continue;
                }
                let (x, y) = (ax.floor() as i64 + dx, ay.floor() as i64 + dy);
                if minable(world.get_cell(x, y), t) {
                    edits.mine(world, x, y, t.mining.drops_crumbs);
                }
            }
        }
    }

    if input.place && input.place_tool == PlaceTool::Pour {
        pour(world, table, p, input, (ax, ay), boxes, t, tick, &mut edits);
    } else if input.place && input.place_tool == PlaceTool::Block && p.place_wait == 0 {
        // Background walls (G-0039): the two back-wall place tools are `background.rs`'s, not a block in front.
        place_block(world, table, p, input, (ax, ay), boxes, t, &mut edits);
    }
    edits
}

/// Place the selected block in the grid cell at `aim`, if the cell holds nothing solid, no player and no piece.
/// Liquid in the cell (Spike 1 M0, A2; before, the block overwrote it): with `place_into_liquid` = push aside it's
/// moved to the nearest free spots first (no room for all of it = no block); with refused, no block.
#[allow(clippy::too_many_arguments)] // the same context every tool gets, spelled out rather than bundled
fn place_block(
    world: &mut World,
    table: &MaterialTable,
    p: &mut Player,
    input: &PlayerInput,
    (ax, ay): (f64, f64),
    boxes: &[(f64, f64)],
    t: &Tuning,
    edits: &mut Edits,
) {
    let (bx, by) = (
        ax.floor() as i64 / BLOCK_PX,
        (ay.floor() as i64).div_euclid(BLOCK_PX),
    );
    let m = Material::from_u8(input.place_material);
    // Never place into a falling piece (M4 slice 2): the block would overlap its pixels.
    let in_piece = p.pieces.as_ref().is_some_and(|mask| {
        mask.any_in(
            bx * BLOCK_PX,
            by * BLOCK_PX,
            (bx + 1) * BLOCK_PX,
            (by + 1) * BLOCK_PX,
        )
    });
    if m == Material::Air || in_piece || !can_place(world, bx, by, boxes) {
        return;
    }
    if !make_room_for_block(world, table, p, (bx, by), boxes, t, edits) {
        return; // liquid in the way and nowhere to put it (or the setting says refuse)
    }
    p.place_wait = PLACE_EVERY;
    // Placed sand falls (Q-0014 C1) unless switched off: then it's marked FIXED and stays put.
    let powder = table.kind(m as u8) == Behaviour::Powder;
    let cell = if powder && !t.placed_sand_falls {
        m as u8 | FIXED
    } else {
        m as u8
    };
    for y in by * BLOCK_PX..(by + 1) * BLOCK_PX {
        for x in bx * BLOCK_PX..(bx + 1) * BLOCK_PX {
            edits.ledger.changed(world.get_cell(x, y), cell); // the block's pixels are made (Spike 1 M0)
        }
    }
    world.fill_block_cells(bx, by, cell);
    edits
        .chunks
        .insert(world.chunk_of(bx * BLOCK_PX, by * BLOCK_PX));
    edits.placed.push((bx, by));
}

/// Spike 1 M0 (A2): empty block cell (bx, by) of liquid before a block goes there. True if the cell is free of
/// liquid now (there was none, or it was all pushed aside); false if the block must not be placed. Never deletes.
fn make_room_for_block(
    world: &mut World,
    table: &MaterialTable,
    p: &Player,
    (bx, by): (i64, i64),
    boxes: &[(f64, f64)],
    t: &Tuning,
    edits: &mut Edits,
) -> bool {
    let mut liquid: Vec<(i64, i64, u8)> = Vec::new();
    for y in by * BLOCK_PX..(by + 1) * BLOCK_PX {
        for x in bx * BLOCK_PX..(bx + 1) * BLOCK_PX {
            let c = world.get_cell(x, y);
            if table.kind(c) == Behaviour::Liquid {
                liquid.push((x, y, c));
            }
        }
    }
    if liquid.is_empty() {
        return true;
    }
    if t.place_into_liquid == PlaceIntoLiquid::Refused {
        return false;
    }
    let corners: Vec<(i64, i64)> = boxes
        .iter()
        .map(|&(x, y)| (x.floor() as i64, y.floor() as i64))
        .collect();
    let Some(homes) = crate::crumble::homes_outside_block(
        world,
        table,
        p.pieces.as_deref(),
        &corners,
        (bx, by),
        &liquid,
        t.push_search_cells as usize,
    ) else {
        return false; // no room for all of it: leave the water and the cell as they are
    };
    for (&(x, y, _), &(tx, ty)) in liquid.iter().zip(&homes) {
        if world.move_cell((x, y), (tx, ty)) {
            edits.moved.extend([(x, y), (tx, ty)]);
            edits.chunks.insert(world.chunk_of(x, y));
            edits.chunks.insert(world.chunk_of(tx, ty));
        }
    }
    // Every home was free and inside the world, so every move happened; check anyway rather than overwrite water.
    liquid
        .iter()
        .all(|&(x, y, _)| table.kind(world.get_cell(x, y)) != Behaviour::Liquid)
}

/// The blocks targeted by block mining: a 1×1, 2×1, 1×2 or 2×2 group of cells, as (first cell, last cell).
///
/// The cursor's own cell is always in it. If the cursor is within `edge_px` of a side of its cell, the
/// neighbour on that side joins in; near a corner (close to two sides) the diagonal one does too, making 4.
/// `edge_px` 0 = always one block; 4 = always four (a block is 8 px).
pub fn mining_cells(ax: f64, ay: f64, edge_px: f64) -> ((i64, i64), (i64, i64)) {
    let b = BLOCK_PX as f64;
    // For one axis: the cell range covered, given where the cursor sits inside its cell.
    let axis = |a: f64| {
        let cell = (a / b).floor() as i64;
        let inside = a - cell as f64 * b; // 0..8
        if inside < edge_px {
            (cell - 1, cell)
        } else if inside >= b - edge_px {
            (cell, cell + 1)
        } else {
            (cell, cell)
        }
    };
    let ((x0, x1), (y0, y1)) = (axis(ax), axis(ay));
    ((x0, y0), (x1, y1))
}

/// Block mining: remove this tick's share of pixels from the targeted blocks, in the chosen order, plus a few
/// random fringe chips just outside them. Each pixel costs 1 / (its material's mining speed) of the budget, so
/// stone (0.7) takes longer than dirt (1.0).
fn mine_block(
    world: &mut World,
    table: &MaterialTable,
    p: &mut Player,
    (ax, ay): (f64, f64),
    t: &Tuning,
    tick: u64,
    edits: &mut Edits,
) {
    let target = mining_cells(ax, ay, t.mining_edge_px);
    if p.mining_cell != Some(target) {
        p.mining_cell = Some(target); // a new target starts from scratch
        p.mining_budget = 0.0;
    }
    let ((c0x, c0y), (c1x, c1y)) = target;
    let blocks = ((c1x - c0x + 1) * (c1y - c0y + 1)) as f64;
    // Split speed (default): the same pixels per second however many blocks are targeted, so aiming at a corner
    // isn't a free 4× speed-up. Unsplit: every targeted block is mined at the full speed.
    let speed = if t.mining_split_speed {
        t.mining_speed
    } else {
        t.mining_speed * blocks
    };
    p.mining_budget += speed * crate::TICK_DT;
    if p.mining_budget < 1.0 / max_mining_speed(table) {
        return; // can't afford even the quickest pixel yet
    }
    // The targeted area in pixels: x0..x1, y0..y1 (end exclusive).
    let (x0, y0, x1, y1) = (
        c0x * BLOCK_PX,
        c0y * BLOCK_PX,
        (c1x + 1) * BLOCK_PX,
        (c1y + 1) * BLOCK_PX,
    );
    // Every pixel that can still be mined, with a score: lowest goes first.
    let air_near = air_pixels_around(world, (x0, y0, x1, y1), 4, t.mining.drops_crumbs);
    let mut candidates: Vec<(f64, i64, i64)> = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            if !minable(world.get_cell(x, y), t) {
                continue;
            }
            let from_cursor = (x as f64 + 0.5 - ax).powi(2) + (y as f64 + 0.5 - ay).powi(2);
            let score = match t.mining_order {
                // A buried area has no air nearby: then it starts from the cursor instead.
                MiningOrder::FromAir if !air_near.is_empty() => air_near
                    .iter()
                    .map(|&(qx, qy)| dist2(x, y, qx, qy))
                    .fold(f64::MAX, f64::min),
                MiningOrder::FromCentre => {
                    // Each block erodes from its own middle.
                    let c = (
                        x.div_euclid(BLOCK_PX) * BLOCK_PX,
                        y.div_euclid(BLOCK_PX) * BLOCK_PX,
                    );
                    (x as f64 - c.0 as f64 - 3.5).powi(2) + (y as f64 - c.1 as f64 - 3.5).powi(2)
                }
                MiningOrder::FromAir | MiningOrder::FromCursor => from_cursor,
            };
            // A little randomness so the edge of the hole is ragged rather than a perfect ring or line.
            candidates.push((score + hash01(tick, x, y) * 1.5, x, y));
        }
    }
    if candidates.is_empty() {
        return; // already empty (or bedrock)
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut mined = 0;
    for &(_, x, y) in &candidates {
        let cost = 1.0 / table.get(world.get(x, y)).mining_speed.max(1e-3);
        if p.mining_budget < cost {
            break;
        }
        p.mining_budget -= cost;
        edits.mine(world, x, y, t.mining.drops_crumbs);
        mined += 1;
    }
    if mined == candidates.len() {
        p.mining_budget = p.mining_budget.fract(); // nothing left to spend it on: don't bank it
    }
    // The fringe: for each pixel mined, a small chance of also chipping one random exposed pixel just outside the
    // targeted area (about 5 per block at 8%), so the hole's surroundings get a little natural noise.
    let f = t.mining_fringe_px.max(0);
    for k in 0..mined {
        if hash01(tick ^ 0x5eed, c0x * 64 + k as i64, c0y) >= t.mining_fringe_chance {
            continue;
        }
        let mut ring: Vec<(i64, i64)> = Vec::new();
        for y in y0 - f..y1 + f {
            for x in x0 - f..x1 + f {
                let inside = x >= x0 && x < x1 && y >= y0 && y < y1;
                let exposed = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .iter()
                    .any(|(dx, dy)| is_open(world, x + dx, y + dy, t.mining.drops_crumbs));
                if !inside && exposed && minable(world.get_cell(x, y), t) {
                    ring.push((x, y));
                }
            }
        }
        if ring.is_empty() {
            break;
        }
        let pick =
            (hash01(tick + k as u64, c0x * 31, c0y * 17) * ring.len() as f64) as usize % ring.len();
        let (x, y) = ring[pick];
        edits.mine(world, x, y, t.mining.drops_crumbs);
    }
}

/// The fastest mining speed multiplier of any material (the cheapest pixel costs 1 / this).
fn max_mining_speed(table: &MaterialTable) -> f64 {
    Material::ALL
        .iter()
        .map(|m| table.get(*m).mining_speed)
        .fold(1e-3, f64::max)
}

/// Every open pixel within `margin` of the area: air, and with `crumbs_open` (mining drops crumbs) loose crumbs too,
/// so mining still erodes from the side it opened (a mined pixel is a crumb now, not air).
fn air_pixels_around(
    world: &World,
    (x0, y0, x1, y1): (i64, i64, i64, i64),
    margin: i64,
    crumbs_open: bool,
) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    for y in y0 - margin..y1 + margin {
        for x in x0 - margin..x1 + margin {
            if is_open(world, x, y, crumbs_open) {
                out.push((x, y));
            }
        }
    }
    out
}

/// Is pixel (x, y) open for mining's purposes: not solid, or (with `crumbs_open`, part B) a loose crumb?
fn is_open(world: &World, x: i64, y: i64, crumbs_open: bool) -> bool {
    let cell = world.get_cell(x, y);
    !Material::from_u8(cell).is_solid() || (crumbs_open && is_loose(cell))
}

fn dist2(ax: i64, ay: i64, bx: i64, by: i64) -> f64 {
    ((ax - bx).pow(2) + (ay - by).pow(2)) as f64
}

// ------------------------------------------------------------------------------------------------------------
// Test bench tools (M3b plan section 4): Pour and Vacuum
// ------------------------------------------------------------------------------------------------------------

/// Where a pour comes from: the pixel byte being poured, and every player's box (pixels never appear inside a
/// player).
struct Spout<'a> {
    cell: u8,
    boxes: &'a [(f64, f64)],
    /// Where the pieces are: their pixels count as taken (review V-0010, L5: poured pixels used to land inside a
    /// resting piece, whose pixels aren't in the world).
    pieces: Option<&'a sa_sim::PixelMask>,
}

/// The pixel byte that pouring `m` makes: sand, gravel and water as they are (they flow by themselves); a solid
/// material such as dirt or stone pours as LOOSE crumbs, so it falls too instead of hanging in the air.
/// WHY not FIXED when "placed sand falls" is off: a pour is a stream, and a stream that froze where it appeared
/// would draw a floating cloud. That switch is for whole blocks.
fn pour_cell(table: &MaterialTable, m: Material) -> u8 {
    if table.kind(m as u8) == Behaviour::Static {
        m as u8 | LOOSE
    } else {
        m as u8
    }
}

/// Pour: while "place" is held, `pour_rate` pixels per second appear at random spots within `pour_radius_px` of
/// the aim point. Only into air, never inside a player; a spot that's taken is simply skipped (so pouring into a
/// full tub doesn't pile up "owed" pixels).
#[allow(clippy::too_many_arguments)] // the same context every tool gets, spelled out rather than bundled
fn pour(
    world: &mut World,
    table: &MaterialTable,
    p: &mut Player,
    input: &PlayerInput,
    aim: (f64, f64),
    boxes: &[(f64, f64)],
    t: &Tuning,
    tick: u64,
    edits: &mut Edits,
) {
    let m = Material::from_u8(input.place_material);
    if m == Material::Air {
        return;
    }
    let pieces = p.pieces.clone();
    let spout = Spout {
        cell: pour_cell(table, m),
        boxes,
        pieces: pieces.as_deref(),
    };
    p.pour_budget += t.pour_rate * crate::TICK_DT;
    let n = p.pour_budget.floor() as i64;
    p.pour_budget -= n as f64;
    for k in 0..n {
        let (x, y) = random_spot(aim, t.pour_radius_px, tick, k);
        pour_one(world, &spout, x, y, edits);
    }
}

/// A random pixel within `radius` of `centre` (evenly spread over the disc), different for every (tick, k).
fn random_spot(centre: (f64, f64), radius: f64, tick: u64, k: i64) -> (i64, i64) {
    // sqrt(u) for the distance spreads the pixels evenly over the disc instead of bunching them in the middle.
    let r = radius.max(0.0) * hash01(tick ^ 0x9055, k, 1).sqrt();
    let angle = std::f64::consts::TAU * hash01(tick ^ 0x9055, k, 2);
    (
        (centre.0 + r * angle.cos()).floor() as i64,
        (centre.1 + r * angle.sin()).floor() as i64,
    )
}

/// Put one poured pixel at (x, y) if that spot is air, inside the world (the sky included, Spike 1 bridge K5) and not
/// inside a player or a piece.
fn pour_one(world: &mut World, spout: &Spout, x: i64, y: i64, edits: &mut Edits) {
    let inside = world.holds_row(y);
    let in_piece = spout.pieces.is_some_and(|m| m.contains(x, y));
    if !inside || in_piece || world.get_cell(x, y) != 0 || in_a_player(world, x, y, spout.boxes) {
        return;
    }
    world.set_cell(x, y, spout.cell);
    edits.ledger.add(spout.cell, 1); // a pixel made (Spike 1 M0 ledger)
    edits.chunks.insert(world.chunk_of(x, y));
    edits.poured.push((x, y));
}

/// Is the pixel (x, y) inside any player's box? (Across the seam too.)
fn in_a_player(world: &World, x: i64, y: i64, boxes: &[(f64, f64)]) -> bool {
    let width = world.size().width_px() as f64;
    boxes.iter().any(|&(px, py)| {
        let dx = shortest_dx(px.floor(), x as f64, width);
        let dy = y as f64 - py.floor();
        (0.0..PLAYER_W as f64).contains(&dx) && (0.0..PLAYER_H as f64).contains(&dy)
    })
}

/// Can the vacuum take this pixel byte? Only things that flow: sand, gravel, water and loose crumbs. Never rock,
/// dirt, bedrock or FIXED sand (they don't flow), so the vacuum can't wreck a test bench's walls.
/// Held generated sand (Q-0019) is taken too: it's ordinary sand that hasn't been disturbed yet, and vacuuming it is
/// the disturbance (otherwise aiming at a sand pocket would do nothing at all).
fn vacuumable(table: &MaterialTable, cell: u8) -> bool {
    matches!(table.kind(cell), Behaviour::Powder | Behaviour::Liquid) || is_held(cell)
}

/// Vacuum: while "dig" is held, removes up to `vacuum_rate` vacuumable pixels per second within
/// `vacuum_radius_px` of the aim point, nearest first.
fn vacuum(
    world: &mut World,
    table: &MaterialTable,
    p: &mut Player,
    aim: (f64, f64),
    t: &Tuning,
    edits: &mut Edits,
) {
    p.vacuum_budget += t.vacuum_rate * crate::TICK_DT;
    let n = p.vacuum_budget.floor() as usize;
    if n == 0 {
        return;
    }
    let near = vacuumable_near(world, table, aim, t.vacuum_radius_px);
    let taken = n.min(near.len());
    // Nothing (or not enough) to take: don't bank the rest, or the next sand to arrive would vanish all at once.
    p.vacuum_budget = if taken < n {
        0.0
    } else {
        p.vacuum_budget - n as f64
    };
    for &(_, x, y) in near.iter().take(taken) {
        edits.ledger.changed(world.get_cell(x, y), 0); // a pixel removed (Spike 1 M0 ledger)
        world.set_cell(x, y, 0);
        edits.chunks.insert(world.chunk_of(x, y));
        edits.vacuumed.push((x, y));
    }
}

/// Every vacuumable pixel within `radius` of `aim`, as (distance², x, y), nearest first.
fn vacuumable_near(
    world: &World,
    table: &MaterialTable,
    aim: (f64, f64),
    radius: f64,
) -> Vec<(f64, i64, i64)> {
    let r = radius.max(0.0).ceil() as i64;
    let (cx, cy) = (aim.0.floor() as i64, aim.1.floor() as i64);
    let mut near: Vec<(f64, i64, i64)> = Vec::new();
    for y in cy - r..=cy + r {
        for x in cx - r..=cx + r {
            let d2 = dist2(x, y, cx, cy);
            if d2 <= radius * radius && vacuumable(table, world.get_cell(x, y)) {
                near.push((d2, x, y));
            }
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near
}

/// Is the block cell (bx, by) entirely empty, inside the world (the sky included, Spike 1 bridge K5), and clear of
/// every player?
fn can_place(world: &World, bx: i64, by: i64, boxes: &[(f64, f64)]) -> bool {
    let (x0, y0) = (bx * BLOCK_PX, by * BLOCK_PX);
    if !world.holds_row(y0)
        || y0 + BLOCK_PX > world.size().height_px()
        || world.any_solid(x0, y0, x0 + BLOCK_PX, y0 + BLOCK_PX)
    {
        return false;
    }
    let width = world.size().width_px() as f64;
    !boxes.iter().any(|&(px, py)| {
        // Overlap test using the shortest distance across the seam.
        let dx = shortest_dx(x0 as f64, px, width);
        dx < BLOCK_PX as f64
            && dx > -(PLAYER_W as f64)
            && py < (y0 + BLOCK_PX) as f64
            && py + PLAYER_H as f64 > y0 as f64
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::flat_world;

    fn player_at(x: f64, y: f64) -> Player {
        Player::new(0, x, y)
    }

    /// The original instant round bite.
    fn circle() -> Tuning {
        Tuning {
            mining_mode: MiningMode::Circle,
            ..Tuning::default()
        }
    }

    /// Hold dig on the cell (13, 25) (pixels 104..112 × 200..208, the top row of the ground) for `ticks` ticks.
    fn mine(w: &mut World, t: &Tuning, ticks: u64) {
        let mut p = player_at(100.0, 178.0);
        let dig = PlayerInput {
            dig: true,
            aim_x: 108.0,
            aim_y: 204.0,
            ..Default::default()
        };
        for tick in 0..ticks {
            act(w, &mut p, &dig, &[], t, tick);
        }
    }

    fn solid_in_cell(w: &World, bx: i64, by: i64) -> usize {
        (0..64)
            .filter(|i| w.get(bx * 8 + i % 8, by * 8 + i / 8).is_solid())
            .count()
    }

    #[test]
    fn block_mining_takes_time_then_clears_the_cell() {
        let t = Tuning::default(); // block mode, 80 px/s
        let mut w = flat_world();
        mine(&mut w, &t, 6); // 0.1 s
        let left = solid_in_cell(&w, 13, 25);
        assert!(
            (50..64).contains(&left),
            "not instant: {left} of 64 left after 0.1 s"
        );
        mine(&mut w, &t, 54); // 1 s in total: 80 px of budget for a 64 px block
        assert_eq!(solid_in_cell(&w, 13, 25), 0, "cleared within a second");
    }

    #[test]
    fn from_air_erodes_the_exposed_side_first() {
        let t = Tuning::default();
        let mut w = flat_world(); // air above row 200
        mine(&mut w, &t, 12); // ~16 px
        let top_row_gone = (104..112).filter(|x| !w.get(*x, 200).is_solid()).count();
        let bottom_row_gone = (104..112).filter(|x| !w.get(*x, 207).is_solid()).count();
        assert!(
            top_row_gone >= 6 && bottom_row_gone == 0,
            "top {top_row_gone}, bottom {bottom_row_gone}"
        );
    }

    #[test]
    fn the_cursor_targets_one_two_or_four_blocks() {
        // Block (13, 25) covers pixels 104..112 × 200..208. Edge zone: 2 px.
        assert_eq!(
            mining_cells(108.0, 204.0, 2.0),
            ((13, 25), (13, 25)),
            "middle: one block"
        );
        assert_eq!(
            mining_cells(111.0, 204.0, 2.0),
            ((13, 25), (14, 25)),
            "right edge: two"
        );
        assert_eq!(
            mining_cells(108.0, 200.5, 2.0),
            ((13, 24), (13, 25)),
            "top edge: two"
        );
        assert_eq!(
            mining_cells(104.5, 207.5, 2.0),
            ((12, 25), (13, 26)),
            "bottom-left corner: four"
        );
        assert_eq!(
            mining_cells(104.5, 207.5, 0.0),
            ((13, 25), (13, 25)),
            "edge zone 0: always one"
        );
    }

    #[test]
    fn corner_mining_clears_four_blocks() {
        let mut w = flat_world();
        for by in 25..27 {
            for bx in 13..15 {
                assert_eq!(solid_in_cell(&w, bx, by), 64);
            }
        }
        // Aim at the corner where blocks (13..=14, 25..=26) meet: pixel (112, 208).
        let mut p = player_at(100.0, 178.0);
        let dig = PlayerInput {
            dig: true,
            aim_x: 112.0,
            aim_y: 208.0,
            ..Default::default()
        };
        let t = Tuning::default(); // split speed: 80 px/s shared → 256 px in ~3.2 s
        for tick in 0..240 {
            act(&mut w, &mut p, &dig, &[], &t, tick);
        }
        for by in 25..27 {
            for bx in 13..15 {
                assert_eq!(solid_in_cell(&w, bx, by), 0, "block ({bx},{by}) cleared");
            }
        }
    }

    #[test]
    fn unsplit_speed_mines_each_block_at_full_speed() {
        let dig = PlayerInput {
            dig: true,
            aim_x: 112.0,
            aim_y: 208.0,
            ..Default::default()
        };
        let removed = |split: bool| {
            let mut w = flat_world();
            let mut p = player_at(100.0, 178.0);
            let t = Tuning {
                mining_split_speed: split,
                mining_fringe_chance: 0.0,
                ..Tuning::default()
            };
            for tick in 0..30 {
                act(&mut w, &mut p, &dig, &[], &t, tick);
            }
            (25..27)
                .flat_map(|by| (13..15).map(move |bx| (bx, by)))
                .map(|(bx, by)| 64 - solid_in_cell(&w, bx, by))
                .sum::<usize>()
        };
        let (split, full) = (removed(true), removed(false));
        assert!(
            (39..=41).contains(&split),
            "split: 80 px/s for 0.5 s = 40, got {split}"
        );
        assert!(
            (158..=161).contains(&full),
            "unsplit: 4 × 40 = 160, got {full}"
        );
    }

    #[test]
    fn a_buried_block_starts_at_the_cursor() {
        let t = Tuning::default();
        let mut w = flat_world();
        // Cell (13, 30) is buried deep (pixels 104..112 × 240..248); aim at its bottom-right corner.
        let mut p = player_at(100.0, 178.0);
        p.y = 200.0; // inside reach (reach is checked from the player's centre)
        let dig = PlayerInput {
            dig: true,
            aim_x: 111.0,
            aim_y: 247.0,
            ..Default::default()
        };
        for tick in 0..3 {
            act(&mut w, &mut p, &dig, &[], &t, tick);
        }
        assert!(
            !w.get(111, 247).is_solid(),
            "the corner under the cursor goes first"
        );
        assert!(w.get(104, 240).is_solid(), "the far corner is still there");
    }

    #[test]
    fn from_centre_starts_in_the_middle() {
        let t = Tuning {
            mining_order: MiningOrder::FromCentre,
            ..Tuning::default()
        };
        let mut w = flat_world();
        mine(&mut w, &t, 6);
        assert!(
            !w.get(107, 203).is_solid() || !w.get(108, 204).is_solid(),
            "the middle goes first"
        );
        assert!(w.get(104, 207).is_solid(), "corners last");
    }

    #[test]
    fn the_fringe_only_nicks_neighbours() {
        let t = Tuning::default();
        let mut w = flat_world();
        mine(&mut w, &t, 180); // 3 s of mining one cell
        assert_eq!(solid_in_cell(&w, 13, 25), 0);
        let nicked: usize = [(12, 25), (14, 25), (13, 26)]
            .iter()
            .map(|&(bx, by)| 64 - solid_in_cell(&w, bx, by))
            .sum();
        assert!(nicked >= 1, "some noise around the hole");
        for (bx, by) in [(12, 25), (14, 25), (13, 26)] {
            assert!(
                solid_in_cell(&w, bx, by) >= 56,
                "neighbour ({bx},{by}) must only be nicked"
            );
        }
    }

    #[test]
    fn aim_is_pulled_in_to_reach_even_across_the_seam() {
        let (x, y) = aim_point((10.0, 100.0), (-500.0, 100.0), 1024.0);
        assert!(
            (shortest_dx(10.0, x, 1024.0) + REACH_PX).abs() < 1e-6,
            "{x}"
        );
        assert_eq!(y, 100.0);
        assert_eq!(
            aim_point((10.0, 100.0), (20.0, 110.0), 1024.0),
            (20.0, 110.0)
        );
    }

    #[test]
    fn digging_chips_a_small_circle_and_never_bedrock() {
        let mut w = flat_world();
        let mut p = player_at(100.0, 178.0); // standing on row 200
        let dig = PlayerInput {
            dig: true,
            aim_x: 110.0,
            aim_y: 204.0,
            ..Default::default()
        };
        let me = [(p.x, p.y)];
        let changed = act(&mut w, &mut p, &dig, &me, &circle(), 0);
        assert!(!changed.is_empty());
        assert_eq!(w.get(110, 204), Material::Air);
        assert_eq!(w.get(110, 210), Material::Dirt, "only a small bite");
        // Bedrock (rows 496..512) can't be dug, even when aimed at directly.
        let mut deep = player_at(100.0, 470.0);
        let at_bedrock = PlayerInput {
            dig: true,
            aim_x: 105.0,
            aim_y: 500.0,
            ..Default::default()
        };
        act(&mut w, &mut deep, &at_bedrock, &[], &circle(), 0);
        assert_eq!(w.get(105, 500), Material::Bedrock);
    }

    #[test]
    fn holding_dig_repeats_at_a_steady_pace() {
        let mut w = flat_world();
        let mut p = player_at(100.0, 178.0);
        let dig = PlayerInput {
            dig: true,
            aim_x: 110.0,
            aim_y: 204.0,
            ..Default::default()
        };
        let bites = (0..30)
            .filter(|_| !act(&mut w, &mut p, &dig, &[], &circle(), 0).is_empty())
            .count();
        assert!((1..=10).contains(&bites), "{bites} bites in 30 ticks");
    }

    #[test]
    fn stone_mines_slower_than_dirt_and_sand_faster() {
        let t = Tuning::default();
        let mined_in_half_a_second = |m: Material| {
            let mut w = flat_world();
            w.fill_block(13, 25, m);
            mine(&mut w, &t, 30);
            64 - solid_in_cell(&w, 13, 25)
        };
        let (dirt, stone, sand) = (
            mined_in_half_a_second(Material::Dirt),
            mined_in_half_a_second(Material::Stone),
            mined_in_half_a_second(Material::Sand),
        );
        assert!(
            (38..=41).contains(&dirt),
            "dirt: 80 px/s × 0.5 s = 40, got {dirt}"
        );
        assert!((26..=29).contains(&stone), "stone at 0.7: 28, got {stone}");
        assert!(sand >= 58, "sand at 1.5: 60, got {sand}");
    }

    #[test]
    fn mining_lists_the_removed_pixels_and_placing_lists_the_block() {
        let mut w = flat_world();
        let mut p = player_at(100.0, 178.0);
        let table = MaterialTable::builtin();
        let dig = PlayerInput {
            dig: true,
            aim_x: 108.0,
            aim_y: 204.0,
            ..Default::default()
        };
        let e = act_with(&mut w, &table, &mut p, &dig, &[], &Tuning::default(), 0);
        assert!(!e.removed.is_empty());
        // Part B (mining crumbs, on by default): every mined pixel stays where it was cut as a loose crumb.
        assert_eq!(e.dropped, e.removed);
        assert!(
            e.removed
                .iter()
                .all(|&(x, y)| w.get_cell(x, y) == Material::Dirt as u8 | LOOSE)
        );
        assert!(
            e.ledger.is_empty(),
            "a crumb is the same pixel: nothing made or lost"
        );
        let old = Tuning {
            mining: crate::collect::MiningTuning {
                drops_crumbs: false,
            },
            ..Tuning::default()
        };
        let e = act_with(&mut w, &table, &mut p, &dig, &[], &old, 1);
        assert!(e.removed.iter().all(|&(x, y)| w.get(x, y) == Material::Air));
        assert!(e.dropped.is_empty());
        let place = PlayerInput {
            place: true,
            aim_x: 124.0,
            aim_y: 196.0,
            place_material: Material::Sand as u8,
            ..Default::default()
        };
        let e = act_with(&mut w, &table, &mut p, &place, &[], &Tuning::default(), 1);
        assert_eq!(e.placed, vec![(15, 24)]);
        assert_eq!(
            w.get_cell(120, 192),
            Material::Sand as u8,
            "falls: no FIXED flag"
        );
        // With "placed sand falls" off, the same block is marked FIXED.
        let off = Tuning {
            placed_sand_falls: false,
            ..Tuning::default()
        };
        p.place_wait = 0;
        let fixed = PlayerInput {
            aim_x: 140.0,
            ..place
        };
        act_with(&mut w, &table, &mut p, &fixed, &[], &off, 2);
        assert_eq!(w.get_cell(136, 192), Material::Sand as u8 | FIXED);
    }

    #[test]
    fn placing_fills_one_empty_cell_but_never_on_a_player() {
        let mut w = flat_world();
        let mut p = player_at(100.0, 178.0);
        let place = |x: f64, y: f64| PlayerInput {
            place: true,
            aim_x: x,
            aim_y: y,
            place_material: Material::Stone as u8,
            ..Default::default()
        };
        let me = [(p.x, p.y)];
        // Into the air beside the player: cell (15, 24) = pixels 120..128 × 192..200.
        act(&mut w, &mut p, &place(124.0, 196.0), &me, &circle(), 0);
        assert_eq!(w.get(120, 192), Material::Stone);
        assert_eq!(w.get(127, 199), Material::Stone);
        // Onto the player: refused.
        p.place_wait = 0;
        let changed = act(&mut w, &mut p, &place(104.0, 190.0), &me, &circle(), 0);
        assert!(changed.is_empty());
        assert_eq!(w.get(104, 190), Material::Air);
        // Into solid ground: refused.
        p.place_wait = 0;
        assert!(act(&mut w, &mut p, &place(124.0, 210.0), &me, &circle(), 0).is_empty());
    }

    // ---- Pour and Vacuum (M3b test bench tools) ----

    fn pour_input(m: Material, x: f64, y: f64) -> PlayerInput {
        PlayerInput {
            place: true,
            aim_x: x,
            aim_y: y,
            place_material: m as u8,
            place_tool: PlaceTool::Pour,
            ..Default::default()
        }
    }

    /// Pour for 1 s at (x, y). Each tick the poured pixels are cleared again, standing in for the sand simulation
    /// (which would let them fall away), so the pour never runs out of free spots. Returns every pixel poured.
    fn pour_for_a_second(p: &mut Player, x: f64, y: f64, boxes: &[(f64, f64)]) -> Vec<(i64, i64)> {
        let mut w = flat_world();
        let table = MaterialTable::builtin();
        let t = Tuning::default(); // 240 px/s, radius 4
        let input = pour_input(Material::Sand, x, y);
        let mut poured = Vec::new();
        for tick in 0..60 {
            let e = act_with(&mut w, &table, p, &input, boxes, &t, tick);
            for &(px, py) in &e.poured {
                w.set_cell(px, py, 0);
            }
            poured.extend(e.poured);
        }
        poured
    }

    #[test]
    fn pour_streams_pixels_at_the_set_rate_within_the_radius_never_inside_a_player() {
        let mut p = player_at(100.0, 178.0); // the box covers x 100..110, y 178..200
        let me = [(p.x, p.y)];
        let open = pour_for_a_second(&mut p, 120.0, 170.0, &me);
        assert!(
            (225..=240).contains(&open.len()),
            "240 px/s (two spots in one tick can clash): {}",
            open.len()
        );
        for &(x, y) in &open {
            let d2 = (x as f64 + 0.5 - 120.0).powi(2) + (y as f64 + 0.5 - 170.0).powi(2);
            assert!(
                d2 <= 5.0 * 5.0,
                "within the 4 px radius (plus rounding): {x},{y}"
            );
        }
        // Aimed at the player's own edge: about half the spots fall inside the box and are skipped.
        let edge = pour_for_a_second(&mut p, 109.0, 185.0, &me);
        assert!(!edge.is_empty() && edge.len() < 200, "{}", edge.len());
        for &(x, y) in &edge {
            assert!(
                !(100..110).contains(&x) || !(178..200).contains(&y),
                "inside the player at {x},{y}"
            );
        }
    }

    #[test]
    fn pouring_dirt_makes_loose_crumbs_and_water_stays_water() {
        let table = MaterialTable::builtin();
        assert_eq!(
            pour_cell(&table, Material::Dirt),
            Material::Dirt as u8 | LOOSE
        );
        assert_eq!(pour_cell(&table, Material::Water), Material::Water as u8);
        assert_eq!(pour_cell(&table, Material::Sand), Material::Sand as u8);
    }

    #[test]
    fn the_vacuum_takes_loose_stuff_nearest_first_but_never_rock() {
        let mut w = flat_world(); // dirt from row 200
        let table = MaterialTable::builtin();
        let t = Tuning::default(); // 600 px/s, radius 6
        for y in 190..200 {
            for x in 120..130 {
                w.set_cell(x, y, Material::Sand as u8); // a 10 × 10 heap of sand on the dirt
            }
        }
        w.set_cell(124, 189, Material::Sand as u8 | FIXED); // one fixed sand pixel: firm, stays
        let before_dirt = (190..230)
            .flat_map(|y| (110..140).map(move |x| (x, y)))
            .filter(|&(x, y)| w.get(x, y) == Material::Dirt)
            .count();
        let mut p = player_at(100.0, 178.0);
        let input = PlayerInput {
            dig: true,
            aim_x: 125.0,
            aim_y: 199.0,
            remove_tool: RemoveTool::Vacuum,
            ..Default::default()
        };
        let first = act_with(&mut w, &table, &mut p, &input, &[], &t, 0);
        assert_eq!(first.vacuumed.len(), 10, "600 px/s = 10 a tick");
        // The 10 nearest sand pixels to the cursor (the dirt under it is skipped): all within about 2 px.
        assert!(
            first
                .vacuumed
                .iter()
                .all(|&(x, y)| (x - 125).pow(2) + (y - 199).pow(2) <= 5)
        );
        for tick in 1..120 {
            act_with(&mut w, &table, &mut p, &input, &[], &t, tick);
        }
        let dirt = (190..230)
            .flat_map(|y| (110..140).map(move |x| (x, y)))
            .filter(|&(x, y)| w.get(x, y) == Material::Dirt)
            .count();
        assert_eq!(dirt, before_dirt, "the dirt under it is untouched");
        assert_eq!(
            w.get_cell(124, 189),
            Material::Sand as u8 | FIXED,
            "fixed sand is firm"
        );
        assert_eq!(
            p.vacuum_budget, 0.0,
            "nothing left in reach: nothing banked"
        );
        assert!(
            first.removed.is_empty(),
            "vacuuming isn't mining (no crumb check)"
        );
    }

    /// Part B (G-0039, Hearty: "foreground and background mining drops crumbs for every pixel"): mining a block with
    /// crumbs on turns all 64 of its pixels into crumbs where they were cut, in about the same time as before (a crumb
    /// is never mined twice), and the ledger stays empty: nothing is made or lost.
    #[test]
    fn mining_with_crumbs_turns_a_whole_block_into_crumbs_and_never_mines_one_twice() {
        let mut w = flat_world();
        let table = MaterialTable::builtin();
        let mut p = player_at(100.0, 178.0);
        let t = Tuning {
            mining_fringe_chance: 0.0,
            ..Tuning::default()
        };
        assert!(t.mining.drops_crumbs, "on by default");
        let dig = PlayerInput {
            dig: true,
            aim_x: 108.0,
            aim_y: 204.0,
            ..Default::default()
        };
        let mut dropped = Vec::new();
        for tick in 0..60 {
            let e = act_with(&mut w, &table, &mut p, &dig, &[], &t, tick);
            assert!(e.ledger.is_empty());
            dropped.extend(e.dropped);
        }
        let crumbs = (0..64)
            .filter(|i| w.get_cell(104 + i % 8, 200 + i / 8) == Material::Dirt as u8 | LOOSE)
            .count();
        assert_eq!(crumbs, 64, "the whole block is crumbs (1 s at 80 px/s)");
        dropped.sort();
        dropped.dedup();
        assert_eq!(dropped.len(), 64, "each pixel dropped exactly one crumb");
    }
}
