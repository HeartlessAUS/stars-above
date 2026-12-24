//! # A wide ship's splash, filled out (looks only; fix run 22)
//!
//! **What it's for.** A block dropped into a pool throws a good splash; a whole ship threw two small tufts. Its water is
//! thrown rightly, but it all leaves from a strip a few px wide beside each side of the hull, over several ticks, and the
//! air holds it back at once, so only a little is up at any moment. Throwing more would cost the server (and every
//! guest's link) for a picture. So this window adds drops of its own beside a wide hull while it goes under:
//!
//! ```text
//!            ·  ·    ·                 ·    ·  ·        these drops: higher near the hull, lower further out,
//!          · · ·· ·                     · ·· · ·        from a strip a quarter of the hull's width
//!     ≈≈≈≈≈≈≈≈≈≈≈≈≈▐███████████████████▌≈≈≈≈≈≈≈≈≈≈≈≈≈
//!                  ▐███ going down ████▌
//! ```
//!
//! How many: with the hull's width past [`BLOCK_WIDE_PX`] and with its speed, so **a single block's splash is exactly what
//! it was**. They fall at the planet's own pull, vanish where they meet water or ground, and are in no world, save or
//! message: the water that really moves is the server's (`sa_server` `meet.rs`).

use crate::session::{ClientPiece, Session};
use sa_world::noise::hash01;
use sa_world::{Material, World, shortest_dx};

#[cfg(test)]
#[path = "spray_tests.rs"]
mod spray_tests;

const SPRAY_SALT: u64 = 0x5B7A_5000_0000_0007;

/// A body no wider than this (px, as it lies in the water) gets no extra drops: a block, a crate, a small chunk.
pub const BLOCK_WIDE_PX: f64 = 24.0;
/// The slowest dive that throws any (px/s down), and the speed the numbers below are for.
const LEAST_SPEED: f64 = 120.0;
const FULL_SPEED: f64 = 400.0;
/// Drops a tick on each side for every px of width past [`BLOCK_WIDE_PX`], at [`FULL_SPEED`].
const PER_PX: f64 = 0.9;
/// Never more than this many a tick on one side, nor this many in the air in a window.
const MOST_A_TICK: f64 = 40.0;
const MOST: usize = 800;
/// They start in a strip this share of the hull's width, beside it.
const STRIP: f64 = 0.25;
/// A hull whose top is this far (px) under the surface has gone: no more drops.
const GONE_PX: f64 = 8.0;
/// The water must be at least this deep (px) where a drop starts: a ship landing on a wet floor throws none.
const DEEP_PX: i64 = 8;

/// One drop: where it is (world px), its speed (px/s, y down).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SprayDrop {
    pub x: f64,
    pub y: f64,
    vx: f64,
    vy: f64,
}

/// The extra drops in this window.
#[derive(Clone, Debug, Default)]
pub struct Spray {
    pub drops: Vec<SprayDrop>,
    /// How many were ever thrown: the next one's dice.
    made: i64,
}

/// A body going under: its middle, half the upright box round it, and its speed down (px/s).
struct Dive {
    middle: (f64, f64),
    half: (f64, f64),
    speed: f64,
}

impl Dive {
    /// `p`, if it is wide and goes down fast enough.
    fn of(p: &ClientPiece) -> Option<Dive> {
        let speed = (p.pose.y - p.prev.y) / sa_server::TICK_DT;
        let (sin, cos) = p.pose.angle.sin_cos();
        let (w, h) = (p.w as f64 / 2.0, p.h as f64 / 2.0);
        let half = (w * cos.abs() + h * sin.abs(), w * sin.abs() + h * cos.abs());
        (speed >= LEAST_SPEED && 2.0 * half.0 > BLOCK_WIDE_PX).then_some(Dive {
            middle: (p.pose.x, p.pose.y),
            half,
            speed,
        })
    }

    /// The water's surface (the air row on top of it) in column `x`, if the body is just going through it there.
    fn surface(&self, world: &World, x: f64) -> Option<i64> {
        let (top, bottom) = (self.middle.1 - self.half.1, self.middle.1 + self.half.1);
        let x = x.floor() as i64;
        // WHY only the top pixel and the one that deep: a churned surface has bubbles in between.
        let water = |y: i64| world.get(x, y) == Material::Water;
        ((top - GONE_PX) as i64..bottom as i64)
            .find(|&y| world.get(x, y) == Material::Air && water(y + 1) && water(y + DEEP_PX))
    }
}

impl Spray {
    /// One frame that `ticks` ticks have passed for: move the drops, and throw new ones beside every wide body going
    /// under. `amount` is the setting (0 = none).
    pub fn step(&mut self, s: &Session, ticks: u64, amount: f64) {
        let (dt, tuning) = (sa_server::TICK_DT, s.tuning());
        for _ in 0..ticks {
            self.drops.retain_mut(|d| {
                d.vy += tuning.gravity_px_at(d.y) * dt;
                (d.x, d.y) = (d.x + d.vx * dt, d.y + d.vy * dt);
                s.world.get(d.x.floor() as i64, d.y.floor() as i64) == Material::Air
            });
        }
        if ticks == 0 || amount <= 0.0 {
            return;
        }
        for dive in s.pieces.values().filter_map(Dive::of) {
            self.throw(&s.world, &dive, amount);
        }
    }

    /// This tick's new drops on both sides of `dive`.
    fn throw(&mut self, world: &World, dive: &Dive, amount: f64) {
        let wide = 2.0 * dive.half.0;
        let many = (wide - BLOCK_WIDE_PX) * PER_PX * (dive.speed / FULL_SPEED) * amount;
        let fast = dive.speed.min(1.5 * FULL_SPEED);
        for side in [-1.0, 1.0] {
            let edge = dive.middle.0 + side * (dive.half.0 + 1.0);
            for _ in 0..many.min(MOST_A_TICK * amount.max(1.0)).round() as usize {
                if self.drops.len() >= MOST {
                    return;
                }
                self.made += 1;
                let dice = |k: i64| hash01(SPRAY_SALT, self.made, k);
                let out = dice(0) * dice(1); // 0 at the hull, 1 at the strip's far edge; most are near the hull
                let x = edge + side * out * STRIP * wide;
                // Where that very column has a surface: not in the bank of a pool, nor in a wall.
                let Some(y) = dive.surface(world, x) else {
                    continue;
                };
                self.drops.push(SprayDrop {
                    x,
                    y: y as f64 + 0.5,
                    vx: side * fast * (0.08 + 0.42 * dice(2)),
                    vy: -fast * (0.3 + 0.6 * dice(3)) * (1.0 - 0.5 * out),
                });
            }
        }
    }

    /// How far apart (px) the drops are from side to side, the outermost tenth on either side left out.
    pub fn spread(xs: impl Iterator<Item = f64>, near: f64, width: f64) -> f64 {
        let mut xs: Vec<f64> = xs.map(|x| shortest_dx(near, x, width)).collect();
        xs.sort_by(f64::total_cmp);
        match xs.len() {
            0 => 0.0,
            n => xs[n - 1 - n / 10] - xs[n / 10],
        }
    }
}
