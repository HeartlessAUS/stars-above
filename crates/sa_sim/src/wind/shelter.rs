//! # Shelter: roofs, hills and walls keep the wind off you
//!
//! **What it's for.** The wind must know, cheaply and many times a tick, "is there a roof over this spot, and is
//! something taller standing upwind of it?" Reading the world's pixels each time would be slow, so this map keeps one
//! bit per pixel (solid or not), packed so that one 64-bit number is a whole chunk's worth of one pixel column:
//!
//! ```text
//!     wind ──►          ┌──┐ roof: under it, no wind          (a platform further up than `roof reach`
//!            wall ██    │  │                                    is too far away to matter)
//!   full wind     ██░░░▒▒▒▒▓▓▓ full again      (just behind a wall: none; it comes back over `reach` px)
//!   ─────────────────────────────── ground
//! ```
//!
//! - **Under a roof** (anything solid above you, at most `roof_reach` px up: a cave, a room, under a platform): no
//!   wind. WHY a limit: the sky is real world, 100,000 px of it, and a platform in orbit must not put the ground below
//!   it in a permanent calm. It is also why the map can't just remember each column's topmost solid pixel: a station
//!   overhead would hide your own roof from it.
//! - **In the open**, looking upwind: something taller than you shelters you, fully right behind it and less the
//!   further away it is. How far its shelter reaches grows with how much taller than you it is (8 px for each px, like
//!   real windbreaks, at most `reach`), so a small bump in the ground doesn't calm half a screen. The same
//!   `roof_reach` limits how far up it looks.
//!
//! **What counts:** solid pixels (not water) of the planet and the sky. Falling pieces and ships aren't in the world's
//! pixels, so they shelter nobody yet. Back walls don't either: the wind blows across the picture, in front of them.
//!
//! **Keeping it right (the incremental part).** Every chunk counts its own changes. [`ShelterMap::update`] compares
//! those counters with the ones it saw last and reads again only the chunks that changed. The property test in
//! `shelter/tests.rs` proves the result is always exactly what reading the whole world afresh gives, and that the
//! answers are the ones a slow look at the pixels gives, across the planet's seam and in the sky too.

use sa_world::{CHUNK, CHUNK_PX, ID_MASK, Material, World, WorldSize};
use std::collections::BTreeMap;

/// Columns are also grouped by this many px (a block), so looking upwind takes a few steps, not a hundred.
const GROUP_PX: i64 = 8;
/// How far shelter reaches (px) for each px the thing is taller than you.
const REACH_PER_PX: f64 = 8.0;

/// How far (px) things shelter: the settings the map's answers need.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShelterReach {
    /// Downwind of a wall or hill, at most.
    pub wall_px: f64,
    /// How far up a roof (or a wall's top) may be and still count.
    pub roof_px: f64,
}

/// What the last [`ShelterMap::update`] did (the same numbers on every run: a script can hold them to a limit).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShelterWork {
    /// Chunks that had changed and were read again.
    pub chunks: u32,
    /// Pixel columns of those chunks in which something solid came or went.
    pub columns: u32,
}

/// One chunk's solid pixels.
#[derive(Clone, Debug, PartialEq)]
struct Solid {
    /// The chunk's change counter when it was read.
    version: u32,
    /// Per pixel column: bit `y` set = the pixel in the chunk's row `y` is solid (bit 0 is the top row).
    column: [u64; CHUNK],
    /// The same for groups of 8 columns: set if any of them is solid in that row.
    group: [u64; CHUNK / GROUP_PX as usize],
    /// The same for the whole chunk: 0 = nothing solid in it (most chunks above the ground), so nothing to look through.
    any: u64,
}

/// The most chunks one look upwards goes through: the roof reach's largest setting (1,024 px) and the two part chunks at
/// its ends.
const ABOVE: usize = 18;

/// What is solid above a place in one chunk column ([`ShelterMap::above`]): the chunks with anything in the rows looked at,
/// highest first, each with its top row and which of its rows count.
struct Above<'a> {
    cx: i64,
    chunks: [Option<(i64, u64, &'a Solid)>; ABOVE],
}

impl Above<'_> {
    fn empty(&self) -> bool {
        self.chunks[0].is_none()
    }

    /// The highest solid row of a strip of this chunk column (`bits` picks which).
    fn highest(&self, bits: impl Fn(&Solid) -> u64) -> Option<i64> {
        self.chunks
            .iter()
            .map_while(|c| *c)
            .find_map(|(top, rows, s)| {
                let b = bits(s) & rows;
                (b != 0).then(|| top + b.trailing_zeros() as i64)
            })
    }
}

