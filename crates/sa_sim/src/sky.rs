//! # The sky in the sand simulation (Spike 1 bridge run 3, L1; plan G-0025)
//!
//! **What it's for.** Since the bridge the sky above the planet strip is stored world (`sa_world`'s `sky.rs`): sand
//! poured on a platform in orbit, water spilled off it, crumbs from digging up there. This file lets those chunks
//! join the simulation: they wake, step and sleep exactly like planet chunks, and sand in them falls at the gravity
//! of its row (slow high up), which the server works out ([`Sim::set_sky_gravity`]).
//!
//! **How a sky chunk is named.** Every per-chunk list in [`Sim`] is keyed by a `usize`. Planet chunk (cx, cy) keeps
//! its old key cy × chunks_x + cx (so nothing on the planet changes). A sky chunk's key is worked out from its
//! coordinates alone:
//!
//! ```text
//!   key = planet chunks + (−cy − 1) × chunks_x + cx        (cy = −1 is the row just above y = 0)
//!   planet: 0 … n − 1  │  sky row −1: n … n + chunks_x − 1  │  row −2: the next chunks_x keys  │ … up to the ceiling
//! ```
//!
//! WHY coordinates and not the world's slots: a save → load numbers the world's slots afresh, but these keys stay the
//! same, so the crumb pass (which goes in key order) and saves can't play differently after a load (the plan's order
//! rule). And the simulation never needs the world to name a chunk.
//!
//! **Sparse.** The sky's awake flags are a set and its "moved this step" bits a map that is emptied after every step,
//! so an untouched sky costs nothing, and a sky chunk costs its 512 bytes of bits only while it steps. Waking a sky
//! chunk that the world hasn't stored is allowed (a piece flying past wakes the chunks round it); the step drops it
//! without stepping it, since an unstored chunk is all air and nothing in it can move ([`Sim::awake_to_step`]).
//!
//! **Order:** a step goes bottom row first by coordinates, so sky rows come after planet row 0, going up.
//!
//! **Planet-only on purpose (the plan, L1):** M2's water bodies, levelling, waves, falling counters and currents stay
//! on the planet; water in the sky flows pixel by pixel. **The planet's hot path** (`motion.rs`: "moved?" bits, the
//! pixel → chunk lookup) asks "planet chunk?" first and then does exactly what it did before the sky, so Spike 0's
//! speed is kept (sandstorm within ±5%).

use crate::Sim;
use sa_world::{CHUNK_PX, SKY_ROWS, World};
use std::collections::{BTreeMap, BTreeSet};

/// The sky's part of the simulation's memory (see the file header).
#[derive(Clone, Debug, Default)]
pub(crate) struct SkyPart {
    /// Sky chunks awake for the next step, by key.
    pub(crate) awake: BTreeSet<usize>,
    /// "Already moved this step" bits of the sky chunks stepping now (64 rows of 64 bits), by key. Emptied after each
    /// step.
    pub(crate) moved: BTreeMap<usize, [u64; 64]>,
    /// Gravity in g per sky chunk row: index 0 = row −1, 1 = row −2, … Rows past the end (and an empty list) fall at
    /// the planet's gravity. Set by the server ([`Sim::set_sky_gravity`]).
    pub(crate) gravity_g: Vec<f64>,
    /// The server's fingerprint of the numbers `gravity_g` was worked out from, so it only works them out again when
    /// one changes ([`Sim::sky_gravity_key`]).
    pub(crate) gravity_key: u64,
}

/// What the sky's part of the simulation remembers between ticks, by chunk coordinates (cx, cy), for a save (the
/// `!sky` section): the planet's part stays in [`crate::SimState`], unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SkySimState {
    /// Sky chunks awake for the next step, in key order (bottom sky row first).
    pub awake: Vec<(i64, i64)>,
    /// Sky chunks holding crumbs, in key order.
    pub crumb_chunks: Vec<(i64, i64)>,
    /// Per player id (in order): the sky chunks where that player's box held powder up or water back.
    pub held_by_player: Vec<(u32, Vec<(i64, i64)>)>,
}

