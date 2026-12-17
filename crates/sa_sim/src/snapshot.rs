//! # The simulation's memory, for saves (M6, plan G-0018)
//!
//! What the falling sand and water remember between ticks, as plain lists, so a save can hold it and a loaded world
//! carries on exactly: sand that was falling keeps falling (its chunk is still awake), crumbs that were waiting to
//! pack or fade still do (and only the crumbs mining made may fade, M4 slices 3–4), and water resting against a
//! player still flows in when they step away.
//!
//! The per-step scratch (the "moved this step" bits) and the piece footprints are not here: the first is empty
//! between ticks, and the server rebuilds the second from its pieces.

use crate::Sim;
use std::collections::BTreeSet;

/// The simulation's memory between ticks (see the file header). Chunk indexes are `cy × chunks_x + cx`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SimState {
    /// Chunks awake for the next step, in order.
    pub awake: Vec<u32>,
    /// Chunks holding crumbs, in order.
    pub crumb_chunks: Vec<u32>,
    /// Per player id (in order): the chunks where that player's box held powder up or water back.
    pub held_by_player: Vec<(u32, Vec<u32>)>,
    /// The crumbs mining made, the only ones that may fade (M4 slices 3–4; world pixels, x wrapped).
    pub fades: Vec<(i64, i64)>,
}

impl Sim {
    /// What this simulation remembers between ticks, on the PLANET (the sky's part, Spike 1 bridge L1, is
    /// [`Sim::sky_state`], saved in its own section so this one stays exactly as before the sky).
    pub fn state(&self) -> SimState {
        let n = self.planet_chunks();
        let planet = |chunks: &BTreeSet<usize>| -> Vec<u32> {
            chunks.range(..n).map(|&i| i as u32).collect()
        };
        SimState {
            awake: (0..self.awake.len())
                .filter(|&i| self.awake[i])
                .map(|i| i as u32)
                .collect(),
            crumb_chunks: planet(&self.crumb_chunks),
            held_by_player: (self.held_by_player.iter())
                .map(|(&id, chunks)| (id, planet(chunks)))
                // WHY: a player holding up only sky sand isn't in the planet's list at all (as before the sky).
                .filter(|(_, chunks)| !chunks.is_empty())
                .collect(),
            fades: self.fades.pixels(),
        }
    }

    /// Put back what a simulation remembered (from [`Sim::state`] on a world the same size). Chunk indexes outside
    /// this world are ignored, so a damaged save can't crash the game. Forgets the sky's part: a load puts it back
    /// afterwards with [`Sim::set_sky_state`].
    pub fn set_state(&mut self, state: &SimState) {
        self.forget_sky_state();
        let n = self.awake.len();
        let inside = |i: &u32| (*i as usize) < n;
        self.awake.iter_mut().for_each(|a| *a = false);
        for &i in state.awake.iter().filter(|i| inside(i)) {
            self.awake[i as usize] = true;
        }
        self.crumb_chunks = state
            .crumb_chunks
            .iter()
            .filter(|i| inside(i))
            .map(|&i| i as usize)
            .collect();
        self.held_by_player = state
            .held_by_player
            .iter()
            .map(|(id, chunks)| {
                let set: BTreeSet<usize> = chunks
                    .iter()
                    .filter(|i| inside(i))
                    .map(|&i| i as usize)
                    .collect();
                (*id, set)
            })
            .collect();
        // Pixels below the world are ignored by the mask itself, and ones above the sky's ceiling here (Spike 1 bridge
        // K5: crumbs in the sky are kept now), so a damaged save can't crash the game or grow the mask without limit.
        self.fades.clear();
        let ceiling = -sa_world::SKY_ROWS * sa_world::CHUNK_PX;
        for &(x, y) in state.fades.iter().filter(|&&(_, y)| y >= ceiling) {
            self.fades.insert(x, y);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_world::floor_world;
    use crate::{Obstacle, SimTuning};
    use sa_world::{Material, MaterialTable};

    #[test]
    fn a_restored_simulation_carries_on_exactly_like_the_original() {
        // Sand falling, a player box holding some of it up: run 10 ticks, copy the state into a fresh simulation on
        // a copy of the world, then run both on. They must stay identical (falling sand keeps falling).
        let mut w = floor_world();
        for y in 100..140 {
            for x in 100..130 {
                w.set(x, y, Material::Sand);
            }
        }
        let table = MaterialTable::builtin();
        let t = SimTuning::default();
        let me = Obstacle {
            id: 0,
            x: 110,
            y: 200,
            w: 10,
            h: 22,
        };
        let mut a = Sim::new(w.size());
        a.wake_rect(100, 100, 130, 140);
        for tick in 1..=10 {
            a.step(&mut w, &table, &t, &[me], tick);
        }
        let mut w2 = w.clone();
        let mut b = Sim::new(w.size());
        b.set_state(&a.state());
        assert_eq!(b.state(), a.state());
        assert!(!a.state().awake.is_empty(), "still falling when copied");
        for tick in 11..=200 {
            a.step(&mut w, &table, &t, &[me], tick);
            b.step(&mut w2, &table, &t, &[me], tick);
        }
        assert_eq!(w.fingerprint(), w2.fingerprint());
        assert_eq!(a.state(), b.state());
    }

    /// Indexes outside the world are dropped. Spike 1 bridge K5: a fading crumb in the sky (y < 0, under the
    /// ceiling) is kept now, since the sky is world (it comes first: the mask lists top row first); one above the
    /// ceiling or below the floor is dropped.
    #[test]
    fn indexes_outside_the_world_are_ignored() {
        let w = floor_world();
        let mut s = Sim::new(w.size());
        s.set_state(&SimState {
            awake: vec![1, 99_999],
            crumb_chunks: vec![u32::MAX],
            held_by_player: vec![(3, vec![2, 70_000])],
            fades: vec![(5, 6), (7, -1), (7, 1 << 40), (7, -(1 << 40))],
        });
        assert_eq!(
            s.state(),
            SimState {
                awake: vec![1],
                crumb_chunks: vec![],
                held_by_player: vec![(3, vec![2])],
                fades: vec![(7, -1), (5, 6)],
            }
        );
    }
}