/// Every chunk's solid pixels (see the file header).
#[derive(Clone, Debug, PartialEq)]
pub struct ShelterMap {
    size: WorldSize,
    /// The planet's chunks, row by row.
    planet: Vec<Solid>,
    /// Those chunks' change counters when they were read, side by side. WHY not only in each `Solid`: [`ShelterMap::update`]
    /// compares all 4,096 every tick, and a counter in every 584 bytes meant fetching a new piece of memory for each.
    seen: Vec<u32>,
    /// The stored sky chunks by (chunk row, chunk column); an unstored one is all air.
    sky: BTreeMap<(i64, i64), Solid>,
}

impl ShelterMap {
    /// The map of `world`, read from scratch.
    pub fn of(world: &World) -> ShelterMap {
        let size = world.size();
        let (cols, rows) = (size.chunks_x as i64, size.chunks_y as i64);
        ShelterMap {
            size,
            planet: (0..rows)
                .flat_map(|cy| (0..cols).map(move |cx| (cx, cy)))
                .map(|(cx, cy)| Solid::of(world.chunk_cells(cx, cy), world.chunk_version(cx, cy)))
                .collect(),
            seen: (0..rows)
                .flat_map(|cy| (0..cols).map(move |cx| (cx, cy)))
                .map(|(cx, cy)| world.chunk_version(cx, cy))
                .collect(),
            sky: (world.sky().iter())
                .map(|(cx, cy, c)| ((cy, cx), Solid::of(c.cells(), c.version())))
                .collect(),
        }
    }

    /// Catch up with everything that changed in `world` since the last look. It must be the same world, edited: after
    /// loading another one, make a new map with [`ShelterMap::of`] (a world of another size gets one here).
    pub fn update(&mut self, world: &World) -> ShelterWork {
        if world.size() != self.size {
            *self = ShelterMap::of(world);
        }
        let mut work = ShelterWork::default();
        let cols = self.size.chunks_x as i64;
        for (i, seen) in self.seen.iter_mut().enumerate() {
            let (cx, cy) = (i as i64 % cols, i as i64 / cols);
            let version = world.chunk_version(cx, cy);
            if *seen != version {
                *seen = version;
                let now = Solid::of(world.chunk_cells(cx, cy), version);
                work.count(self.planet[i].replace(now));
            }
        }
        for (cx, cy, c) in world.sky().iter() {
            let was = self.sky.entry((cy, cx)).or_insert(Solid::AIR);
            if was.version != c.version() {
                work.count(was.replace(Solid::of(c.cells(), c.version())));
            }
        }
        work
    }

    /// The chunk at (cx, cy); cx wraps. None: nothing solid there (unstored sky, or below the world).
    fn chunk(&self, cx: i64, cy: i64) -> Option<&Solid> {
        let cols = self.size.chunks_x as i64;
        let cx = cx.rem_euclid(cols);
        if cy < 0 {
            // (Nearly always an empty sky: no search then.)
            return (!self.sky.is_empty())
                .then(|| self.sky.get(&(cy, cx)))
                .flatten();
        }
        (cy < self.size.chunks_y as i64).then(|| &self.planet[(cy * cols + cx) as usize])
    }

    /// The highest solid row in rows `from..to` of a strip of chunk column `cx` (`bits` picks which strip of a chunk).
    fn highest(&self, cx: i64, from: i64, to: i64, bits: impl Fn(&Solid) -> u64) -> Option<i64> {
        (from.div_euclid(CHUNK_PX)..=(to - 1).div_euclid(CHUNK_PX)).find_map(|cy| {
            let top = cy * CHUNK_PX;
            let mut b = bits(self.chunk(cx, cy)?);
            if from > top {
                b &= u64::MAX << (from - top);
            }
            if to < top + CHUNK_PX {
                b &= !(u64::MAX << (to - top));
            }
            (b != 0).then(|| top + b.trailing_zeros() as i64)
        })
    }

    /// The first solid row of pixel column `x` (it wraps) from row `from` down to just above row `to`: where something
    /// falling straight down would land (drawn rain).
    pub fn first_solid(&self, x: i64, from: i64, to: i64) -> Option<i64> {
        let lx = x.rem_euclid(CHUNK_PX) as usize;
        self.highest(x.div_euclid(CHUNK_PX), from, to, |s| s.column[lx])
    }

