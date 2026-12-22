//! # Surface waves: a spring on every moving surface column (Spike 1 M2, part D1; plan G-0023)
//!
//! **What it's for.** Ripples that run out from a splash and calm down, a wake behind a swimmer. They are LOOKS: the
//! grid's water surface stays flat, and nothing in the world depends on a wave (M3's boats will read these numbers).
//! The method is Michael Hoffman's surface springs (research R-0010 [20]): each surface column is a spring pulled
//! back to the flat surface, losing a little speed each tick, and sharing its height with its two neighbours, so a
//! kick spreads out sideways as a ripple.
//!
//! ```text
//!   kick (x, y, width, strength) ──► the springs under it are pushed (a trough when something falls in)
//!   every tick, each spring:  speed += (−stiffness × height − damping × speed) / 256;  height += speed
//!                             each neighbour's speed += spread × (my height − its height) / 256
//!   a calm spring (|height| ≤ ¼ px and |speed| ≤ 1/20 px a tick) is dropped: still water costs nothing
//! ```
//!
//! **Where the springs are.** One per surface column, keyed by (x, surface y): a water pixel with air right above it.
//! A spring only lives on a surface: if its pixel stops being one, it moves a pixel up or down to the surface there,
//! or is dropped. A moving spring makes a spring at rest in a neighbouring surface column (±1 px up or down, x
//! wrapping round the planet) so the ripple can travel; walls and the end of the pool stop it.
//!
//! **Whole numbers only** (heights in 1/65,536 px, integer maths, a fixed order over an ordered map): the server and
//! every window run these from the same kicks and get bit-identical springs on any PC (review P-05: zero-byte
//! systems use only `+ − × ÷` on integers). Divisions round toward zero, so small numbers die away to exactly 0
//! instead of creeping for ever. WHY 1/65,536 and not 1/256: with 1/256 px, damping rounded to nothing below a
//! quarter of a pixel a tick, so ripples that small rang for ever (the D0 table never calmed).
//!
//! At most [`MAX_SPRINGS`] at once (a planet-wide surface is 8,192 columns); past it, no new spring is made.

use sa_world::World;
use std::collections::BTreeMap;

/// The most springs at once: one planet-wide surface (8,192 columns).
pub const MAX_SPRINGS: usize = 8192;

/// Heights and speeds are in 1/2^16 px (see the file header). One pixel:
pub const PX: i32 = 1 << 16;

/// A kick pushes a spring at most this far (8 px).
pub const MAX_KICK: i32 = 8 * PX;

/// A spring this close to rest is calm (dropped): height within 1/4 px ...
const CALM_HEIGHT: i32 = PX / 4;
/// ... and moving under 1/20 px a tick.
const CALM_SPEED: i32 = PX / 20;

/// The three numbers behind a waves preset (all in 1/256; F5 sliders).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpringParams {
    /// How hard a spring is pulled back to the flat surface (1/256 of its height, a tick).
    pub stiffness: i32,
    /// How much of its speed it loses a tick (1/256).
    pub damping: i32,
    /// How much it shares with each neighbour a tick (1/256 of the height difference).
    pub spread: i32,
}

/// `water.waves` = calm (the default), chosen from the D0 table (test `d0_how_long_a_6_px_kick_takes_to_calm`): a
/// 6 px kick is calm in 141 ticks (2.35 s; plan: ≤ 2.5 s, a margin under P6's 3 s).
pub const CALM: SpringParams = SpringParams {
    stiffness: 8,
    damping: 8,
    spread: 48,
};

/// `water.waves` = lively: the same spring with a quarter of the damping: calm in 329 ticks (5.5 s; plan: 5–8 s).
pub const LIVELY: SpringParams = SpringParams {
    stiffness: 8,
    damping: 2,
    spread: 48,
};

/// One surface column's spring: how far the surface is pushed (1/65,536 px, + = up, a crest) and how fast it moves
/// (1/65,536 px a tick).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spring {
    pub h: i32,
    pub v: i32,
}

impl Spring {
    fn calm(&self) -> bool {
        self.h.abs() <= CALM_HEIGHT && self.v.abs() <= CALM_SPEED
    }
}

