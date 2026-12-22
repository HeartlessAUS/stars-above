//! # Regions: which cells are connected, kept up to date chunk by chunk (Spike 1 M2, part B1; plan G-0023)
//!
//! **What it's for.** Several systems ask the same question: "which cells belong together, and what changed since
//! last tick?" M2's water bodies (water connected to water), M3's ship rooms (air or water enclosed by a hull, on a
//! ship's own grid), and later air pressure, pipes and power. This file answers it ONCE, generically, so each of
//! those is a small [`Rule`] instead of a new copy of the hardest algorithm in the game (outside review E-01/P-06).
//! Water bodies (`water/bodies.rs`) are the first use.
//!
//! The method is spike 002's, which measured 12–24 µs for a one-pixel change whatever the body's size (a flood fill of
//! a whole sea pixel by pixel takes up to 15 ms):
//!
//! ```text
//!   cells the Rule says are members, inside ONE chunk (64 × 64) ──flood fill──► REGIONS
//!        (each region keeps a summary the Rule adds up pixel by pixel: water keeps its highest surface and
//!         lowest open spot)
//!   regions touching across a chunk edge (x wraps on a planet) ──► LINKS ──walk the links──► BODIES
//!        (each body keeps its regions, its pixel count and a total the Rule folds from its regions' summaries)
//!   a chunk's cells change ──► rescan that chunk, relink its 4 edges, walk again only the bodies it touched
//! ```
//!
//! **The two things a use supplies:**
//! - a [`Grid`]: the cells, in 64 × 64 chunks, with a change counter per chunk and what lies outside the edges.
//!   [`World`] is one (x wraps round the planet); a ship's own grid will be another (no wrap).
//! - a [`Rule`]: which cells are members (it sees the cell and the one under it, so water can leave out falling
//!   pixels), what a region adds up from its cells (it sees each member's four neighbours, across chunk edges too),
//!   and how a body totals its regions.
//!
//! **What a chunk's regions depend on**, and so when they must be worked out again: the chunk's own cells, plus the
//! one-cell border of its four neighbours (a Rule may look one cell across an edge). So a chunk is rescanned when its
//! own cells changed (its change counter moved since the last scan) or when a neighbour's edge next to it no longer
//! matches what it read (each scan remembers a short hash of the four one-cell strips it read outside itself).
//!
//! **Budgets belong to the caller:** [`Regions::rescan`] takes a cap (chunks with members rescanned this call; a
//! chunk with no members before or after costs one quick look and isn't counted); the rest wait in a queue, oldest
//! first. [`Regions::waiting_bodies`] says which bodies may be stale meanwhile, so the caller can leave them alone.
//!
//! **Proof** (the project's rule for incremental code): [`Regions::build`] is the full-rebuild reference. The
//! proptests in `water/bodies.rs` (the water Rule) and at the bottom of this file (a plain "is stone" Rule) make
//! random edits on a small wrapping world and check after EVERY step that the incremental state equals a fresh build
//! (regions, labels, links, bodies); mutation-checked three ways (see `water/bodies.rs`).
//!
//! Not yet (left for the first use that needs it): body ids that survive a split ("keep the larger part's id", for
//! state attached to a body such as M2 run 2's waves); today every walk hands out fresh ids.

use sa_world::{CHUNK, CHUNK_PX, World};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Debug;

/// Cells along one side of a chunk.
const C: usize = CHUNK;

/// The cells the regions are found in, stored in 64 × 64 chunks (see the file header).
pub trait Grid {
    /// The grid's size in chunks.
    fn chunks_x(&self) -> i64;
    fn chunks_y(&self) -> i64;
    /// Does x wrap round (a planet strip), or does the grid end at its left and right edges (a ship)?
    fn wraps_x(&self) -> bool;
    /// Chunk (cx, cy)'s 4,096 cells, row by row.
    fn chunk_cells(&self, cx: i64, cy: i64) -> &[u8];
    /// The cell at (x, y). Outside the grid it answers whatever lies outside (a planet: air above, bedrock below).
    fn cell(&self, x: i64, y: i64) -> u8;
    /// Chunk (cx, cy)'s change counter: it moves whenever a cell in it changes.
    fn chunk_version(&self, cx: i64, cy: i64) -> u32;
}

impl Grid for World {
    fn chunks_x(&self) -> i64 {
        self.size().chunks_x as i64
    }
    fn chunks_y(&self) -> i64 {
        self.size().chunks_y as i64
    }
    fn wraps_x(&self) -> bool {
        true
    }
    fn chunk_cells(&self, cx: i64, cy: i64) -> &[u8] {
        World::chunk_cells(self, cx, cy)
    }
    fn cell(&self, x: i64, y: i64) -> u8 {
        self.get_cell(x, y)
    }
    fn chunk_version(&self, cx: i64, cy: i64) -> u32 {
        World::chunk_version(self, cx, cy)
    }
}

/// One member cell as a [`Rule`] sees it when its region adds it up: where it is, and its four neighbours' bytes
/// (read across chunk edges too).
#[derive(Clone, Copy, Debug)]
pub struct Cell {
    /// Grid coordinates (x inside the grid).
    pub x: i64,
    pub y: i64,
    pub here: u8,
    pub up: u8,
    pub down: u8,
    pub left: u8,
    pub right: u8,
}

