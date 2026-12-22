//! # Support (M4 slice 1): what holds each block up, found exactly
//!
//! **What it's for.** In M4 a block with nothing holding it up breaks off and falls. This file only *finds* those
//! blocks; nothing falls yet (that's slice 2). The server keeps a [`Support`] up to date every tick, and the client
//! runs the same full sweep on its own copy of the world for the F6 support view. Plan: G-0015 (slice 1 spec).
//!
//! **The rule** (Hearty's B1 from Q-0015/Q-0016, plus A-0015), on the grid of 8 × 8 pixel blocks:
//! - Each block counts its **rock** pixels (materials that stay put: grass, dirt, stone, bedrock; not loose crumbs)
//!   and its **heap** pixels (sand, gravel, fixed sand and loose crumbs). Water and air count for nothing.
//! - Its [`Kind`]: *anchor* (holds any bedrock, or is in the bottom block row: below the world is bedrock), *strong*
//!   (at least `hold_px` = 32 rock pixels), *heap* (fewer rock pixels, but rock + heap reach `hold_px`, while
//!   `heap_holds` is on) or *weak* (everything else: it holds nothing and nothing holds it).
//! - **Held-by links** between neighbours (x wraps round the planet):
//!   - strong or anchor next to strong or anchor, on any of the 4 sides, with at least `touch_px` (2) **rock pairs**
//!     (a rock pixel on each side of the shared edge, facing each other): each holds the other up.
//!   - a strong or heap block resting on the block **directly below** it (strong, heap or anchor), with at least
//!     `touch_px` **solid pairs** (rock or heap on each side): the lower block holds the upper one, never the other
//!     way round. Things rest on sand; nothing hangs from sand or leans on it sideways.
//! - **Grounded** = a chain of held-by links reaches an anchor. A strong block that isn't grounded is about to fall
//!   (red in the F6 view).
//!
//! **The full sweep** is the reference answer: start at every anchor and walk the links backwards ("what does this
//! block hold up?"), marking everything reached. The Spike 0 planet has 262,144 blocks.
//!
//! **The incremental update** ([`Support::update`], what the server runs every tick) must give exactly the same answer
//! for much less work:
//! 1. Recount the blocks of every chunk whose pixels changed (each chunk's change counter says which).
//! 2. Work out their kinds and the links round them again. If no kind or link flipped, stop there: most sand
//!    movement ends here.
//! 3. Seeds: every block whose kind or links flipped, and its 4 neighbours. From each seed, search along held-by
//!    links (downhill first) for an anchor or a block already **confirmed** grounded this tick. Last tick's answer
//!    can't be trusted: the change being checked may be exactly what cut it.
//!    - Found one: the path is grounded. Anything that was unsupported and is held up by the path (directly or through
//!      other blocks) is grounded again, so a placed block that reconnects an island turns it back from red.
//!    - Ran out: everything the search saw is unsupported (if one of them could reach ground, the seed could too).
//!      Blocks resting on them through a one-way link (a slab on sand) are searched next, because a search never
//!      climbs a one-way link.
//! 4. A tick whose searches look at more than `search_budget` blocks stops and runs the full sweep instead. It never
//!    guesses "supported": that shortcut left Teardown's houses floating (research note R-0008).
//!
//! **Why that's exact** (in words): a block whose status changed had a chain to ground that broke, or gained one.
//! Every broken or new chain crosses a link that flipped this tick, and both ends of a flipped link are seeds. A
//! broken chain is followed back from its seed through the searches and step 3's one-way seeds; a new chain is
//! followed back by the regrounding in step 3. The proptest at the bottom checks it: after every random dig, placement,
//! sand fill and threshold change on a small wrapping world, the incremental answer equals a fresh full sweep.

use sa_world::{
    BLOCKS_PER_CHUNK, Behaviour, CHUNK, LOOSE, Material, MaterialTable, World, WorldSize,
};
use std::time::Instant;

// Spike 1 bridge run 3 (L2, G-0025): the band of sky rows below the edge of space, where the normal rule applies too.
mod band;
use band::{RowRule, band_chunk_rows, band_fits, band_with_headroom, lid_kind};

/// The support numbers (F5 "Crumble" tab). The server keeps them in its tuning. Saved with the world (M6) as text,
/// so `#[serde(default)]`: a save from before a field existed gets that field's default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SupportTuning {
    /// Crumble on/off. Off = no support tracking at all (the M3 world, for comparing).
    pub on: bool,
    /// Rock pixels (of 64) a block needs to hold anything up (B1: 32). 1 to 64.
    pub hold_px: u32,
    /// Pixels that must face each other across a shared edge to pass support that way (B1: 2). 1 to 8.
    pub touch_px: u32,
    /// Sand and gravel hold up what rests on them, from below only (A-0015). Off = things resting on sand fall.
    pub heap_holds: bool,
    /// The F6 view's yellow line (48): a block that is grounded with the hold line at `hold_px` but not with it at
    /// this many pixels hangs on half-mined blocks, and shows yellow. Only the view uses it.
    pub warn_px: u32,
    /// Most blocks the support search may look at in one tick; past that, the tick runs a full sweep instead.
    /// ⚠ Low = more full sweeps (each costs about as much as one search through the whole planet).
    pub search_budget: u32,
    /// Background walls (G-0039, A-bg3): BUILT back-wall pixels (of 64) behind a block that make it an anchor (held
    /// up by its back wall). 32 = half the block, like `hold_px`. 0 = back walls hold nothing. Natural back walls
    /// never count (caves still collapse). The setting itself is `background.hold_px` in the server's tuning (appended
    /// there, so saved tunings and the wire keep their old bytes); the server copies it here every tick. Never saved or
    /// sent from here (`skip`).
    #[serde(skip, default = "default_background_hold_px")]
    pub background_hold_px: u32,
    /// Fix run 10c (E-0062): chunk rows of air the sky band is built with above the highest stored sky chunk
    /// (`support/band.rs` `band_with_headroom`), so a body rising through the sky rebuilds the support grid
    /// once every few chunk rows instead of at every one. Changes no answer, only how often the grid is rebuilt. The
    /// setting is `sky.band_headroom_rows` in the server's tuning (appended to `Tuning.sky`, so older saved tunings
    /// keep their bytes); the server copies it here every tick. Never saved or sent from here (`skip`).
    #[serde(skip, default = "default_band_headroom_rows")]
    pub band_headroom_rows: u32,
}

/// The default of [`SupportTuning::background_hold_px`] (A-bg3: half a block, like `hold_px`).
fn default_background_hold_px() -> u32 {
    32
}

/// The default of [`SupportTuning::band_headroom_rows`] (fix run 10c). Measured on E-0062's replay (the float-boat's
/// splash climbing the sky): headroom 0 rebuilt the support grid 11 times, 4 rebuilt it 3 times, 8 twice; the slowest
/// rebuild grew only a little with the taller band (dev build 68 → 69 → 73 ms), and ordinary ticks didn't change.
pub const BAND_HEADROOM_ROWS: u32 = 4;

/// See [`BAND_HEADROOM_ROWS`].
fn default_band_headroom_rows() -> u32 {
    BAND_HEADROOM_ROWS
}

impl Default for SupportTuning {
    fn default() -> Self {
        SupportTuning {
            on: true,
            hold_px: 32,
            touch_px: 2,
            heap_holds: true,
            warn_px: 48,
            search_budget: 20_000,
            background_hold_px: default_background_hold_px(),
            band_headroom_rows: default_band_headroom_rows(),
        }
    }
}

impl SupportTuning {
    /// The numbers that decide kinds and links (changing any of them rebuilds everything and runs a full sweep).
    fn rules(&self) -> (u32, u32, bool, u32) {
        (
            self.hold_px,
            self.touch_px,
            self.heap_holds,
            self.background_hold_px,
        )
    }
}

/// What a block is, for support (see the file header).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    /// Holds nothing up and isn't held: too few pixels (or empty).
    #[default]
    Weak = 0,
    /// Mostly sand, gravel or crumbs: rests on what's below and holds up what rests on it.
    Heap = 1,
    /// At least `hold_px` rock pixels: holds and is held on all four sides.
    Strong = 2,
    /// Holds bedrock or sits on the bottom row: always grounded.
    Anchor = 3,
}

