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
//!
//! **Spike 1 M2 (review GP-04): only near the surface.** With Spike 1's water a body sinking into a sea used to keep
//! "splashing" all the way down, and every drop that deep searched through the sea for air to start in (55–97 ms
//! ticks). Now only water within `water.splash_depth_px` (6) of the surface above it may fly
//! ([`SplashRule::near_surface`]); deeper water is pushed aside like any other. Spike 0's water keeps the old rule.
//!
//! **Gravity everywhere S2: splashes follow gravity** ([`SplashRule::at_gravity`], setting
//! `water.splashes_follow_gravity`, on). Before it, the 1-g numbers made splashes vanish on light worlds: on the Moon
//! a slab dropped 88 px hits the water at 159 px/s, under the 300 px/s splash speed, and threw nothing (fall lab:
//! 0 drops; now 177). On heavy worlds a body falls √g as far in a tick, so more of the water it newly covers is
//! already deeper than the 6 px window: at 4 g the same slab threw 192 drops (1 g: 350; now 334, with the window
//! × √g). (The audit's "0 at 2.5 g" was the `splash` script counting from too late: at 2.5 g the slab lands before
//! the dig ends; counted from the dig it threw 303, now 423.)

use crate::gravity_here::{GravityHere, LONE_DRIP, SPLASH_SPEED};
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
    /// Fix run 9 (E-0050): a lone drip (no water among its 8 neighbours) flies at most this fast (px/s; 0 = no limit).
    pub lone_top: f64,
    /// Seeds the dice (the tick, or anything else that changes between splashes).
    pub seed: u64,
    /// Spike 1 (review GP-04): only water within this many water pixels of the surface above it flies (None = any
    /// depth, Spike 0's rule). Set with [`SplashRule::with_depth`] from `water.splash_depth_px`.
    pub depth_px: Option<i64>,
}

/// How far up [`SplashRule::near_surface`] walks through water and the body's own pixels looking for the surface. A
/// body taller than this deep under water simply doesn't splash.
const SURFACE_LOOK_PX: i64 = 512;

impl SplashRule {
    /// The rule from the F5 Particles tab's numbers, seeded with `seed`.
    pub fn new(t: &ParticleTuning, seed: u64) -> SplashRule {
        SplashRule {
            share: t.splash.share(),
            speed: t.splash_speed,
            throw_share: t.splash_throw_share,
            lone_top: t.lone_drip_speed,
            seed,
            depth_px: None,
        }
    }

    /// The same rule, splashing only near the surface (`depth_px`; None = any depth). See [`SplashRule::near_surface`].
    pub fn with_depth(self, depth_px: Option<i64>) -> SplashRule {
        SplashRule { depth_px, ..self }
    }

    /// Gravity everywhere S2: the same rule on a planet whose gravity is `here`, while `on`
    /// (`water.splashes_follow_gravity`). The splash speed and the lone-drip cap × √g (a body dropped from the same
    /// height hits √g as fast, and a drip then flies as HIGH as on Earth), and the depth window × √g on heavy worlds
    /// (a body falls √g as far in a tick; never below the set window). Call it after [`SplashRule::with_depth`]. At
    /// 1 g, or with `on` false, the rule is exactly what it was (every factor is exactly 1.0).
    pub fn at_gravity(self, here: &GravityHere, on: bool) -> SplashRule {
        let depth = here.splash_depth_factor(on);
        SplashRule {
            speed: self.speed * here.scale_when(&SPLASH_SPEED, on),
            lone_top: self.lone_top * here.scale_when(&LONE_DRIP, on),
            depth_px: self.depth_px.map(|d| (d as f64 * depth).round() as i64),
            ..self
        }
    }

    /// Gravity everywhere S2: the same rule with its splash speed no higher than `cap` (px/s). WHY (players): a
    /// player's top falling speed (`max_fall`, 500 px/s) doesn't follow gravity (a feel choice in the law table), so
    /// on a heavy planet a dive can't hit the water faster than on Earth; a splash speed raised × √g (600 at 4 g) would
    /// then never be beaten. Players' splash speed stops at Earth's.
    pub fn speed_at_most(self, cap: f64) -> SplashRule {
        SplashRule {
            speed: self.speed.min(cap),
            ..self
        }
    }

