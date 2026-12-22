//! # Background walls on the server: mining and building the back wall, saving it, counting it (plan G-0039)
//!
//! **What it's for.** The world's background layer (`sa_world` `background.rs`) is data; this file is what the game
//! DOES with it on the server:
//! - **Mining** ([`act`]): while a player holds "mine the back wall" (right click by default, setting
//!   `edit.right_click`), the back wall at the aim point is mined pixel by pixel, at the same reach and speed as the
//!   ground in front (`mining_speed` × each material's own speed), over the same 1–4 blocks the cursor targets. Only
//!   where the pixel in FRONT is already empty (air or a liquid): Hearty, "requires foreground in block removed
//!   first". Bedrock never breaks, as in front.
//! - **Building** (setting `edit.right_click` = place background block, until Spike 5's hotbar): fills the empty back
//!   wall of the block cell at the aim point with the selected material, marked BUILT. Only built back walls hold up
//!   the block in front (support, `sa_sim` `support.rs`).
//! - **Nothing made or lost**: every back-wall pixel a tool mines or builds goes into its own ledger
//!   ([`BackState::ledger`]); the check is: back-wall totals now − ledger = totals at the start, every tick, for free
//!   (the world keeps running counts). Part B (mining crumbs) turns mined pixels into crumbs instead.
//! - **Saves** ([`Server::back_to_save`], [`lay_back`]): only back-wall chunks that differ from the natural one, in
//!   the optional critical section `!background` (`sa_save`); the natural back wall is worked out from the seed again.
//! - **Guests**: a chunk whose back wall changed goes out as `ServerMsg::ChunkBack` with that chunk's news
//!   (`clients.rs`); a late joiner is sent every changed one ([`Server::changed_back_chunks`]).
//!
//! ```text
//!   right click held ──place, PlaceTool::MineBack──► act(): pixels behind empty front pixels → 0 (ledger −1 each)
//!                    ──place, PlaceTool::PlaceBack─► act(): empty back pixels of the cell → material | BUILT (ledger +1)
//!   changed chunks ──► dirty (clients) ──► ChunkBack to every window; support recounts that chunk's blocks
//! ```

use crate::conservation::Ledger;
use crate::edit::{Edits, aim_point, mining_cells};
use crate::player::Player;
use crate::tuning::Tuning;
use crate::{Server, TICK_DT};
use sa_net::{PlayerId, PlayerInput};
use sa_world::{
    BLOCK_PX, BUILT, Behaviour, CHUNK, ID_MASK, LOOSE, MATERIAL_IDS, Material, MaterialTable, World,
};
use std::collections::BTreeMap;

mod ships; // ships' back walls: mining them, their holes, guests' news (step 7)

/// Ticks between back-wall blocks built while the button is held (as for blocks in front).
const PLACE_BACK_EVERY: u32 = 8;

/// The back walls' world settings (`Tuning.background`; F5 Crumble tab). Appended to `Tuning`, so older saved tunings
/// load with these defaults.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct BackgroundTuning {
    /// BUILT back-wall pixels (of 64) behind a block that make it an anchor (A-bg3: 32, half a block, like the support
    /// hold line). 0 = back walls hold nothing. Copied into the support numbers every tick (`sa_sim` `support.rs`).
    pub hold_px: u32,
}

impl Default for BackgroundTuning {
    fn default() -> Self {
        BackgroundTuning { hold_px: 32 }
    }
}

/// One player's back-wall tool between ticks: which blocks it is mining, the pixels "owed", and the build wait.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BackTool {
    cell: Option<((i64, i64), (i64, i64))>,
    budget: f64,
    place_wait: u32,
}

/// The server's background memory between ticks (see the file header).
#[derive(Clone, Debug, Default)]
pub(crate) struct BackState {
    /// Each player's tool.
    pub(crate) tools: BTreeMap<PlayerId, BackTool>,
    /// Back-wall chunk counters of the world as it started (or as generated again under a loaded save): a chunk
    /// whose counter has moved since changed (saves keep it, late joiners are sent it).
    base: BTreeMap<(i64, i64), u32>,
    /// Back-wall totals per material when counting started (None until the first tick).
    start: Option<[u64; MATERIAL_IDS]>,
    /// What tools mined (−) and built (+) of back walls since then.
    pub ledger: Ledger,
    /// Running totals for the flight log and F3: back-wall pixels mined and built since the start, all players.
    pub mined_total: u64,
    pub placed_total: u64,
    /// Ships' back walls: their mined holes and the mining in progress (`background/ships.rs`).
    pub(crate) ships: ships::ShipBacks,
}