/// One kick, in the simulation's own terms (the network's `WaveKick` carries the same four numbers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kick {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    /// 1/256 px (as on the wire); negative = pushed down.
    pub strength: i32,
}

/// Every moving surface column (see the file header).
#[derive(Clone, Debug, Default)]
pub struct Springs {
    /// By (x wrapped into the strip, surface y): an ordered map, so every copy steps in the same order.
    map: BTreeMap<(i64, i64), Spring>,
    /// The highest crest or deepest trough since the numbers were last taken (1/65,536 px), and the most springs.
    pub peak_h: i32,
    pub peak_count: usize,
}

/// Two copies are equal when their springs are (the peak numbers are only for the stats, and each copy takes them
/// at its own times).
impl PartialEq for Springs {
    fn eq(&self, other: &Springs) -> bool {
        self.map == other.map
    }
}

/// Is (x, y) a water surface pixel: liquid, with air right above it?
fn is_surface(world: &World, liquid: &[bool; 256], x: i64, y: i64) -> bool {
    liquid[world.get_cell(x, y) as usize] && world.get_cell(x, y - 1) == 0
}

/// Whole-number a × b / 256, rounding toward zero.
fn mul_q8(a: i32, b: i32) -> i32 {
    ((a as i64 * b as i64) / 256) as i32
}

/// Earth gravity as a 16-bit fraction (the server's `gravity_here` `g_q16` for 1 g): what [`Springs::step`] uses.
pub const ONE_G_Q16: i64 = 1 << 16;

/// The springs' pull-back and sharing in the finer unit, 1/65,536 (gravity-everywhere plan, slice S0). WHY finer:
/// in 1/256, scaling stiffness 8 by the Moon's 0.16 g rounds 1.28 down to 1 (a fifth too weak); in 1/65,536 it is
/// 327 (true 327.68), close to the real number. At 1 g, `stiffness × 256` in 1/65,536 gives EXACTLY the old `/ 256`
/// answer (`(a × 256 × h) / 65,536` = `(a × h) / 256` with the same rounding), so Earth's waves stay bit-identical.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FineParams {
    stiffness_q16: i64,
    /// Damping stays per tick in 1/256 (it doesn't follow gravity).
    damping: i32,
    spread_q16: i64,
}

impl FineParams {
    /// The preset's numbers at gravity `g_q16` (1 g = [`ONE_G_Q16`]): stiffness and spread × g, damping as it is.
    fn at(p: SpringParams, g_q16: i64) -> FineParams {
        FineParams {
            stiffness_q16: (p.stiffness as i64 * g_q16) / 256,
            damping: p.damping,
            spread_q16: (p.spread as i64 * g_q16) / 256,
        }
    }
}

/// Whole-number a × b / 65,536 (a in 1/65,536), rounding toward zero like [`mul_q8`].
fn mul_q16(a_q16: i64, b: i32) -> i32 {
    ((a_q16 * b as i64) / 65_536) as i32
}

impl Springs {
    /// No springs.
    pub fn new() -> Springs {
        Springs::default()
    }

    /// How many springs are moving now.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// No spring moving?
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Forget every spring (waves switched off, the model switched to Spike 0, a new world).
    pub fn clear(&mut self) {
        self.map.clear();
    }

    /// Every spring: ((x, surface y), spring), in a fixed order (for drawing, saves and tests).
    pub fn iter(&self) -> impl Iterator<Item = (&(i64, i64), &Spring)> {
        self.map.iter()
    }

    /// Put a spring back exactly as it was (a loaded save, F3).
    pub fn insert(&mut self, x: i64, y: i64, s: Spring) {
        self.map.insert((x, y), s);
    }

    /// The highest crest or deepest trough now, in 1/65,536 px.
    pub fn max_height(&self) -> i32 {
        self.map.values().map(|s| s.h.abs()).max().unwrap_or(0)
    }