/// What a use of [`Regions`] decides (see the file header).
pub trait Rule {
    /// What a region adds up from its cells (water: its highest surface and lowest open spot).
    type Summary: Clone + Debug + PartialEq;
    /// What a body adds up from its regions' summaries (water: the body's highest surface and lowest open spot).
    type Total: Clone + Debug + PartialEq;
    /// Is a cell with byte `here`, and byte `below` under it, a member?
    fn member(&self, here: u8, below: u8) -> bool;
    /// A new region's summary, before any cell is added.
    fn start(&self) -> Self::Summary;
    /// A member cell joins the region. Called in a fixed order, so equal answers pick the same example cell on
    /// every run.
    fn add(&self, s: &mut Self::Summary, c: &Cell);
    /// A new body's total, before any region is folded in.
    fn total(&self) -> Self::Total;
    /// Fold one region (its key and summary) into a body's total. Called in key order.
    fn fold(&self, t: &mut Self::Total, key: Key, s: &Self::Summary);
}

/// A plain rule: every cell `f` says yes to is a member; regions and bodies only count cells. (Ship rooms, rock
/// islands and the tests use this shape.)
pub struct Connected<F: Fn(u8) -> bool>(pub F);

impl<F: Fn(u8) -> bool> Rule for Connected<F> {
    type Summary = ();
    type Total = ();
    fn member(&self, here: u8, _below: u8) -> bool {
        (self.0)(here)
    }
    fn start(&self) {}
    fn add(&self, _s: &mut (), _c: &Cell) {}
    fn total(&self) {}
    fn fold(&self, _t: &mut (), _k: Key, _s: &()) {}
}

/// A region's key: chunk index × 4,096 + region number (a chunk can't hold more than 2,048 regions).
pub type Key = u32;

/// A rescanned chunk's state from before the rescan, kept while [`Regions::apply`] decides how much to redo:
/// (chunk index, each old region's links, each old region's body id).
type OldChunk = (usize, Vec<Vec<Key>>, Vec<u32>);

fn key(ci: usize, r: usize) -> Key {
    ((ci as u32) << 12) | r as u32
}

fn unkey(k: Key) -> (usize, usize) {
    ((k >> 12) as usize, (k & 0xFFF) as usize)
}

/// One region: connected members inside one chunk, with the Rule's summary.
#[derive(Clone, Debug, PartialEq)]
pub struct Region<S> {
    pub cells: u32,
    pub summary: S,
}

/// One chunk's regions. Empty (no labels) when the chunk holds no region.
#[derive(Clone, Debug, PartialEq)]
struct ChunkRegions<S> {
    /// For each of the 4,096 cells: 0 = not in a region, n = region n − 1.
    labels: Vec<u16>,
    regions: Vec<Region<S>>,
    /// Each region's neighbours in other chunks (region keys).
    adj: Vec<Vec<Key>>,
    /// Each region's body id.
    body: Vec<u32>,
    /// Walk marker (the pass number when last visited).
    stamp: Vec<u32>,
}

impl<S> Default for ChunkRegions<S> {
    fn default() -> Self {
        ChunkRegions {
            labels: Vec::new(),
            regions: Vec::new(),
            adj: Vec::new(),
            body: Vec::new(),
            stamp: Vec::new(),
        }
    }
}

/// What a walk over one body found (kept per body id).
#[derive(Clone, Debug, PartialEq)]
pub struct BodyInfo<T> {
    /// Every region in the body, sorted by key.
    pub regions: Vec<Key>,
    /// Member cells in it.
    pub cells: u64,
    /// The Rule's total.
    pub total: T,
}

/// What one [`Regions::rescan`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RescanReport {
    /// Chunks with members rescanned (these count against the cap).
    pub counted: usize,
    /// Chunks with no members before or after: one quick look each, not counted.
    pub quick: usize,
    /// The longest any rescanned chunk had waited in the queue, ticks.
    pub wait_max: u64,
    /// Regions the walks visited.
    pub walked: usize,
}

/// Every chunk's regions, their links, the bodies, and the queue of chunks waiting to be rescanned.
#[derive(Clone, Debug)]
pub struct Regions<R: Rule> {
    rule: R,
    chunks_x: i64,
    chunks_y: i64,
    wraps_x: bool,
    chunks: Vec<ChunkRegions<R::Summary>>,
    infos: BTreeMap<u32, BodyInfo<R::Total>>,
    next_body: u32,
    pass: u32,
    /// Each chunk's change counter when it was last scanned.
    seen_version: Vec<u32>,
    /// Hashes of the four one-cell strips just outside each chunk (above, below, left, right) as its last scan READ
    /// them. WHY what the chunk read, not what its neighbour held: with a cap, a neighbour can change an edge, be
    /// scanned late, and have changed it back by then; comparing against what this chunk actually saw still catches it.
    seen: Vec<[u64; 4]>,
    /// Member-ish cells in each chunk at the last scan: cells the Rule says are members with nothing special under
    /// them (water: every liquid pixel, falling ones too). 0 = the chunk can be quick-looked.
    filled: Vec<u32>,
    /// Chunks waiting to be rescanned, oldest first, with the tick each joined the queue.
    queue: VecDeque<(usize, u64)>,
    queued: Vec<bool>,
}

/// A chunk as scanned: its regions, the hashes of its own four edges (top row, bottom row, left column, right column),
/// the hashes of the strips it read outside itself (zeros when it has no possible members, as it read none), and how
/// many cells could be members.
struct Scan<S> {
    regions: ChunkRegions<S>,
    edges: [u64; 4],
    seen: [u64; 4],
    filled: u32,
}