    /// Spike 1, review GP-04: is the water pixel at (x, y) near enough to the surface to fly? Walks straight up,
    /// through water (counted) and the body's own pixels (`in_body`: a piece's footprint or a player's box, which are
    /// air in the grid but aren't the surface), to the first other cell: it must be air, with at most `depth_px`
    /// water pixels passed. WHY: a body sinking deep into a sea kept "splashing" all the way down, and each drop so
    /// deep had to search through rock for air (55–97 ms ticks in a 600 px sea). Deep water is pushed aside instead.
    pub fn near_surface(
        &self,
        world: &World,
        table: &MaterialTable,
        (x, y): (i64, i64),
        in_body: impl Fn(i64, i64) -> bool,
    ) -> bool {
        let Some(depth) = self.depth_px else {
            return true;
        };
        let mut water = 0;
        for k in 1..=SURFACE_LOOK_PX {
            let cell = world.get_cell(x, y - k);
            if table.kind(cell) == Behaviour::Liquid {
                water += 1;
                if water > depth {
                    return false;
                }
            } else if !(cell == 0 && in_body(x, y - k)) {
                return cell == 0;
            }
        }
        false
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
            let in_box = |bx: i64, by: i64| {
                (bx - x0).rem_euclid(world.size().width_px()) < PLAYER_W
                    && (y0..y0 + PLAYER_H).contains(&by)
            };
            if !rule.near_surface(world, table, (x, y), in_box) {
                continue; // deep under water: pushed aside, not thrown (GP-04)
            }
            world.set_cell(x, y, 0);
            touched.push((x, y));
            let (vx, vy) = rule.velocity(v, centre, (x, y), out.len());
            let (vx, vy) = rule.lone_drip_cap(world, table, (x, y), (vx, vy));
            out.push(Particle::new(cell, x as f64 + 0.5, y as f64 + 0.5, vx, vy));
        }
    }
    out
}

impl SplashRule {
    /// Fix run 9 (E-0050): a drop thrown from a lone water pixel (none of its 8 neighbours is water: a drip lying on
    /// the ground) flies at most `lone_top` px/s, same direction. Water from a pool keeps its full speed. WHY: a drip
    /// got the same kick as a body of water, so landing or jumping beside one flung it high into the air.
    fn lone_drip_cap(
        &self,
        world: &World,
        table: &MaterialTable,
        (x, y): (i64, i64),
        (vx, vy): (f64, f64),
    ) -> (f64, f64) {
        let speed = vx.hypot(vy);
        if self.lone_top <= 0.0 || speed <= self.lone_top {
            return (vx, vy);
        }
        let wet =
            |dx: i64, dy: i64| table.kind(world.get_cell(x + dx, y + dy)) == Behaviour::Liquid;
        let lone = !(-1..=1).any(|dy| (-1..=1).any(|dx| (dx, dy) != (0, 0) && wet(dx, dy)));
        if !lone {
            return (vx, vy);
        }
        let k = self.lone_top / speed;
        (vx * k, vy * k)
    }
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

