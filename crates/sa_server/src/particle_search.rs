//! # Where a new particle starts: the nearest free cell, without the slow search (fix run 16, issue E-0080)
//!
//! **What it's for.** Every new particle (a chip, a splash, a settling body's pixel that had nowhere to go) starts in
//! the nearest cell a particle can land in (`particles.rs` `Particles::add`): a breadth-first search outwards from
//! where it was made, through anything, up first, then left, right and down. That search is exact but slow when
//! the nearest free cell is far: in `bodies-soak` the stone-keel raft settles 3 px into its pool's stone wall, and
//! each of its 96 pixels there searched ~9,000 cells (66 px, to a cave under the pool) with a queue and a seen-set:
//! 30 ms in one tick (issue E-0080).
//!
//! **Same answer, less work.** Two tricks, each giving exactly the cell the old search gives:
//!
//! ```text
//!   1. the search order, made once: the old search passes through EVERYTHING, so on an open strip of rows the
//!      order it visits cells in is always the same list of offsets (0,0), (0,-1), (-1,0), (1,0), (0,1), (0,-2), …
//!      ──► walk that ready-made list and test each cell: no queue, no seen-set
//!   2. skip what can't be free: if the last particle's nearest free cell was d px away, nothing within
//!      d − (how far apart the two particles are) of this one is free (it would be nearer the last one too)
//!      ──► start the walk at that distance (a settling body's pixels sit side by side: one ring each, not 9,000)
//! ```
//!
//! WHY exact matters: particles land in the world, so a different start cell changes the pixels, every fingerprint
//! after it and every replay. The old search still runs whenever the ready-made list can't be used (rows near the
//! top or bottom of the world, where the old search's order bends round the edge; a free cell further than
//! [`ORDER_REACH`]), and with `Sim.shortcuts` off (the test-only switch every speed-up sits behind).

use std::sync::OnceLock;

/// How far (px, across + up/down) the ready-made order reaches: 160 px holds 51,521 offsets (~400 KB, made once).
/// Further than that the old search runs. Not a setting: it changes only speed, never where a particle starts.
pub(crate) const ORDER_REACH: i64 = 160;

/// The old search's visiting order on an open grid, as offsets from the start, and where each distance begins.
struct Order {
    offsets: Vec<(i32, i32)>,
    /// `first_at[d]` = the index of the first offset `d` px away; `first_at[ORDER_REACH + 1]` = the list's length.
    first_at: Vec<usize>,
}

/// The ready-made order (made on first use): the same breadth-first search the old code runs (neighbours up,
/// left, right, down, in that order) on a grid with no edges, recording each cell when it is first seen.
fn order() -> &'static Order {
    static ORDER: OnceLock<Order> = OnceLock::new();
    ORDER.get_or_init(|| {
        let r = ORDER_REACH;
        let side = (2 * r + 1) as usize;
        let index = |dx: i64, dy: i64| ((dy + r) as usize) * side + (dx + r) as usize;
        let mut seen = vec![false; side * side];
        seen[index(0, 0)] = true;
        let mut offsets = vec![(0i32, 0i32)];
        let mut head = 0;
        while head < offsets.len() {
            let (cx, cy) = (offsets[head].0 as i64, offsets[head].1 as i64);
            head += 1;
            for (nx, ny) in [(cx, cy - 1), (cx - 1, cy), (cx + 1, cy), (cx, cy + 1)] {
                if nx.abs() + ny.abs() > r || seen[index(nx, ny)] {
                    continue;
                }
                seen[index(nx, ny)] = true;
                offsets.push((nx as i32, ny as i32));
            }
        }
        let mut first_at = vec![offsets.len(); (r + 2) as usize];
        for (i, &(dx, dy)) in offsets.iter().enumerate().rev() {
            first_at[(dx.abs() + dy.abs()) as usize] = i;
        }
        Order { offsets, first_at }
    })
}

/// Can the ready-made order stand in for the old search from row `y`? Only if every row within [`ORDER_REACH`] of
/// it is inside the world (`holds_row`: the old search skips rows outside it, which bends its order) and the planet
/// is wide enough that the search can't meet itself round the back (`width_px`).
pub(crate) fn order_fits(holds_row: impl Fn(i64) -> bool, width_px: i64, y: i64) -> bool {
    2 * ORDER_REACH + 1 < width_px && holds_row(y - ORDER_REACH) && holds_row(y + ORDER_REACH)
}

/// The first cell in the old search's order from (x, y) for which `free` holds, looking only at cells at least
/// `from_dist` px away (the caller knows nothing nearer is free), and how far it is. None: nothing free within
/// [`ORDER_REACH`] (then the caller runs the old search). The caller checks [`order_fits`] first.
pub(crate) fn first_free(
    free: impl Fn(i64, i64) -> bool,
    (x, y): (i64, i64),
    from_dist: i64,
) -> Option<((i64, i64), i64)> {
    let o = order();
    let from = o.first_at[from_dist.clamp(0, ORDER_REACH + 1) as usize];
    o.offsets[from..].iter().find_map(|&(dx, dy)| {
        let (fx, fy) = (x + dx as i64, y + dy as i64);
        free(fx, fy).then_some(((fx, fy), (dx.abs() + dy.abs()) as i64))
    })
}

/// Trick 2's memory for one batch of new particles (the world doesn't change while a batch starts): the start
/// cells found so far and how far each was from its particle. Keeps the last [`NearestMemory::KEEP`].
#[derive(Default)]
pub(crate) struct NearestMemory {
    found: Vec<((i64, i64), i64)>,
}

impl NearestMemory {
    /// How many earlier answers to compare with (any number gives the right answer; more only skips more).
    const KEEP: usize = 32;