/// Which strip of a neighbour reads each of a chunk's edges: in [`Regions::neighbours`] order (above, below, left,
/// right), the chunk above reads our top row as ITS below strip (1), the one below reads our bottom row as its above
/// strip (0), the one on the left reads our left column as its right strip (3), and so on.
const READ_AS: [usize; 4] = [1, 0, 3, 2];

/// The cells just outside a chunk (above its top row, below its bottom row, left and right of it), read once per
/// scan so the flood fill can look across the chunk's edges.
struct Border {
    above: [u8; C],
    below: [u8; C],
    left: [u8; C],
    right: [u8; C],
}

impl Border {
    fn of(grid: &impl Grid, cx: i64, cy: i64) -> Border {
        let (x0, y0) = (cx * CHUNK_PX, cy * CHUNK_PX);
        let mut b = Border {
            above: [0; C],
            below: [0; C],
            left: [0; C],
            right: [0; C],
        };
        for k in 0..C {
            let k64 = k as i64;
            b.above[k] = grid.cell(x0 + k64, y0 - 1);
            b.below[k] = grid.cell(x0 + k64, y0 + CHUNK_PX);
            b.left[k] = grid.cell(x0 - 1, y0 + k64);
            b.right[k] = grid.cell(x0 + CHUNK_PX, y0 + k64);
        }
        b
    }

    /// Hashes of the four strips (above, below, left, right), with the same hash as [`edge_hashes`] so a strip and
    /// the neighbour's edge it copies hash the same.
    fn hashes(&self) -> [u64; 4] {
        [
            fnv(self.above.iter().copied()),
            fnv(self.below.iter().copied()),
            fnv(self.left.iter().copied()),
            fnv(self.right.iter().copied()),
        ]
    }

    /// The cell under local cell i (from the border below the chunk on its bottom row).
    fn below(&self, cells: &[u8], i: usize) -> u8 {
        if i / C + 1 < C {
            cells[i + C]
        } else {
            self.below[i % C]
        }
    }

    /// Local cell i with its four neighbours, at grid position (x0 + lx, y0 + ly).
    fn cell(&self, cells: &[u8], i: usize, x0: i64, y0: i64) -> Cell {
        let (lx, ly) = (i % C, i / C);
        Cell {
            x: x0 + lx as i64,
            y: y0 + ly as i64,
            here: cells[i],
            up: if ly > 0 { cells[i - C] } else { self.above[lx] },
            down: self.below(cells, i),
            left: if lx > 0 { cells[i - 1] } else { self.left[ly] },
            right: if lx + 1 < C {
                cells[i + 1]
            } else {
                self.right[ly]
            },
        }
    }
}

/// FNV-1a over some bytes (a short, repeatable hash of a chunk edge).
fn fnv(bytes: impl Iterator<Item = u8>) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// The four edge hashes of a chunk's cells: top row, bottom row, left column, right column.
fn edge_hashes(cells: &[u8]) -> [u64; 4] {
    [
        fnv(cells[..C].iter().copied()),
        fnv(cells[(C - 1) * C..].iter().copied()),
        fnv((0..C).map(|k| cells[k * C])),
        fnv((0..C).map(|k| cells[k * C + C - 1])),
    ]
}

/// Flood-fill chunk (cx, cy)'s members into regions, numbered in scan order (so a fresh build and an incremental
/// rescan number them the same way).
fn scan_chunk<R: Rule>(rule: &R, grid: &impl Grid, cx: i64, cy: i64) -> Scan<R::Summary> {
    let cells = grid.chunk_cells(cx, cy);
    let edges = edge_hashes(cells);
    // "Could be a member": a member if the cell under it were anything solid. WHY count these and not members: a chunk
    // whose only water is falling has no region, but its cells still matter (they join one when they land), so it
    // must not be quick-looked as empty.
    let filled = cells.iter().filter(|&&c| rule.member(c, u8::MAX)).count() as u32;
    if filled == 0 {
        return Scan {
            regions: ChunkRegions::default(),
            edges,
            seen: [0; 4],
            filled,
        };
    }
    let border = Border::of(grid, cx, cy);
    Scan {
        regions: fill_regions(rule, cells, &border, cx, cy),
        edges,
        seen: border.hashes(),
        filled,
    }
}

/// The flood fill itself (see [`scan_chunk`]).
fn fill_regions<R: Rule>(
    rule: &R,
    cells: &[u8],
    border: &Border,
    cx: i64,
    cy: i64,
) -> ChunkRegions<R::Summary> {
    let member = |i: usize| rule.member(cells[i], border.below(cells, i));
    let (x0, y0) = (cx * CHUNK_PX, cy * CHUNK_PX);
    let mut labels = vec![0u16; C * C];
    let mut regions = Vec::new();
    let mut stack: Vec<u16> = Vec::with_capacity(C * C);
    for start in 0..C * C {
        if labels[start] != 0 || !member(start) {
            continue;
        }
        let id = regions.len() as u16 + 1;
        let mut reg = Region {
            cells: 0,
            summary: rule.start(),
        };
        labels[start] = id;
        stack.push(start as u16);
        while let Some(i) = stack.pop() {
            let i = i as usize;
            reg.cells += 1;
            rule.add(&mut reg.summary, &border.cell(cells, i, x0, y0));
            let (lx, ly) = (i % C, i / C);
            for (ok, j) in [
                (lx > 0, i.wrapping_sub(1)),
                (lx + 1 < C, i + 1),
                (ly > 0, i.wrapping_sub(C)),
                (ly + 1 < C, i + C),
            ] {
                if ok && labels[j] == 0 && member(j) {
                    labels[j] = id;
                    stack.push(j as u16);
                }
            }
        }
        regions.push(reg);
    }
    let n = regions.len();
    ChunkRegions {
        labels,
        regions,
        adj: vec![Vec::new(); n],
        body: vec![u32::MAX; n],
        stamp: vec![0; n],
    }
}