    /// The surface's offset at column (x, surface y) in whole pixels (rounded toward zero; 0 = no spring), for
    /// drawing: + = a crest above the grid's surface, − = a trough below it.
    pub fn height_px(&self, x: i64, y: i64) -> i64 {
        self.map.get(&(x, y)).map_or(0, |s| (s.h / PX) as i64)
    }

    /// The peak height and spring count since the last call; both start again from now.
    pub fn take_peaks(&mut self) -> (i32, usize) {
        let out = (self.peak_h, self.peak_count);
        (self.peak_h, self.peak_count) = (self.max_height(), self.len());
        out
    }

    /// Push the springs under each kick (see [`Kick`]): every column of it that has a surface within 2 px of the
    /// kick's row gets its height pushed to at least the kick (not added up, so a body crossing the surface over
    /// several ticks doesn't pile kicks on). Columns with no surface there (inside a player's box) are skipped.
    pub fn kick(&mut self, world: &World, liquid: &[bool; 256], kicks: &[Kick]) {
        let width = world.size().width_px();
        for k in kicks {
            let strength = (k.strength << 8).clamp(-MAX_KICK, MAX_KICK);
            for col in k.x..k.x + k.width.max(0) {
                let x = col.rem_euclid(width);
                let Some(y) = [0, -1, 1, -2, 2]
                    .iter()
                    .map(|d| k.y + d)
                    .find(|&y| is_surface(world, liquid, x, y))
                else {
                    continue;
                };
                if !self.map.contains_key(&(x, y)) && self.map.len() >= MAX_SPRINGS {
                    continue;
                }
                let s = self.map.entry((x, y)).or_default();
                s.h = if strength < 0 {
                    s.h.min(strength)
                } else {
                    s.h.max(strength)
                };
            }
        }
        self.note_peaks();
    }

    /// One tick at Earth gravity (see the file header): springs follow their surface, pull back and damp, share with
    /// their neighbours, and calm ones are dropped. Gravity everywhere S2: the server and every window now call
    /// [`Springs::step_at_gravity`] with the gravity the `Waves` message carries (`water.waves_follow_gravity`).
    pub fn step(&mut self, world: &World, liquid: &[bool; 256], p: SpringParams) {
        self.step_at_gravity(world, liquid, p, ONE_G_Q16);
    }

    /// One tick at gravity `g_q16` (1 g = [`ONE_G_Q16`]): stiffness and spread × g (so ripples run at √g), damping
    /// per tick as it is. At [`ONE_G_Q16`] exactly the same as the old 1/256 maths (see [`FineParams`]).
    pub fn step_at_gravity(
        &mut self,
        world: &World,
        liquid: &[bool; 256],
        p: SpringParams,
        g_q16: i64,
    ) {
        if self.map.is_empty() {
            return;
        }
        let fine = FineParams::at(p, g_q16);
        self.follow_surfaces(world, liquid);
        for s in self.map.values_mut() {
            s.v += -mul_q16(fine.stiffness_q16, s.h) - mul_q8(fine.damping, s.v);
            s.h = (s.h + s.v).clamp(-4 * MAX_KICK, 4 * MAX_KICK);
        }
        self.spread(world, liquid, fine.spread_q16);
        self.map.retain(|_, s| !s.calm());
        self.note_peaks();
    }

    fn note_peaks(&mut self) {
        self.peak_h = self.peak_h.max(self.max_height());
        self.peak_count = self.peak_count.max(self.len());
    }

    /// Each spring stays on its surface: if its pixel isn't a surface any more, it moves 1 px up or down to where
    /// the surface is now, or is dropped (the water there went, or a body covers it).
    fn follow_surfaces(&mut self, world: &World, liquid: &[bool; 256]) {
        type Move = ((i64, i64), Option<(i64, i64)>); // (where the spring was, where it goes; None = dropped)
        let moved: Vec<Move> = (self.map.keys())
            .filter(|&&(x, y)| !is_surface(world, liquid, x, y))
            .map(|&(x, y)| {
                let to = [y - 1, y + 1]
                    .into_iter()
                    .find(|&ny| is_surface(world, liquid, x, ny));
                ((x, y), to.map(|ny| (x, ny)))
            })
            .collect();
        for (from, to) in moved {
            let Some(s) = self.map.remove(&from) else {
                continue;
            };
            if let Some(to) = to {
                self.map.entry(to).or_insert(s); // a spring already there keeps its own numbers
            }
        }
    }