    /// Fix run 9 (E-0050): a lone drip (no water beside it) flies at most `lone_drip_speed`, the same way; water with
    /// a neighbour keeps the full splash speed; 0 = no limit.
    #[test]
    fn a_lone_drip_flies_no_faster_than_its_cap() {
        let table = MaterialTable::builtin();
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 2,
                chunks_y: 2,
            },
            0,
            Material::Air,
        );
        w.set(10, 10, Material::Water); // lone
        w.set(20, 10, Material::Water); // with a neighbour
        w.set(21, 10, Material::Water);
        let r = rule(SplashAmount::Medium);
        let (vx, vy) = r.lone_drip_cap(&w, &table, (10, 10), (-300.0, -400.0));
        assert!((vx.hypot(vy) - 120.0).abs() < 1e-9, "capped to 120");
        assert!((vx / vy - 0.75).abs() < 1e-9, "same direction");
        assert_eq!(
            r.lone_drip_cap(&w, &table, (20, 10), (-300.0, -400.0)),
            (-300.0, -400.0)
        );
        let off = SplashRule { lone_top: 0.0, ..r };
        assert_eq!(
            off.lone_drip_cap(&w, &table, (10, 10), (-300.0, -400.0)),
            (-300.0, -400.0)
        );
    }

    /// Gravity everywhere S2 (`at_gravity`): at 1 g, and with the setting off at any gravity, the rule is exactly
    /// what it was. On the Moon the splash speed and lone-drip cap × 0.4 and the depth window stays 6; at 4 g the
    /// speeds × 2 and the window 12. `speed_at_most` (players) stops the speed at Earth's.
    #[test]
    fn splashes_follow_gravity_and_are_unchanged_at_one_g() {
        let base = rule(SplashAmount::Medium).with_depth(Some(6));
        let here = |g: f64| {
            crate::Tuning {
                planet_g: g,
                ..crate::Tuning::default()
            }
            .gravity_planet()
        };
        let same = |a: SplashRule, b: SplashRule| {
            (a.speed.to_bits(), a.lone_top.to_bits(), a.depth_px)
                == (b.speed.to_bits(), b.lone_top.to_bits(), b.depth_px)
        };
        assert!(same(base.at_gravity(&here(1.0), true), base));
        for g in [0.16, 0.38, 2.5, 4.0] {
            assert!(same(base.at_gravity(&here(g), false), base), "off at {g}");
        }
        let moon = base.at_gravity(&here(0.16), true);
        assert!((moon.speed - 120.0).abs() < 1e-9 && (moon.lone_top - 48.0).abs() < 1e-9);
        assert_eq!(moon.depth_px, Some(6));
        let crush = base.at_gravity(&here(4.0), true);
        assert!((crush.speed - 600.0).abs() < 1e-9 && crush.depth_px == Some(12));
        assert_eq!(crush.speed_at_most(300.0).speed, 300.0);
        assert_eq!(moon.speed_at_most(300.0).speed, moon.speed);
        assert_eq!(
            rule(SplashAmount::Medium)
                .at_gravity(&here(4.0), true)
                .depth_px,
            None
        );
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

    /// Review GP-04 (unit): only water within `depth_px` of the surface above it flies; the body's own pixels on the
    /// way up don't count as the surface or as water; no depth (Spike 0) = any depth.
    #[test]
    fn only_water_near_the_surface_may_fly() {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 2,
                chunks_y: 2,
            },
            0,
            Material::Air,
        );
        for y in 40..128 {
            for x in 0..128 {
                w.set(x, y, Material::Water);
            }
        }
        let table = MaterialTable::builtin();
        let r = rule(SplashAmount::Medium).with_depth(Some(6));
        let nobody = |_: i64, _: i64| false;
        assert!(
            r.near_surface(&w, &table, (10, 40), nobody),
            "the top pixel"
        );
        assert!(r.near_surface(&w, &table, (10, 46), nobody), "6 deep");
        assert!(!r.near_surface(&w, &table, (10, 47), nobody), "7 deep");
        assert!(!r.near_surface(&w, &table, (10, 100), nobody), "deep down");
        for y in 30..60 {
            w.set_cell(10, y, 0); // a body's footprint: air in the grid from 30 down to 59
        }
        let body = |x: i64, y: i64| x == 10 && (30..60).contains(&y);
        assert!(
            r.near_surface(&w, &table, (10, 62), body),
            "2 water px under the body"
        );
        assert!(
            !r.near_surface(&w, &table, (10, 70), body),
            "10 water px under the body"
        );
        assert!(rule(SplashAmount::Medium).near_surface(&w, &table, (10, 100), nobody));
    }

    /// Review GP-04, fail-first through the server: a stone slab (2 × 2 blocks) dropped into a 600 px sea. With
    /// Spike 0's rule (no depth limit, the bug) it keeps throwing drops all the way down, and each deep drop searches
    /// through the sea for air (the 55–97 ms ticks). With Spike 1's depth rule it splashes only as it goes in.
    /// Counts decide, never times: the times are printed for the report.
    #[test]
    fn a_slab_sinking_into_a_deep_sea_splashes_only_at_the_surface() {
        use crate::Server;
        use sa_net::{ClientMsg, DebugCmd, WaterCmd, WaterModel};
        let made = |model: WaterModel| {
            let size = WorldSize {
                chunks_x: 16,
                chunks_y: 16,
            };
            let mut w = World::new_filled(size, 0, Material::Air);
            for y in 300..1024 {
                for x in 0..1024 {
                    let m = if y >= 900 {
                        Material::Dirt
                    } else {
                        Material::Water
                    };
                    w.set(x, y, m);
                }
            }
            for by in 20..22 {
                for bx in 60..62 {
                    w.fill_block(bx, by, Material::Stone);
                }
            }
            let mut s = Server::new(w);
            s.handle(ClientMsg::Debug(DebugCmd::Water(WaterCmd::Model(model))));
            // Spike 1 M3 (C3): this test is about the WATER model's depth rule for a slab falling fast through the
            // sea; with water's buoyancy and drag (slice C) the stone sinks slowly (about 55 px/s), so it's pinned
            // off here to keep measuring that rule as written (slice C's own tests: `floating/float_tests.rs`).
            s.handle(ClientMsg::Debug(DebugCmd::Set {
                key: "floating.buoyancy".into(),
                value: sa_net::TuneValue::Bool(false),
            }));
            s.prepare_water();
            let (mut worst, started) = (0u128, std::time::Instant::now());
            for _ in 0..180 {
                let t0 = std::time::Instant::now();
                s.tick();
                worst = worst.max(t0.elapsed().as_micros());
            }
            let n = s.particle_stats().made[2];
            let avg = started.elapsed().as_micros() / 180;
            println!("GP-04 {model:?}: splash drops {n}, worst tick {worst} µs, average {avg} µs");
            n
        };
        let spike0 = made(WaterModel::Spike0);
        let spike1 = made(WaterModel::Spike1);
        assert!(spike1 > 0, "it still splashes going in");
        assert!(
            spike1 * 4 < spike0,
            "deep water isn't thrown: Spike 1 {spike1} drops, Spike 0 {spike0}"
        );
    }
}