impl<R: Rule> Regions<R> {
    /// Build everything from scratch: every chunk scanned, every edge linked, every body walked (what a world load
    /// does; 5–20 ms for a sea on the Spike 0 planet, spike 002). Also the reference the incremental updates are
    /// tested against.
    pub fn build(rule: R, grid: &impl Grid) -> Regions<R> {
        let (chunks_x, chunks_y) = (grid.chunks_x(), grid.chunks_y());
        let n = (chunks_x * chunks_y) as usize;
        let mut b = Regions {
            rule,
            chunks_x,
            chunks_y,
            wraps_x: grid.wraps_x(),
            chunks: Vec::with_capacity(n),
            infos: BTreeMap::new(),
            next_body: 0,
            pass: 0,
            seen_version: vec![0; n],
            seen: vec![[0; 4]; n],
            filled: vec![0; n],
            queue: VecDeque::new(),
            queued: vec![false; n],
        };
        for ci in 0..n {
            let (cx, cy) = b.coords(ci);
            let scan = scan_chunk(&b.rule, grid, cx, cy);
            b.seen_version[ci] = grid.chunk_version(cx, cy);
            b.seen[ci] = scan.seen;
            b.filled[ci] = scan.filled;
            b.chunks.push(scan.regions);
        }
        for ci in 0..n {
            if let Some(r) = b.right_of(ci) {
                b.link(ci, r, true);
            }
            if let Some(d) = b.below_of(ci) {
                b.link(ci, d, false);
            }
        }
        b.pass += 1;
        for ci in 0..n {
            for r in 0..b.chunks[ci].regions.len() {
                if b.chunks[ci].stamp[r] != b.pass {
                    b.walk_new(key(ci, r));
                }
            }
        }
        b
    }

    /// The Rule this was built with.
    pub fn rule(&self) -> &R {
        &self.rule
    }

    /// (cx, cy) of chunk list index `ci`.
    fn coords(&self, ci: usize) -> (i64, i64) {
        (ci as i64 % self.chunks_x, ci as i64 / self.chunks_x)
    }

    /// The chunk to the right (x wraps on a wrapping grid; None past the edge of one that doesn't).
    fn right_of(&self, ci: usize) -> Option<usize> {
        let (cx, cy) = self.coords(ci);
        let nx = cx + 1;
        (self.wraps_x || nx < self.chunks_x)
            .then(|| (cy * self.chunks_x + nx.rem_euclid(self.chunks_x)) as usize)
    }

    fn left_of(&self, ci: usize) -> Option<usize> {
        let (cx, cy) = self.coords(ci);
        let nx = cx - 1;
        (self.wraps_x || nx >= 0)
            .then(|| (cy * self.chunks_x + nx.rem_euclid(self.chunks_x)) as usize)
    }

    fn below_of(&self, ci: usize) -> Option<usize> {
        let (cx, cy) = self.coords(ci);
        (cy + 1 < self.chunks_y).then(|| ((cy + 1) * self.chunks_x + cx) as usize)
    }

    fn above_of(&self, ci: usize) -> Option<usize> {
        let (cx, cy) = self.coords(ci);
        (cy > 0).then(|| ((cy - 1) * self.chunks_x + cx) as usize)
    }

    /// The (up to) four neighbours of chunk `ci`: above, below, left, right (in the order of [`edge_hashes`]: the
    /// chunk above reads our top row, the one below our bottom row, and so on).
    fn neighbours(&self, ci: usize) -> [Option<usize>; 4] {
        [
            self.above_of(ci),
            self.below_of(ci),
            self.left_of(ci),
            self.right_of(ci),
        ]
    }

    /// Link the regions that touch across the edge between chunk `a` and the chunk `b` to its right (`side`) or
    /// below it.
    fn link(&mut self, a: usize, b: usize, side: bool) {
        if self.chunks[a].labels.is_empty() || self.chunks[b].labels.is_empty() {
            return;
        }
        for k in 0..C {
            let (ia, ib) = if side {
                (k * C + C - 1, k * C)
            } else {
                ((C - 1) * C + k, k)
            };
            let (la, lb) = (self.chunks[a].labels[ia], self.chunks[b].labels[ib]);
            if la > 0 && lb > 0 {
                let (ka, kb) = (key(a, la as usize - 1), key(b, lb as usize - 1));
                let (ra, rb) = (la as usize - 1, lb as usize - 1);
                if !self.chunks[a].adj[ra].contains(&kb) {
                    self.chunks[a].adj[ra].push(kb);
                }
                if !self.chunks[b].adj[rb].contains(&ka) {
                    self.chunks[b].adj[rb].push(ka);
                }
            }
        }
    }

