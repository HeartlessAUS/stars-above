//! # Room cargo's weight (plan G-0056 slice 2)
//!
//! **What it's for.** Hearty's option A: grains in a ship's rooms "weigh it down: a cabin full of dirt makes the boat
//! sit lower, and enough of it sinks the boat". Room water already does exactly that through the floating plan's
//! LOAD (a force pulling down at one point, `FloatPlan.load_kg` / `load_at`, `physics/float.rs`). Cargo joins that
//! same load, so the free-surface effect, sinking and the unsinkable hold-up all see it with no new physics:
//!
//! ```text
//!   floating_before_physics:  … room_water_loads (water's load) ──► cargo_loads (here):
//!     for each body holding cargo (cargo.weight on):
//!       its grains' mass (each = its material's density × MASS_PER_DENSITY ÷ 256 kg: dirt 0.023, sand 0.025)
//!       and their middle (worked out again only when a grain moved: the grid's version), turned into the world
//!       ──► combined with the water's load: one load_kg, load_at = the mass-weighted middle of both
//! ```
//!
//! WHY a load and not the Rapier body's mass: the same path as room water, which is proven (sinking, listing, the
//! hold-up), and mass and spin inertia by parts waits for ship parts (I-0157). With no cargo nothing here runs, so a
//! run with no cargo keeps every fingerprint.

use crate::Server;
use crate::physics::FloatPlan;
use sa_sim::cargo::CargoGrid;
use sa_world::MaterialTable;
use std::collections::BTreeMap;

/// One body's cargo weight, worked out when its grains last moved: the grid's version then, the mass (kg) and the
/// middle of the mass (picture px from the picture's middle, along its own axes).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct CargoLoad {
    version: u64,
    kg: f64,
    middle: (f64, f64),
}

/// The mass (kg) of a grain whose world cell byte is `cell`: its material's density on the same yardstick as a
/// piece's pixels and room water (`MASS_PER_DENSITY` kg per square metre of density 1, 256 pixels a square metre).
fn grain_kg(table: &MaterialTable, cell: u8) -> f64 {
    crate::crumble::MASS_PER_DENSITY as f64 / 256.0 * table.density(cell) as f64
}

/// Body `grid`'s cargo weight now (see [`CargoLoad`]).
fn load_of(grid: &CargoGrid, table: &MaterialTable) -> CargoLoad {
    let (w, h) = grid.size();
    let (mut kg, mut su, mut sv) = (0.0, 0.0, 0.0);
    for (i, &c) in grid.cells().iter().enumerate().filter(|(_, c)| **c != 0) {
        let (x, y) = (i as i64 % w, i as i64 / w);
        let m = grain_kg(table, c);
        let (u, v) = (
            x as f64 + 0.5 - w as f64 / 2.0,
            y as f64 + 0.5 - h as f64 / 2.0,
        );
        (kg, su, sv) = (kg + m, su + m * u, sv + m * v);
    }
    let middle = if kg > 0.0 {
        (su / kg, sv / kg)
    } else {
        (0.0, 0.0)
    };
    CargoLoad {
        version: grid.version(),
        kg,
        middle,
    }
}

/// Add `kg` pulling down at world point `at` to `plan`'s load: one load, at the mass-weighted middle of both.
fn add_load(plan: &mut FloatPlan, kg: f64, at: (f64, f64)) {
    let total = plan.load_kg + kg;
    if total <= 0.0 {
        return;
    }
    let share = kg / total;
    plan.load_at = (
        plan.load_at.0 + (at.0 - plan.load_at.0) * share,
        plan.load_at.1 + (at.1 - plan.load_at.1) * share,
    );
    plan.load_kg = total;
}