impl BackState {
    /// The memory for a world that starts now: its stored back-wall chunks' counters are the base.
    pub(crate) fn new(world: &World) -> BackState {
        BackState {
            base: world
                .back_stored_chunks()
                .map(|(cx, cy, _)| ((cx, cy), world.back_version(cx, cy)))
                .collect(),
            ..Default::default()
        }
    }
}

/// Apply one player's back-wall tool for this tick (see the file header). `p` is at its world spot (aboard players
/// are measured there, as for the tools in front). Writes what it did into `edits`. `boxes` are every player's
/// top-left: a back-wall crumb behind water pushes the water pixel aside, never into a player (part B).
#[allow(clippy::too_many_arguments)] // the same context every tool gets, spelled out rather than bundled
pub(crate) fn act(
    world: &mut World,
    table: &MaterialTable,
    p: &Player,
    tool: &mut BackTool,
    input: &PlayerInput,
    t: &Tuning,
    edits: &mut Edits,
    boxes: &[(f64, f64)],
) {
    tool.place_wait = tool.place_wait.saturating_sub(1);
    if !input.mine_back() {
        tool.cell = None;
        tool.budget = 0.0;
    }
    let width = world.size().width_px() as f64;
    let aim = aim_point(p.centre(), (input.aim_x, input.aim_y), width);
    if input.mine_back() {
        edits.mining_at.get_or_insert(aim); // I-0162: back-wall crumbs rumble too (`rumble.rs`)
        let corners: Vec<(i64, i64)> = (boxes.iter())
            .map(|&(x, y)| (x.floor() as i64, y.floor() as i64))
            .collect();
        let around = Around {
            pieces: p.pieces.as_deref(),
            corners: &corners,
        };
        mine(world, table, tool, aim, t, edits, &around);
    }
    if input.place_back() && tool.place_wait == 0 {
        place(world, table, tool, aim, input.place_material, edits);
    }
}

/// Can the back wall behind pixel (x, y) be reached: is the pixel in front empty (air or a liquid)?
pub fn front_is_clear(world: &World, table: &MaterialTable, x: i64, y: i64) -> bool {
    let cell = world.get_cell(x, y);
    Material::from_u8(cell) == Material::Air || table.kind(cell) == Behaviour::Liquid
}

/// Mine this tick's share of back-wall pixels in the targeted blocks, nearest the cursor first, each costing
/// 1 / (its material's mining speed) of the budget (the same rule as the ground in front, `edit.rs`). With
/// `mining.drops_crumbs` on, each mined pixel drops a crumb in front ([`drop_back_crumb`]).
fn mine(
    world: &mut World,
    table: &MaterialTable,
    tool: &mut BackTool,
    (ax, ay): (f64, f64),
    t: &Tuning,
    edits: &mut Edits,
    around: &Around,
) {
    let target = mining_cells(ax, ay, t.mining_edge_px);
    if tool.cell != Some(target) {
        tool.cell = Some(target);
        tool.budget = 0.0;
    }
    let ((c0x, c0y), (c1x, c1y)) = target;
    let blocks = ((c1x - c0x + 1) * (c1y - c0y + 1)) as f64;
    let speed = if t.mining_split_speed {
        t.mining_speed
    } else {
        t.mining_speed * blocks
    };
    tool.budget += speed * TICK_DT;
    let mut candidates: Vec<(f64, i64, i64)> = Vec::new();
    for y in c0y * BLOCK_PX..(c1y + 1) * BLOCK_PX {
        for x in c0x * BLOCK_PX..(c1x + 1) * BLOCK_PX {
            let back = world.back(x, y);
            if back == Material::Air || !back.is_breakable() || !front_is_clear(world, table, x, y)
            {
                continue;
            }
            // Part B: a back-wall pixel behind a player's body isn't mined while mining drops crumbs (its crumb would
            // land inside the player). WHY skip rather than move it: the free-spot search never starts inside a player.
            if t.mining.drops_crumbs && around.in_player(world, x, y) {
                continue;
            }
            let d = (x as f64 + 0.5 - ax).powi(2) + (y as f64 + 0.5 - ay).powi(2);
            candidates.push((d, x, y));
        }
    }
    if candidates.is_empty() {
        tool.budget = tool.budget.min(1.0); // nothing to spend it on: don't bank it
        return;
    }
    // Nearest first; ties broken by position, so every run (and every window) mines the same pixels.
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.2, a.1).cmp(&(b.2, b.1))));
    for &(_, x, y) in &candidates {
        let cost = 1.0 / table.get(world.back(x, y)).mining_speed.max(1e-3);
        if tool.budget < cost {
            break;
        }
        tool.budget -= cost;
        if let Some(old) = world.swap_back_cell(x, y, 0) {
            edits.back_ledger.changed(old, 0);
            edits.chunks.insert(world.chunk_of(x, y));
            edits.back_removed.push((x, y));
            if t.mining.drops_crumbs {
                drop_back_crumb(world, table, around, (x, y), old, t, edits);
            }
        }
    }
}