    /// Walk one body from region `seed` (not yet visited in this pass), give every region in it a new body id and
    /// record what the walk found. Returns how many regions it visited.
    fn walk_new(&mut self, seed: Key) -> usize {
        let id = self.next_body;
        self.next_body += 1;
        let pass = self.pass;
        let mut regions = Vec::new();
        let mut stack = vec![seed];
        let (ci, r) = unkey(seed);
        self.chunks[ci].stamp[r] = pass;
        while let Some(k) = stack.pop() {
            let (ci, r) = unkey(k);
            // A region joining this walk leaves its old body: forget that body's numbers. WHY here as well as in
            // `apply`: a new link (a chunk that just got water beside this one) can pull in a region whose body
            // had nothing dirty in it; every other region of that body is reached by this same walk.
            let old = self.chunks[ci].body[r];
            if old != u32::MAX && old != id {
                self.infos.remove(&old);
            }
            self.chunks[ci].body[r] = id;
            regions.push(k);
            for j in 0..self.chunks[ci].adj[r].len() {
                let nk = self.chunks[ci].adj[r][j];
                let (nci, nr) = unkey(nk);
                if self.chunks[nci].stamp[nr] != pass {
                    self.chunks[nci].stamp[nr] = pass;
                    stack.push(nk);
                }
            }
        }
        // Sorted, and folded in key order, so the total doesn't depend on the order the walk took.
        regions.sort_unstable();
        let mut info = BodyInfo {
            regions,
            cells: 0,
            total: self.rule.total(),
        };
        for &k in &info.regions {
            let reg = self.region(k);
            info.cells += reg.cells as u64;
            self.rule.fold(&mut info.total, k, &reg.summary);
        }
        let visited = info.regions.len();
        self.infos.insert(id, info);
        visited
    }

    /// Note every chunk whose cells changed since its last scan (its change counter moved): it joins the end of the
    /// queue, stamped with `tick`. A chunk already waiting keeps its place.
    pub fn note_changes(&mut self, grid: &impl Grid, tick: u64) {
        for ci in 0..self.chunks.len() {
            self.note_if_changed(grid, ci, tick);
        }
    }

    /// [`Regions::note_changes`] for only the listed chunks (cx, cy): the caller's own list of chunks that may have
    /// changed (the server's changed-chunk news). WHY (run 2, open issue 3): looking at every chunk's counter costs
    /// about 10 µs a tick on the Spike 0 planet (4,096 chunks) even when nothing changed; the list is a handful. The
    /// caller must still call [`Regions::note_changes`] now and then as a safety net (the server does every 64
    /// ticks), so a change missing from its list can't leave the bodies stale for long.
    pub fn note_changes_in(
        &mut self,
        grid: &impl Grid,
        chunks: impl IntoIterator<Item = (i64, i64)>,
        tick: u64,
    ) {
        // In chunk-list order, as `note_changes` queues them: with a cap, the queue's order decides which chunks wait.
        let mut list: Vec<usize> = (chunks.into_iter())
            .filter(|&(cx, cy)| {
                (0..self.chunks_y).contains(&cy)
                    && (self.wraps_x || (0..self.chunks_x).contains(&cx))
            })
            .map(|(cx, cy)| (cy * self.chunks_x + cx.rem_euclid(self.chunks_x)) as usize)
            .collect();
        list.sort_unstable();
        list.dedup();
        for ci in list {
            self.note_if_changed(grid, ci, tick);
        }
    }

    /// Queue chunk `ci` if its change counter moved since its last scan.
    fn note_if_changed(&mut self, grid: &impl Grid, ci: usize, tick: u64) {
        if self.queued[ci] {
            return;
        }
        let (cx, cy) = self.coords(ci);
        if grid.chunk_version(cx, cy) != self.seen_version[ci] {
            self.enqueue(ci, tick);
        }
    }

    fn enqueue(&mut self, ci: usize, tick: u64) {
        if !self.queued[ci] {
            self.queued[ci] = true;
            self.queue.push_back((ci, tick));
        }
    }

    /// Chunks waiting to be rescanned.
    pub fn waiting_chunks(&self) -> usize {
        self.queue.len()
    }

    /// Rescan waiting chunks, oldest first: at most `cap` chunks with members (a chunk with none before or after is a
    /// quick look, not counted). A rescanned chunk whose edge changed queues the neighbour that reads that edge; it's
    /// done in this call too while the cap allows. Then the batch's links are redone and every body it touched is
    /// walked again (bodies can split and join).
    pub fn rescan(&mut self, grid: &impl Grid, cap: usize, tick: u64) -> RescanReport {
        let mut report = RescanReport::default();
        let mut batch: Vec<(usize, Scan<R::Summary>)> = Vec::new();
        while let Some(&(ci, since)) = self.queue.front() {
            // Run 5b (E-0016): a chunk that had members can't be a quick look, so once the cap is used up it waits
            // whatever its scan says. Stop BEFORE scanning it (the old order scanned it and threw the scan away: a
            // whole flood fill a tick wasted on the sea). Same chunks scanned, same results.
            if report.counted >= cap && self.filled[ci] != 0 {
                break;
            }
            let (cx, cy) = self.coords(ci);
            let scan = scan_chunk(&self.rule, grid, cx, cy);
            let quick = scan.filled == 0 && self.filled[ci] == 0;
            if !quick && report.counted >= cap {
                break; // the rest wait for a later call
            }
            self.queue.pop_front();
            self.queued[ci] = false;
            self.seen_version[ci] = grid.chunk_version(cx, cy);
            self.seen[ci] = scan.seen;
            self.filled[ci] = scan.filled;
            self.queue_readers_of_changed_edges(ci, &scan.edges, tick);
            if quick {
                report.quick += 1;
                continue;
            }
            report.counted += 1;
            report.wait_max = report.wait_max.max(tick.saturating_sub(since));
            batch.push((ci, scan));
        }
        report.walked = self.apply(batch);
        report
    }

