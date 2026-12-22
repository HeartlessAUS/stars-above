//! # Nothing made or lost: the tool ledger and the every-tick check (Spike 1 M0, part A3; plan G-0020, P-0016)
//!
//! **What it's for.** Spike 1's rule P3 says no pixel is ever made or lost without the game knowing. Most of the game
//! only MOVES pixels (sand falling, water flowing, pieces breaking off and settling, particles flying), so every
//! material's total stays the same. A few things make or remove pixels on purpose: the player's tools (dig, place,
//! pour, vacuum) and crumbs fading away. Each of those writes what it did into a [`Ledger`] (per material: pixels
//! made +, removed −). Then, for every material and every tick:
//!
//! ```text
//!   totals now (world + pieces + flying particles)  −  ledger  −  exported  −  collected  ==  totals at the start
//! ```
//!
//! Background walls part B: mining crumbs pulled into a player's tally leave the world on purpose; they are written
//! into their own line, `collected` (`collect.rs`), and count in the totals while they fly in.
//!
//! Spike 1 M1 run 2: pieces that fly past the lost-above line leave as driftmail (`space/driftmail.rs`); their pixels
//! are written into their own ledger line, `exported`, so the check still adds up.
//!
//! Anything else that changes a total is a bug, and [`Server::conservation`] says which material and by how much.
//!
//! **Cheap enough for every tick.** The world keeps a running count of every material (`sa_world`, `World::
//! material_counts`), so the totals cost a walk over the pieces and particles, not a 16.8 MB scan of the planet.
//! [`Server::counts_match_full_scan`] does the slow scan to check those running counts (the harness every 120
//! ticks, and the F3 warning every 10 s).
//!
//! **When the start moves.** The start is taken at the first tick (scenarios build their structures and ships
//! before that). Loading a save builds a new server (`save.rs`), so counting starts again from the loaded world.
//!
//! Air (material 0) isn't counted: a piece breaking off turns world pixels into air while its own picture holds
//! them, so the air total changes all the time without anything being made or lost.

use crate::Server;
use sa_world::{ID_MASK, MATERIAL_IDS, Material};

/// Pixels made (+) and removed (−) on purpose, per material id (index = material id, flags ignored).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ledger(pub [i64; MATERIAL_IDS]);

impl Default for Ledger {
    fn default() -> Self {
        Ledger([0; MATERIAL_IDS])
    }
}

impl Ledger {
    /// A pixel byte `cell` was made (`n` = +1) or removed (`n` = −1).
    pub fn add(&mut self, cell: u8, n: i64) {
        self.0[(cell & ID_MASK) as usize] += n;
    }

    /// A pixel changed from byte `old` to byte `new` by a tool (counted only if the material changed).
    pub fn changed(&mut self, old: u8, new: u8) {
        if old & ID_MASK != new & ID_MASK {
            self.add(old, -1);
            self.add(new, 1);
        }
    }

    /// Add another ledger's entries to this one.
    pub fn merge(&mut self, other: &[i64; MATERIAL_IDS]) {
        for (a, b) in self.0.iter_mut().zip(other) {
            *a += b;
        }
    }

    /// Nothing recorded?
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|&n| n == 0)
    }
}

/// The server's memory for the check: the totals at the start and everything the tools did since.
#[derive(Clone, Debug, Default)]
pub(crate) struct Conservation {
    /// Every material's total (world + pieces + particles) when counting started. None until the first tick.
    start: Option<[u64; MATERIAL_IDS]>,
    /// What tools made and removed since then.
    pub ledger: Ledger,
    /// Spike 1 M1 run 2: pixels that left the world as driftmail (`space/driftmail.rs`), as removals (−). Its own
    /// line, so the check can say "exported", not "a tool removed".
    pub exported: Ledger,
    /// Background walls part B (G-0039): mining crumbs collected into players' tallies (`collect.rs`), as removals
    /// (−). Its own line, so the check can say "collected".
    pub collected: Ledger,
}

/// One material whose total doesn't add up: `expected` = start + ledger, `actual` = now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mismatch {
    pub material: Material,
    pub expected: i64,
    pub actual: i64,
}

