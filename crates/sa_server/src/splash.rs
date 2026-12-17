//! # Splashes: a fast body hitting water throws some of it out (M4 slice 4, G-0015)
//!
//! **What it's for.** When a piece or a player enters water faster than `splash_speed`, part of the water its body
//! would push aside is thrown out as particles instead, in a fan away from the body's motion. The drops land back
//! as water (`particles.rs`), so not one pixel is made or lost. The rest is pushed aside as before (`crumble.rs`'s
//! `push_aside` for pieces, `water.rs`'s `displace` for players).
//!
//! ```text
//!   body moving faster than splash_speed, covering a water pixel it hadn't covered before
//!        │  dice roll < splash share (off 0 / low ¼ / medium ½ / high all)
//!        ▼
//!   the pixel leaves the grid as a particle:
//!        direction = straight back against the body's motion, turned 20°–70° to the side of the body the pixel is on
//!        speed     = splash_throw_share × the body's speed (× 0.6–1, so drops spread out)
//!
//!            body falling ↓                       drops fly ↖  ↗  (a crown)
//! ```
//!
//! This file only decides WHICH pixels fly and HOW; the callers move them.

use crate::particle_tuning::ParticleTuning;
use crate::particles::{Particle, dice};
use crate::player::{PLAYER_H, PLAYER_W};
use sa_world::{Behaviour, MaterialTable, World};

/// Salt for the splash dice (who flies, which way, how fast).
const SPLASH_SALT: u64 = 0x5b1a_5000;

/// The splash numbers for one body this tick: copied from the F5 Particles tab, plus a seed for the dice.
#[derive(Clone, Copy, Debug)]
pub struct SplashRule {
    /// Share of the pushed water that flies (0 = splashes off).
    pub share: f64,
    /// The body must move faster than this (px/s).
    pub speed: f64,
    /// Drops fly at this share of the body's speed.
    pub throw_share: f64,
    /// Seeds the dice (the tick, or anything else that changes between splashes).
    pub seed: u64,
}

impl SplashRule {
    /// The rule from the F5 Particles tab's numbers, seeded with `seed`.
    pub fn new(t: &ParticleTuning, seed: u64) -> SplashRule {
        SplashRule {
            share: t.splash.share(),
            speed: t.splash_speed,
            throw_share: t.splash_throw_share,
            seed,
        }
    }

    /// Is a body moving at `v` (px/s) fast enough to splash at all?
    pub fn fast(&self, v: (f64, f64)) -> bool {
        self.share > 0.0 && v.0.hypot(v.1) > self.speed
    }

    /// Does the water pixel `cell` at (x, y), which a body moving at `v` is pushing aside, fly? (Water only; the body
    /// fast enough; a dice roll under the share.)
    pub fn throws(&self, table: &MaterialTable, cell: u8, v: (f64, f64), x: i64, y: i64) -> bool {
        self.fast(v)
            && table.kind(cell) == Behaviour::Liquid
            && dice(self.seed, SPLASH_SALT, x, y, 0) < self.share
    }

    /// The speed a thrown drop at (x, y) flies at, for a body moving at `v` with its centre at `centre` (see the file
    /// header). `i` numbers the drops of one splash.
    pub fn velocity(
        &self,
        v: (f64, f64),
        centre: (f64, f64),
        (x, y): (i64, i64),
        i: usize,
    ) -> (f64, f64) {
        let speed = v.0.hypot(v.1);
        if speed <= 0.0 {
            return (0.0, 0.0);
        }
        let back = (-v.0 / speed, -v.1 / speed);
        // Which side of the body the drop is on, looking along `back`: the side vector is `back` turned a quarter
        // turn clockwise on screen, (−back.y, back.x).
        let (rx, ry) = (x as f64 + 0.5 - centre.0, y as f64 + 0.5 - centre.1);
        let across = rx * -back.1 + ry * back.0;
        let side = if across.abs() > 1e-9 {
            across.signum()
        } else if dice(self.seed, SPLASH_SALT ^ 3, x, y, i) < 0.5 {
            -1.0
        } else {
            1.0
        };
        let turn = side * (20.0 + 50.0 * dice(self.seed, SPLASH_SALT ^ 1, x, y, i)).to_radians();
        let (s, c) = turn.sin_cos();
        let dir = (back.0 * c - back.1 * s, back.0 * s + back.1 * c);
        let fly =
            speed * self.throw_share * (0.6 + 0.4 * dice(self.seed, SPLASH_SALT ^ 2, x, y, i));
        (dir.0 * fly, dir.1 * fly)
    }
}