impl Kind {
    /// Strong or anchor: the kinds that pass support through rock on any side.
    fn rocky(self) -> bool {
        matches!(self, Kind::Strong | Kind::Anchor)
    }
}

/// Numbers from the support work (F5 "Crumble" tab, harness reports).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SupportStats {
    /// Blocks the incremental searches have looked at since the start. Exactly the same on every run and every PC,
    /// so a test script can gate cost with it (like chunk steps).
    pub visits: u64,
    /// Blocks looked at in the last update.
    pub last_visits: u64,
    /// Full sweeps run so far (at the start, after a threshold change, over the budget, or from the F5 button).
    pub full_sweeps: u64,
    /// How long the last update took (µs), full sweep included.
    pub last_us: u64,
    /// How long the last full sweep took on its own (µs).
    pub last_sweep_us: u64,
}

// ---- Pixel classes: what each possible pixel byte counts as (worked out once per material table) ----

/// Class bit: a rock pixel.
const ROCK: u8 = 1;
/// Class bit: a solid pixel for resting on (rock or heap).
const SOLID: u8 = 2;
/// Class bit: bedrock (makes its block an anchor).
const BEDROCK: u8 = 4;

/// For every pixel byte, its class bits. Rock = a material that stays put (`Static` in the table) and isn't a loose
/// crumb; heap = a powder (fixed or not) or a loose crumb; water and air count for nothing.
fn pixel_classes(table: &MaterialTable) -> [u8; 256] {
    let mut classes = [0u8; 256];
    for byte in 0..=255u8 {
        let m = Material::from_u8(byte);
        if m == Material::Air {
            continue; // air (and unknown ids, which read as air) holds nothing
        }
        classes[byte as usize] = match table.get(m).behaviour {
            Behaviour::Static if byte & LOOSE == 0 => {
                ROCK | SOLID | if m == Material::Bedrock { BEDROCK } else { 0 }
            }
            Behaviour::Static | Behaviour::Powder => SOLID, // crumbs and powders: heap
            Behaviour::Liquid => 0,
        };
    }
    classes
}

// ---- One block's pixel counts: everything the rule needs, independent of the thresholds ----

/// Which edge of a block, as an index into [`BlockPixels`]' edge masks.
const TOP: usize = 0;
const BOTTOM: usize = 1;
const LEFT: usize = 2;
const RIGHT: usize = 3;

/// A block's pixels, counted. Kept per block so a threshold change (F5) needs no pixel reads at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct BlockPixels {
    rock: u8,
    heap: u8,
    bedrock: bool,
    /// Rock pixels along each edge (top, bottom, left, right), one bit per pixel: bit k is the k-th pixel from the
    /// left (top and bottom edges) or from the top (left and right edges). Two neighbours' facing edges ANDed
    /// together give their pairs.
    rock_edge: [u8; 4],
    /// The same for solid pixels (rock or heap).
    solid_edge: [u8; 4],
    /// Background walls (G-0039): BUILT back-wall pixels behind this block (0 to 64). Enough of them make a block
    /// with something in it an anchor (`background_hold_px`); natural back walls never count.
    built_back: u8,
}

/// Background walls (G-0039): how many BUILT back-wall pixels are behind the block whose top-left is (x0, y0) inside
/// a chunk's stored back-wall bytes (None = the chunk's back wall was never written: natural, none built).
fn count_built_back(back: Option<&[u8]>, x0: usize, y0: usize) -> u8 {
    let Some(back) = back else {
        return 0;
    };
    let mut n = 0u8;
    for dy in 0..8 {
        let start = (y0 + dy) * CHUNK + x0;
        n += back[start..start + 8]
            .iter()
            .filter(|&&b| sa_world::is_built(b))
            .count() as u8;
    }
    n
}

/// Count the block whose top-left pixel is (x0, y0) inside a chunk's bytes.
fn count_block(cells: &[u8], x0: usize, y0: usize, classes: &[u8; 256]) -> BlockPixels {
    let mut p = BlockPixels::default();
    let (mut rock_n, mut solid_n, mut any) = (0u32, 0u32, 0u8);
    for dy in 0..8 {
        let start = (y0 + dy) * CHUNK + x0;
        let (mut rock, mut solid) = (0u8, 0u8);
        for (dx, &cell) in cells[start..start + 8].iter().enumerate() {
            let c = classes[cell as usize];
            rock |= (c & ROCK) << dx;
            solid |= ((c & SOLID) >> 1) << dx;
            any |= c;
        }
        rock_n += rock.count_ones();
        solid_n += solid.count_ones();
        if dy == 0 {
            (p.rock_edge[TOP], p.solid_edge[TOP]) = (rock, solid);
        }
        if dy == 7 {
            (p.rock_edge[BOTTOM], p.solid_edge[BOTTOM]) = (rock, solid);
        }
        p.rock_edge[LEFT] |= (rock & 1) << dy;
        p.solid_edge[LEFT] |= (solid & 1) << dy;
        p.rock_edge[RIGHT] |= (rock >> 7) << dy;
        p.solid_edge[RIGHT] |= (solid >> 7) << dy;
    }
    p.rock = rock_n as u8;
    p.heap = (solid_n - rock_n) as u8;
    p.bedrock = any & BEDROCK != 0;
    p
}

/// Background walls (G-0039): a chunk's change stamp for the support counts: its pixels' counter in the low half and
/// its back wall's in the high half, so building or mining a back wall recounts that chunk's blocks too. A world
/// whose back walls never changed has the same stamps as before (high half 0).
fn chunk_stamp(world: &World, cx: i64, cy: i64) -> u64 {
    world.chunk_version(cx, cy) as u64 | (world.back_version(cx, cy) as u64) << 32
}

/// A block's kind under these numbers (see the file header).
fn kind_of(p: &BlockPixels, bottom_row: bool, t: &SupportTuning) -> Kind {
    let filled = p.rock as u32 >= t.hold_px
        || (t.heap_holds && (p.rock as u32 + p.heap as u32) >= t.hold_px);
    // Background walls (G-0039, A-bg3): a block with enough BUILT back wall behind it is held by it (Hearty: "only
    // background you build"). Only a block with something in it: an empty one has nothing to hold.
    let backed = t.background_hold_px > 0 && p.built_back as u32 >= t.background_hold_px;
    if p.bedrock || bottom_row || (backed && filled) {
        Kind::Anchor
    } else if p.rock as u32 >= t.hold_px {
        Kind::Strong
    } else if t.heap_holds && (p.rock as u32 + p.heap as u32) >= t.hold_px {
        Kind::Heap
    } else {
        Kind::Weak
    }
}

// ---- Links between neighbours ----

/// Link bit: this block and the one to its right hold each other up (rock pairs).
const SIDE_RIGHT: u8 = 1;
/// Link bit: this block rests on the one below it (is held up by it).
const REST_DOWN: u8 = 2;
/// Link bit: the block below hangs from this one (rock pairs; it's held up by this one).
const HANG_DOWN: u8 = 4;
/// Both bits about the edge between a block and the one below it.
const DOWN_BITS: u8 = REST_DOWN | HANG_DOWN;

/// Block positions on the support grid: index = row × width + bx, x wrapping round. Row 0 is the planet's top block
/// row, or (Spike 1 bridge L2, `support/band.rs`) the band's top row: then block row `by` is grid row `by + off`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Grid {
    wb: usize,
    /// Rows in the grid: the planet's block rows plus the band's.
    hb: usize,
    /// Block rows of band above y = 0 (0 without a band).
    off: usize,
    /// The grid row of the lid (the first row above the edge of space), with a band.
    lid: Option<usize>,
}

