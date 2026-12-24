//! # Pixel particles: flying pixels that land back in the grid (M4 slices 3–4, G-0015)
//!
//! **What it's for.** Some pixels need to FLY for a moment instead of dropping straight down in the grid: pixels a
//! settling piece can't put anywhere (clashes), pixels a hard landing knocks off a piece (chips), water a fast body
//! throws out (splashes), and, with the F5 switch "crumbs fly as particles", fresh mining crumbs. This file is the
//! one system that carries all of them. Each particle IS a pixel: its byte (material and flags) is kept exactly,
//! and when it lands it is written back into the world. Nothing is made, nothing is lost, nothing is deleted.
//!
//! ```text
//!   sources (settle clashes, chips, splashes, flying crumbs)
//!        │  a Spawn each: its particles + what kind of burst it was
//!        ▼
//!   Particles::add ── each starts in a free cell (one starting inside rock moves to the nearest free cell)
//!        │           ── the burst is noted in `news` (what M7 will send instead of positions)
//!        ▼
//!   every tick: gravity × the planet's g; through water with drag; in moving air, along with the wind
//!        │      (`wind/drops.rs`); moved ONE CELL AT A TIME along its path
//!        │
//!        ├─ next cell is free (air; or water, for a heavy particle) ──► keep flying
//!        └─ next cell is rock, sand, a piece, a player, the world's floor ──► LAND in the last free cell
//!                (a heavy particle that stopped in water goes to the nearest free cell above it: it then sinks
//!                 through the water like any loose pixel)
//! ```
//!
//! **No tunnelling.** A particle never jumps over a cell: its path is walked cell by cell (the "voxel walk" of
//! Amanatides and Woo: at each step, cross whichever cell border the line reaches first), and the walk only ever
//! moves sideways OR up/down, never diagonally, so it can't slip between two pixels that touch at a corner either.
//! Speed is capped at [`TOP_SPEED_PX_S`] only so one tick's walk stays short.
//!
//! **They hit the grid, piece footprints and players, not each other.** Over the cap (`max_particles`) the OLDEST
//! land at once, where they are.
//!
//! **Repeatable.** Particles live in a plain list in the order they were made, and every random choice (spreads,
//! speeds) comes from a hash of the tick and position (`sa_world::noise::hash01`), so a script gives the same
//! result every run.
//!
//! **Saving (M6) and the network (M7).** [`Server::land_all_particles`] puts every particle into the grid at its
//! nearest free cell (nothing made or lost), so a save never has to store flying pixels. The bursts of each tick
//! are collected in one place, [`Particles::news`], for M7 to send instead of [`ServerMsg::ParticleFrame`].

use crate::player::{PLAYER_H, PLAYER_W};
use crate::wind::drops::{DropAir, DropWind};
use crate::{Server, TICK_DT};
use sa_net::{ParticleDot, ServerMsg};
use sa_sim::{PixelMask, Sim};
use sa_world::{Behaviour, MaterialTable, World, is_loose, noise::hash01};
use std::collections::{BTreeSet, VecDeque};
use std::time::Instant;

/// The fastest a particle may fly (px/s). Not a feel number: it only keeps one tick's cell-by-cell walk short (20
/// cells a tick). Falling pieces top out at 960 px/s and players at 500, so nothing thrown by them is slowed.
pub const TOP_SPEED_PX_S: f64 = 1200.0;

/// How many cells the search for a free cell may look at when a particle starts (or finds itself) inside something
/// solid: a clash pixel inside rock, a splash drop inside a player's box. 64 × 64.
const NEAR_SEARCH_CELLS: usize = 4096;
/// I-0161 run 2 S1: how far up a heavy particle landing in water looks for the water's surface to push its water to
/// (rows; the harbour is about 200 px deep).
const WATER_COLUMN_ROWS: i64 = 512;

/// The last-resort search when a particle MUST land (over the cap, or the whole list for a save) and nothing is free
/// nearby: a whole planet's worth of cells, so a free cell is always found (there is always air somewhere).
const FAR_SEARCH_CELLS: usize = 1 << 24;

/// One flying pixel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Particle {
    /// The pixel byte it will land as (material and flags, exactly).
    pub cell: u8,
    /// Position (world pixels, y down; x kept inside the planet strip) and speed (px/s).
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    /// A mining crumb ("crumbs fly as particles"): it may still fade once it lands (the M3 rule only fades crumbs
    /// that mining made).
    pub mining_crumb: bool,
    /// I-0161 run 2 S3 (`meet.rs`): the air takes this share of this drop's sideways and upward speed a second (0 = it
    /// feels no air, as every other particle), once `glide` more ticks have passed.
    pub air_drag: f64,
    pub glide: u8,
}

impl Particle {
    /// A particle with this byte at (x, y), flying at (vx, vy).
    pub fn new(cell: u8, x: f64, y: f64, vx: f64, vy: f64) -> Particle {
        Particle {
            cell,
            x,
            y,
            vx,
            vy,
            mining_crumb: false,
            air_drag: 0.0,
            glide: 0,
        }
    }

    /// The world cell it is in.
    fn cell_pos(&self) -> (i64, i64) {
        (self.x.floor() as i64, self.y.floor() as i64)
    }
}

/// What made a burst of particles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BurstKind {
    /// A settling piece's pixel that had nowhere to go (rock, another piece or a player was there).
    Clash = 0,
    /// Pixels a hard landing knocked off a piece.
    Chip = 1,
    /// Water a fast piece or player threw out.
    Splash = 2,
    /// Mining crumbs, with "crumbs fly as particles" on.
    Crumb = 3,
    /// I-0161 run 2 S1: loose grains (sand, gravel, crumbs) a fast body ploughed into and flung like an impact
    /// (`crumble/plough.rs`). Appended: never reorder (the numbers index `ParticleStats::made`).
    Plough = 4,
}

/// One source event's particles, summed up (the "particle news" of a tick; what M7 will send instead of every
/// position): what made it, where (the centre of its particles, world pixels), how many, and their average speed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Burst {
    pub kind: BurstKind,
    pub x: f64,
    pub y: f64,
    pub count: u32,
    pub vx: f64,
    pub vy: f64,
}

/// Particles a source has made, waiting to join the flying ones (see [`Particles::add`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Spawn {
    pub kind: BurstKind,
    pub particles: Vec<Particle>,
}

/// Numbers from the particles' work (F5 Particles tab, harness reports, the spec's measurements).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ParticleStats {
    /// Flying now, and the most at once since the start.
    pub flying: usize,
    pub peak: usize,
    /// Made since the start, by [`BurstKind`] (clash, chip, splash, crumb, plough).
    pub made: [u64; 5],
    /// Landed since the start; of those, how many landed early because the cap was reached.
    pub landed: u64,
    pub landed_at_cap: u64,
    /// Bytes the last tick's `ParticleFrame` takes on the wire (the real encoded size: about 4 + 5 a particle), and
    /// in total.
    pub last_frame_bytes: usize,
    pub total_frame_bytes: u64,
    /// Time of the last tick's particle step (µs).
    pub step_us: u64,
}