/// Who and what a back-wall crumb mustn't land in: the falling pieces and every player's box (top-left corners).
pub(crate) struct Around<'a> {
    pub pieces: Option<&'a sa_sim::PixelMask>,
    pub corners: &'a [(i64, i64)],
}

impl Around<'_> {
    /// Is world pixel (x, y) inside some player's box (x wraps round the planet)?
    fn in_player(&self, world: &World, x: i64, y: i64) -> bool {
        let width = world.size().width_px();
        (self.corners.iter()).any(|&(bx, by)| {
            (x - bx).rem_euclid(width) < crate::PLAYER_W && y >= by && y < by + crate::PLAYER_H
        })
    }
}

/// Mining crumbs (G-0039 part B; Hearty: "foreground and background mining drops crumbs for every pixel"): the
/// back-wall pixel `old` just mined at `at` drops a LOOSE crumb of its material in FRONT, where it was cut (the front
/// pixel is empty there: back walls are only mined behind air or a liquid). Behind a liquid, the liquid pixel is first
/// moved to the nearest free spot outside its block (the search placing a block uses); with no free spot there is no
/// crumb (the pixel is gone, as before part B; counted in `back_no_room`). Ledgers: the back wall's −1 is written by
/// the caller; the world's +1 here (a tool made a pixel in front), so both stay exact.
fn drop_back_crumb(
    world: &mut World,
    table: &MaterialTable,
    around: &Around,
    (x, y): (i64, i64),
    old: u8,
    t: &Tuning,
    edits: &mut Edits,
) {
    let crumb = (old & ID_MASK) | LOOSE;
    let front = world.get_cell(x, y);
    if table.kind(front) == Behaviour::Liquid {
        let block = (x.div_euclid(BLOCK_PX), y.div_euclid(BLOCK_PX));
        let cap = t.push_search_cells as usize;
        let home = crate::crumble::homes_outside_block(
            world,
            table,
            around.pieces,
            around.corners,
            block,
            &[(x, y, front)],
            cap,
        )
        .and_then(|h| h.first().copied());
        let Some(home) = home.filter(|&h| world.move_cell((x, y), h)) else {
            edits.back_no_room += 1;
            return;
        };
        edits.moved.extend([(x, y), home]);
        edits.chunks.insert(world.chunk_of(home.0, home.1));
    } else if Material::from_u8(front) != Material::Air {
        edits.back_no_room += 1; // can't happen (mined only behind empty front pixels); never overwrite
        return;
    }
    world.set_cell(x, y, crumb);
    edits.ledger.add(crumb, 1);
    edits.chunks.insert(world.chunk_of(x, y));
    edits.dropped.push((x, y));
    edits.back_dropped += 1;
}

/// Build a back wall in the block cell at the aim point: every empty back pixel of the cell gets `material | BUILT`.
/// Nothing happens for air or an unknown material.
fn place(
    world: &mut World,
    table: &MaterialTable,
    tool: &mut BackTool,
    (ax, ay): (f64, f64),
    material: u8,
    edits: &mut Edits,
) {
    let m = Material::from_u8(material);
    if m == Material::Air || table.kind(m as u8) == Behaviour::Liquid {
        return; // a back wall of water would mean nothing
    }
    let (bx, by) = (
        (ax.floor() as i64).div_euclid(BLOCK_PX),
        (ay.floor() as i64).div_euclid(BLOCK_PX),
    );
    let cell = m as u8 | BUILT;
    let mut any = false;
    for y in by * BLOCK_PX..(by + 1) * BLOCK_PX {
        for x in bx * BLOCK_PX..(bx + 1) * BLOCK_PX {
            if world.back_cell(x, y) != 0 {
                continue;
            }
            if let Some(old) = world.swap_back_cell(x, y, cell) {
                edits.back_ledger.changed(old, cell);
                edits.back_placed.push((x, y));
                any = true;
            }
        }
    }
    if any {
        edits
            .chunks
            .insert(world.chunk_of(bx * BLOCK_PX, by * BLOCK_PX));
        tool.place_wait = PLACE_BACK_EVERY;
    }
}