impl Server {
    /// Before physics, just after `room_water_loads`: each body's cargo weighs it down (see the file header). Makes a
    /// plan for a body that isn't touching water (as room water does), and wakes the body when its grains moved.
    pub(crate) fn cargo_loads(&mut self, plans: &mut BTreeMap<u32, FloatPlan>) {
        if !(self.tuning.cargo.weighs() && self.tuning.floating.rooms_on()) {
            return;
        }
        let ids: Vec<u32> = self.floating.cargo.grids.keys().copied().collect();
        for id in ids {
            let (Some(grid), Some(piece)) =
                (self.floating.cargo_grid(id), self.crumble.pieces().get(&id))
            else {
                continue;
            };
            let pose = piece.pose;
            let old = self.floating.cargo.loads.get(&id).copied();
            let load = match old {
                Some(l) if l.version == grid.version() => l,
                _ => load_of(grid, &self.materials),
            };
            let moved = old.is_none_or(|l| l.version != load.version);
            self.floating.cargo.loads.insert(id, load);
            if load.kg <= 0.0 {
                continue;
            }
            let (s, c) = pose.angle.sin_cos();
            let (u, v) = load.middle;
            let at = (pose.x + u * c - v * s, pose.y + u * s + v * c);
            let plan = plans.entry(id).or_insert(FloatPlan {
                centre: (pose.x, pose.y),
                ..FloatPlan::default()
            });
            add_load(plan, load.kg, at);
            plan.wake |= moved;
        }
        let grids = &self.floating.cargo.grids;
        self.floating
            .cargo
            .loads
            .retain(|id, _| grids.get(id).is_some_and(|g| g.count() > 0));
    }

    /// Body `id`'s cargo weight as last put on it, kg, without counting its grains again (`room_down.rs`, every tick).
    pub(crate) fn cargo_load_kg(&self, id: u32) -> f64 {
        let weighs = self.tuning.cargo.weighs() && self.tuning.floating.rooms_on();
        match self.floating.cargo.loads.get(&id) {
            Some(l) if weighs => l.kg,
            _ => 0.0,
        }
    }

    /// Body `id`'s cargo weight now, kg (0: none, or `cargo.weight` off). The harness and the flight log read it.
    pub fn cargo_kg(&self, id: u32) -> f64 {
        match self.floating.cargo_grid(id) {
            Some(g) if self.tuning.cargo.weighs() => load_of(g, &self.materials).kg,
            _ => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two loads combine at their mass-weighted middle: 1 kg at x 0 and 3 kg at x 8 pull 4 kg at x 6; adding to an
    /// empty plan (no room water) is the cargo's own load.
    #[test]
    fn cargo_and_room_water_make_one_load_at_their_weighted_middle() {
        let mut plan = FloatPlan {
            load_kg: 1.0,
            load_at: (0.0, 10.0),
            ..FloatPlan::default()
        };
        add_load(&mut plan, 3.0, (8.0, 10.0));
        assert!((plan.load_kg - 4.0).abs() < 1e-12);
        assert!((plan.load_at.0 - 6.0).abs() < 1e-12 && (plan.load_at.1 - 10.0).abs() < 1e-12);
        let mut empty = FloatPlan::default();
        add_load(&mut empty, 2.5, (3.0, -4.0));
        assert_eq!((empty.load_kg, empty.load_at), (2.5, (3.0, -4.0)));
    }

    /// A grain weighs its material's density ÷ 64 kg (dirt 1.5 → 0.0234, sand 1.6 → 0.025), and a grid's load sits at
    /// its grains' middle: two sand grains at picture (0, 0) and (2, 0) of a 4 × 2 picture are 0.05 kg at (-0.5, -0.5)
    /// from the middle.
    #[test]
    fn a_grids_load_is_its_grains_mass_at_their_middle() {
        let t = MaterialTable::builtin();
        let sand = sa_world::Material::Sand as u8;
        let kg = grain_kg(&t, sand);
        assert!((kg - t.density(sand) as f64 / 64.0).abs() < 1e-12, "{kg}");
        let mut g = CargoGrid::new(4, 2);
        assert!(g.put(0, 0, sand) && g.put(2, 0, sand));
        let l = load_of(&g, &t);
        assert!((l.kg - 2.0 * kg).abs() < 1e-12);
        assert!(
            (l.middle.0 + 0.5).abs() < 1e-12 && (l.middle.1 + 0.5).abs() < 1e-12,
            "{:?}",
            l.middle
        );
    }
}