impl Grid {
    /// The grid for a world this size, with the band for an edge of space at block row `band` (None: no band).
    fn of(size: WorldSize, band: Option<i64>) -> Grid {
        let off = (band_chunk_rows(band) * BLOCKS_PER_CHUNK) as usize;
        Grid {
            wb: size.width_blocks() as usize,
            hb: size.height_blocks() as usize + off,
            off,
            lid: band.map(|line| (line - 1 + off as i64) as usize),
        }
    }
    /// How block row `i`'s row is treated (`support/band.rs`): the normal rule, or above the edge of space.
    fn row_rule(self, i: usize) -> RowRule {
        match self.lid {
            Some(lid) if i / self.wb < lid => RowRule::AboveLid,
            Some(lid) if i / self.wb == lid => RowRule::Lid,
            _ => RowRule::Normal,
        }
    }
    /// Block `i`'s kind under these numbers: the planet's rule (file header), except above the edge of space (the
    /// lid's top-edge rule and the rows above it, `support/band.rs`).
    fn kind_at(self, p: &BlockPixels, i: usize, t: &SupportTuning) -> Kind {
        match self.row_rule(i) {
            RowRule::AboveLid => Kind::Weak,
            RowRule::Lid => lid_kind(p, t),
            RowRule::Normal => kind_of(p, self.bottom_row(i), t),
        }
    }
    fn n(self) -> usize {
        self.wb * self.hb
    }
    fn left(self, i: usize) -> usize {
        self.sides(i).0
    }
    fn right(self, i: usize) -> usize {
        self.sides(i).1
    }
    fn up(self, i: usize) -> Option<usize> {
        i.checked_sub(self.wb)
    }
    fn down(self, i: usize) -> Option<usize> {
        Some(i + self.wb).filter(|&d| d < self.n())
    }
    fn bottom_row(self, i: usize) -> bool {
        i / self.wb == self.hb - 1
    }
    /// The left and right neighbours of block `i` (x wraps). One division instead of two: the full sweep calls this
    /// for every grounded block, so it matters.
    fn sides(self, i: usize) -> (usize, usize) {
        let x = i % self.wb;
        let l = if x == 0 { i + self.wb - 1 } else { i - 1 };
        let r = if x == self.wb - 1 {
            i + 1 - self.wb
        } else {
            i + 1
        };
        (l, r)
    }
    /// The blocks holding block `i` up. Down comes LAST, so a search that pushes these onto a stack tries down
    /// first ("downhill first": ground is below).
    fn held_by(self, links: &[u8], i: usize) -> [Option<usize>; 4] {
        let (l, r) = self.sides(i);
        [
            self.up(i).filter(|&u| links[u] & HANG_DOWN != 0),
            Some(l).filter(|&l| links[l] & SIDE_RIGHT != 0),
            (links[i] & SIDE_RIGHT != 0).then_some(r),
            self.down(i).filter(|_| links[i] & REST_DOWN != 0),
        ]
    }
    /// The blocks that block `i` holds up (the links read backwards, as the full sweep walks them).
    fn holds_up(self, links: &[u8], i: usize) -> [Option<usize>; 4] {
        let (l, r) = self.sides(i);
        [
            self.up(i).filter(|&u| links[u] & REST_DOWN != 0),
            Some(l).filter(|&l| links[l] & SIDE_RIGHT != 0),
            (links[i] & SIDE_RIGHT != 0).then_some(r),
            self.down(i).filter(|_| links[i] & HANG_DOWN != 0),
        ]
    }
}

/// How many bits are set in both masks (pixels facing each other across an edge).
fn pairs(a: u8, b: u8) -> u32 {
    (a & b).count_ones()
}

/// The link bit for the edge between block `i` and the block to its right.
fn side_bit(g: Grid, px: &[BlockPixels], kinds: &[Kind], t: &SupportTuning, i: usize) -> u8 {
    let r = g.right(i);
    let linked = kinds[i].rocky()
        && kinds[r].rocky()
        && pairs(px[i].rock_edge[RIGHT], px[r].rock_edge[LEFT]) >= t.touch_px;
    if linked { SIDE_RIGHT } else { 0 }
}

/// The link bits for the edge between block `i` and the block below it.
fn down_bits(g: Grid, px: &[BlockPixels], kinds: &[Kind], t: &SupportTuning, i: usize) -> u8 {
    let Some(d) = g.down(i) else {
        return 0; // the bottom row: below is outside the world (and the bottom row is all anchors anyway)
    };
    let (k, kd) = (kinds[i], kinds[d]);
    let rock_pairs = pairs(px[i].rock_edge[BOTTOM], px[d].rock_edge[TOP]);
    // WHY rock pairs when heap_holds is off: then sand holds nothing up at all, not even inside a mostly-rock block.
    let solid_pairs = if t.heap_holds {
        pairs(px[i].solid_edge[BOTTOM], px[d].solid_edge[TOP])
    } else {
        rock_pairs
    };
    let rests =
        matches!(k, Kind::Strong | Kind::Heap) && kd != Kind::Weak && solid_pairs >= t.touch_px;
    let hangs = k.rocky() && kd.rocky() && rock_pairs >= t.touch_px;
    (if rests { REST_DOWN } else { 0 }) | (if hangs { HANG_DOWN } else { 0 })
}

/// Every block's kind under these numbers, written into `kinds`.
fn all_kinds(g: Grid, px: &[BlockPixels], t: &SupportTuning, kinds: &mut Vec<Kind>) {
    kinds.clear();
    kinds.extend((0..g.n()).map(|i| g.kind_at(&px[i], i, t)));
}

/// Every block's link bits under these numbers (kinds already worked out), written into `links`.
fn all_links(g: Grid, px: &[BlockPixels], kinds: &[Kind], t: &SupportTuning, links: &mut Vec<u8>) {
    links.clear();
    links.extend((0..g.n()).map(|i| side_bit(g, px, kinds, t, i) | down_bits(g, px, kinds, t, i)));
}

/// **The full sweep**, the reference answer: mark every anchor grounded, then everything an anchor holds up,
/// directly or through other blocks. `stack` is scratch space (kept between calls so it isn't reallocated).
fn sweep(g: Grid, kinds: &[Kind], links: &[u8], grounded: &mut [bool], stack: &mut Vec<usize>) {
    grounded.fill(false);
    stack.clear();
    for (i, k) in kinds.iter().enumerate() {
        if *k == Kind::Anchor {
            grounded[i] = true;
            stack.push(i);
        }
    }
    while let Some(b) = stack.pop() {
        for a in g.holds_up(links, b).into_iter().flatten() {
            if !grounded[a] {
                grounded[a] = true;
                stack.push(a);
            }
        }
    }
}

/// How one search from a seed ended.
enum Search {
    /// Reached this block: an anchor, or a block confirmed grounded this tick.
    Grounded(usize),
    /// Ran out: every block it saw (in `Support::visited`) is unsupported.
    Island,
    /// Looked at more than the budget allows this tick.
    OverBudget,
}

/// The support state of a whole planet: counts, kinds and links per block, and which blocks are grounded.
pub struct Support {
    size: WorldSize,
    grid: Grid,
    /// Pixel byte → class bits, from the material table these counts were made with.
    classes: [u8; 256],
    pixels: Vec<BlockPixels>,
    kinds: Vec<Kind>,
    links: Vec<u8>,
    grounded: Vec<bool>,
    /// Each chunk's change stamp when its blocks were last counted ([`chunk_stamp`]: its pixels' counter and, since
    /// background walls, its back wall's) (index: (cy + the band's chunk rows) × chunks_x + cx, so the band's chunk
    /// rows come first).
    versions: Vec<u64>,
    /// The numbers the kinds and links were worked out with.
    tuning: SupportTuning,
    /// Spike 1 bridge L2 (`support/band.rs`): the edge of space's block row the server last gave (None = sky blocks
    /// hold themselves anywhere), and the line the band was built for (None = no band now).
    line: Option<i64>,
    band: Option<i64>,
    // ---- Scratch for the incremental searches ----
    /// Per block: `tick << 1 | grounded` when confirmed this tick (see [`Support::confirmed`]).
    confirm: Vec<u32>,
    tick: u32,
    /// Per block: the number of the last search that saw it.
    seen: Vec<u32>,
    search_no: u32,
    /// Per block: where the current search came from (to walk a found path back to its seed).
    parent: Vec<u32>,
    stack: Vec<usize>,
    visited: Vec<usize>,
    stats: SupportStats,
}

impl Support {
    /// Count every block of `world`, work out every kind and link, and run the full sweep. No band (the planet strip
    /// only) until the server gives a line ([`Support::set_sky_line`]).
    pub fn new(world: &World, table: &MaterialTable, t: &SupportTuning) -> Support {
        Support::build(world, table, t, None, None)
    }