    /// How much of the wind reaches (x, y): 0 = none (under a roof, or right behind a wall) to 1 = all of it. `blows`
    /// is which way the wind blows (its sign: + = right).
    pub fn open_share(&self, x: f64, y: f64, blows: f64, reach: ShelterReach) -> f64 {
        let (col, row) = (x.floor() as i64, y.floor() as i64);
        let from = row - reach.roof_px as i64;
        if from >= row {
            return 1.0; // nothing above may count
        }
        // The highest solid row above (x, y)'s row in pixel column `c`, and in group `g` of 8 columns. The chunks above are
        // looked up once per chunk column, not once per strip (slice 2: hundreds of pushed things ask every tick).
        let mut above = self.above(col.div_euclid(CHUNK_PX), from, row);
        if above
            .highest(|s| s.column[col.rem_euclid(CHUNK_PX) as usize])
            .is_some()
        {
            return 0.0;
        }
        if blows == 0.0 || reach.wall_px < 1.0 {
            return 1.0;
        }
        // Upwind is left when the wind blows right.
        let up: i64 = if blows > 0.0 { -1 } else { 1 };
        let mut share = 1.0f64;
        let mut block = |top: Option<i64>, distance: f64| {
            if let Some(top) = top {
                let reaches = ((row - top) as f64 * REACH_PER_PX).min(reach.wall_px);
                share = share.min(distance.max(0.0) / reaches);
            }
        };
        // The rest of our own group column by column, then whole groups; `distance` is from x to the near edge.
        let home = col.div_euclid(GROUP_PX);
        let mut c = col + up;
        while !above.empty() && c.div_euclid(GROUP_PX) == home {
            let top = above.highest(|s| s.column[c.rem_euclid(CHUNK_PX) as usize]);
            block(top, near_edge_distance(x, c, 1, up));
            c += up;
        }
        let per_chunk = CHUNK_PX / GROUP_PX;
        for k in 1..=(reach.wall_px / GROUP_PX as f64) as i64 + 1 {
            let g = home + up * k;
            if g.div_euclid(per_chunk) != above.cx {
                above = self.above(g.div_euclid(per_chunk), from, row);
            }
            if above.empty() {
                continue; // open sky over the whole chunk column
            }
            let top = above.highest(|s| s.group[g.rem_euclid(per_chunk) as usize]);
            block(top, near_edge_distance(x, g, GROUP_PX, up));
        }
        share.min(1.0)
    }

    /// The chunks of chunk column `cx` with anything solid in rows `from..to`, highest first.
    fn above(&self, cx: i64, from: i64, to: i64) -> Above<'_> {
        let mut out = Above {
            cx,
            chunks: [None; ABOVE],
        };
        let (first, last) = (from.div_euclid(CHUNK_PX), (to - 1).div_euclid(CHUNK_PX));
        let mut n = 0;
        // (A longer reach than the array holds looks at the nearest rows; the setting stops well before that.)
        for cy in first.max(last - ABOVE as i64 + 1)..=last {
            let top = cy * CHUNK_PX;
            let mut rows = u64::MAX;
            if from > top {
                rows &= u64::MAX << (from - top);
            }
            if to < top + CHUNK_PX {
                rows &= !(u64::MAX << (to - top));
            }
            if let Some(s) = self.chunk(cx, cy).filter(|s| s.any & rows != 0) {
                out.chunks[n] = Some((top, rows, s));
                n += 1;
            }
        }
        out
    }
}

impl ShelterWork {
    /// One more chunk read again, with this many columns changed.
    fn count(&mut self, columns: u32) {
        self.chunks += 1;
        self.columns += columns;
    }
}

impl Solid {
    /// A chunk nothing was ever written to.
    const AIR: Solid = Solid {
        version: 0,
        column: [0; CHUNK],
        group: [0; CHUNK / GROUP_PX as usize],
        any: 0,
    };

    /// Read a chunk's cells. WHY eight rows at a time into bytes, then the bytes into 64-bit columns: the compiler
    /// turns the inner loop into instructions that do 16 pixels at once, and awake sand and water make this run for
    /// every chunk they touch, every tick.
    fn of(cells: &[u8], version: u32) -> Solid {
        let mut out = Solid {
            version,
            ..Solid::AIR
        };
        let mut bytes = [[0u8; CHUNK]; 8];
        for (y, row) in cells.as_chunks::<CHUNK>().0.iter().enumerate() {
            let (bit, into) = (1u8 << (y % 8), &mut bytes[y / 8]);
            for (b, &cell) in into.iter_mut().zip(row) {
                *b |= bit * is_solid(cell) as u8;
            }
        }
        for x in 0..CHUNK {
            let column = u64::from_le_bytes(std::array::from_fn(|k| bytes[k][x]));
            out.column[x] = column;
            out.group[x / GROUP_PX as usize] |= column;
            out.any |= column;
        }
        out
    }

    /// Become `new`; returns how many columns are different.
    fn replace(&mut self, new: Solid) -> u32 {
        let changed = (self.column.iter().zip(&new.column)).filter(|(a, b)| a != b);
        let changed = changed.count() as u32;
        *self = new;
        changed
    }
}

/// Is this cell solid ([`Material::is_solid`], as two plain comparisons)?
fn is_solid(cell: u8) -> bool {
    let id = cell & ID_MASK;
    (id != Material::Air as u8) & (id != Material::Water as u8)
}

/// How far (px) `x` is from the near edge of strip number `n` of strips `wide` px wide, which lies on side `up`.
fn near_edge_distance(x: f64, n: i64, wide: i64, up: i64) -> f64 {
    if up < 0 {
        x - ((n + 1) * wide) as f64
    } else {
        (n * wide) as f64 - x
    }
}

#[cfg(test)]
mod tests;
