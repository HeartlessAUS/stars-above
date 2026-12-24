//! # The wind carries flying pixels (Spike 1 M4, slice 2)
//!
//! **What it's for.** Spray, chips and crumbs in the air drift downwind. There can be thousands of them, so they share
//! their looks at the wind: the air is cut into square cells, each cell looks once a tick, and every pixel in it uses that
//! answer. The more pixels are flying, the bigger the cells, so a storm of drops costs little more than a splash.
//!
//! ```text
//!   pixels flying     up to 100   up to 400   up to 1,500   more
//!   a cell            8 px        16 px       32 px         64 px     (a block is 8 px)
//! ```
//!
//! **One air drag for each pixel, never two.** Most flying pixels feel no air at all in calm weather; the wind pulls them
//! along its own direction toward its own speed, `wind.particles` a second (weaker winds more slowly, so calm and nearly
//! calm look alike). The spray a hull throws up already has an air drag of its own (`particles.spray_air_drag`, much
//! stronger): in wind that same drag pulls it toward the moving air instead of toward a standstill, and `wind.particles`
//! leaves it alone. Under water there is no wind.
//!
//! The answer of a cell is the wind at its middle, so it doesn't depend on which pixel asked first.

use crate::space::Air;
use sa_sim::wind::WindField;

/// Winds slower than this (px/s) pull flying pixels along more slowly, in proportion.
const FULL_PULL_PX_S: f64 = 100.0;

/// The most cells remembered at once (a power of two). Two cells that want the same place take turns, and look again.
const SLOTS: usize = 1024;

/// The moving air one flying pixel is in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DropAir {
    /// The wind × how thick the air is (px/s, y down).
    pub v: (f64, f64),
    /// How much of the way to it an ordinary flying pixel goes in one tick (0 to 1).
    pub pull: f64,
}

impl DropAir {
    /// An ordinary flying pixel's speed after one tick in this air: pulled along the wind's direction only.
    pub fn carry(&self, v: (f64, f64)) -> (f64, f64) {
        let speed = self.v.0.hypot(self.v.1);
        if speed <= 0.0 {
            return v;
        }
        let (dx, dy) = (self.v.0 / speed, self.v.1 / speed);
        let gain = (speed - (v.0 * dx + v.1 * dy)) * self.pull;
        (v.0 + gain * dx, v.1 + gain * dy)
    }
}

/// One cell's answer.
#[derive(Clone, Copy)]
struct Slot {
    cell: (i64, i64),
    air: Option<DropAir>,
}

/// This tick's wind for flying pixels (see the file header).
pub struct DropWind<'a> {
    field: WindField<'a>,
    air: Air,
    /// `wind.particles` × a tick.
    pull: f64,
    cell_px: i64,
    slots: Vec<Option<Slot>>,
    /// Looks at the wind so far.
    pub looks: u32,
}

impl<'a> DropWind<'a> {
    /// The wind for `flying` pixels, or None if none blows or `rate` (`wind.particles`) is 0.
    pub fn new(
        field: WindField<'a>,
        air: Option<Air>,
        rate: f64,
        flying: usize,
    ) -> Option<DropWind<'a>> {
        let air = air?;
        if rate <= 0.0 || flying == 0 || !field.blows() {
            return None;
        }
        let cell_px = match flying {
            0..=100 => 8,
            101..=400 => 16,
            401..=1_500 => 32,
            _ => 64,
        };
        Some(DropWind {
            field,
            air,
            pull: rate * crate::TICK_DT,
            cell_px,
            slots: vec![None; (flying * 2).next_power_of_two().min(SLOTS)],
            looks: 0,
        })
    }

    /// The moving air at world pixel (x, y); None where none blows.
    pub fn at(&mut self, x: f64, y: f64) -> Option<DropAir> {
        let px = self.cell_px;
        let cell = (
            (x.floor() as i64).div_euclid(px),
            (y.floor() as i64).div_euclid(px),
        );
        // Neighbours along both axes land in different places, so one splash rarely collides with itself.
        let place = (cell.0 + cell.1 * 31).rem_euclid(self.slots.len() as i64) as usize;
        if let Some(s) = self.slots[place]
            && s.cell == cell
        {
            return s.air;
        }
        self.looks += 1;
        let middle = |c: i64| (c * px) as f64 + px as f64 / 2.0;
        let (mx, my) = (middle(cell.0), middle(cell.1));
        let thick = self.air.density_at_y(my);
        let s = self.field.at(mx, my);
        let v = (s.vx * thick, s.vy * thick);
        let speed = v.0.hypot(v.1);
        let air = (speed > 0.0).then(|| DropAir {
            v,
            pull: (self.pull * (speed / FULL_PULL_PX_S).min(1.0)).min(1.0),
        });
        self.slots[place] = Some(Slot { cell, air });
        air
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pulled toward the wind's speed along its direction and never past it; the fall is its own.
    #[test]
    fn a_drop_is_carried_along_the_wind_only() {
        let air = DropAir {
            v: (-120.0, 0.0),
            pull: 2.0 / 60.0,
        };
        let mut v = (80.0, 200.0);
        for _ in 0..600 {
            let next = air.carry(v);
            assert!(next.0 < v.0 && next.0 >= -120.0);
            assert_eq!(next.1, 200.0);
            v = next;
        }
        assert!((v.0 + 120.0).abs() < 0.1, "{}", v.0);
        assert_eq!(DropAir::default().carry((3.0, 4.0)), (3.0, 4.0));
    }
}