impl ParticleStats {
    /// Every particle made since the start, of any kind.
    pub fn made_total(&self) -> u64 {
        self.made.iter().sum()
    }
}

/// The world as particles see it, and where landing leaves its marks. Built by the server for each particle job.
pub struct Ground<'a> {
    pub world: &'a mut World,
    pub table: &'a MaterialTable,
    /// Every piece's footprint (solid to particles).
    pub pieces: &'a PixelMask,
    /// Every player's box (top-left pixel); solid to particles.
    pub boxes: &'a [(i64, i64)],
    pub sim: &'a mut Sim,
    /// Chunks that changed (sent to clients).
    pub dirty: &'a mut BTreeSet<(i64, i64)>,
    /// Pixels that changed (held generated sand near them lets go, Q-0019).
    pub changes: &'a mut Vec<(i64, i64)>,
    /// I-0161 run 2 S1: a heavy particle that stops in water lands there, swapping with the water
    /// (`particles.heavy_sink_in_water`; see [`Ground::land`]).
    pub heavy_sink: bool,
}

impl Ground<'_> {
    fn height(&self) -> i64 {
        self.world.size().height_px()
    }

    /// Is (x, y) inside a player's box?
    fn in_box(&self, x: i64, y: i64) -> bool {
        let width = self.world.size().width_px();
        self.boxes
            .iter()
            .any(|&(bx, by)| (x - bx).rem_euclid(width) < PLAYER_W && y >= by && y < by + PLAYER_H)
    }

    /// Can a particle LAND in (x, y): air, inside the world (the sky included, up to its ceiling: Spike 1 bridge K5),
    /// no piece, no player?
    fn free(&self, x: i64, y: i64) -> bool {
        self.world.holds_row(y)
            && self.world.get_cell(x, y) == 0
            && !self.pieces.contains(x, y)
            && !self.in_box(x, y)
    }

    /// Can a particle FLY into (x, y)? Air (an unstored sky chunk, or above the sky's ceiling, reads as air); water
    /// too for a heavy particle. Never a piece, a player, the floor of the world. Pieces and players are checked
    /// first (Spike 1 M0, C3). Since the bridge (K5) the sky is real cells, so a platform up there stops a particle
    /// like the ground does.
    fn passable(&self, x: i64, y: i64, liquid: bool) -> bool {
        if y >= self.height() {
            return false;
        }
        if self.pieces.contains(x, y) || self.in_box(x, y) {
            return false;
        }
        let c = self.world.get_cell(x, y);
        c == 0 || (!liquid && self.table.kind(c) == Behaviour::Liquid)
    }

    /// Is the byte at (x, y) water?
    fn wet(&self, x: i64, y: i64) -> bool {
        self.table.kind(self.world.get_cell(x, y)) == Behaviour::Liquid
    }

    /// The nearest cell a particle can land in, searching outwards from (x, y) (up first, so of two equally near the
    /// higher wins), looking at most `cap` cells. `through_rock` = the search may pass through anything (a pixel that
    /// starts INSIDE rock); otherwise only through air, water, loose stuff, pieces and players (a particle in the
    /// open never jumps through a wall).
    fn nearest_free(&self, x: i64, y: i64, cap: usize, through_rock: bool) -> Option<(i64, i64)> {
        if self.free(x, y) {
            return Some((x, y));
        }
        let mut seen = PixelMask::new(self.world.size());
        seen.insert(x, y);
        let mut queue = VecDeque::from([(x, y)]);
        while let Some((cx, cy)) = queue.pop_front() {
            for (nx, ny) in [(cx, cy - 1), (cx - 1, cy), (cx + 1, cy), (cx, cy + 1)] {
                if !self.world.holds_row(ny) || seen.contains(nx, ny) {
                    continue;
                }
                if seen.len() >= cap {
                    return None;
                }
                seen.insert(nx, ny);
                if self.free(nx, ny) {
                    return Some((nx, ny));
                }
                let c = self.world.get_cell(nx, ny);
                let open = c == 0 || self.table.kind(c) != Behaviour::Static;
                if through_rock || open || self.pieces.contains(nx, ny) || self.in_box(nx, ny) {
                    queue.push_back((nx, ny));
                }
            }
        }
        None
    }

    /// Where a new particle made at (x, y) starts: the nearest free cell, searching through anything (it may be made
    /// inside rock). Exactly the old two-step search (`nearest_free` near, then far), but with `Sim.shortcuts` on and
    /// room round the row it walks a ready-made order and skips what `memory` (this batch's earlier answers) proves
    /// can't be free (fix run 16, E-0080: `particle_search.rs`).
    pub(crate) fn start_cell(
        &self,
        x: i64,
        y: i64,
        memory: &mut crate::particle_search::NearestMemory,
    ) -> Option<(i64, i64)> {
        use crate::particle_search::{first_free, order_fits};
        let width = self.world.size().width_px();
        if self.sim.shortcuts && order_fits(|r| self.world.holds_row(r), width, y) {
            let from = memory.nothing_nearer_than((x, y));
            if let Some((cell, dist)) = first_free(|fx, fy| self.free(fx, fy), (x, y), from) {
                memory.note((x, y), dist);
                return Some(cell);
            }
        }
        self.nearest_free(x, y, NEAR_SEARCH_CELLS, true)
            .or_else(|| self.nearest_free(x, y, FAR_SEARCH_CELLS, true))
    }

    /// Write particle `p` into the world at (x, y), or at the nearest free cell if (x, y) isn't free. Returns false
    /// (it keeps flying) only if no free cell exists anywhere the search looked.
    ///
    /// Spike 1 bridge K5 (replaces M0's drop down the column): the sky is real cells now, so a particle lands where it
    /// is, up there too (before, it was dropped down its column to the ground first). One above the sky's ceiling
    /// (102,400 px up: it can only get there by flying) starts its search from the ceiling's top row, so nothing is
    /// lost. Since bridge run 3 (L3) one flying past the lost-above line lands there (`Particles::land_past_line`).
    fn land(&mut self, p: &Particle, (x, y): (i64, i64)) -> bool {
        let y = y.max(self.world.top_px());
        if self.sinks_here(p.cell, (x, y)) && self.land_in_water(p, (x, y)) {
            return true;
        }
        let spot = self
            .nearest_free(x, y, NEAR_SEARCH_CELLS, false)
            .or_else(|| self.nearest_free(x, y, FAR_SEARCH_CELLS, true));
        let Some((tx, ty)) = spot else {
            return false;
        };
        self.put(p, (tx, ty));
        true
    }

    /// I-0161 run 2 S1: does a particle of `cell` stopping at (x, y) sink there? Only with the setting on, in water,
    /// and only if it is denser than that water (sand, gravel, crumbs, stone chips; planks float).
    fn sinks_here(&self, cell: u8, (x, y): (i64, i64)) -> bool {
        if !self.heavy_sink || self.table.kind(cell) == Behaviour::Liquid || !self.wet(x, y) {
            return false;
        }
        self.table.density(cell) > self.table.density(self.world.get_cell(x, y))
    }

    /// I-0161 run 2 S1 (main's decision on `pillar-by-sinking-ship`): land `p` IN the water at (x, y): the water
    /// pixel there moves to the nearest free cell (exactly one pixel moved, nothing made or lost; up first, as a
    /// sinking grain pushes water up) and the grain takes its place. WHY: before, the grain itself was put on the
    /// nearest free cell above, the water's surface, so flung sand piled up on the sea for a while and read as water
    /// towers. False (nothing written) if no free cell is near: then the old rule runs.
    fn land_in_water(&mut self, p: &Particle, (x, y): (i64, i64)) -> bool {
        let Some(spot) = self
            .top_of_water_above(x, y)
            .or_else(|| self.nearest_free(x, y, NEAR_SEARCH_CELLS, false))
        else {
            return false;
        };
        let water = self.world.get_cell(x, y);
        self.world.set_cell(spot.0, spot.1, water);
        self.sim.wake_around(spot.0, spot.1);
        self.dirty.insert(self.world.chunk_of(spot.0, spot.1));
        self.changes.push(spot);
        self.put(p, (x, y));
        true
    }

    /// The free cell just above the water column standing over (x, y), if the column ends in a free cell (not a
    /// piece, a player, rock or the sky's ceiling): where a grain sinking to (x, y) has pushed its water. At most
    /// `WATER_COLUMN_ROWS` rows up (deeper: the nearest free cell instead).
    fn top_of_water_above(&self, x: i64, y: i64) -> Option<(i64, i64)> {
        let mut ty = y - 1;
        while y - ty < WATER_COLUMN_ROWS && self.world.holds_row(ty) && self.wet(x, ty) {
            ty -= 1;
        }
        self.free(x, ty).then_some((x, ty))
    }

    /// Write particle `p`'s byte at (x, y) (free, or water it swaps with), wake the sand there and note the change.
    fn put(&mut self, p: &Particle, (tx, ty): (i64, i64)) {
        self.world.set_cell(tx, ty, p.cell);
        self.sim.wake_around(tx, ty);
        self.dirty.insert(self.world.chunk_of(tx, ty));
        self.changes.push((tx, ty));
        if is_loose(p.cell) {
            self.sim.add_crumb(tx, ty);
            if p.mining_crumb {
                self.sim.set_may_fade(tx, ty, true);
            }
        }
    }
}