    /// The nearest distance a free cell can be from (x, y), given the earlier answers: if particle P's nearest free
    /// cell was d away and (x, y) is k from P, a free cell nearer than d − k to (x, y) would be nearer than d to P.
    /// WHY plain (not wrapped) differences: they are never shorter than the real ones, so the bound only gets weaker.
    pub(crate) fn nothing_nearer_than(&self, (x, y): (i64, i64)) -> i64 {
        (self.found.iter())
            .map(|&((px, py), d)| d - ((x - px).abs() + (y - py).abs()))
            .max()
            .unwrap_or(0)
            .max(0)
    }

    /// Remember that the nearest free cell from `start` was `dist` px away.
    pub(crate) fn note(&mut self, start: (i64, i64), dist: i64) {
        if self.found.len() == Self::KEEP {
            self.found.remove(0);
        }
        self.found.push((start, dist));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashSet, VecDeque};

    /// The old search (particles.rs `nearest_free` with `through_rock`), on a set of free cells and an open grid.
    fn old_search(free: &HashSet<(i64, i64)>, x: i64, y: i64) -> Option<(i64, i64)> {
        if free.contains(&(x, y)) {
            return Some((x, y));
        }
        let mut seen = HashSet::from([(x, y)]);
        let mut queue = VecDeque::from([(x, y)]);
        while let Some((cx, cy)) = queue.pop_front() {
            for n in [(cx, cy - 1), (cx - 1, cy), (cx + 1, cy), (cx, cy + 1)] {
                if (n.0 - x).abs() + (n.1 - y).abs() > ORDER_REACH || !seen.insert(n) {
                    continue;
                }
                if free.contains(&n) {
                    return Some(n);
                }
                queue.push_back(n);
            }
        }
        None
    }

    /// The ready-made order starts as the old search does and holds every cell within reach once, nearest first.
    #[test]
    fn the_order_is_the_old_searchs_order_nearest_first() {
        let o = order();
        assert_eq!(
            &o.offsets[..6],
            &[(0, 0), (0, -1), (-1, 0), (1, 0), (0, 1), (0, -2)]
        );
        let r = ORDER_REACH as usize;
        assert_eq!(o.offsets.len(), 2 * r * r + 2 * r + 1);
        let dist = |&(dx, dy): &(i32, i32)| dx.abs() + dy.abs();
        assert!(o.offsets.windows(2).all(|w| dist(&w[0]) <= dist(&w[1])));
        assert_eq!(dist(&o.offsets[o.first_at[7]]), 7);
        assert_eq!(dist(&o.offsets[o.first_at[7] - 1]), 6);
    }

    proptest::proptest! {
        /// Random free cells round a start, and random batches of starts: the ready-made order with the skip
        /// (trick 2) finds exactly the cell the old search finds, every time.
        #[test]
        fn the_fast_search_finds_exactly_the_old_searchs_cell(
            cells in proptest::collection::vec((-40i64..40, -40i64..40), 0..30),
            starts in proptest::collection::vec((-12i64..12, -12i64..12), 1..20),
        ) {
            let free: HashSet<(i64, i64)> = cells.into_iter().collect();
            let mut memory = NearestMemory::default();
            for s in starts {
                let old = old_search(&free, s.0, s.1);
                let fast = first_free(|x, y| free.contains(&(x, y)), s, memory.nothing_nearer_than(s));
                proptest::prop_assert_eq!(fast.map(|f| f.0), old);
                if let Some((_, d)) = fast {
                    memory.note(s, d);
                }
            }
        }
    }

    /// The speed-up's switch test (the project's rule for speed work): a batch of chips made deep inside the ground
    /// and under a pool, played 300 ticks with `Sim.shortcuts` on and off: every tick's fingerprint is the same, and
    /// nothing is made or lost. The chips start 30-100 px from any air, so the ready-made order is really used.
    #[test]
    fn particle_starts_are_the_same_with_the_shortcut_on_and_off() {
        use crate::particles::{Particle, Spawn};
        use sa_world::{LOOSE, Material};
        let run = |shortcuts: bool| {
            let mut w = crate::tests::flat_world(); // ground from row 200
            for x in 300..420 {
                for y in 150..200 {
                    w.set(x, y, Material::Water); // a pool on the ground, walled by stone
                }
                for y in 200..230 {
                    w.set(x, y, Material::Water);
                }
            }
            let mut s = crate::Server::new(w);
            s.sim.shortcuts = shortcuts;
            let stone = Material::Stone as u8 | LOOSE;
            let water = Material::Water as u8;
            let deep = (0..60).map(|i| {
                Particle::new(
                    stone,
                    200.5 + (i % 6) as f64,
                    260.5 + (i / 6) as f64,
                    0.0,
                    0.0,
                )
            });
            let pooled = (0..40).map(|i| {
                Particle::new(
                    water,
                    350.5 + (i % 8) as f64,
                    222.5 + (i / 8) as f64,
                    0.0,
                    0.0,
                )
            });
            s.pending_spawns.push(Spawn {
                kind: crate::BurstKind::Chip,
                particles: deep.chain(pooled).collect(),
            });
            let mut prints = Vec::new();
            s.tick(); // the chips join the flying particles (counted in the totals from here)
            prints.push(s.fingerprint());
            let totals = s.material_totals();
            for _ in 1..300 {
                s.tick();
                prints.push(s.fingerprint());
            }
            assert_eq!(
                s.material_totals()[1..],
                totals[1..],
                "nothing made or lost"
            );
            prints
        };
        assert_eq!(run(true), run(false));
    }
}