    /// [`Support::new`] for the sky line `line`, with the band for `band` (`support/band.rs`).
    fn build(
        world: &World,
        table: &MaterialTable,
        t: &SupportTuning,
        line: Option<i64>,
        band: Option<i64>,
    ) -> Support {
        let size = world.size();
        let grid = Grid::of(size, band);
        let n = grid.n();
        let chunk_rows = size.chunks_y as i64 + band_chunk_rows(band);
        let mut s = Support {
            size,
            grid,
            classes: pixel_classes(table),
            pixels: vec![BlockPixels::default(); n],
            kinds: vec![Kind::Weak; n],
            links: vec![0; n],
            grounded: vec![false; n],
            versions: vec![0; (chunk_rows * size.chunks_x as i64) as usize],
            tuning: *t,
            line,
            band,
            confirm: vec![0; n],
            tick: 1,
            seen: vec![0; n],
            search_no: 0,
            parent: vec![0; n],
            stack: Vec::new(),
            visited: Vec::new(),
            stats: SupportStats::default(),
        };
        s.recount_all(world);
        s.rebuild();
        s
    }

    /// Count everything again and sweep, keeping the running stats and the sky line, with the band the world needs
    /// now (a different world size or materials, or the band appearing, moving or going). Fix run 10c: built with
    /// `t.band_headroom_rows` rows of air to spare (`band.rs`).
    fn start_again(&mut self, world: &World, table: &MaterialTable, t: &SupportTuning) {
        let stats = self.stats;
        let band = band_with_headroom(self.line, world, t.band_headroom_rows);
        *self = Support::build(world, table, t, self.line, band);
        self.stats.full_sweeps += stats.full_sweeps;
        self.stats.visits = stats.visits;
    }

    /// **The server's update, once per tick** (file header, steps 1–4): recount the chunks that changed, relink the
    /// blocks round them, and search from every block whose kind or links flipped. The answer always equals a fresh
    /// full sweep. A change of materials or of `hold_px` / `touch_px` / `heap_holds` rebuilds everything instead, and
    /// so does the band appearing or the edge of space moving (Spike 1 bridge L2).
    pub fn update(&mut self, world: &World, table: &MaterialTable, t: &SupportTuning) {
        let started = Instant::now();
        self.stats.last_visits = 0;
        if self.must_start_again(world, table, t) {
            self.start_again(world, table, t);
        } else {
            let rules_changed = t.rules() != self.tuning.rules();
            self.tuning = *t;
            let changed = self.recount_changed(world);
            if rules_changed {
                self.rebuild();
            } else if !changed.is_empty() {
                let flipped = self.relink(&changed);
                if !flipped.is_empty() {
                    self.resolve_or_sweep(&flipped);
                }
            }
        }
        self.stats.last_us = started.elapsed().as_micros() as u64;
    }

    /// **The client's way** (F6 view): recount the chunks that changed, then work every kind and link out again and run
    /// the full sweep. Simple and plainly right; the client only does it every few frames. Returns true if the answer
    /// may have changed.
    pub fn refresh_full(
        &mut self,
        world: &World,
        table: &MaterialTable,
        t: &SupportTuning,
    ) -> bool {
        if self.must_start_again(world, table, t) {
            let band = band_with_headroom(self.line, world, t.band_headroom_rows);
            *self = Support::build(world, table, t, self.line, band);
            return true;
        }
        let rules_changed = t.rules() != self.tuning.rules();
        self.tuning = *t;
        let changed = self.recount_changed(world);
        if changed.is_empty() && !rules_changed {
            return false;
        }
        self.rebuild();
        true
    }

    /// The F5 "full sweep now" button: work every kind and link out again from the counts, and sweep.
    pub fn full_sweep(&mut self) {
        self.rebuild();
    }

    /// A different world size, or materials that changed what counts as rock or heap: the counts are no good. Also
    /// (Spike 1 bridge L2) when the band the world needs isn't the one built: it appeared, or the edge of space moved.
    /// Fix run 10c (E-0062): a band built with headroom stays while it still fits (`band.rs` `band_fits`), so a body
    /// rising through the sky no longer rebuilds everything at each new sky chunk row.
    fn must_start_again(&self, world: &World, table: &MaterialTable, t: &SupportTuning) -> bool {
        world.size() != self.size
            || pixel_classes(table) != self.classes
            || !band_fits(self.band, self.line, world, t.band_headroom_rows)
    }

    // ---- Counting ----

    /// The chunk rows the grid covers: the band's (negative, from its top) and the planet's.
    fn chunk_rows(&self) -> std::ops::Range<i64> {
        -band_chunk_rows(self.band)..self.size.chunks_y as i64
    }

    /// Count every block of every chunk (the band's too).
    fn recount_all(&mut self, world: &World) {
        for cy in self.chunk_rows() {
            for cx in 0..self.size.chunks_x as i64 {
                self.recount_chunk(world, cx, cy, &mut Vec::new());
            }
        }
    }

    /// Recount the blocks of every chunk whose change counter moved. Returns the blocks whose counts changed.
    fn recount_changed(&mut self, world: &World) -> Vec<usize> {
        let mut changed = Vec::new();
        for cy in self.chunk_rows() {
            for cx in 0..self.size.chunks_x as i64 {
                if chunk_stamp(world, cx, cy) != self.versions[self.version_index(cx, cy)] {
                    self.recount_chunk(world, cx, cy, &mut changed);
                }
            }
        }
        changed
    }

    /// Where chunk (cx, cy)'s counter is kept in `versions` (the band's rows first).
    fn version_index(&self, cx: i64, cy: i64) -> usize {
        ((cy + band_chunk_rows(self.band)) * self.size.chunks_x as i64 + cx) as usize
    }

    /// Count the 64 blocks of one chunk, noting in `changed` every block whose counts differ from before.
    fn recount_chunk(&mut self, world: &World, cx: i64, cy: i64, changed: &mut Vec<usize>) {
        let ci = self.version_index(cx, cy);
        self.versions[ci] = chunk_stamp(world, cx, cy);
        let cells = world.chunk_cells(cx, cy);
        let back = world.back_stored(cx, cy); // background walls (G-0039): built back walls anchor blocks
        let per = BLOCKS_PER_CHUNK as usize;
        // The chunk's top block row on the grid (the band's rows come first: `off` of them).
        let row0 = (cy * BLOCKS_PER_CHUNK + self.grid.off as i64) as usize;
        for lby in 0..per {
            for lbx in 0..per {
                let mut p = count_block(cells, lbx * 8, lby * 8, &self.classes);
                p.built_back = count_built_back(back, lbx * 8, lby * 8);
                let i = (row0 + lby) * self.grid.wb + cx as usize * per + lbx;
                if p != self.pixels[i] {
                    self.pixels[i] = p;
                    changed.push(i);
                }
            }
        }
    }

    // ---- Kinds and links ----

    /// Work out every kind and link from the counts, and run the full sweep.
    fn rebuild(&mut self) {
        let started = Instant::now();
        all_kinds(self.grid, &self.pixels, &self.tuning, &mut self.kinds);
        all_links(
            self.grid,
            &self.pixels,
            &self.kinds,
            &self.tuning,
            &mut self.links,
        );
        sweep(
            self.grid,
            &self.kinds,
            &self.links,
            &mut self.grounded,
            &mut self.stack,
        );
        self.stats.full_sweeps += 1;
        self.stats.last_sweep_us = started.elapsed().as_micros() as u64;
    }

    /// After a recount: new kinds for the `changed` blocks, then the four links round each of them. Returns the
    /// blocks whose kind or links flipped (each is one end of every link it flipped, so it and its 4 neighbours
    /// cover both ends).
    fn relink(&mut self, changed: &[usize]) -> Vec<usize> {
        let (g, t) = (self.grid, self.tuning);
        let mut flipped = vec![false; changed.len()];
        // All the kinds first: a link depends on the kinds at both its ends.
        for (k, &i) in changed.iter().enumerate() {
            let kind = g.kind_at(&self.pixels[i], i, &t);
            if kind != self.kinds[i] {
                self.kinds[i] = kind;
                flipped[k] = true;
            }
        }
        // Then exactly the links that touch each changed block (its right and down edges, its left neighbour's
        // right edge, the down edge of the block above), so every flip is credited to one of its own two ends.
        for (k, &i) in changed.iter().enumerate() {
            let edges = [
                Some((i, SIDE_RIGHT)),
                Some((i, DOWN_BITS)),
                Some((g.left(i), SIDE_RIGHT)),
                g.up(i).map(|u| (u, DOWN_BITS)),
            ];
            for (j, mask) in edges.into_iter().flatten() {
                let bits = if mask == SIDE_RIGHT {
                    side_bit(g, &self.pixels, &self.kinds, &t, j)
                } else {
                    down_bits(g, &self.pixels, &self.kinds, &t, j)
                };
                let new = (self.links[j] & !mask) | bits;
                if new != self.links[j] {
                    self.links[j] = new;
                    flipped[k] = true;
                }
            }
        }
        changed
            .iter()
            .zip(flipped)
            .filter(|(_, f)| *f)
            .map(|(i, _)| *i)
            .collect()
    }