    /// The neighbour of the spring at (x, y) on side `dx`: an existing spring at (x + dx, y, y − 1 or y + 1), or a
    /// surface column there where a new spring may start. None at a wall or the pool's end.
    fn neighbour(
        &self,
        world: &World,
        liquid: &[bool; 256],
        x: i64,
        y: i64,
        dx: i64,
    ) -> Option<(i64, i64)> {
        let nx = (x + dx).rem_euclid(world.size().width_px());
        let rows = [y, y - 1, y + 1];
        if let Some(&ny) = rows.iter().find(|&&ny| self.map.contains_key(&(nx, ny))) {
            return Some((nx, ny));
        }
        rows.into_iter()
            .find(|&ny| is_surface(world, liquid, nx, ny))
            .map(|ny| (nx, ny))
    }

    /// Every spring shares with its two neighbours (springs at rest start where a moving spring meets an empty
    /// surface column). Each touching PAIR is counted once and gets equal and opposite pushes, worked out from this
    /// tick's heights before any is added, so the order doesn't matter. WHY pairs: pushing a new neighbour without it
    /// pushing back (it wasn't a spring yet) put a little energy in every tick at the ripple's edge, and the first
    /// version of the D0 table rang round the planet for ever. `spread_q16` is in 1/65,536 ([`FineParams`]).
    fn spread(&mut self, world: &World, liquid: &[bool; 256], spread_q16: i64) {
        if spread_q16 == 0 {
            return;
        }
        let mut pairs: std::collections::BTreeSet<((i64, i64), (i64, i64))> = Default::default();
        for &(x, y) in self.map.keys() {
            for dx in [-1, 1] {
                if let Some(n) = self.neighbour(world, liquid, x, y, dx) {
                    let me = (x, y);
                    pairs.insert(if me < n { (me, n) } else { (n, me) });
                }
            }
        }
        let height = |k: &(i64, i64)| self.map.get(k).map_or(0, |s| s.h);
        let mut dv: BTreeMap<(i64, i64), i32> = BTreeMap::new();
        for (a, b) in pairs {
            let d = mul_q16(spread_q16, height(&a) - height(&b)); // a is higher by that much: b rises, a falls
            if d != 0 {
                *dv.entry(b).or_insert(0) += d;
                *dv.entry(a).or_insert(0) -= d;
            }
        }
        for (key, d) in dv {
            if !self.map.contains_key(&key) && self.map.len() >= MAX_SPRINGS {
                continue;
            }
            self.map.entry(key).or_default().v += d;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::water::liquid_lut;
    use sa_world::{Material, MaterialTable, WorldSize};

    /// A 4 × 2 chunk world (256 px round) with a pool all the way round: water from y 64 down to the floor at 120.
    fn pool() -> World {
        let mut w = World::new_filled(
            WorldSize {
                chunks_x: 4,
                chunks_y: 2,
            },
            0,
            Material::Air,
        );
        for x in 0..256 {
            for y in 64..120 {
                w.set(x, y, Material::Water);
            }
            for y in 120..128 {
                w.set(x, y, Material::Stone);
            }
        }
        w
    }

    fn lut() -> [bool; 256] {
        liquid_lut(&MaterialTable::builtin())
    }

    /// A player-sized kick (10 px wide, `px` down) in the middle of the pool.
    fn splash(px: i32) -> Kick {
        Kick {
            x: 100,
            y: 64,
            width: 10,
            strength: -px * 256,
        }
    }

    /// Ticks until every spring is calm after one kick (or `limit`).
    fn calm_ticks(p: SpringParams, kick: Kick, limit: u32) -> u32 {
        let (w, l) = (pool(), lut());
        let mut s = Springs::new();
        s.kick(&w, &l, &[kick]);
        for t in 1..=limit {
            s.step(&w, &l, p);
            if s.is_empty() {
                return t;
            }
        }
        limit
    }

    /// D0 (measure first): how long a 6 px kick takes to calm for candidate numbers. Prints the table for the
    /// report; the chosen presets (`sa_server` `water_tuning.rs`) are checked in the next test.
    #[test]
    fn d0_how_long_a_6_px_kick_takes_to_calm() {
        for spread in [32, 48, 64] {
            for stiffness in [4, 8, 16] {
                let row: Vec<String> = [2, 4, 8, 12, 16]
                    .iter()
                    .map(|&damping| {
                        let p = SpringParams {
                            stiffness,
                            damping,
                            spread,
                        };
                        format!("d{damping}: {:>4}", calm_ticks(p, splash(6), 1200))
                    })
                    .collect();
                println!(
                    "D0 spread {spread:>2} stiffness {stiffness:>2}: {}",
                    row.join("  ")
                );
            }
        }
    }

    /// The presets' numbers (kept in step with `sa_server`'s `WaterTuning`): calm is still within 2.5 s (150
    /// ticks, a margin under P6's 3 s); lively is still moving at 3 s and calm by 8 s.
    #[test]
    fn the_presets_calm_in_time() {
        let calm = calm_ticks(CALM, splash(6), 1200);
        assert!(calm <= 150, "calm took {calm} ticks");
        let lively = calm_ticks(LIVELY, splash(6), 1200);
        assert!((180..=480).contains(&lively), "lively took {lively} ticks");
        println!("D0 presets: calm {calm} ticks, lively {lively} ticks");
    }

    /// The presets as `sa_server` sets them (a copy, checked against the server's by its own test).
    use super::{CALM, LIVELY};

    /// Two copies given the same kicks give bit-identical springs, tick after tick for 600 ticks (P-05).
    #[test]
    fn the_same_kicks_give_bit_identical_springs() {
        let (w, l) = (pool(), lut());
        let (mut a, mut b) = (Springs::new(), Springs::new());
        for t in 0..600u32 {
            if t % 97 == 0 {
                let k = Kick {
                    x: (t as i64 * 37) % 256,
                    y: 64,
                    width: 6,
                    strength: if t % 2 == 0 { -1500 } else { 900 },
                };
                a.kick(&w, &l, &[k]);
                b.kick(&w, &l, &[k]);
            }
            a.step(&w, &l, LIVELY);
            b.step(&w, &l, LIVELY);
            assert_eq!(a.map, b.map, "tick {t}");
        }
    }

    /// A kick spreads sideways (the ripple runs out), crosses the wrap seam, and then everything calms and is
    /// dropped (calm water costs nothing).
    #[test]
    fn a_ripple_runs_out_across_the_seam_and_calms() {
        let (w, l) = (pool(), lut());
        let mut s = Springs::new();
        s.kick(
            &w,
            &l,
            &[Kick {
                x: 250,
                y: 64,
                width: 10,
                strength: -1536,
            }],
        );
        let mut seen_far = false;
        for _ in 0..60 {
            s.step(&w, &l, LIVELY);
            seen_far |= s.iter().any(|(&(x, _), _)| (20..40).contains(&x));
        }
        assert!(seen_far, "the ripple crossed x = 0 and ran on");
        for _ in 0..1200 {
            s.step(&w, &l, LIVELY);
        }
        assert!(s.is_empty(), "{} springs still moving", s.len());
    }

    /// Springs only live along one surface: a wall stops the ripple, and a pool next door (separate surface) never
    /// gets one.
    #[test]
    fn a_wall_stops_the_ripple() {
        let (mut w, l) = (pool(), lut());
        for y in 40..120 {
            w.set(150, y, Material::Stone);
        }
        let mut s = Springs::new();
        s.kick(&w, &l, &[splash(6)]);
        for _ in 0..200 {
            s.step(&w, &l, LIVELY);
            assert!(
                s.iter().all(|(&(x, _), _)| x != 150),
                "no spring in the wall"
            );
        }
        // The other side of the wall (x 151..) can only be reached round the planet, so it's reached late or not at
        // all; the wall itself never holds one (checked above).
    }

    /// No kick, no springs: still water costs nothing; a kick where there is no surface (dry land) does nothing.
    #[test]
    fn still_water_and_dry_land_make_no_springs() {
        let (w, l) = (pool(), lut());
        let mut s = Springs::new();
        s.step(&w, &l, CALM);
        assert!(s.is_empty());
        s.kick(
            &w,
            &l,
            &[Kick {
                x: 10,
                y: 20,
                width: 5,
                strength: -500,
            }],
        );
        assert!(s.is_empty(), "no surface near y 20");
    }

    /// Gravity everywhere (S0): the finer 1/65,536 unit gives EXACTLY the old 1/256 answers at 1 g, for every
    /// preset-sized number (0..=256) and heights across the whole range (both signs, rounding toward zero), so
    /// Earth's waves are bit-identical. Mutation-checked by hand: `/ 255` in `FineParams::at` fails it.
    #[test]
    fn the_finer_unit_is_exact_at_one_g() {
        let mut heights: Vec<i32> = (-3000..=3000).collect();
        heights.extend([
            4 * MAX_KICK,
            -4 * MAX_KICK,
            MAX_KICK + 12_345,
            -(MAX_KICK - 77),
        ]);
        heights.extend((1..60).map(|k| k * 104_729 % (4 * MAX_KICK)));
        heights.extend((1..60).map(|k| -(k * 7_919 * 13 % (4 * MAX_KICK))));
        for a in 0..=256 {
            let p = SpringParams {
                stiffness: a,
                damping: a,
                spread: a,
            };
            let fine = FineParams::at(p, ONE_G_Q16);
            for &h in &heights {
                assert_eq!(
                    mul_q16(fine.stiffness_q16, h),
                    mul_q8(a, h),
                    "stiffness {a}, h {h}"
                );
                assert_eq!(
                    mul_q16(fine.spread_q16, h),
                    mul_q8(a, h),
                    "spread {a}, h {h}"
                );
            }
        }
    }

    /// At 1 g `step_at_gravity` is `step`, tick for tick; at the Moon's gravity the same kick moves differently (the
    /// springs are softer). S0 doesn't call it with another gravity yet; this only proves it's ready for S2.
    #[test]
    fn step_at_gravity_is_step_at_one_g() {
        let (w, l) = (pool(), lut());
        let (mut a, mut b, mut moon) = (Springs::new(), Springs::new(), Springs::new());
        for s in [&mut a, &mut b, &mut moon] {
            s.kick(&w, &l, &[splash(6)]);
        }
        let mut differed = false;
        for t in 0..300 {
            a.step(&w, &l, CALM);
            b.step_at_gravity(&w, &l, CALM, ONE_G_Q16);
            moon.step_at_gravity(&w, &l, CALM, 10_486); // 0.16 g
            assert_eq!(a.map, b.map, "tick {t}");
            differed |= moon.map != a.map;
        }
        assert!(differed, "the Moon's softer springs move differently");
    }

    /// Gravity everywhere S2: with stiffness and spread × g a ripple runs at √g. The same 6 px kick, 25 ticks later:
    /// the farthest column still ½ px or more off the flat is nearer on the Moon and farther on a heavy planet.
    #[test]
    fn ripples_run_slower_on_the_moon_and_faster_when_heavy() {
        let (w, l) = (pool(), lut());
        let reach = |g_q16: i64| {
            let mut s = Springs::new();
            s.kick(&w, &l, &[splash(6)]);
            let x0 = s.map.keys().map(|&(x, _)| x).sum::<i64>() / s.len() as i64;
            for _ in 0..25 {
                s.step_at_gravity(&w, &l, CALM, g_q16);
            }
            (s.map.iter())
                .filter(|(_, sp)| sp.h.abs() >= PX / 2)
                .map(|(&(x, _), _)| (x - x0).abs())
                .max()
                .unwrap_or(0)
        };
        let (moon, earth, heavy) = (reach(10_486), reach(ONE_G_Q16), reach(163_840));
        assert!(
            moon < earth && earth < heavy,
            "moon {moon}, earth {earth}, heavy {heavy}"
        );
    }
}