/// Every flying particle, oldest first, and this tick's news.
pub struct Particles {
    list: Vec<Particle>,
    /// The bursts made this tick (cleared by [`Particles::begin_tick`]).
    news: Vec<Burst>,
    /// An empty frame has been sent since the last particle landed (so clients have cleared theirs).
    sent_empty: bool,
    pub stats: ParticleStats,
}

impl Default for Particles {
    fn default() -> Self {
        Particles::new()
    }
}

impl Particles {
    /// No particles.
    pub fn new() -> Particles {
        Particles {
            list: Vec::new(),
            news: Vec::new(),
            sent_empty: true,
            stats: ParticleStats::default(),
        }
    }

    /// How many are flying.
    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// None flying?
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// The flying particles, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = &Particle> {
        self.list.iter()
    }

    /// This tick's bursts (the "particle news"): one per source event, in the order they happened.
    pub fn news(&self) -> &[Burst] {
        &self.news
    }

    /// Start a new tick: forget last tick's news.
    pub fn begin_tick(&mut self) {
        self.news.clear();
    }

    /// Add a source's particles. Each one starts in a free cell: one that starts inside rock, a piece or a player
    /// (a clash pixel, a splash drop inside the player's box) moves to the nearest free cell first. The burst goes
    /// into this tick's news.
    pub fn add(&mut self, spawn: Spawn, ground: &mut Ground) {
        let n = spawn.particles.len();
        if n == 0 {
            return;
        }
        let (mut sx, mut sy, mut svx, mut svy) = (0.0, 0.0, 0.0, 0.0);
        let mut memory = crate::particle_search::NearestMemory::default(); // fix run 16 (E-0080)
        for mut p in spawn.particles {
            let (x, y) = p.cell_pos();
            let start = ground.start_cell(x, y, &mut memory);
            if let Some((fx, fy)) = start
                && (fx, fy) != (x, y)
            {
                (p.x, p.y) = (fx as f64 + 0.5, fy as f64 + 0.5);
            }
            (sx, sy, svx, svy) = (sx + p.x, sy + p.y, svx + p.vx, svy + p.vy);
            self.list.push(p);
        }
        let k = n as f64;
        self.news.push(Burst {
            kind: spawn.kind,
            x: sx / k,
            y: sy / k,
            count: n as u32,
            vx: svx / k,
            vy: svy / k,
        });
        self.stats.made[spawn.kind as usize] += n as u64;
        self.note_count();
    }

    /// Over the cap: the OLDEST particles land at once, where they are (none are deleted).
    pub fn enforce_cap(&mut self, max: usize, ground: &mut Ground) {
        if self.list.len() <= max {
            return;
        }
        let excess = self.list.len() - max;
        let oldest: Vec<Particle> = self.list.drain(..excess).collect();
        let mut kept = Vec::new();
        for p in oldest {
            if ground.land(&p, p.cell_pos()) {
                self.stats.landed += 1;
                self.stats.landed_at_cap += 1;
            } else {
                kept.push(p); // nowhere at all to land (can't happen with air in the world): keep it flying
            }
        }
        kept.append(&mut self.list);
        self.list = kept;
        self.note_count();
    }

    /// One tick for every particle: gravity (`gravity_at(y)` px/s² at the particle's height, already × the planet's
    /// g), water drag, the wind (`wind`: None in calm, `wind/drops.rs`), and the cell-by-cell move; those that hit
    /// something land (see the file header).
    pub fn step(
        &mut self,
        gravity_at: &dyn Fn(f64) -> f64,
        water_drag: f64,
        mut wind: Option<&mut DropWind>,
        ground: &mut Ground,
    ) {
        let started = Instant::now();
        let width = ground.world.size().width_px() as f64;
        let mut still = Vec::with_capacity(self.list.len());
        for mut p in std::mem::take(&mut self.list) {
            let gravity_px = gravity_at(p.y);
            let air = wind.as_mut().and_then(|w| w.at(p.x, p.y));
            match fly(&mut p, gravity_px, water_drag, air, ground) {
                Some(at) if ground.land(&p, at) => self.stats.landed += 1,
                _ => {
                    p.x = p.x.rem_euclid(width);
                    still.push(p);
                }
            }
        }
        self.list = still;
        self.note_count();
        self.stats.step_us = started.elapsed().as_micros() as u64;
    }

    /// Spike 1 bridge L3 (G-0025): every particle above the lost-above line (world y `line_y`) lands now, at the line
    /// under where it is (or the nearest free cell there), so nothing flies off for ever and nothing is lost (the
    /// sky's ceiling is above the line). Returns how many landed. WHY a separate pass: it costs one comparison per
    /// particle, and the list's order is untouched when none crossed (every older script's particles are far below).
    pub fn land_past_line(&mut self, line_y: f64, ground: &mut Ground) -> usize {
        if !self.list.iter().any(|p| p.y < line_y) {
            return 0;
        }
        let (past, mut still): (Vec<Particle>, Vec<Particle>) = std::mem::take(&mut self.list)
            .into_iter()
            .partition(|p| p.y < line_y);
        let mut landed = 0;
        for p in past {
            if ground.land(&p, (p.x.floor() as i64, line_y.ceil() as i64)) {
                landed += 1;
            } else {
                still.push(p); // nowhere at all to land (can't happen with air there): keep it flying
            }
        }
        self.list = still;
        self.stats.landed += landed as u64;
        self.note_count();
        landed
    }

    /// Land every particle at once, each in its nearest free cell (for a save, M6). Nothing made or lost. Returns how
    /// many landed.
    pub fn land_all(&mut self, ground: &mut Ground) -> usize {
        let n = self.list.len();
        self.enforce_cap(0, ground);
        n - self.list.len()
    }

    /// This tick's [`ServerMsg::ParticleFrame`]: every particle's pixel, while there are any, then one empty frame
    /// (so clients clear theirs); None when there's nothing new to say.
    pub fn frame(&mut self, tick: u64) -> Option<ServerMsg> {
        if self.list.is_empty() && self.sent_empty {
            self.stats.last_frame_bytes = 0;
            return None;
        }
        self.sent_empty = self.list.is_empty();
        let dots: Vec<ParticleDot> = self
            .list
            .iter()
            .map(|p| ParticleDot {
                x: p.x.floor() as i32,
                y: p.y.floor() as i32,
                cell: p.cell,
            })
            .collect();
        let msg = ServerMsg::ParticleFrame { tick, dots };
        // The real encoded size (M7's codec; about 4 + 5 a particle), as the local player's outbox sends it.
        self.stats.last_frame_bytes = sa_net::codec::encoded_len(&msg);
        self.stats.total_frame_bytes += self.stats.last_frame_bytes as u64;
        Some(msg)
    }

    /// Add every particle's pixel to a per-material count (index = material id; for "nothing made or lost").
    pub fn add_totals(&self, out: &mut [u64; 64]) {
        for p in &self.list {
            out[(p.cell & sa_world::ID_MASK) as usize] += 1;
        }
    }

    /// Keep `flying` and `peak` up to date.
    fn note_count(&mut self) {
        self.stats.flying = self.list.len();
        self.stats.peak = self.stats.peak.max(self.list.len());
    }
}