    // ---- The incremental search ----

    /// Search from every flipped block and its 4 neighbours (step 3); over the budget, run the full sweep (step 4).
    fn resolve_or_sweep(&mut self, flipped: &[usize]) {
        self.next_tick();
        let g = self.grid;
        let mut seeds = Vec::with_capacity(flipped.len() * 5);
        for &c in flipped {
            seeds.extend(
                [
                    Some(c),
                    Some(g.left(c)),
                    Some(g.right(c)),
                    g.up(c),
                    g.down(c),
                ]
                .into_iter()
                .flatten(),
            );
        }
        let budget = self.tuning.search_budget as u64;
        let mut visits = 0;
        let finished = self.resolve(seeds, budget, &mut visits);
        self.stats.visits += visits;
        self.stats.last_visits = visits;
        if !finished {
            // WHY a sweep and not "assume it's still held": a cut-free piece bigger than the budget must still fall.
            self.rebuild();
        }
    }

    /// Settle every seed (and the seeds the islands add). False = went over the budget part-way.
    fn resolve(&mut self, mut seeds: Vec<usize>, budget: u64, visits: &mut u64) -> bool {
        while let Some(s) = seeds.pop() {
            if self.confirmed(s).is_some() {
                continue; // already settled this tick
            }
            match self.search(s, budget, visits) {
                Search::OverBudget => return false,
                Search::Grounded(end) => {
                    if !self.ground_path(end, budget, visits) {
                        return false;
                    }
                }
                Search::Island => self.drop_island(&mut seeds),
            }
        }
        true
    }

    /// Search from `s` along held-by links, downhill first, for an anchor or a block confirmed grounded this tick.
    /// Blocks confirmed unsupported this tick are dead ends. Every block taken off the stack counts as a visit.
    fn search(&mut self, s: usize, budget: u64, visits: &mut u64) -> Search {
        let no = self.next_search();
        self.visited.clear();
        self.stack.clear();
        self.seen[s] = no;
        self.parent[s] = s as u32;
        if self.is_ground(s) {
            *visits += 1;
            return Search::Grounded(s);
        }
        self.stack.push(s);
        while let Some(i) = self.stack.pop() {
            *visits += 1;
            if *visits > budget {
                return Search::OverBudget;
            }
            self.visited.push(i);
            for n in self.grid.held_by(&self.links, i).into_iter().flatten() {
                if self.seen[n] == no || self.confirmed(n) == Some(false) {
                    continue;
                }
                self.seen[n] = no;
                self.parent[n] = i as u32;
                if self.is_ground(n) {
                    return Search::Grounded(n);
                }
                self.stack.push(n);
            }
        }
        Search::Island
    }

    /// The search reached `end` (an anchor or a confirmed-grounded block): every block on its path back to the seed
    /// is grounded. Any of them that was unsupported until now lifts the red from everything it holds up. False =
    /// over the budget.
    fn ground_path(&mut self, end: usize, budget: u64, visits: &mut u64) -> bool {
        let mut lifted = Vec::new();
        let mut i = end;
        loop {
            self.set_confirmed(i, true);
            if !self.grounded[i] {
                self.grounded[i] = true;
                lifted.push(i);
            }
            let p = self.parent[i] as usize;
            if p == i {
                break; // the seed (its own parent)
            }
            i = p;
        }
        self.reground(lifted, budget, visits)
    }

    /// Blocks that just became grounded hold up whatever they hold up: walk the links backwards from them (like the
    /// full sweep) through blocks that were unsupported, marking them grounded. False = over the budget.
    fn reground(&mut self, mut stack: Vec<usize>, budget: u64, visits: &mut u64) -> bool {
        while let Some(b) = stack.pop() {
            *visits += 1;
            if *visits > budget {
                return false;
            }
            for a in self.grid.holds_up(&self.links, b).into_iter().flatten() {
                if !self.grounded[a] {
                    self.grounded[a] = true;
                    self.set_confirmed(a, true);
                    stack.push(a);
                }
            }
        }
        true
    }

    /// The search ran out: everything it saw is unsupported. WHY the extra seeds: a block resting on one of them
    /// through a one-way link (on sand, say) was never climbed to, so it gets a search of its own.
    fn drop_island(&mut self, seeds: &mut Vec<usize>) {
        for k in 0..self.visited.len() {
            let v = self.visited[k];
            self.set_confirmed(v, false);
            self.grounded[v] = false;
        }
        for k in 0..self.visited.len() {
            let v = self.visited[k];
            if let Some(u) = self.grid.up(v)
                && self.links[u] & REST_DOWN != 0
                && self.confirmed(u).is_none()
            {
                seeds.push(u);
            }
        }
    }

    /// Anchors, and blocks confirmed grounded this tick, end a search.
    fn is_ground(&self, i: usize) -> bool {
        self.kinds[i] == Kind::Anchor || self.confirmed(i) == Some(true)
    }

    /// What this tick's searches proved about block `i`: Some(true) grounded, Some(false) unsupported, None not yet.
    fn confirmed(&self, i: usize) -> Option<bool> {
        let c = self.confirm[i];
        (c >> 1 == self.tick).then_some(c & 1 == 1)
    }

    fn set_confirmed(&mut self, i: usize, grounded: bool) {
        self.confirm[i] = (self.tick << 1) | grounded as u32;
    }

    /// A new tick for the confirmations. WHY a counter instead of clearing a list of 262,144 every tick: clearing
    /// would cost more than most ticks' searches.
    fn next_tick(&mut self) {
        self.tick += 1;
        if self.tick >= u32::MAX >> 1 {
            self.confirm.fill(0);
            self.tick = 1;
        }
    }

    /// A new number for the next search's "seen" marks (same trick as [`Support::next_tick`]).
    fn next_search(&mut self) -> u32 {
        self.search_no = self.search_no.wrapping_add(1);
        if self.search_no == 0 {
            self.seen.fill(0);
            self.search_no = 1;
        }
        self.search_no
    }

    // ---- Questions ----

    /// The planet's size in blocks: (width, height). The band (Spike 1 bridge L2) isn't counted: see
    /// [`Support::band_rows`].
    pub fn size_blocks(&self) -> (i64, i64) {
        (self.grid.wb as i64, (self.grid.hb - self.grid.off) as i64)
    }

    /// The list index of block (bx, by) (bx wraps), or None above the band (or the planet, without one) or below the
    /// world.
    fn index(&self, bx: i64, by: i64) -> Option<usize> {
        let row = by + self.grid.off as i64;
        if row < 0 || row >= self.grid.hb as i64 {
            return None;
        }
        Some(row as usize * self.grid.wb + bx.rem_euclid(self.grid.wb as i64) as usize)
    }

    /// The kind of block (bx, by) (bx wraps). Outside the world: weak.
    pub fn kind(&self, bx: i64, by: i64) -> Kind {
        self.index(bx, by).map_or(Kind::Weak, |i| self.kinds[i])
    }

    /// Is block (bx, by) grounded (a chain of held-by links reaches an anchor)?
    pub fn is_grounded(&self, bx: i64, by: i64) -> bool {
        self.index(bx, by).is_some_and(|i| self.grounded[i])
    }

    /// Is block (bx, by) a strong block with nothing holding it up (about to fall; red in the F6 view)?
    pub fn is_unsupported(&self, bx: i64, by: i64) -> bool {
        self.index(bx, by)
            .is_some_and(|i| self.kinds[i] == Kind::Strong && !self.grounded[i])
    }

    /// Rock pixels in block (bx, by).
    pub fn rock_px(&self, bx: i64, by: i64) -> u32 {
        self.index(bx, by).map_or(0, |i| self.pixels[i].rock as u32)
    }