/// A player's splash (slice 4; A-0017: players splash too): the water inside the player's box at `corner` (top-left
/// pixel), which `water.rs` is about to push aside, flies instead, by the `rule`'s share, when the player moves at
/// `v` faster than `splash_speed`. Each drop's old spot goes into `touched` (the server wakes the simulation and
/// sends the chunk). Returns the drops.
pub fn from_player_box(
    world: &mut World,
    table: &MaterialTable,
    rule: &SplashRule,
    corner: (i64, i64),
    v: (f64, f64),
    touched: &mut Vec<(i64, i64)>,
) -> Vec<Particle> {
    let mut out = Vec::new();
    if !rule.fast(v) {
        return out;
    }
    let (x0, y0) = corner;
    let centre = (
        x0 as f64 + PLAYER_W as f64 / 2.0,
        y0 as f64 + PLAYER_H as f64 / 2.0,
    );
    for y in y0..y0 + PLAYER_H {
        for x in x0..x0 + PLAYER_W {
            let cell = world.get_cell(x, y);
            if !rule.throws(table, cell, v, x, y) {
                continue;
            }
            world.set_cell(x, y, 0);
            touched.push((x, y));
            let (vx, vy) = rule.velocity(v, centre, (x, y), out.len());
            out.push(Particle::new(cell, x as f64 + 0.5, y as f64 + 0.5, vx, vy));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_net::SplashAmount;
    use sa_world::{Material, WorldSize};

    fn rule(amount: SplashAmount) -> SplashRule {
        let t = ParticleTuning {
            splash: amount,
            ..ParticleTuning::default()
        };
        SplashRule::new(&t, 42)
    }

    #[test]
    fn a_falling_body_throws_drops_up_and_out_to_its_own_side() {
        let r = rule(SplashAmount::Medium);
        let falling = (0.0, 500.0);
        let (lx, ly) = r.velocity(falling, (100.0, 100.0), (95, 105), 0);
        let (rx, ry) = r.velocity(falling, (100.0, 100.0), (104, 105), 1);
        assert!(ly < 0.0 && ry < 0.0, "up: {ly} {ry}");
        assert!(lx < 0.0 && rx > 0.0, "out to each side: {lx} {rx}");
        let speed = lx.hypot(ly);
        assert!(
            (0.6 * 0.6 * 500.0 - 1.0..=0.6 * 500.0 + 1.0).contains(&speed),
            "{speed}"
        );
    }

    #[test]
    fn only_fast_bodies_splash_only_water_flies_and_off_means_none() {
        let table = MaterialTable::builtin();
        let water = Material::Water as u8;
        let slow = (0.0, 200.0);
        let fast = (0.0, 600.0);
        let medium = rule(SplashAmount::Medium);
        assert!(!medium.fast(slow) && medium.fast(fast));
        let thrown = (0..200)
            .filter(|&x| medium.throws(&table, water, fast, x, 7))
            .count();
        assert!((70..130).contains(&thrown), "about half: {thrown}");
        assert!(
            !medium.throws(&table, Material::Sand as u8, fast, 3, 7),
            "sand is only pushed"
        );
        assert!((0..200).all(|x| !rule(SplashAmount::Off).throws(&table, water, fast, x, 7)));
        assert!((0..200).all(|x| rule(SplashAmount::High).throws(&table, water, fast, x, 7)));
    }

    #[test]
    fn a_player_box_full_of_water_throws_its_share_and_nothing_is_lost() {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 4,
                chunks_y: 4,
            },
            0,
            Material::Water,
        );
        let table = MaterialTable::builtin();
        let mut touched = Vec::new();
        let drops = from_player_box(
            &mut w,
            &table,
            &rule(SplashAmount::Low),
            (50, 50),
            (0.0, 450.0),
            &mut touched,
        );
        let box_px = (PLAYER_W * PLAYER_H) as usize;
        assert!(
            !drops.is_empty() && drops.len() < box_px / 2,
            "about a quarter: {}",
            drops.len()
        );
        assert_eq!(touched.len(), drops.len());
        let left = (50..50 + PLAYER_H)
            .flat_map(|y| (50..50 + PLAYER_W).map(move |x| (x, y)))
            .filter(|&(x, y)| w.get(x, y) == Material::Water)
            .count();
        assert_eq!(
            left + drops.len(),
            box_px,
            "every pixel is either still there or a drop"
        );
        let none = from_player_box(
            &mut w,
            &table,
            &rule(SplashAmount::High),
            (50, 50),
            (0.0, 100.0),
            &mut touched,
        );
        assert!(none.is_empty(), "too slow to splash");
    }
}