impl Sim {
    /// How many planet chunks there are: keys below this are planet chunks, keys from it on are sky chunks.
    pub(crate) fn planet_chunks(&self) -> usize {
        self.awake.len() // = chunks_x × chunks_y (one awake flag per planet chunk); a plain load on the hot path
    }

    /// The key of chunk (cx, cy) (cx wraps): a planet chunk's index, or a sky chunk's key (file header). None below the
    /// planet or above the sky's ceiling.
    pub(crate) fn chunk_key(&self, cx: i64, cy: i64) -> Option<usize> {
        let cx = cx.rem_euclid(self.chunks_x);
        if (0..self.chunks_y).contains(&cy) {
            return Some((cy * self.chunks_x + cx) as usize);
        }
        if (-SKY_ROWS..0).contains(&cy) {
            return Some(self.planet_chunks() + ((-cy - 1) * self.chunks_x + cx) as usize);
        }
        None
    }

    /// (cx, cy) of a chunk key (planet or sky).
    pub(crate) fn key_coords(&self, i: usize) -> (i64, i64) {
        let n = self.planet_chunks();
        if i < n {
            return (i as i64 % self.chunks_x, i as i64 / self.chunks_x);
        }
        let k = (i - n) as i64;
        (k % self.chunks_x, -1 - k / self.chunks_x)
    }

    /// Is chunk `i` awake?
    pub(crate) fn is_awake(&self, i: usize) -> bool {
        if i < self.planet_chunks() {
            self.awake[i]
        } else {
            self.sky.awake.contains(&i)
        }
    }

    /// Wake chunk `i` (`on`) or let it sleep.
    pub(crate) fn set_awake(&mut self, i: usize, on: bool) {
        if i < self.planet_chunks() {
            self.awake[i] = on;
        } else if on {
            self.sky.awake.insert(i);
        } else {
            self.sky.awake.remove(&i);
        }
    }

    /// Every awake chunk that steps this time can come from, planet first (by key), then the sky's (by key). Sky
    /// chunks the world hasn't stored are let sleep here, unstepped: they are all air, nothing in them can move.
    pub(crate) fn awake_to_step(&mut self, world: &World) -> Vec<usize> {
        let n = self.planet_chunks();
        let mut out: Vec<usize> = (0..n).filter(|&i| self.awake[i]).collect();
        if !self.sky.awake.is_empty() {
            let keys: Vec<usize> = self.sky.awake.iter().copied().collect();
            for i in keys {
                let (cx, cy) = self.key_coords(i);
                if world.sky().get(cx, cy).is_some() {
                    out.push(i);
                } else {
                    self.sky.awake.remove(&i);
                }
            }
        }
        out
    }

    /// Has the pixel at (lx, ly) of chunk `i` already moved this step?
    pub(crate) fn moved_at(&self, i: usize, lx: usize, ly: usize) -> bool {
        let row = if i < self.planet_chunks() {
            self.moved[i][ly]
        } else {
            self.sky.moved.get(&i).map_or(0, |bits| bits[ly])
        };
        row & (1 << lx) != 0
    }

    /// Remember that the pixel at (lx, ly) of chunk `i` moved this step.
    pub(crate) fn mark_moved_at(&mut self, i: usize, lx: usize, ly: usize) {
        if i < self.planet_chunks() {
            if self.moved[i] == [0; 64] {
                self.touched.push(i);
            }
            self.moved[i][ly] |= 1 << lx;
        } else {
            self.sky.moved.entry(i).or_insert([0; 64])[ly] |= 1 << lx;
        }
    }

    /// The gravity (g) sand and water in chunk `i` fall at: `planet_g` on the planet, the row's own number in the sky
    /// (see [`Sim::set_sky_gravity`]). The caller still applies [`crate::MIN_GRAVITY_G`].
    pub(crate) fn gravity_of(&self, i: usize, planet_g: f64) -> f64 {
        let n = self.planet_chunks();
        if i < n {
            return planet_g;
        }
        let row = (i - n) / self.chunks_x as usize;
        self.sky.gravity_g.get(row).copied().unwrap_or(planet_g)
    }