    /// Is there a held-by link (either way) across the edge between block (bx, by) and its neighbour one step in
    /// direction (dx, dy) (one of (1, 0), (−1, 0), (0, 1), (0, −1); x wraps)? Read-only, for the server's break-off
    /// (M4 slice 2): blocks of one island that are linked stay together as one piece.
    pub fn linked(&self, bx: i64, by: i64, dx: i64, dy: i64) -> bool {
        let (Some(i), Some(j)) = (self.index(bx, by), self.index(bx + dx, by + dy)) else {
            return false;
        };
        match (dx, dy) {
            (1, 0) => self.links[i] & SIDE_RIGHT != 0,
            (-1, 0) => self.links[j] & SIDE_RIGHT != 0,
            (0, 1) => self.links[i] & DOWN_BITS != 0,
            (0, -1) => self.links[j] & DOWN_BITS != 0,
            _ => false,
        }
    }

    /// Every unsupported strong block, as (bx, by) (band blocks have by < 0).
    pub fn unsupported(&self) -> Vec<(i64, i64)> {
        let (wb, off) = (self.grid.wb, self.grid.off as i64);
        (0..self.grid.n())
            .filter(|&i| self.kinds[i] == Kind::Strong && !self.grounded[i])
            .map(|i| ((i % wb) as i64, (i / wb) as i64 - off))
            .collect()
    }

    /// How many strong blocks are unsupported (the band's included).
    pub fn unsupported_count(&self) -> usize {
        (0..self.grid.n())
            .filter(|&i| self.kinds[i] == Kind::Strong && !self.grounded[i])
            .count()
    }

    /// Every PLANET block's grounded flag, row by row from the top-left (index = by × width + bx). The band's rows
    /// (Spike 1 bridge L2) aren't in it, so the F6 view and the client's copy line up as before.
    pub fn grounded(&self) -> &[bool] {
        &self.grounded[self.grid.off * self.grid.wb..]
    }

    /// Every planet block's kind, in the same order as [`Support::grounded`].
    pub fn kinds(&self) -> &[Kind] {
        &self.kinds[self.grid.off * self.grid.wb..]
    }

    /// The planet's grounded flags as they would be with the hold line at `hold_px` instead (the same counts; kinds,
    /// links and a full sweep worked out afresh). The F6 view uses it with `warn_px` to find blocks held only through
    /// half-mined blocks (yellow).
    pub fn grounded_with_hold(&self, hold_px: u32) -> Vec<bool> {
        let t = SupportTuning {
            hold_px,
            ..self.tuning
        };
        let (mut kinds, mut links) = (Vec::new(), Vec::new());
        all_kinds(self.grid, &self.pixels, &t, &mut kinds);
        all_links(self.grid, &self.pixels, &kinds, &t, &mut links);
        let mut grounded = vec![false; self.grid.n()];
        sweep(self.grid, &kinds, &links, &mut grounded, &mut Vec::new());
        grounded.split_off(self.grid.off * self.grid.wb)
    }

    /// The numbers the kinds and links were worked out with.
    pub fn tuning(&self) -> &SupportTuning {
        &self.tuning
    }