/// Move one particle for one tick (see the file header). Some(cell) = it hit something and lands in that cell (the
/// last free one on its path); None = still flying (its position and speed are updated). `air`: the moving air it is in
/// (Spike 1 M4 slice 2; None in calm).
fn fly(
    p: &mut Particle,
    gravity_px: f64,
    water_drag: f64,
    air: Option<DropAir>,
    ground: &Ground,
) -> Option<(i64, i64)> {
    let liquid = ground.table.kind(p.cell) == Behaviour::Liquid;
    let (mut x, mut y) = p.cell_pos();
    if !ground.passable(x, y, liquid) {
        // Something moved into it since last tick (sand fell, a piece or a player came by): land where it is (the
        // landing finds the nearest free cell).
        return Some((x, y));
    }
    // Sky water counts as water too (Spike 1 bridge K5: the sky is real cells; unstored sky reads as air).
    let in_water = !liquid && ground.wet(x, y);
    let keep = if in_water {
        1.0 - water_drag.clamp(0.0, 1.0)
    } else {
        1.0
    };
    // I-0161 run 2 S3: the air holds spray hit out of the air back, so it falls behind the hull that hit it. WHY never
    // its fall: held back too, it would drift down at 45 px/s like mist, not fall like water.
    if p.glide > 0 {
        p.glide -= 1;
    } else if p.air_drag > 0.0 {
        let keep = (1.0 - p.air_drag * TICK_DT).max(0.0);
        p.vx *= keep;
        p.vy = if p.vy < 0.0 { p.vy * keep } else { p.vy };
        // In wind the same drag pulls it toward the moving air, not toward a standstill (and `wind.particles` leaves
        // it alone, so it never feels two drags); a side wind still never touches its fall.
        if let Some(a) = air {
            p.vx += a.v.0 * (1.0 - keep);
            p.vy += a.v.1 * (1.0 - keep);
        }
    } else if let Some(a) = air.filter(|_| !in_water) {
        (p.vx, p.vy) = a.carry((p.vx, p.vy));
    }
    p.vx *= keep;
    p.vy = p.vy * keep + gravity_px * TICK_DT * keep;
    let speed = p.vx.hypot(p.vy);
    if speed > TOP_SPEED_PX_S {
        (p.vx, p.vy) = (p.vx * TOP_SPEED_PX_S / speed, p.vy * TOP_SPEED_PX_S / speed);
    }
    let (tx, ty) = (p.x + p.vx * TICK_DT, p.y + p.vy * TICK_DT);
    let (ex, ey) = (tx.floor() as i64, ty.floor() as i64);
    // The voxel walk (Amanatides & Woo): `t` runs from 0 (start) to 1 (end of this tick's move); `next_x` is the t
    // at which the line crosses the next vertical cell border, `step_x` how much t one whole cell takes. Each step
    // crosses whichever border comes first, so the walk visits every cell the line passes through, one side at a
    // time (never diagonally).
    let (dx, dy) = (tx - p.x, ty - p.y);
    let border = |pos: f64, cell: i64, d: f64| {
        if d > 0.0 {
            ((cell + 1) as f64 - pos) / d
        } else if d < 0.0 {
            (pos - cell as f64) / -d
        } else {
            f64::INFINITY
        }
    };
    let (mut next_x, mut next_y) = (border(p.x, x, dx), border(p.y, y, dy));
    let (step_x, step_y) = (1.0 / dx.abs(), 1.0 / dy.abs());
    let most = (ex - x).abs() + (ey - y).abs();
    for _ in 0..most {
        let (nx, ny) = if next_x < next_y {
            next_x += step_x;
            (x + dx.signum() as i64, y)
        } else {
            next_y += step_y;
            (x, y + dy.signum() as i64)
        };
        if !ground.passable(nx, ny, liquid) {
            return Some((x, y));
        }
        (x, y) = (nx, ny);
    }
    (p.x, p.y) = (tx, ty);
    None
}

/// A random number from 0 to 1 for particle `i` of a burst at (x, y) on `tick`, with a `salt` per use (so the
/// spreads of speed and direction don't line up).
pub fn dice(tick: u64, salt: u64, x: i64, y: i64, i: usize) -> f64 {
    hash01(
        tick ^ salt ^ (i as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15),
        x,
        y,
    )
}

// ---- The server's side: where particles come from and go each tick ----