/// The check's answer for one moment (F3 and the harness show it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConservationReport {
    /// Totals now, world + pieces + particles (index = material id).
    pub totals: Vec<u64>,
    /// What tools made (+) and removed (−) since the start.
    pub ledger: Vec<i64>,
    /// Spike 1 M1 run 2: what left the world as driftmail (−) since the start.
    pub exported: Vec<i64>,
    /// Every material (air aside) where `totals − ledger − exported − collected != start`. Empty = nothing made or lost.
    pub mismatches: Vec<Mismatch>,
    /// Background walls part B: what players collected (−) since the start (mining crumbs, `collect.rs`).
    pub collected: Vec<i64>,
}

impl Server {
    /// Start counting now if nothing has been counted yet (called at the start of every tick). A loaded save builds a
    /// new server (`save.rs`), so counting starts again from the loaded world.
    pub(crate) fn conservation_begin(&mut self) {
        if self.conservation.start.is_none() {
            self.conservation.start = Some(self.material_totals());
        }
    }

    /// Note what a tool or crumb fading made or removed this tick.
    pub(crate) fn note_ledger(&mut self, entries: &[i64; MATERIAL_IDS]) {
        self.conservation.ledger.merge(entries);
    }

    /// Run 4 (the flight log's water detector, `sa_client` `detectors.rs` #10): water now (world, particles, pieces
    /// and ships' room water) less what tools made and what left with driftmail, less the start: 0 while nothing has
    /// been made or lost. Cheap: the world keeps running counts.
    pub fn water_balance(&self) -> i64 {
        let w = Material::Water as usize;
        let totals = self.material_totals();
        let start = self.conservation.start.unwrap_or(totals);
        totals[w] as i64
            - self.conservation.ledger.0[w]
            - self.conservation.exported.0[w]
            - start[w] as i64
    }

    /// Does every material's total, less what the tools did, still equal the start? (See the file header.) Before
    /// the first tick everything trivially adds up.
    pub fn conservation(&self) -> ConservationReport {
        let totals = self.material_totals();
        let ledger = self.conservation.ledger.0;
        let exported = self.conservation.exported.0;
        let collected = self.conservation.collected.0; // part B: mining crumbs pulled into players' tallies
        let start = self.conservation.start.unwrap_or(totals);
        let mut mismatches: Vec<Mismatch> = (1..MATERIAL_IDS)
            .filter(|&i| {
                totals[i] as i64 - ledger[i] - exported[i] - collected[i] != start[i] as i64
            })
            .map(|i| Mismatch {
                material: Material::from_u8(i as u8),
                expected: start[i] as i64 + ledger[i] + exported[i] + collected[i],
                actual: totals[i] as i64,
            })
            .collect();
        // Background walls (G-0039): back walls are counted on their own (`background.rs`); a back-wall total that
        // doesn't add up is listed here too, so every check that reads this report catches it.
        mismatches.extend(
            self.back_mismatches()
                .into_iter()
                .map(|(m, e, a)| Mismatch {
                    material: m,
                    expected: e,
                    actual: a,
                }),
        );
        ConservationReport {
            totals: totals.to_vec(),
            ledger: ledger.to_vec(),
            exported: exported.to_vec(),
            mismatches,
            collected: collected.to_vec(),
        }
    }

    /// The slow check of the world's running counts: read every pixel and compare (16.8 MB on the Spike 0 planet,
    /// a few milliseconds). True if they agree.
    pub fn counts_match_full_scan(&self) -> bool {
        self.world().material_counts() == self.world().count_materials()
            && self.world().back_counts() == self.world().count_back() // background walls (G-0039)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ledger_counts_only_material_changes() {
        let mut l = Ledger::default();
        l.changed(Material::Water as u8, Material::Stone as u8);
        l.changed(Material::Sand as u8, Material::Sand as u8 | sa_world::FIXED); // flags only
        l.add(Material::Dirt as u8 | sa_world::LOOSE, -1);
        assert_eq!(l.0[Material::Water as usize], -1);
        assert_eq!(l.0[Material::Stone as usize], 1);
        assert_eq!(l.0[Material::Sand as usize], 0);
        assert_eq!(l.0[Material::Dirt as usize], -1);
        assert!(!l.is_empty() && Ledger::default().is_empty());
    }
}