    /// Chunk `ci` was just scanned again, and `edges` are its four edges now. Each edge is read by one neighbour (see
    /// [`READ_AS`]); if that neighbour has possible members and last read something different there, queue it.
    /// (A neighbour scanned earlier in this same call read the current edge, so it isn't queued twice.)
    fn queue_readers_of_changed_edges(&mut self, ci: usize, edges: &[u64; 4], tick: u64) {
        for (side, n) in self.neighbours(ci).into_iter().enumerate() {
            let Some(n) = n else { continue };
            if n != ci && self.filled[n] > 0 && self.seen[n][READ_AS[side]] != edges[side] {
                self.enqueue(n, tick);
            }
        }
    }

    /// Install a batch of fresh scans. Two ways:
    /// - **Same links** (the common case: a pixel or two moved on a surface): every rescanned chunk has as many
    ///   regions as before and each links to exactly the same neighbours, so the bodies are the same sets of regions.
    ///   Keep every body id and just add each touched body's regions up again ([`Regions::try_same_links`]).
    /// - Otherwise spike 002's update: unlink the old regions from their neighbours (who become walk seeds), forget the
    ///   bodies they were in, relink all four edges of each new chunk, and walk every touched body again.
    ///
    /// Returns how many regions the walks visited (0 on the same-links way).
    fn apply(&mut self, batch: Vec<(usize, Scan<R::Summary>)>) -> usize {
        if batch.is_empty() {
            return 0;
        }
        let dirty: BTreeSet<usize> = batch.iter().map(|(ci, _)| *ci).collect();
        // The new regions go in; each chunk's old links and body ids are kept aside for either way.
        let mut old: Vec<(usize, Vec<Vec<Key>>, Vec<u32>)> = Vec::with_capacity(batch.len());
        for (ci, scan) in batch {
            let prev = std::mem::replace(&mut self.chunks[ci], scan.regions);
            old.push((ci, prev.adj, prev.body));
        }
        if self.try_same_links(&old) {
            return 0;
        }
        self.relink_and_walk(&dirty, old)
    }

    /// The fast way of [`Regions::apply`] (run 2, open issue 3: a rescan on the planet-wide sea re-walked all 770 of
    /// its regions, about 32 µs a chunk). Every new chunk in `old` (already installed) must have as many regions as
    /// before, each linking to the same neighbour keys. WHY that's enough: links are symmetric, so the clean
    /// neighbours' links into these chunks are unchanged too; the graph of regions is the same, so every body is the
    /// same set of region keys. Then each region keeps its body id and the touched bodies' sums are added up again.
    /// Returns false (and changes nothing but the new chunks' links) when any chunk's links differ.
    fn try_same_links(&mut self, old: &[OldChunk]) -> bool {
        let mut fresh = Vec::with_capacity(old.len());
        for (ci, old_adj, _) in old {
            if self.chunks[*ci].regions.len() != old_adj.len() {
                return false;
            }
            let new_adj = self.links_of(*ci);
            let same = new_adj.iter().zip(old_adj).all(|(n, o)| {
                let mut o = o.clone();
                o.sort_unstable();
                *n == o
            });
            if !same {
                return false;
            }
            fresh.push(new_adj);
        }
        let mut touched = BTreeSet::new();
        for ((ci, _, body), adj) in old.iter().zip(fresh) {
            touched.extend(body.iter().copied());
            let ch = &mut self.chunks[*ci];
            ch.adj = adj;
            ch.body = body.clone();
        }
        for id in touched {
            self.refold(id);
        }
        true
    }

    /// Body `id`'s cells and total, added up again from its regions (same order as [`Regions::walk_new`]).
    fn refold(&mut self, id: u32) {
        let Some(regions) = self.infos.get(&id).map(|i| i.regions.clone()) else {
            return;
        };
        let mut cells = 0;
        let mut total = self.rule.total();
        for &k in &regions {
            let reg = self.region(k);
            cells += reg.cells as u64;
            self.rule.fold(&mut total, k, &reg.summary);
        }
        if let Some(info) = self.infos.get_mut(&id) {
            (info.cells, info.total) = (cells, total);
        }
    }

    /// Chunk `ci`'s links as its labels and its neighbours' labels say now (each region's list sorted), without
    /// changing anything: what [`Regions::relink`] would build.
    fn links_of(&self, ci: usize) -> Vec<Vec<Key>> {
        let mut adj = vec![Vec::new(); self.chunks[ci].regions.len()];
        if self.chunks[ci].labels.is_empty() {
            return adj;
        }
        // For each side: the neighbour there, our cell k along that edge, and the neighbour's cell next to it.
        type Side = (Option<usize>, fn(usize) -> usize, fn(usize) -> usize);
        let sides: [Side; 4] = [
            (self.right_of(ci), |k| k * C + C - 1, |k| k * C),
            (self.left_of(ci), |k| k * C, |k| k * C + C - 1),
            (self.below_of(ci), |k| (C - 1) * C + k, |k| k),
            (self.above_of(ci), |k| k, |k| (C - 1) * C + k),
        ];
        for (nb, mine, theirs) in sides {
            let Some(nb) = nb else { continue };
            if self.chunks[nb].labels.is_empty() {
                continue;
            }
            for k in 0..C {
                let (la, lb) = (
                    self.chunks[ci].labels[mine(k)],
                    self.chunks[nb].labels[theirs(k)],
                );
                if la > 0 && lb > 0 {
                    let nk = key(nb, lb as usize - 1);
                    let list = &mut adj[la as usize - 1];
                    if !list.contains(&nk) {
                        list.push(nk);
                    }
                }
            }
        }
        adj.iter_mut().for_each(|a| a.sort_unstable());
        adj
    }