/// Lay a save's changed back-wall chunks over the (regenerated) world. A chunk of the wrong size or outside the
/// world means a damaged save: an error, never half-loaded.
pub(crate) fn lay_back(world: &mut World, chunks: &[sa_save::BackChunkSave]) -> Result<(), String> {
    for c in chunks {
        let (cx, cy) = (c.cx as i64, c.cy as i64);
        let inside = cx < world.size().chunks_x as i64 && world.holds_row(cy * CHUNK as i64);
        if !inside || c.cells.len() != CHUNK * CHUNK {
            return Err(format!("the save's back wall ({cx}, {cy}) is damaged"));
        }
        world.set_back_chunk_cells(cx, cy, &c.cells);
    }
    Ok(())
}

impl Server {
    /// Note what the back-wall tools did this tick (the ledger and the running totals).
    pub(crate) fn note_back_edits(&mut self, e: &Edits) {
        self.back.ledger.merge(&e.back_ledger.0);
        self.back.mined_total += e.back_removed.len() as u64;
        self.back.placed_total += e.back_placed.len() as u64;
    }

    /// Start counting back walls now if not yet started (called at the start of every tick).
    pub(crate) fn back_conservation_begin(&mut self) {
        if self.back.start.is_none() {
            self.back.start = Some(self.world.back_counts());
        }
    }

    /// Back-wall materials whose totals don't add up: (material, expected, actual). Empty = nothing made or lost.
    pub fn back_mismatches(&self) -> Vec<(Material, i64, i64)> {
        let now = self.world.back_counts();
        let start = self.back.start.unwrap_or(now);
        (1..MATERIAL_IDS)
            .filter(|&i| now[i] as i64 - self.back.ledger.0[i] != start[i] as i64)
            .map(|i| {
                let expected = start[i] as i64 + self.back.ledger.0[i];
                (Material::from_u8(i as u8), expected, now[i] as i64)
            })
            .collect()
    }

    /// Back-wall pixels mined and built since the start, all players (the flight log's and F3's numbers).
    pub fn back_totals(&self) -> (u64, u64) {
        (self.back.mined_total, self.back.placed_total)
    }

    /// The back-wall chunks whose counter moved since the start (what a save keeps and a late joiner is sent), as
    /// (cx, cy), top row first.
    pub fn changed_back_chunks(&self) -> Vec<(i64, i64)> {
        let mut out: Vec<(i64, i64)> = self
            .world
            .back_stored_chunks()
            .filter(|&(cx, cy, _)| {
                self.back.base.get(&(cx, cy)).copied().unwrap_or(0)
                    != self.world.back_version(cx, cy)
            })
            .map(|(cx, cy, _)| (cx, cy))
            .collect();
        out.sort_by_key(|&(cx, cy)| (cy, cx));
        out
    }

    /// The `!background` section: every back-wall chunk that differs from the natural back wall, and ships' mined
    /// back walls. Empty (no section written) while nobody changed a back wall.
    pub(crate) fn back_to_save(&self) -> sa_save::BackgroundSection {
        sa_save::BackgroundSection {
            ships: self.ship_backs_to_save(),
            chunks: self
                .world
                .back_changed_chunks()
                .map(|(cx, cy, cells)| sa_save::BackChunkSave {
                    cx: cx as u32,
                    cy: cy as i32,
                    cells: cells.to_vec(),
                })
                .collect(),
        }
    }

    /// After a load: the regenerated world's back-wall counters are the base, so the loaded ones count as changed.
    pub(crate) fn set_back_base(&mut self, base: BackState) {
        self.back.base = base.base;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_world::{NaturalBack, WorldSize};

    /// A 4 × 2 chunk world: air above row 64, stone below, natural back wall (stone) from row 64.
    fn world() -> World {
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 2,
        };
        let mut w = World::new_filled(size, 1, Material::Air);
        for y in 64..128 {
            for x in 0..256 {
                w.set(x, y, Material::Stone);
            }
        }
        let n = size.width_px() as usize;
        w.set_natural_back(NaturalBack {
            top: vec![64; n],
            dirt_end: vec![64; n],
            bedrock_top: vec![120; n],
        });
        w
    }

    fn input(mine: bool, aim: (f64, f64)) -> PlayerInput {
        PlayerInput {
            place: mine,
            place_tool: sa_net::PlaceTool::MineBack,
            aim_x: aim.0,
            aim_y: aim.1,
            ..Default::default()
        }
    }