impl Server {
    /// The flying particles (M4 slices 3–4).
    pub fn particles(&self) -> &Particles {
        &self.particles
    }

    /// This tick's particle bursts (one per source event): the "particle news" M7 will send instead of positions.
    pub fn particle_news(&self) -> &[Burst] {
        self.particles.news()
    }

    /// The particles' numbers (F5 Particles tab, harness reports).
    pub fn particle_stats(&self) -> ParticleStats {
        self.particles.stats
    }

    /// Set what piece `id` is (Spike 1 M3 A4, `crumble/kind.rs`): e.g. `BodyKind::Lost` makes a body that never
    /// settles back into pixels. False if there's no such piece.
    pub fn set_body_kind(&mut self, id: u32, kind: crate::BodyKind) -> bool {
        self.crumble.set_kind(id, kind)
    }

    /// Put every flying particle into the grid at its nearest free cell, now (for a save, M6: then nothing in flight
    /// needs saving). Nothing is made or lost. Returns how many landed. Held generated sand next to where they land
    /// lets go at once (as at the end of a tick, `held.rs`), so nothing is left waiting between ticks for a save to
    /// miss; the chunks they changed go out with [`Server::send_news_now`] or the next tick's news.
    pub fn land_all_particles(&mut self) -> usize {
        if self.particles.is_empty() {
            return 0;
        }
        let mask = self.crumble.mask();
        let places = self.crumble.places();
        let boxes: Vec<(i64, i64)> = self.players.iter().map(|p| p.world_box(places)).collect();
        let mut ground = Ground {
            world: &mut self.world,
            table: &self.materials,
            pieces: &mask,
            boxes: &boxes,
            sim: &mut self.sim,
            dirty: &mut self.dirty,
            changes: &mut self.held_changes,
            heavy_sink: self.tuning.particles.heavy_sink_in_water,
        };
        let n = self.particles.land_all(&mut ground);
        self.let_go_held_near_changes();
        n
    }

    /// Between ticks, after [`Server::land_all_particles`]: send the news now (the chunks the particles landed in,
    /// and the empty particle frame that clears them) exactly as at the end of a tick, and return the local player's
    /// messages. WHY: a save lands the particles; without this the local copy of the world would lag a tick behind
    /// the saved one, and the harness's `SameAsSaved` compares our copy too. WHY through the outboxes and not by
    /// copying chunks: each outbox keeps the copy each client has (the XOR base of `ChunkDelta`); a chunk copied
    /// behind its back would make the next delta wrong. Guests' outboxes get the same news.
    pub fn send_news_now(&mut self) -> Vec<ServerMsg> {
        if self.dirty.is_empty() {
            return Vec::new(); // nothing landed: nothing new to tell anyone
        }
        self.send_news()
    }

    /// The crumb check after mining (the M3 rule: tiny islands left by mining become loose crumbs), and, with F5
    /// "crumbs fly as particles" on, those new crumbs leave the grid as particles with a little random speed.
    pub(crate) fn loosen_crumbs(&mut self, removed: &[(i64, i64)]) {
        let watch = self.tuning.particles.crumbs_fly.then(|| {
            firm_near(
                &self.world,
                removed,
                self.tuning.sim.crumb_max_px as i64 + 1,
            )
        });
        let crumbs =
            self.sim
                .loosen_strays(&mut self.world, &self.materials, &self.tuning.sim, removed);
        self.dirty.extend(crumbs);
        let Some(watch) = watch else {
            return;
        };
        let mut flying = Vec::new();
        for (i, (x, y)) in watch.into_iter().enumerate() {
            let cell = self.world.get_cell(x, y);
            if !is_loose(cell) {
                continue;
            }
            self.world.set_cell(x, y, 0);
            self.sim.set_may_fade(x, y, false);
            self.sim.wake_around(x, y);
            self.dirty.insert(self.world.chunk_of(x, y));
            let spread = dice(self.tick, 0xc4b, x, y, i) - 0.5;
            let mut p = Particle::new(cell, x as f64 + 0.5, y as f64 + 0.5, spread * 80.0, -30.0);
            p.mining_crumb = true;
            flying.push(p);
        }
        self.pending_spawns.push(Spawn {
            kind: BurstKind::Crumb,
            particles: flying,
        });
    }

    /// Move every new particle (from pieces, players and crumbs) into the flying list, then land the oldest if the
    /// list is over the cap. Called after each part of the tick that makes particles, so a pixel is never in
    /// between (the totals count world + pieces + particles).
    pub(crate) fn collect_particles(&mut self) {
        let mut spawns = std::mem::take(&mut self.pending_spawns);
        spawns.extend(self.crumble.take_spawns());
        for p in self.players.iter_mut() {
            if !p.splashed.is_empty() {
                spawns.push(Spawn {
                    kind: BurstKind::Splash,
                    particles: std::mem::take(&mut p.splashed),
                });
            }
        }
        if spawns.is_empty() && self.particles.len() <= self.tuning.particles.max_particles as usize
        {
            return;
        }
        let mask = self.crumble.mask();
        let places = self.crumble.places();
        let boxes: Vec<(i64, i64)> = self.players.iter().map(|p| p.world_box(places)).collect();
        let mut ground = Ground {
            world: &mut self.world,
            table: &self.materials,
            pieces: &mask,
            boxes: &boxes,
            sim: &mut self.sim,
            dirty: &mut self.dirty,
            changes: &mut self.held_changes,
            heavy_sink: self.tuning.particles.heavy_sink_in_water,
        };
        for s in spawns {
            self.particles.add(s, &mut ground);
        }
        self.particles
            .enforce_cap(self.tuning.particles.max_particles as usize, &mut ground);
    }

    /// One tick of flying particles (after the pieces have moved, so their footprints are this tick's).
    pub(crate) fn step_particles(&mut self) {
        self.collect_particles();
        if self.particles.is_empty() {
            self.particles.stats.step_us = 0;
            return;
        }
        let time = self.world_time(); // the wind's clock (Spike 1 M4 slice 2)
        let mask = self.crumble.mask();
        let places = self.crumble.places();
        let boxes: Vec<(i64, i64)> = self.players.iter().map(|p| p.world_box(places)).collect();
        let mut ground = Ground {
            world: &mut self.world,
            table: &self.materials,
            pieces: &mask,
            boxes: &boxes,
            sim: &mut self.sim,
            dirty: &mut self.dirty,
            changes: &mut self.held_changes,
            heavy_sink: self.tuning.particles.heavy_sink_in_water,
        };
        let tuning = self.tuning;
        let mut wind = (self.wind).for_drops(&tuning, ground.world, time, self.particles.len());
        // Each particle feels the pull where it is: the one gravity function (Spike 1 M0).
        self.particles.step(
            &|y| tuning.gravity_px_at(y),
            tuning.particles.water_drag,
            wind.as_mut(),
            &mut ground,
        );
        let looks = wind.map_or(0, |w| w.looks);
        // Spike 1 bridge L3: nothing flies past the lost-above line (it lands there).
        (self.particles).land_past_line(tuning.lost_above_y(), &mut ground);
        self.wind.looked(looks);
    }
}