    /// The slow way of [`Regions::apply`] (spike 002's update), with the new chunks already installed and their old
    /// links and body ids in `old`. Returns how many regions the walks visited.
    fn relink_and_walk(
        &mut self,
        dirty: &BTreeSet<usize>,
        old: Vec<(usize, Vec<Vec<Key>>, Vec<u32>)>,
    ) -> usize {
        let mut seeds = Vec::new();
        let mut stale_bodies = BTreeSet::new();
        // 1. Unlink each dirty chunk's old regions from its clean neighbours (who become seeds).
        for (ci, old_adj, old_body) in &old {
            stale_bodies.extend(old_body.iter().copied());
            for list in old_adj {
                for &nk in list {
                    let (nci, nr) = unkey(nk);
                    if dirty.contains(&nci) {
                        continue;
                    }
                    self.chunks[nci].adj[nr].retain(|&k| unkey(k).0 != *ci);
                    stale_bodies.insert(self.chunks[nci].body[nr]);
                    seeds.push(nk);
                }
            }
        }
        // 2. Relink all four edges of each dirty chunk (its new regions start with no links); its regions are seeds.
        for &ci in dirty {
            self.relink(ci);
            seeds.extend((0..self.chunks[ci].regions.len()).map(|r| key(ci, r)));
        }
        // 3. Forget the touched bodies and walk them again (every one of their regions is reached from a seed).
        for id in stale_bodies {
            self.infos.remove(&id);
        }
        self.pass += 1;
        let mut visited = 0;
        for s in seeds {
            let (ci, r) = unkey(s);
            if self.chunks[ci].stamp[r] != self.pass {
                visited += self.walk_new(s);
            }
        }
        visited
    }

    /// Link chunk `ci`'s regions across all four of its edges.
    fn relink(&mut self, ci: usize) {
        if let Some(r) = self.right_of(ci) {
            self.link(ci, r, true);
        }
        if let Some(l) = self.left_of(ci) {
            self.link(l, ci, true);
        }
        if let Some(d) = self.below_of(ci) {
            self.link(ci, d, false);
        }
        if let Some(u) = self.above_of(ci) {
            self.link(u, ci, false);
        }
    }

    /// The bodies whose numbers may be stale: those with a region in a chunk still waiting in the queue, or in a chunk
    /// next to one (its border may have changed). The caller should leave them alone until the queue reaches them.
    pub fn waiting_bodies(&self) -> BTreeSet<u32> {
        let mut out = BTreeSet::new();
        for &(ci, _) in &self.queue {
            for c in std::iter::once(Some(ci))
                .chain(self.neighbours(ci))
                .flatten()
            {
                out.extend(self.chunks[c].body.iter().copied());
            }
        }
        out
    }

    /// Every body, by id (ids are handed out in walk order, so they're the same on every run).
    pub fn infos(&self) -> &BTreeMap<u32, BodyInfo<R::Total>> {
        &self.infos
    }

    /// How many regions there are, over every chunk.
    pub fn region_count(&self) -> usize {
        self.chunks.iter().map(|c| c.regions.len()).sum()
    }

    /// The region with this key.
    pub fn region(&self, k: Key) -> &Region<R::Summary> {
        let (ci, r) = unkey(k);
        &self.chunks[ci].regions[r]
    }

    /// The chunk (cx, cy) a region is in.
    pub fn chunk_of(&self, k: Key) -> (i64, i64) {
        self.coords(unkey(k).0)
    }

    /// The region key of the cell at (x, y) (x wraps on a wrapping grid), or None if it's in no region.
    pub fn region_at(&self, x: i64, y: i64) -> Option<Key> {
        let width = self.chunks_x * CHUNK_PX;
        if y < 0 || y >= self.chunks_y * CHUNK_PX || (!self.wraps_x && !(0..width).contains(&x)) {
            return None;
        }
        let x = x.rem_euclid(width);
        let ci = ((y / CHUNK_PX) * self.chunks_x + x / CHUNK_PX) as usize;
        let ch = &self.chunks[ci];
        let l = ((y % CHUNK_PX) as usize) * C + (x % CHUNK_PX) as usize;
        (!ch.labels.is_empty() && ch.labels[l] > 0).then(|| key(ci, ch.labels[l] as usize - 1))
    }

    /// The body id of the cell at (x, y), if it's in a region.
    pub fn body_at(&self, x: i64, y: i64) -> Option<u32> {
        self.region_at(x, y).map(|k| self.body_of(k))
    }

    /// The body id of a region.
    pub fn body_of(&self, k: Key) -> u32 {
        let (ci, r) = unkey(k);
        self.chunks[ci].body[r]
    }

    /// Test helper: everything that must match between an incremental update and a fresh build, in a form that
    /// doesn't depend on body numbering or link order: each chunk's regions and labels, each region's sorted links,
    /// and the set of bodies (each as its sorted region list with its sums). Also checks every region's body id names
    /// a live body that lists it.
    #[cfg(test)]
    pub(crate) fn canonical(&self) -> Canonical<R::Summary, R::Total> {
        let chunks = (self.chunks.iter())
            .map(|c| {
                let mut adj: Vec<Vec<Key>> = c.adj.clone();
                adj.iter_mut().for_each(|a| a.sort_unstable());
                (c.labels.clone(), c.regions.clone(), adj)
            })
            .collect();
        let mut bodies: Vec<BodyInfo<R::Total>> = self.infos.values().cloned().collect();
        bodies.sort_by_key(|b| b.regions.first().copied());
        for (ci, c) in self.chunks.iter().enumerate() {
            for (r, id) in c.body.iter().enumerate() {
                let info = self.infos.get(id).expect("a region's body exists");
                assert!(
                    info.regions.contains(&key(ci, r)),
                    "body {id} lists its region"
                );
            }
        }
        Canonical { chunks, bodies }
    }
}