    /// Use these gravities (g) for the sky's chunk rows from now on: index 0 = row −1 (just above y = 0), 1 = row −2…
    /// Rows past the end fall at the planet's gravity; an empty list = the planet's gravity everywhere. `key` is the
    /// server's fingerprint of the numbers they came from ([`Sim::sky_gravity_key`]).
    pub fn set_sky_gravity(&mut self, key: u64, rows: Vec<f64>) {
        self.sky.gravity_key = key;
        self.sky.gravity_g = rows;
    }

    /// The fingerprint the sky's row gravities were last set with (0 = never set).
    pub fn sky_gravity_key(&self) -> u64 {
        self.sky.gravity_key
    }

    /// The gravity (g) sand falls at in sky chunk row `cy` (< 0), as the simulation will use it (before the 0.05 g
    /// floor): for tests, F3 and the harness.
    pub fn sky_row_gravity(&self, cy: i64, planet_g: f64) -> f64 {
        match self.chunk_key(0, cy) {
            Some(i) => self.gravity_of(i, planet_g),
            None => planet_g,
        }
    }

    /// How many sky chunks are awake for the next step (F3's "sky chunks awake"). May count a chunk the world hasn't
    /// stored, which the next step drops unstepped.
    pub fn sky_awake_count(&self) -> usize {
        self.sky.awake.len()
    }

    /// What the sky's part remembers between ticks (for a save's `!sky` section; see [`SkySimState`]).
    pub fn sky_state(&self) -> SkySimState {
        let n = self.planet_chunks();
        let sky = |set: &BTreeSet<usize>| -> Vec<(i64, i64)> {
            set.range(n..).map(|&i| self.key_coords(i)).collect()
        };
        SkySimState {
            awake: sky(&self.sky.awake),
            crumb_chunks: sky(&self.crumb_chunks),
            held_by_player: (self.held_by_player.iter())
                .map(|(&id, chunks)| (id, sky(chunks)))
                .filter(|(_, chunks)| !chunks.is_empty())
                .collect(),
        }
    }

    /// Put back what the sky's part remembered (from [`Sim::sky_state`]). Call it AFTER [`Sim::set_state`], which
    /// forgets the sky's part. Chunks outside the sky (a damaged save) are ignored.
    pub fn set_sky_state(&mut self, state: &SkySimState) {
        let key = |&(cx, cy): &(i64, i64)| (cy < 0).then(|| self.chunk_key(cx, cy)).flatten();
        let awake: Vec<usize> = state.awake.iter().filter_map(key).collect();
        let crumbs: Vec<usize> = state.crumb_chunks.iter().filter_map(key).collect();
        let held: Vec<(u32, Vec<usize>)> = (state.held_by_player.iter())
            .map(|(id, chunks)| (*id, chunks.iter().filter_map(key).collect()))
            .collect();
        self.sky.awake.extend(awake);
        self.crumb_chunks.extend(crumbs);
        for (id, chunks) in held.into_iter().filter(|(_, c)| !c.is_empty()) {
            self.held_by_player.entry(id).or_default().extend(chunks);
        }
    }

    /// Forget the sky's awake chunks, crumb chunks and held chunks (a load puts its own back).
    pub(crate) fn forget_sky_state(&mut self) {
        let n = self.planet_chunks();
        self.sky.awake.clear();
        self.crumb_chunks.retain(|&i| i < n);
        for chunks in self.held_by_player.values_mut() {
            chunks.retain(|&i| i < n);
        }
        self.held_by_player.retain(|_, chunks| !chunks.is_empty());
    }
}

/// The middle pixel row of sky chunk row `cy` (where the server measures that row's gravity).
pub fn sky_row_middle_y(cy: i64) -> f64 {
    (cy * CHUNK_PX + CHUNK_PX / 2) as f64
}

#[cfg(test)]
mod tests;