/// Every pixel within `reach` px (a square) of the `removed` pixels that is NOT a loose crumb now: after the crumb
/// check, the ones that ARE loose are the new crumbs (for "crumbs fly as particles"). Sorted, so their order repeats.
fn firm_near(world: &World, removed: &[(i64, i64)], reach: i64) -> BTreeSet<(i64, i64)> {
    let mut out = BTreeSet::new();
    for &(x, y) in removed {
        for py in y - reach..=y + reach {
            for px in x - reach..=x + reach {
                let c = world.get_cell(px, py);
                if c != 0 && !is_loose(c) {
                    out.insert((px.rem_euclid(world.size().width_px()), py));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::flat_world;
    use sa_world::{LOOSE, Material};

    /// A test bench: the flat test world (ground from row 200), no pieces, no players.
    struct Bench {
        world: World,
        sim: Sim,
        mask: PixelMask,
        dirty: BTreeSet<(i64, i64)>,
        changes: Vec<(i64, i64)>,
        table: MaterialTable,
        /// `particles.heavy_sink_in_water` (default on, as the game).
        heavy_sink: bool,
    }

    impl Bench {
        fn new() -> Bench {
            let world = flat_world();
            let size = world.size();
            Bench {
                world,
                sim: Sim::new(size),
                mask: PixelMask::new(size),
                dirty: BTreeSet::new(),
                changes: Vec::new(),
                table: MaterialTable::builtin(),
                heavy_sink: true,
            }
        }

        fn ground<'a>(&'a mut self, boxes: &'a [(i64, i64)]) -> Ground<'a> {
            Ground {
                world: &mut self.world,
                table: &self.table,
                pieces: &self.mask,
                boxes,
                sim: &mut self.sim,
                dirty: &mut self.dirty,
                changes: &mut self.changes,
                heavy_sink: self.heavy_sink,
            }
        }
    }

    fn stone_dust() -> u8 {
        Material::Stone as u8 | LOOSE
    }

    /// Spike 1 bridge K5 (replaces M0's `a_particle_above_the_top_edge_lands_in_its_column`): the sky is real cells,
    /// so a particle 500 px above y = 0 lands WHERE IT IS, in a sky chunk stored for it (before the bridge it dropped
    /// down its column to the ground, M0's patch). One above the sky's ceiling lands in the ceiling's top row.
    #[test]
    fn a_particle_in_the_sky_lands_where_it_is() {
        let mut b = Bench::new();
        let mut parts = Particles::new();
        parts
            .list
            .push(Particle::new(stone_dust(), 120.5, -500.5, 0.0, 0.0));
        let top = b.world.top_px();
        parts.list.push(Particle::new(
            stone_dust(),
            300.5,
            (top - 50) as f64,
            0.0,
            0.0,
        ));
        let before = b.world.material_counts()[Material::Stone as usize];
        let landed = parts.land_all(&mut b.ground(&[]));
        assert_eq!((landed, parts.len()), (2, 0), "both landed");
        assert_eq!(b.world.get_cell(120, -501), stone_dust(), "where it was");
        assert_eq!(b.world.get_cell(120, 199), 0, "not on the ground below");
        assert_eq!(
            b.world.get_cell(300, top),
            stone_dust(),
            "the ceiling's top row"
        );
        assert_eq!(b.world.sky().len(), 2, "a sky chunk stored for each");
        assert_eq!(
            b.world.material_counts()[Material::Stone as usize],
            before + 2
        );
    }

    /// Spike 1 bridge K5: a particle fired straight up into a stone platform 3,000 px above y = 0 lands ON the
    /// platform's underside, where it hit (before the bridge the platform couldn't exist, and a particle up there was
    /// dropped down its column to the ground). Nothing made or lost.
    #[test]
    fn a_particle_fired_up_into_a_sky_platform_lands_on_it() {
        let mut w = flat_world();
        for x in 200..300 {
            for y in -3016..-3000 {
                w.set(x, y, Material::Stone);
            }
        }
        let mut s = Server::new(w);
        s.tuning.gravity = 0.0;
        // WHY paused (bridge run 3, L1): this checks where the particle LANDS. Since L1 the sky's loose pixels fall
        // like any sand once landed (the simulation steps sky chunks), so without the pause it would fall away again.
        s.tuning.sim_paused = true;
        s.particles
            .list
            .push(Particle::new(stone_dust(), 250.5, -2900.5, 0.0, -600.0));
        let before = s.material_totals();
        for _ in 0..30 {
            s.tick();
        }
        assert!(s.particles.is_empty(), "it hit the platform and landed");
        assert_eq!(
            s.world().get_cell(250, -3000),
            stone_dust(),
            "just under it"
        );
        assert_eq!(s.world().get_cell(250, 199), 0, "not on the ground");
        assert_eq!(
            s.material_totals()[1..],
            before[1..],
            "nothing made or lost"
        );
    }

    /// Spike 1 bridge L3: a particle flying up past the lost-above line lands there, under where it crossed (before,
    /// with nothing to stop it, it flew on for ever: with gravity off here it never comes back). Nothing made or lost.
    #[test]
    fn a_particle_flying_past_the_lost_above_line_lands_there() {
        let mut s = Server::new(flat_world());
        s.tuning.gravity = 0.0;
        s.tuning.sim_paused = true; // where it lands, not where it falls to afterwards
        s.tuning.space.lost_above_px = 4000.0;
        let line = s.tuning.lost_above_y();
        s.particles.list.push(Particle::new(
            stone_dust(),
            250.5,
            line + 150.5,
            0.0,
            -6000.0,
        ));
        let before = s.material_totals();
        for _ in 0..30 {
            s.tick(); // at the particles' top speed (1,200 px/s) the line is 8 ticks away
        }
        assert!(s.particles.is_empty(), "it landed");
        assert_eq!(s.world().get_cell(250, line.ceil() as i64), stone_dust());
        assert_eq!(
            s.material_totals()[1..],
            before[1..],
            "nothing made or lost"
        );
    }

    /// Spike 1 M0 (C1): saving lands every particle first, so one flying above the top edge must survive a save →
    /// load: every material's total is the same afterwards (before M0 the save quietly dropped it). Since the bridge
    /// (K3, K5) it lands in the sky and comes back through the save's `!sky` section.
    #[test]
    fn a_save_keeps_a_particle_flying_above_the_top_edge() {
        let base = flat_world();
        let mut s = Server::new(base.clone());
        s.particles
            .list
            .push(Particle::new(stone_dust(), 300.5, -500.5, 0.0, 0.0));
        let before = s.material_totals();
        let file = s.snapshot(false);
        assert_eq!(file.sky.chunks.len(), 1, "it landed in the sky");
        let (loaded, _) = Server::restore(base, MaterialTable::builtin(), &file).unwrap();
        // Air (index 0) aside: the landed pixel fills one air cell (and its sky chunk adds air).
        assert_eq!(
            loaded.material_totals()[1..],
            before[1..],
            "nothing lost across save and load"
        );
        assert!(loaded.particles().is_empty());
        assert_eq!(loaded.world().get_cell(300, -501), stone_dust());
    }

    /// Spike 1 M0 (C3, V-0012 #3): a particle fired straight up into a ship 200 px ABOVE y = 0 hits it (with gravity
    /// off, it would otherwise fly up for ever). Before M0 the sky had no piece mask: it flew straight through the
    /// ship. Since the bridge (K5) the sky is real cells, so it lands where it hit, just under the hull (before, M0's
    /// patch dropped it down its column to the ground).
    #[test]
    fn a_particle_fired_into_a_ship_above_the_top_edge_hits_it() {
        let mut s = Server::new(flat_world());
        s.tuning.gravity = 0.0;
        s.tuning.sim_paused = true; // WHY: see a_particle_fired_up_into_a_sky_platform_lands_on_it (L1)
        let mut hull = crate::piece::Bitmap::new(64, 8);
        for y in 0..8 {
            for x in 0..64 {
                hull.set(x, y, Material::Stone as u8);
            }
        }
        let t = s.tuning;
        (s.crumble).add_body(
            hull,
            (200, -208),
            crate::BodyKind::Ship,
            &s.materials,
            &t,
            &s.world,
        );
        s.particles
            .list
            .push(Particle::new(stone_dust(), 232.5, -40.5, 0.0, -600.0));
        let before = s.material_totals();
        for _ in 0..30 {
            s.tick();
            assert!(
                s.particles.iter().all(|p| p.y > -200.0),
                "never through the ship's hull"
            );
        }
        assert!(s.particles.is_empty(), "it hit the hull and landed");
        assert_eq!(s.world().get_cell(232, 199), 0, "not dropped to the ground");
        let under_hull: Vec<(i64, i64)> = (-200..-180)
            .flat_map(|y| (220..245).map(move |x| (x, y)))
            .filter(|&(x, y)| s.world().get_cell(x, y) == stone_dust())
            .collect();
        assert_eq!(under_hull.len(), 1, "landed just under the hull");
        assert_eq!(
            s.material_totals()[1..],
            before[1..],
            "nothing made or lost"
        );
    }

    /// The spec's tunnelling test (G-0015): a particle at the top speed inside a closed 9 × 9 px room with walls ONE
    /// pixel thick, aimed every way (sideways, up, down, diagonally straight at a corner, and at odd angles) and
    /// from several sub-pixel starts, always lands inside the room: it never gets through a wall or a corner.
    #[test]
    fn a_particle_at_top_speed_never_tunnels_through_a_1_px_wall() {
        let directions: [(f64, f64); 9] = [
            (1.0, 0.0),
            (-1.0, 0.0),
            (0.0, -1.0),
            (0.0, 1.0),
            (1.0, 1.0),
            (-1.0, -1.0),
            (1.0, -1.0),
            (1.0, -0.37),
            (-0.2, 1.0),
        ];
        for (dirx, diry) in directions {
            for k in 0..10 {
                let mut b = Bench::new();
                for i in 120..=130 {
                    for (x, y) in [(120, i), (130, i), (i, 120), (i, 130)] {
                        b.world.set(x, y, Material::Stone);
                    }
                }
                let mut parts = Particles::new();
                let (sx, sy) = (125.0 + k as f64 * 0.09, 125.0 + k as f64 * 0.07);
                let len = (dirx * dirx + diry * diry).sqrt();
                let p = Particle::new(
                    stone_dust(),
                    sx,
                    sy,
                    dirx / len * TOP_SPEED_PX_S,
                    diry / len * TOP_SPEED_PX_S,
                );
                let mut ground = b.ground(&[]);
                parts.add(
                    Spawn {
                        kind: BurstKind::Chip,
                        particles: vec![p],
                    },
                    &mut ground,
                );
                for _ in 0..5 {
                    parts.step(&|_| 0.0, 0.0, None, &mut ground);
                }
                assert!(parts.is_empty(), "{dirx},{diry}: it landed");
                let landed: Vec<(i64, i64)> = (100..160)
                    .flat_map(|y| (100..160).map(move |x| (x, y)))
                    .filter(|&(x, y)| ground.world.get_cell(x, y) == stone_dust())
                    .collect();
                assert_eq!(landed.len(), 1, "{dirx},{diry}: one pixel landed");
                let (x, y) = landed[0];
                assert!(
                    (121..130).contains(&x) && (121..130).contains(&y),
                    "{dirx},{diry} from ({sx}, {sy}): landed at ({x}, {y}), outside the room"
                );
            }
        }
    }

    #[test]
    fn a_particle_falls_and_lands_as_the_same_pixel_byte_on_the_ground() {
        let mut b = Bench::new();
        let mut parts = Particles::new();
        let mut ground = b.ground(&[]);
        parts.add(
            Spawn {
                kind: BurstKind::Clash,
                particles: vec![Particle::new(stone_dust(), 100.5, 150.5, 30.0, -60.0)],
            },
            &mut ground,
        );
        assert_eq!(parts.news().len(), 1);
        assert_eq!(parts.news()[0].count, 1);
        for _ in 0..120 {
            parts.step(&|_| 900.0, 0.15, None, &mut ground);
        }
        assert!(parts.is_empty());
        let row: Vec<i64> = (90..140)
            .filter(|&x| ground.world.get_cell(x, 199) == stone_dust())
            .collect();
        assert_eq!(
            row.len(),
            1,
            "on the ground's top row, a little to the right"
        );
        assert!(row[0] > 100, "{row:?}");
        assert_eq!(parts.stats.landed, 1);
        assert!(!ground.dirty.is_empty() && !ground.changes.is_empty());
    }

    #[test]
    fn a_pixel_starting_inside_rock_flies_from_the_nearest_free_cell_above() {
        let mut b = Bench::new();
        let mut parts = Particles::new();
        let mut ground = b.ground(&[]);
        // Inside the ground, 3 px below its top (row 200): the nearest free cell is straight up, row 199.
        let p = Particle::new(stone_dust(), 50.5, 203.5, 0.0, 0.0);
        parts.add(
            Spawn {
                kind: BurstKind::Clash,
                particles: vec![p],
            },
            &mut ground,
        );
        let q = parts.iter().next().unwrap();
        assert_eq!(q.cell_pos(), (50, 199));
    }

    #[test]
    fn water_particles_land_on_water_and_heavy_ones_go_through_it() {
        let mut b = Bench::new();
        // The old rule, kept with `particles.heavy_sink_in_water` off (I-0161 run 2 S1).
        b.heavy_sink = false;
        // A pool: water from row 180 to the ground (200), x 100..160.
        for y in 180..200 {
            for x in 100..160 {
                b.world.set(x, y, Material::Water);
            }
        }
        let mut parts = Particles::new();
        let mut ground = b.ground(&[]);
        let water = Material::Water as u8;
        parts.add(
            Spawn {
                kind: BurstKind::Splash,
                particles: vec![
                    Particle::new(water, 120.5, 150.5, 0.0, 0.0),
                    Particle::new(stone_dust(), 140.5, 150.5, 0.0, 0.0),
                ],
            },
            &mut ground,
        );
        let before = |w: &World, cell: u8| {
            (0..260)
                .flat_map(|y| (0..300).map(move |x| (x, y)))
                .filter(|&(x, y)| w.get_cell(x, y) == cell)
                .count()
        };
        let waters = before(ground.world, water);
        for _ in 0..90 {
            parts.step(&|_| 900.0, 0.15, None, &mut ground);
        }
        assert!(parts.is_empty());
        assert_eq!(
            ground.world.get_cell(120, 179),
            water,
            "the drop lies on the water's surface"
        );
        assert_eq!(before(ground.world, water), waters + 1);
        // The heavy one went into the water, stopped on the bottom, and was put on the nearest free cell above it:
        // the water's surface, from where it sinks like any loose pixel.
        assert_eq!(ground.world.get_cell(140, 179), stone_dust());
    }

    /// I-0161 run 2 S1 (main's decision on `pillar-by-sinking-ship`), fail-first against the old rule above: with
    /// `particles.heavy_sink_in_water` on, sand and stone dust that stop on the bottom of a pool land THERE, swapping
    /// with the water pixel (which goes up to the surface: same water count, nothing on top of the pool but water);
    /// a planks chip (lighter than water) keeps the old rule.
    #[test]
    fn heavy_particles_stopping_in_water_land_there_and_light_ones_float() {
        let mut b = Bench::new();
        for y in 180..200 {
            for x in 100..160 {
                b.world.set(x, y, Material::Water);
            }
        }
        let mut parts = Particles::new();
        let mut ground = b.ground(&[]);
        let (water, sand, planks) = (
            Material::Water as u8,
            Material::Sand as u8,
            Material::Crate as u8,
        );
        let count = |w: &World, cell: u8| {
            (0..260)
                .flat_map(|y| (0..300).map(move |x| (x, y)))
                .filter(|&(x, y)| w.get_cell(x, y) == cell)
                .count()
        };
        let waters = count(ground.world, water);
        parts.add(
            Spawn {
                kind: BurstKind::Plough,
                particles: vec![
                    Particle::new(sand, 110.5, 150.5, 0.0, 0.0),
                    Particle::new(stone_dust(), 130.5, 150.5, 0.0, 0.0),
                    Particle::new(planks, 150.5, 150.5, 0.0, 0.0),
                ],
            },
            &mut ground,
        );
        for _ in 0..90 {
            parts.step(&|_| 900.0, 0.15, None, &mut ground);
        }
        assert!(parts.is_empty());
        assert_eq!(
            ground.world.get_cell(110, 199),
            sand,
            "sand landed on the pool's bottom"
        );
        assert_eq!(
            ground.world.get_cell(130, 199),
            stone_dust(),
            "so did the stone dust"
        );
        assert_eq!(
            ground.world.get_cell(110, 179),
            water,
            "its water went up to the surface"
        );
        assert_eq!(ground.world.get_cell(130, 179), water);
        let found: Vec<(i64, i64)> = (0..260)
            .flat_map(|y| (0..300).map(move |x| (x, y)))
            .filter(|&(x, y)| ground.world.get_cell(x, y) == planks)
            .collect();
        // Planks keep the old rule: the nearest free cell (here the dry bank at the pool's edge, x 160), never a
        // swap with water.
        assert_eq!(found, vec![(160, 199)], "planks: the old rule");
        assert_eq!(count(ground.world, water), waters, "no water made or lost");
    }

    #[test]
    fn over_the_cap_the_oldest_land_at_once_and_none_are_deleted() {
        let mut b = Bench::new();
        let mut parts = Particles::new();
        let mut ground = b.ground(&[]);
        let many: Vec<Particle> = (0..10)
            .map(|i| Particle::new(stone_dust(), 50.5 + i as f64 * 3.0, 100.5, 0.0, 0.0))
            .collect();
        parts.add(
            Spawn {
                kind: BurstKind::Chip,
                particles: many,
            },
            &mut ground,
        );
        parts.enforce_cap(4, &mut ground);
        assert_eq!(parts.len(), 4);
        assert_eq!(parts.stats.landed_at_cap, 6);
        // The 6 oldest (x 50..65) landed where they were, in mid-air (they fall as loose pixels from there).
        assert_eq!(ground.world.get_cell(50, 100), stone_dust());
        assert_eq!(
            parts.iter().next().unwrap().x,
            50.5 + 18.0,
            "the newest stay"
        );
        // Landing everything (a save) leaves none flying, and every pixel is in the world.
        assert_eq!(parts.land_all(&mut ground), 4);
        let n = (0..260)
            .flat_map(|y| (0..300).map(move |x| (x, y)))
            .filter(|&(x, y)| ground.world.get_cell(x, y) == stone_dust())
            .count();
        assert_eq!(n, 10);
    }

    #[test]
    fn particles_hit_players_and_never_land_inside_one() {
        let mut b = Bench::new();
        let mut parts = Particles::new();
        let boxes = [(100, 178)]; // a player standing on the ground (rows 178..200)
        let mut ground = b.ground(&boxes);
        parts.add(
            Spawn {
                kind: BurstKind::Chip,
                particles: vec![Particle::new(stone_dust(), 104.5, 120.5, 0.0, 0.0)],
            },
            &mut ground,
        );
        for _ in 0..60 {
            parts.step(&|_| 900.0, 0.0, None, &mut ground);
        }
        assert!(parts.is_empty());
        assert_eq!(
            ground.world.get_cell(104, 177),
            stone_dust(),
            "on the player's head"
        );
    }

    #[test]
    fn the_frame_lists_every_particle_then_one_empty_frame() {
        let mut b = Bench::new();
        let mut parts = Particles::new();
        assert!(parts.frame(1).is_none(), "nothing to say");
        let mut ground = b.ground(&[]);
        parts.add(
            Spawn {
                kind: BurstKind::Chip,
                particles: vec![Particle::new(stone_dust(), 10.5, 190.5, 0.0, 0.0)],
            },
            &mut ground,
        );
        match parts.frame(2) {
            Some(ServerMsg::ParticleFrame { dots, .. }) => {
                assert_eq!(
                    dots,
                    vec![ParticleDot {
                        x: 10,
                        y: 190,
                        cell: stone_dust()
                    }]
                )
            }
            other => panic!("{other:?}"),
        }
        // The real encoded size (merged with M7's codec): message 1 + tick 1 + count 1 + the dot (x 1, y 2, byte 1).
        assert_eq!(parts.stats.last_frame_bytes, 7);
        for _ in 0..30 {
            parts.step(&|_| 900.0, 0.0, None, &mut ground);
        }
        assert!(
            matches!(parts.frame(3), Some(ServerMsg::ParticleFrame { dots, .. }) if dots.is_empty())
        );
        assert!(parts.frame(4).is_none());
    }
}