    /// Work and timing numbers (F5 panel, harness reports).
    pub fn stats(&self) -> SupportStats {
        self.stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// A small wrapping world of `cx` × `cy` chunks (8 blocks each), all air, with a bedrock floor along the bottom
    /// block row when `bedrock` is set.
    fn world(cx: u32, cy: u32, bedrock: bool) -> World {
        let size = WorldSize {
            chunks_x: cx,
            chunks_y: cy,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        if bedrock {
            for bx in 0..size.width_blocks() {
                w.fill_block(bx, size.height_blocks() - 1, Material::Bedrock);
            }
        }
        w
    }

    /// Fill a column of blocks bx, rows y0..y1 (ends excluded).
    fn column(w: &mut World, bx: i64, y0: i64, y1: i64, m: Material) {
        for by in y0..y1 {
            w.fill_block(bx, by, m);
        }
    }

    /// Fill a row of blocks by, columns x0..x1 (ends excluded; x wraps).
    fn row(w: &mut World, by: i64, x0: i64, x1: i64, m: Material) {
        for bx in x0..x1 {
            w.fill_block(bx, by, m);
        }
    }

    /// Set a rectangle of pixels (ends excluded) to one byte. Rows outside the world are skipped (Spike 1 M0: writing
    /// a material there would stop a debug build; they were never written anyway).
    fn pixels(w: &mut World, x0: i64, y0: i64, x1: i64, y1: i64, cell: u8) {
        for y in y0.max(0)..y1.min(w.size().height_px()) {
            for x in x0..x1 {
                w.set_cell(x, y, cell);
            }
        }
    }

    fn table() -> MaterialTable {
        MaterialTable::builtin()
    }

    /// Update incrementally, then check the answer equals a fresh full sweep (kinds, links and grounded flags).
    fn update_and_check(s: &mut Support, w: &World, t: &SupportTuning) {
        s.update(w, &table(), t);
        let fresh = Support::new(w, &table(), t);
        assert_eq!(s.kinds, fresh.kinds, "kinds");
        assert_eq!(s.links, fresh.links, "links");
        assert_eq!(s.grounded, fresh.grounded, "grounded");
    }

    #[test]
    fn linked_says_which_neighbours_hold_each_other_including_across_the_seam() {
        let mut w = world(2, 2, true); // 16 blocks wide: column 15's right neighbour is column 0
        row(&mut w, 5, 14, 18, Material::Stone); // 14, 15, 0, 1 (wraps)
        w.fill_block(1, 6, Material::Stone); // one block under the end
        pixels(&mut w, 8, 40, 9, 48, Material::Air as u8); // carve column 1's left edge: 0 pairs with column 0
        let s = Support::new(&w, &table(), &SupportTuning::default());
        assert!(
            s.linked(15, 5, 1, 0) && s.linked(0, 5, -1, 0),
            "across the seam, both ways"
        );
        assert!(s.linked(14, 5, 1, 0));
        assert!(!s.linked(0, 5, 1, 0), "the carved edge: no rock pairs");
        assert!(s.linked(1, 5, 0, 1) && s.linked(1, 6, 0, -1), "up and down");
        assert!(!s.linked(14, 5, 0, 1), "air below");
        assert!(!s.linked(14, 5, 1, 1), "not a neighbour");
    }

    /// Background walls (G-0039, A-bg3): a floating slab with a BUILT back wall behind one block hangs from it (that
    /// block is an anchor); natural back walls hold nothing; mining the built back wall leaves the slab unsupported.
    /// The incremental answer matches a fresh sweep after each back-wall change (back walls move the chunk's stamp).
    #[test]
    fn a_built_back_wall_holds_the_block_in_front_but_a_natural_one_does_not() {
        let mut w = world(2, 2, true);
        row(&mut w, 4, 3, 8, Material::Stone); // a slab hanging in the air
        let n = w.size().width_px() as usize;
        w.set_natural_back(sa_world::NaturalBack {
            top: vec![0; n],
            dirt_end: vec![0; n],
            bedrock_top: vec![1000; n],
        }); // natural stone back wall everywhere
        let t = SupportTuning::default();
        let mut s = Support::new(&w, &table(), &t);
        assert_eq!(s.unsupported().len(), 5, "natural back walls hold nothing");
        for y in 32..40 {
            for x in 40..48 {
                w.swap_back_cell(x, y, Material::Stone as u8 | sa_world::BUILT); // block (5, 4)
            }
        }
        update_and_check(&mut s, &w, &t);
        assert_eq!(s.kind(5, 4), Kind::Anchor);
        assert_eq!(
            s.unsupported_count(),
            0,
            "the slab hangs from the built back wall"
        );
        for y in 32..40 {
            for x in 40..44 {
                w.swap_back_cell(x, y, 0); // mine half of it: 32 built pixels left, still enough
            }
        }
        update_and_check(&mut s, &w, &t);
        assert_eq!(s.unsupported_count(), 0, "32 of 64 still holds (A-bg3)");
        w.swap_back_cell(44, 32, 0); // one more: 31
        update_and_check(&mut s, &w, &t);
        assert_eq!(s.unsupported().len(), 5, "too little back wall left");
        let off = SupportTuning {
            background_hold_px: 0,
            ..t
        };
        update_and_check(&mut s, &w, &off);
        assert_eq!(s.unsupported().len(), 5, "0 = back walls hold nothing");
    }

    #[test]
    fn a_tower_on_bedrock_is_held_and_unsupported_once_its_base_is_dug() {
        let mut w = world(2, 2, true); // 16 x 16 blocks, bedrock on row 15
        column(&mut w, 5, 8, 15, Material::Stone);
        let t = SupportTuning::default();
        let mut s = Support::new(&w, &table(), &t);
        assert_eq!(s.unsupported_count(), 0);
        assert!((8..15).all(|by| s.is_grounded(5, by)));
        w.fill_block(5, 14, Material::Air); // dig out the base
        update_and_check(&mut s, &w, &t);
        assert_eq!(
            s.unsupported(),
            (8..14).map(|by| (5, by)).collect::<Vec<_>>()
        );
        assert!(
            s.stats().last_visits > 0 && s.stats().full_sweeps == 1,
            "found by searching, not a sweep"
        );
    }

    #[test]
    fn a_bridge_holds_while_either_pillar_stands() {
        let mut w = world(2, 2, true);
        column(&mut w, 3, 10, 15, Material::Stone);
        column(&mut w, 9, 10, 15, Material::Stone);
        row(&mut w, 9, 3, 10, Material::Dirt); // the deck, resting on both pillars
        let t = SupportTuning::default();
        let mut s = Support::new(&w, &table(), &t);
        column(&mut w, 3, 10, 15, Material::Air);
        update_and_check(&mut s, &w, &t);
        assert_eq!(
            s.unsupported_count(),
            0,
            "the right pillar still holds the deck"
        );
        w.fill_block(9, 13, Material::Air);
        update_and_check(&mut s, &w, &t);
        // The deck (7 blocks) and the right pillar's top part (rows 10..13) are cut off.
        assert_eq!(s.unsupported_count(), 7 + 3);
    }

    #[test]
    fn an_arch_across_the_wrap_seam_holds_from_either_side() {
        let mut w = world(2, 2, true); // 16 blocks wide: x 15 and x 0 are neighbours
        column(&mut w, 14, 10, 15, Material::Stone);
        column(&mut w, 1, 10, 15, Material::Stone);
        row(&mut w, 9, 14, 18, Material::Stone); // 14, 15, 16 = 0, 17 = 1: across the seam
        let t = SupportTuning::default();
        let mut s = Support::new(&w, &table(), &t);
        assert_eq!(s.unsupported_count(), 0);
        column(&mut w, 1, 10, 15, Material::Air); // the right foot goes
        update_and_check(&mut s, &w, &t);
        assert_eq!(
            s.unsupported_count(),
            0,
            "held across the seam by the left foot"
        );
        w.fill_block(14, 14, Material::Air); // and the left foot's base
        update_and_check(&mut s, &w, &t);
        assert!(s.is_unsupported(0, 9) && s.is_unsupported(15, 9) && s.is_unsupported(1, 9));
        assert_eq!(
            s.unsupported_count(),
            4 + 4,
            "the lintel and what's left of the left foot"
        );
    }

    #[test]
    fn a_block_needs_hold_px_rock_pixels_to_hold_a_column_up() {
        let mut w = world(2, 2, true);
        // Two columns standing on a half block each: x 4 on 32 pixels, x 10 on 31.
        pixels(
            &mut w,
            4 * 8,
            14 * 8,
            4 * 8 + 4,
            15 * 8,
            Material::Stone as u8,
        );
        pixels(
            &mut w,
            10 * 8,
            14 * 8,
            10 * 8 + 4,
            15 * 8,
            Material::Stone as u8,
        );
        w.set(10 * 8 + 3, 14 * 8, Material::Air);
        column(&mut w, 4, 9, 14, Material::Stone);
        column(&mut w, 10, 9, 14, Material::Stone);
        let s = Support::new(&w, &table(), &SupportTuning::default());
        assert_eq!((s.rock_px(4, 14), s.rock_px(10, 14)), (32, 31));
        assert_eq!(s.kind(10, 14), Kind::Weak);
        assert!((9..15).all(|by| s.is_grounded(4, by)), "32 pixels hold");
        assert_eq!(
            s.unsupported(),
            (9..14).map(|by| (10, by)).collect::<Vec<_>>(),
            "31 don't"
        );
    }

    #[test]
    fn support_passes_only_where_touch_px_pixels_face_each_other() {
        let mut w = world(2, 2, true);
        column(&mut w, 2, 8, 15, Material::Stone);
        column(&mut w, 9, 8, 15, Material::Stone);
        row(&mut w, 9, 3, 6, Material::Stone); // a ledge off each wall
        row(&mut w, 9, 10, 13, Material::Stone);
        // Carve each ledge's first block free along the wall, leaving 2 pixels touching on one and 1 on the other.
        pixels(&mut w, 3 * 8, 9 * 8, 3 * 8 + 1, 9 * 8 + 6, 0);
        pixels(&mut w, 10 * 8, 9 * 8, 10 * 8 + 1, 9 * 8 + 7, 0);
        let mut t = SupportTuning::default();
        let mut s = Support::new(&w, &table(), &t);
        assert!(
            (3..6).all(|bx| s.is_grounded(bx, 9)),
            "2 touching pixels pass support"
        );
        assert_eq!(
            s.unsupported(),
            vec![(10, 9), (11, 9), (12, 9)],
            "1 doesn't"
        );
        t.touch_px = 1;
        update_and_check(&mut s, &w, &t);
        assert_eq!(s.unsupported_count(), 0, "with touch_px 1 it does");
    }

    #[test]
    fn sand_holds_up_what_rests_on_it_but_nothing_hangs_from_it_or_leans_on_it() {
        let mut w = world(3, 2, true);
        row(&mut w, 14, 2, 8, Material::Sand); // a sand bed on the bedrock
        row(&mut w, 13, 3, 6, Material::Stone); // a slab resting on it
        // A stone lump hanging under fixed sand that hangs under a held beam.
        column(&mut w, 12, 8, 15, Material::Stone);
        row(&mut w, 8, 13, 16, Material::Stone);
        for bx in 14..16 {
            w.fill_block_cells(bx, 9, Material::Sand as u8 | sa_world::FIXED);
            w.fill_block(bx, 10, Material::Stone);
        }
        // A stone block only touching sand from the side.
        column(&mut w, 18, 12, 15, Material::Sand);
        w.fill_block(19, 12, Material::Stone);
        let mut t = SupportTuning::default();
        let mut s = Support::new(&w, &table(), &t);
        assert_eq!(s.kind(4, 14), Kind::Heap);
        assert!(
            (3..6).all(|bx| s.is_grounded(bx, 13)),
            "the slab rests on sand"
        );
        assert!(s.is_grounded(4, 14), "and the sand on bedrock");
        assert_eq!(
            s.unsupported(),
            vec![(14, 10), (15, 10), (19, 12)],
            "the lump and the leaner fall"
        );
        t.heap_holds = false;
        update_and_check(&mut s, &w, &t);
        assert!(
            s.is_unsupported(4, 13),
            "with heap_holds off the slab is unsupported too"
        );
    }

    #[test]
    fn the_bottom_row_is_an_anchor_even_without_bedrock() {
        let mut w = world(2, 2, false);
        column(&mut w, 6, 10, 16, Material::Dirt); // down to the bottom row (15)
        let s = Support::new(&w, &table(), &SupportTuning::default());
        assert_eq!(s.kind(6, 15), Kind::Anchor);
        assert_eq!(s.unsupported_count(), 0);
        assert!(s.is_grounded(6, 10));
    }

    #[test]
    fn changing_the_hold_line_rebuilds_everything_with_one_full_sweep() {
        let mut w = world(2, 2, true);
        pixels(
            &mut w,
            4 * 8,
            14 * 8,
            4 * 8 + 4,
            15 * 8,
            Material::Stone as u8,
        ); // a 32-pixel base
        column(&mut w, 4, 10, 14, Material::Stone);
        let mut t = SupportTuning::default();
        let mut s = Support::new(&w, &table(), &t);
        assert_eq!(s.unsupported_count(), 0);
        t.hold_px = 33;
        update_and_check(&mut s, &w, &t);
        assert_eq!(s.unsupported_count(), 4, "the base no longer holds");
        assert_eq!(s.stats().full_sweeps, 2);
        t.hold_px = 32;
        update_and_check(&mut s, &w, &t);
        assert_eq!(s.unsupported_count(), 0);
    }

    #[test]
    fn a_search_over_the_budget_runs_a_full_sweep_instead() {
        let mut w = world(4, 2, true); // 32 x 16 blocks
        column(&mut w, 2, 6, 15, Material::Stone);
        for by in 2..6 {
            row(&mut w, by, 2, 30, Material::Stone); // a big slab on one pillar
        }
        let mut t = SupportTuning {
            search_budget: 50,
            ..SupportTuning::default()
        };
        let mut s = Support::new(&w, &table(), &t);
        w.fill_block(2, 14, Material::Air); // cut the pillar: the slab (112 blocks) is more than 50
        update_and_check(&mut s, &w, &t);
        assert_eq!(
            s.stats().full_sweeps,
            2,
            "one at the start, one for the overflow"
        );
        assert_eq!(s.unsupported_count(), 4 * 28 + 8);
        // With room in the budget the same cut is found by searching alone.
        t.search_budget = 20_000;
        w.fill_block(2, 14, Material::Stone);
        update_and_check(&mut s, &w, &t);
        assert_eq!(
            s.unsupported_count(),
            0,
            "a placed block reconnects the island"
        );
        w.fill_block(2, 14, Material::Air);
        update_and_check(&mut s, &w, &t);
        assert_eq!(s.stats().full_sweeps, 2, "no sweep this time");
        assert_eq!(s.unsupported_count(), 4 * 28 + 8);
    }

    #[test]
    fn sand_moving_inside_a_full_heap_costs_nothing() {
        let mut w = world(2, 2, true);
        row(&mut w, 14, 2, 8, Material::Sand);
        let t = SupportTuning::default();
        let mut s = Support::new(&w, &table(), &t);
        // Swap a sand pixel for water and back within a block that stays a heap: no kind or link flips.
        w.set(4 * 8 + 3, 14 * 8 + 4, Material::Water);
        update_and_check(&mut s, &w, &t);
        assert_eq!(s.stats().last_visits, 0);
    }

    /// One random change to the test world.
    #[derive(Clone, Debug)]
    enum Op {
        /// Fill a whole block with material choice `what` (see [`cell_for`]).
        Block {
            bx: i64,
            by: i64,
            what: u8,
        },
        /// Fill a run of blocks going down (a tower) or right (a bridge, a slab), so the random worlds have long
        /// chains of links, sand resting on towers and stone resting on sand.
        Run {
            bx: i64,
            by: i64,
            len: i64,
            down: bool,
            what: u8,
        },
        /// Fill a small rectangle of pixels.
        Pixels {
            x: i64,
            y: i64,
            w: i64,
            h: i64,
            what: u8,
        },
        Hold(u32),
        Touch(u32),
        HeapHolds(bool),
        Budget(u32),
    }

    /// The pixel byte for a random choice: air, stone, dirt, sand, fixed sand, water, a loose dirt crumb, bedrock.
    fn cell_for(what: u8) -> u8 {
        match what % 8 {
            0 => 0,
            1 => Material::Stone as u8,
            2 => Material::Dirt as u8,
            3 => Material::Sand as u8,
            4 => Material::Sand as u8 | sa_world::FIXED,
            5 => Material::Water as u8,
            6 => Material::Dirt as u8 | LOOSE,
            _ => Material::Bedrock as u8,
        }
    }

    fn apply(w: &mut World, t: &mut SupportTuning, op: &Op) {
        match *op {
            Op::Block { bx, by, what } => w.fill_block_cells(bx, by, cell_for(what)),
            Op::Run {
                bx,
                by,
                len,
                down,
                what,
            } => {
                for k in 0..len {
                    let (x, y) = if down { (bx, by + k) } else { (bx + k, by) };
                    // A run reaching past the floor stops there (Spike 1 M0: see `pixels`).
                    if y < w.size().height_blocks() {
                        w.fill_block_cells(x, y, cell_for(what));
                    }
                }
            }
            Op::Pixels {
                x,
                y,
                w: ww,
                h,
                what,
            } => pixels(w, x, y, x + ww, y + h, cell_for(what)),
            Op::Hold(px) => t.hold_px = px,
            Op::Touch(px) => t.touch_px = px,
            Op::HeapHolds(on) => t.heap_holds = on,
            Op::Budget(n) => t.search_budget = n,
        }
    }

    /// Random changes, mostly stone and dirt blocks (to build towers, bridges and arches) and pixel digs.
    fn op() -> impl Strategy<Value = Op> {
        // 3 x 2 chunks = 24 x 16 blocks = 192 x 128 pixels.
        let block_what = prop_oneof![4 => Just(1u8), 3 => Just(2u8), 3 => Just(0u8), 1 => 0u8..8];
        let run_what = prop_oneof![4 => Just(1u8), 2 => Just(3u8), 1 => Just(4u8), 2 => Just(0u8), 1 => 0u8..8];
        prop_oneof![
            10 => (0i64..24, 2i64..16, block_what).prop_map(|(bx, by, what)| Op::Block { bx, by, what }),
            6 => (0i64..24, 2i64..16, 2i64..10, any::<bool>(), run_what)
                .prop_map(|(bx, by, len, down, what)| Op::Run { bx, by, len, down, what }),
            6 => (0i64..192, 16i64..128, 1i64..12, 1i64..12, 0u8..8)
                .prop_map(|(x, y, w, h, what)| Op::Pixels { x, y, w, h, what }),
            1 => (1u32..=64).prop_map(Op::Hold),
            1 => (1u32..=8).prop_map(Op::Touch),
            1 => any::<bool>().prop_map(Op::HeapHolds),
            1 => prop_oneof![Just(0u32), 1u32..40, Just(20_000u32)].prop_map(Op::Budget),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 300, ..ProptestConfig::default() })]

        /// **The exactness test (required by the plan):** after every random step, the incremental answer equals a
        /// fresh full sweep. Starts from a random build-up, then digs, places, pours and changes thresholds.
        #[test]
        fn incremental_support_always_equals_a_fresh_full_sweep(
            setup in prop::collection::vec(op(), 0..60),
            steps in prop::collection::vec(op(), 1..40),
        ) {
            let mut w = world(3, 2, false);
            row(&mut w, 15, 0, 24, Material::Stone); // the bottom row (anchors without bedrock)
            let mut t = SupportTuning::default();
            for o in &setup {
                apply(&mut w, &mut t, o);
            }
            let mut s = Support::new(&w, &table(), &t);
            for (k, o) in steps.iter().enumerate() {
                apply(&mut w, &mut t, o);
                s.update(&w, &table(), &t);
                let fresh = Support::new(&w, &table(), &t);
                prop_assert_eq!(&s.kinds, &fresh.kinds, "kinds after step {} {:?}", k, o);
                prop_assert_eq!(&s.links, &fresh.links, "links after step {} {:?}", k, o);
                prop_assert_eq!(&s.grounded, &fresh.grounded, "grounded after step {} {:?}", k, o);
            }
        }
    }

    /// Not a check: prints how long a full sweep takes on the Spike 0 planet and how many strong blocks seed 1 leaves
    /// unsupported at load. Run with
    /// `cargo test --release -p sa_sim -- --ignored --nocapture spike0`.
    #[test]
    #[ignore]
    fn spike0_full_sweep_time_and_unsupported_at_load() {
        let world = sa_world::generate(1, WorldSize::SPIKE0);
        let t = SupportTuning::default();
        let started = Instant::now();
        let mut s = Support::new(&world, &table(), &t);
        let build = started.elapsed();
        let runs = 20;
        let started = Instant::now();
        for _ in 0..runs {
            s.full_sweep();
        }
        let per = started.elapsed() / runs;
        let walk_only = {
            let started = Instant::now();
            for _ in 0..runs {
                sweep(s.grid, &s.kinds, &s.links, &mut s.grounded, &mut s.stack);
            }
            started.elapsed() / runs
        };
        println!(
            "Spike 0 (seed 1): first build (count 16.8 M pixels + sweep) {build:?}; full sweep (kinds + links + walk) {per:?}; walk alone {walk_only:?}; unsupported strong blocks at load: {}",
            s.unsupported_count()
        );
    }
}