    /// Hearty: "requires foreground in block removed first". Behind solid stone nothing is mined; once the front
    /// pixels are gone, the back wall behind them goes, and only behind them.
    #[test]
    fn the_back_wall_is_mined_only_behind_empty_front_pixels() {
        let mut w = world();
        let table = MaterialTable::builtin();
        let p = Player::new(0, 100.0, 50.0);
        let mut tool = BackTool::default();
        let t = Tuning::default();
        let aim = (108.0, 76.0); // block (13, 9), inside the stone
        for _ in 0..120 {
            let mut e = Edits::default();
            act(
                &mut w,
                &table,
                &p,
                &mut tool,
                &input(true, aim),
                &t,
                &mut e,
                &[],
            );
            assert!(e.back_removed.is_empty(), "nothing behind solid stone");
        }
        for y in 72..80 {
            for x in 104..108 {
                w.set(x, y, Material::Air); // the left half of the block in front is dug out
            }
        }
        let mut mined = 0;
        for _ in 0..300 {
            let mut e = Edits::default();
            act(
                &mut w,
                &table,
                &p,
                &mut tool,
                &input(true, aim),
                &t,
                &mut e,
                &[],
            );
            mined += e.back_removed.len();
            assert_eq!(
                e.back_ledger.0[Material::Stone as usize],
                -(e.back_removed.len() as i64)
            );
            // Part B (mining crumbs): each mined back pixel drops a stone crumb in front, made in the world's ledger.
            assert_eq!(e.dropped, e.back_removed);
            assert_eq!(
                e.ledger.0[Material::Stone as usize],
                e.back_removed.len() as i64
            );
        }
        assert_eq!(mined, 32, "exactly the 32 pixels behind the dug half");
        assert!((104..108).all(|x| w.back_cell(x, 75) == 0));
        assert!((104..108).all(|x| w.get_cell(x, 75) == Material::Stone as u8 | LOOSE));
        assert!((108..112).all(|x| w.back(x, 75) == Material::Stone));
        assert_eq!(w.back_counts(), w.count_back());
    }

    /// Part B: behind water, the water pixel is pushed aside and the crumb takes its place (nothing made or lost).
    #[test]
    fn a_back_wall_crumb_behind_water_pushes_the_water_aside() {
        let mut w = world();
        let table = MaterialTable::builtin();
        let p = Player::new(0, 100.0, 40.0);
        let mut tool = BackTool::default();
        let t = Tuning::default();
        w.set(108, 64, Material::Water); // one water pixel in front of the stone back wall at (108, 64), air above
        let mut e = Edits::default();
        for _ in 0..4 {
            act(
                &mut w,
                &table,
                &p,
                &mut tool,
                &input(true, (108.5, 64.5)),
                &t,
                &mut e,
                &[],
            );
        }
        assert_eq!(w.back_cell(108, 64), 0, "mined");
        assert_eq!(
            w.get_cell(108, 64),
            Material::Stone as u8 | LOOSE,
            "the crumb"
        );
        assert_eq!(e.moved.len(), 2, "the water moved to a free spot");
        assert_eq!(
            table.kind(w.get_cell(e.moved[1].0, e.moved[1].1)),
            Behaviour::Liquid
        );
        assert_eq!(e.back_no_room, 0);
    }

    /// Building fills only the empty back pixels of the cell, BUILT, and the ledger counts them.
    #[test]
    fn building_a_back_wall_fills_the_empty_cell_with_built_pixels() {
        let mut w = world();
        let table = MaterialTable::builtin();
        let p = Player::new(0, 100.0, 20.0);
        let mut tool = BackTool::default();
        let t = Tuning::default();
        let mut i = input(false, (100.0, 30.0)); // block (12, 3), in the sky
        i.place = true;
        i.place_tool = sa_net::PlaceTool::PlaceBack;
        i.place_material = Material::Dirt as u8;
        let mut e = Edits::default();
        act(&mut w, &table, &p, &mut tool, &i, &t, &mut e, &[]);
        assert_eq!(e.back_placed.len(), 64);
        assert_eq!(e.back_ledger.0[Material::Dirt as usize], 64);
        assert_eq!(w.back_cell(97, 25), Material::Dirt as u8 | BUILT);
        let mut again = Edits::default();
        tool.place_wait = 0;
        act(&mut w, &table, &p, &mut tool, &i, &t, &mut again, &[]);
        assert!(again.back_placed.is_empty(), "already full");
    }
}