/// One chunk in a [`Canonical`] form: its labels, its regions and each region's links.
#[cfg(test)]
type CanonicalChunk<S> = (Vec<u16>, Vec<Region<S>>, Vec<Vec<Key>>);

/// See [`Regions::canonical`]. Its Debug output leaves out the 4,096 labels per chunk (a hash stands in), so a failed
/// comparison prints something a person can read.
#[cfg(test)]
#[derive(PartialEq)]
pub(crate) struct Canonical<S, T> {
    chunks: Vec<CanonicalChunk<S>>,
    bodies: Vec<BodyInfo<T>>,
}

#[cfg(test)]
impl<S: Debug, T: Debug> Debug for Canonical<S, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (ci, (labels, regions, adj)) in self.chunks.iter().enumerate() {
            if !regions.is_empty() {
                let h = fnv(labels.iter().flat_map(|l| l.to_le_bytes()));
                writeln!(
                    f,
                    "chunk {ci}: labels #{h:x} regions {regions:?} links {adj:?}"
                )?;
            }
        }
        writeln!(f, "bodies {:?}", self.bodies)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use sa_world::{Material, WorldSize};

    const STONE: u8 = Material::Stone as u8;

    fn stone_rule() -> Connected<fn(u8) -> bool> {
        Connected(|c| c == STONE)
    }

    /// A plain rule finds rock islands, across the wrap seam too.
    #[test]
    fn a_plain_rule_finds_islands_across_the_seam() {
        let size = WorldSize {
            chunks_x: 3,
            chunks_y: 2,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for y in 10..20 {
            for x in -5..5 {
                w.set(x, y, Material::Stone); // one island across x = 0
            }
            w.set(100, y, Material::Stone); // another
        }
        let r = Regions::build(stone_rule(), &w);
        let mut sizes: Vec<u64> = r.infos().values().map(|b| b.cells).collect();
        sizes.sort_unstable();
        assert_eq!(sizes, vec![10, 100]);
        assert_eq!(
            r.body_at(-2, 12),
            r.body_at(3, 12),
            "one body across the seam"
        );
    }

    /// A grid that doesn't wrap (a ship's own grid, later): x = 0 and the right edge don't join.
    struct Flat(World);
    impl Grid for Flat {
        fn chunks_x(&self) -> i64 {
            self.0.chunks_x()
        }
        fn chunks_y(&self) -> i64 {
            self.0.chunks_y()
        }
        fn wraps_x(&self) -> bool {
            false
        }
        fn chunk_cells(&self, cx: i64, cy: i64) -> &[u8] {
            self.0.chunk_cells(cx, cy)
        }
        fn cell(&self, x: i64, y: i64) -> u8 {
            if (0..self.0.size().width_px()).contains(&x) {
                self.0.get_cell(x, y)
            } else {
                0
            }
        }
        fn chunk_version(&self, cx: i64, cy: i64) -> u32 {
            self.0.chunk_version(cx, cy)
        }
    }

    #[test]
    fn a_grid_that_doesnt_wrap_keeps_its_ends_apart() {
        let size = WorldSize {
            chunks_x: 3,
            chunks_y: 2,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for y in 10..20 {
            for x in -5..5 {
                w.set(x, y, Material::Stone);
            }
        }
        let r = Regions::build(stone_rule(), &Flat(w));
        assert_eq!(
            r.infos().len(),
            2,
            "the two ends are two islands on a flat grid"
        );
        assert_eq!(r.body_at(-2, 12), None, "nothing outside a flat grid");
    }

    fn any_edit() -> impl Strategy<Value = (i64, i64, i64, i64, u8)> {
        (
            -10i64..202,
            0i64..192,
            prop_oneof![3 => Just(1i64), 1 => 1i64..30],
            prop_oneof![3 => Just(1i64), 1 => 1i64..30],
            prop_oneof![Just(STONE), Just(0u8)],
        )
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]

        /// The generic core with a plain "is stone" rule: after every random edit, incremental = a fresh build.
        #[test]
        fn a_plain_rule_stays_equal_to_a_full_rebuild(edits in prop::collection::vec(any_edit(), 1..20)) {
            let size = WorldSize { chunks_x: 3, chunks_y: 3 };
            let mut w = World::new_filled(size, 0, Material::Air);
            for x in 0..size.width_px() {
                for y in 100..140 {
                    if x % 40 < 30 { w.set(x, y, Material::Stone); }
                }
            }
            let mut r = Regions::build(stone_rule(), &w);
            for (t, (x0, y0, ww, hh, cell)) in edits.into_iter().enumerate() {
                for y in y0..(y0 + hh).min(192) {
                    for x in x0..x0 + ww {
                        w.set_cell(x, y, cell);
                    }
                }
                r.note_changes(&w, t as u64);
                r.rescan(&w, usize::MAX, t as u64);
                prop_assert_eq!(r.canonical(), Regions::build(stone_rule(), &w).canonical());
            }
        }
    }
}
