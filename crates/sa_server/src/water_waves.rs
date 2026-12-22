//! # Waves and currents on the server (Spike 1 M2, slices D and E; plan G-0023)
//!
//! **What it's for.** The server's side of surface waves (`sa_sim` `springs.rs`) and the current map (`sa_sim`
//! `currents.rs`): who kicks the waves, who writes and reads the currents, and what goes out to the windows.
//!
//! ```text
//!   tick ─► water_before_players(): currents carry swimmers (water.currents_push); remember every box
//!        ─► players move … the pixel step (water flows, steered by strong currents; falling water lands) …
//!        ─► run_waves() at the end of the tick:
//!             wakes: blocks a block-width BEHIND each swimmer are raised toward their sideways speed × wake_share
//!             the current map steps (turns up at walls, decays); only blocks strong enough to surge are woken
//!             kicks: a player crossing a surface faster than kick_speed, fast falling water landing on water,
//!                    a strong surface current (every 8th tick per block)
//!             the springs take the kicks and step; on every tick they move, a ServerMsg::Waves goes out
//! ```
//!
//! **Gravity everywhere S2:** the springs step at the planet's gravity (`water.waves_follow_gravity`: ripples roll
//! √g as fast) and the `Waves` message says which gravity, so every window steps the same springs; a crossing must
//! beat `kick_speed` × √g to kick (`water.splashes_follow_gravity`). Both are exactly the old numbers at 1 g.
//!
//! Waves are looks: the server's springs are only for its numbers (F5, the harness) and M3's boats; every window runs
//! its own copy from the same kicks. Currents change how water moves (they steer the pixel step), so they stay on the
//! server and are never sent.

use crate::gravity_here::WAVE_KICK;
use crate::place::Place;
use crate::player::{box_blocked, box_in_piece};
use crate::{PLAYER_H, PLAYER_W, Server, TICK_DT, obstacle_of};
use sa_net::WaveKick;
use sa_sim::Obstacle;
use sa_sim::water::currents::{BLOCK_PX, UNIT_PX_S};
use sa_sim::water::{Kick, Springs, liquid_lut};
use sa_world::Behaviour;
use std::collections::BTreeSet;
use std::time::Instant;

/// The most kicks one tick sends (the rest are dropped: they're looks).
const MAX_KICKS: usize = 32;

/// A strong surface current kicks its block's springs every this many ticks (spread over blocks by x).
const CURRENT_KICK_EVERY: u64 = 8;

/// The waves' and currents' memory between ticks (inside the server's `WaterState`).
#[derive(Default)]
pub(crate) struct WaveState {
    /// The server's surface springs (looks; M3's boats will read them).
    pub springs: Springs,
    /// Where every player's box was at the start of this tick (for wakes and kicks).
    before: Vec<Obstacle>,
    /// This tick's kicks, waiting for the outboxes (`ServerMsg::Waves`).
    news: Option<WaveTick>,
}

/// One tick of waves as it goes to the windows (`ServerMsg::Waves`): the server tick, its kicks, and (gravity
/// everywhere S2) the gravity its springs stepped at, in 1/2,048 g (`sa_net` `wave_g_to_wire`).
#[derive(Clone, Debug, PartialEq)]
pub struct WaveTick {
    pub tick: u64,
    pub kicks: Vec<WaveKick>,
    pub g: u16,
}

impl Server {
    /// Before players move (one call in `tick`): currents carry swimmers, and every box's place is remembered.
    pub(crate) fn water_before_players(&mut self) {
        let places = self.crumble.places();
        self.water.waves.before = self
            .players
            .iter()
            .map(|p| obstacle_of(p, places))
            .collect();
        let share = self.tuning.water.push_share();
        if !self.tuning.water.currents_on() || share == 0.0 || self.sim.currents().is_empty() {
            return;
        }
        for i in 0..self.players.len() {
            self.drift_with_current(i, share);
        }
    }

    /// Player `i`, if swimming, drifts with the current round them (the average over the blocks their box overlaps,
    /// `Currents::average_over`): `share` of its speed this tick, each way only if the box isn't blocked there. WHY a
    /// drift of the position and not a push on the speed: the controller pulls the speed back toward what the keys
    /// ask every tick (400 px/s² in water), which swallowed any gentle push whole.
    fn drift_with_current(&mut self, i: usize, share: f64) {
        // Fix run 1 (E-0002, E-0003): only a player on the planet drifts. A player aboard keeps x/y in their SHIP's
        // own frame (`place.rs`); drifting them added a world step to those numbers and wrapped x with the planet's
        // width (u −40 → 8,152), so the box left every deck cell: it sank through the plank (E-0002) or was handed
        // off the ship 56 px higher (E-0003). The ship itself is what the water moves; whoever stands on it goes along.
        if self.players[i].place != Place::Planet {
            return;
        }
        let b = obstacle_of(&self.players[i], self.crumble.places());
        if !self.wet(b) {
            return;
        }
        let world = &self.world;
        let (ux, uy) = self.sim.currents().average_over(b.x, b.y, b.w, b.h);
        let step = |units: i64| units as f64 * UNIT_PX_S as f64 * share * TICK_DT;
        let (dx, dy) = (step(ux), step(uy));
        let pieces = (!self.crumble.pieces().is_empty()).then(|| self.crumble.mask());
        let free = |x: f64, y: f64| {
            !box_blocked(world, x, y) && pieces.as_ref().is_none_or(|m| !box_in_piece(m, x, y))
        };
        let width = world.size().width_px() as f64;
        let p = &mut self.players[i];
        if dx != 0.0 && free(p.x + dx, p.y) {
            p.x = (p.x + dx).rem_euclid(width);
        }
        if dy != 0.0 && free(p.x, p.y + dy) {
            p.y += dy;
        }
    }

    /// The end of the tick's waves and currents (see the file header). Called from `water_end_of_tick`.
    pub(crate) fn run_waves(&mut self) {
        let started = Instant::now();
        let kicks = self.step_waves_and_currents();
        let (springs_peak_h, springs_peak) = self.water.waves.springs.take_peaks();
        let current_peak = self.sim.currents_mut().take_peak();
        let st = &mut self.water.stats;
        st.springs = self.water.waves.springs.len();
        st.springs_peak = springs_peak;
        st.wave_height_q16 = springs_peak_h as i64;
        st.wave_kicks = kicks;
        st.current_blocks = self.sim.currents().blocks();
        st.current_peak_px_s = current_peak * UNIT_PX_S;
        st.waves_us = started.elapsed().as_micros() as u64;
    }

    /// The tick's currents and waves (see the file header); returns how many kicks it made.
    fn step_waves_and_currents(&mut self) -> usize {
        let lut = liquid_lut(&self.materials);
        let mut kicks = Vec::new();
        if self.tuning.water.currents_on() {
            self.write_wakes();
            let table = &self.materials;
            let solid = |c: u8| c != 0 && table.kind(c) != Behaviour::Liquid;
            let damping = self.tuning.water.current_damping;
            self.sim.currents_mut().step(&self.world, solid, damping);
            // Only blocks strong enough to surge are woken (see `sa_sim` `currents.rs`, "Sleep").
            for (x0, y0) in self
                .sim
                .currents()
                .surging_blocks(self.tuning.water.surge_units)
            {
                self.sim.wake_rect(x0, y0 - 1, x0 + BLOCK_PX, y0 + BLOCK_PX);
            }
            self.current_kicks(&lut, &mut kicks);
        }
        let landings = self.sim.take_landings();
        let Some(params) = self.tuning.water.spring_params() else {
            self.water.waves.springs.clear();
            return 0;
        };
        self.player_kicks(&lut, &mut kicks);
        self.landing_kicks(&landings, &mut kicks);
        kicks.truncate(MAX_KICKS);
        // Gravity everywhere S2: the springs step at the planet's gravity (`water.waves_follow_gravity`), rounded to
        // what the `Waves` message carries, so every window steps the very same springs (`gravity_here.rs` `WAVES`).
        let g = (self.tuning.gravity_planet()).waves_g_wire(self.tuning.water.waves_follow_gravity);
        let springs = &mut self.water.waves.springs;
        let moving = !springs.is_empty() || !kicks.is_empty();
        springs.kick(&self.world, &lut, &kicks);
        springs.step_at_gravity(&self.world, &lut, params, sa_net::wave_g_q16(g));
        // WHY a message on every tick the springs move, kicks or not: each window steps its springs exactly when
        // a `Waves` message says this tick stepped, with its world as it is at the end of that tick, like the
        // server's. About 7 bytes a tick while waves are moving; none while the water is calm.
        if moving {
            let kicks = kicks.iter().map(to_wire).collect();
            self.water.waves.news = Some(WaveTick {
                tick: self.tick,
                kicks,
                g,
            });
        }
        kicks.len()
    }

    /// Gravity everywhere S2: what `water.kick_speed` (the speed a crossing must beat to kick waves) is multiplied by:
    /// √g while `water.splashes_follow_gravity` is on (a body dropped from the same height hits √g as fast), exactly
    /// 1.0 at 1 g or off.
    fn kick_factor(&self) -> f64 {
        let here = self.tuning.gravity_planet();
        here.scale_when(&WAVE_KICK, self.tuning.water.splashes_follow_gravity)
    }

    /// Every swimmer who moved writes a wake: the blocks a block-width behind the strip their box left this tick
    /// (only where there's water) are raised toward their speed × `wake_share`. WHY a block behind: see `sa_sim`
    /// `currents.rs`.
    fn write_wakes(&mut self) {
        let share = self.tuning.water.wake_share;
        for (i, was) in self.water.waves.before.clone().into_iter().enumerate() {
            let Some(p) = self.players.get(i) else {
                continue;
            };
            let now = obstacle_of(p, self.crumble.places());
            if (was.x, was.y) == (now.x, now.y) || !self.wet(now) {
                continue;
            }
            let units = |v: f64| (v / UNIT_PX_S as f64) as i64 * share / 256;
            // Sideways only. WHY: an up-and-down wake (a treading swimmer bobs, a sinking one falls) put upward
            // currents beside the swimmer strong enough to surge the surface next to them, which changed how much
            // water their sides felt and made a treading swimmer bob 5–8 px (`treading_water_holds_still_...`).
            // Upward currents now only come from a current turning at a wall, which is what surges are for.
            let (ux, uy) = (units(p.vx), 0);
            if (ux, uy) == (0, 0) {
                continue;
            }
            for (x, y) in self.wake_blocks(was, now) {
                self.sim.currents_mut().raise_toward(x, y, ux, uy);
            }
        }
    }

    /// The blocks (a pixel inside each) a block-width behind the strip a box left moving from `was` to `now`, that
    /// hold any water.
    fn wake_blocks(&self, was: Obstacle, now: Obstacle) -> BTreeSet<(i64, i64)> {
        let width = self.world.size().width_px();
        let back = (
            -(now.x - was.x).signum() * BLOCK_PX,
            -(now.y - was.y).signum() * BLOCK_PX,
        );
        let mut blocks = BTreeSet::new();
        for y in was.y..was.y + was.h {
            for x in (was.x..was.x + was.w).filter(|&x| !now.contains(x, y, width)) {
                let (bx, by) = (
                    (x + back.0).div_euclid(BLOCK_PX),
                    (y + back.1).div_euclid(BLOCK_PX),
                );
                blocks.insert((bx * BLOCK_PX, by * BLOCK_PX));
            }
        }
        let liquid =
            |x: i64, y: i64| self.materials.kind(self.world.get_cell(x, y)) == Behaviour::Liquid;
        blocks.retain(|&(x0, y0)| {
            (0..BLOCK_PX).any(|d| liquid(x0 + d, y0 + d) || liquid(x0 + d, y0 + BLOCK_PX - 1))
        });
        blocks
    }

    /// Is a player's box in water: any liquid just outside its left or right side, or just under it? WHY not
    /// `Player::in_water`: the water is pushed out of a player's box, and a swimmer at the surface (head out) isn't
    /// "in water" by that test, so a surface swim left no wake at all.
    fn wet(&self, b: Obstacle) -> bool {
        let liquid =
            |x: i64, y: i64| self.materials.kind(self.world.get_cell(x, y)) == Behaviour::Liquid;
        (b.y..b.y + b.h).any(|y| liquid(b.x - 1, y) || liquid(b.x + b.w, y))
            || (b.x..b.x + b.w).any(|x| liquid(x, b.y + b.h))
    }

    /// Players crossing a surface faster than `kick_speed` push the springs where they cross (down when falling
    /// in, up when leaving): speed × `kick_share`, at most 8 px. A treading swimmer bobs far slower, so they don't
    /// keep waves alive.
    fn player_kicks(&self, lut: &[bool; 256], kicks: &mut Vec<Kick>) {
        let w = &self.tuning.water;
        let fast = w.kick_speed as f64 * self.kick_factor(); // gravity everywhere S2: × √g
        for (i, p) in self.players.iter().enumerate() {
            if p.vy.abs() < fast {
                continue;
            }
            let now = obstacle_of(p, self.crumble.places());
            let was = self.water.waves.before.get(i).copied().unwrap_or(now);
            let (top, bottom) = (was.y.min(now.y) - 4, was.y.max(now.y) + PLAYER_H + 4);
            let (x0, x1) = (now.x - 3, now.x + PLAYER_W + 3);
            let surface = (top..bottom).find(|&y| {
                (x0..x1).any(|x| {
                    lut[self.world.get_cell(x, y) as usize] && self.world.get_cell(x, y - 1) == 0
                })
            });
            if let Some(y) = surface {
                let px = (p.vy.abs() * w.kick_share as f64 / 1000.0).min(8.0);
                let q8 = (px * 256.0) as i32 * if p.vy > 0.0 { -1 } else { 1 };
                kicks.push(Kick {
                    x: x0,
                    y,
                    width: x1 - x0,
                    strength: q8,
                });
            }
        }
    }

    /// Fast falling water landing on water (`sa_sim`'s landings: x, y, px a tick) kicks a trough there if it fell
    /// faster than `kick_speed`; landings side by side on one row become one kick.
    fn landing_kicks(&self, landings: &[(i64, i64, i64)], kicks: &mut Vec<Kick>) {
        let w = &self.tuning.water;
        let share = w.kick_share as f64 / 1000.0;
        // M3 run 6a (E-0026): a slow floating body's own splash makes no waves (`floating/own_splash.rs`).
        let quiet = self.own_splash_zones();
        let width = self.world.size().width_px();
        // Gravity everywhere S2: × √g. WHY compared as f64: at 1 g it's exactly the old whole-number test.
        let fast = w.kick_speed.max(1) as f64 * self.kick_factor();
        let lands_on_water = |&&(x, y, px_tick): &&(i64, i64, i64)| {
            (px_tick * 60) as f64 >= fast
                && self.materials.kind(self.world.get_cell(x, y + 1)) == Behaviour::Liquid
                && !quiet.iter().any(|z| z.contains(x, y, width))
        };
        let mut sorted: Vec<(i64, i64, i64)> =
            landings.iter().filter(lands_on_water).copied().collect();
        sorted.sort_unstable_by_key(|&(x, y, _)| (y, x));
        let mut run: Option<Kick> = None;
        for (x, y, px_tick) in sorted {
            let px = (px_tick as f64 * 60.0 * share).min(8.0);
            let q8 = -((px * 256.0) as i32);
            match run.as_mut() {
                Some(k) if k.y == y && k.x + k.width == x => {
                    k.width += 1;
                    k.strength = k.strength.min(q8);
                }
                _ => {
                    kicks.extend(run.take());
                    run = Some(Kick {
                        x,
                        y,
                        width: 1,
                        strength: q8,
                    });
                }
            }
        }
        kicks.extend(run);
    }

    /// A strong sideways current at a surface makes ripples: each such block (at least twice `surge_units`, so above
    /// what plain pixel flow makes) kicks its surface every [`CURRENT_KICK_EVERY`] ticks (blocks take turns by x, so
    /// the bytes stay small).
    fn current_kicks(&self, lut: &[bool; 256], kicks: &mut Vec<Kick>) {
        let strong = 2 * self.tuning.water.surge_units.max(1);
        for ((x0, y0), f) in self.sim.currents().iter_blocks() {
            let units = (f.vx as i64).abs();
            if units < strong
                || !(self.tick + (x0 / BLOCK_PX) as u64).is_multiple_of(CURRENT_KICK_EVERY)
            {
                continue;
            }
            let surface = (y0..y0 + BLOCK_PX).find(|&y| {
                (x0..x0 + BLOCK_PX).any(|x| {
                    lut[self.world.get_cell(x, y) as usize] && self.world.get_cell(x, y - 1) == 0
                })
            });
            if let Some(y) = surface {
                kicks.push(Kick {
                    x: x0,
                    y,
                    width: BLOCK_PX,
                    strength: -((units * 16).min(512) as i32),
                });
            }
        }
    }

    /// This tick's kicks for the outboxes (taken once).
    pub(crate) fn take_wave_news(&mut self) -> Option<WaveTick> {
        self.water.waves.news.take()
    }

    /// The server's surface springs (F5, the harness, M3's boats).
    pub fn springs(&self) -> &Springs {
        &self.water.waves.springs
    }
}

/// A kick as it goes on the wire.
fn to_wire(k: &Kick) -> WaveKick {
    WaveKick {
        x: k.x as i32,
        y: k.y as i32,
        width: k.width.clamp(0, u16::MAX as i64) as u16,
        strength: k.strength.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
    }
}

/// A kick off the wire (the client's copy of the springs).
pub fn from_wire(k: &WaveKick) -> Kick {
    Kick {
        x: k.x as i64,
        y: k.y as i64,
        width: k.width as i64,
        strength: k.strength as i32,
    }
}

#[cfg(test)]
mod tests {
    use crate::Server;
    use sa_net::{ClientMsg, DebugCmd, WaterCmd, WaterModel};
    use sa_world::{Material, World, WorldSize};

    /// A 4 × 4 chunk world: a pool (x 0..256, y 160..240) on stone, and a 10 × 10 lump of water high above it.
    fn pool_and_lump() -> World {
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 4,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for x in 0..256 {
            for y in 160..240 {
                w.set(x, y, Material::Water);
            }
            for y in 240..256 {
                w.set(x, y, Material::Stone);
            }
        }
        for x in 100..110 {
            for y in 10..20 {
                w.set(x, y, Material::Water);
            }
        }
        w
    }

    fn model(s: &mut Server, m: WaterModel) {
        s.handle(ClientMsg::Debug(DebugCmd::Water(WaterCmd::Model(m))));
    }

    /// F1 (live model switch): Spike 1 → Spike 0 in the middle of a fall, a wave and a current clears the fall
    /// counters, the springs and the current map, and leaves every pixel where it was (nothing lost); switching back
    /// builds the bodies once, inside that tick.
    #[test]
    fn switching_to_spike_0_mid_wave_clears_waves_currents_and_fall_counters() {
        let mut s = Server::new(pool_and_lump());
        s.wake_rect(0, 0, 256, 256);
        s.prepare_water();
        let water = |s: &Server| s.world().material_counts()[Material::Water as usize];
        let total = water(&s);
        let mut moving = false;
        for _ in 0..120 {
            s.tick();
            moving |= !s.water.waves.springs.is_empty() && !s.sim.currents().is_empty();
            if moving && s.sim.falling_count() > 0 {
                break;
            }
        }
        s.sim.currents_mut().add(50, 200, 20, 0); // make sure the map has something in it now
        assert!(
            !s.water.waves.springs.is_empty(),
            "the lump landing made waves"
        );
        assert!(
            s.sim.falling_count() > 0,
            "some of the lump is still falling"
        );
        let world_before = s.world().fingerprint();
        model(&mut s, WaterModel::Spike0);
        s.water_before_sim(); // the rules reach the simulation at the start of a tick: check it without moving pixels
        s.run_waves();
        assert_eq!(
            s.world().fingerprint(),
            world_before,
            "switching moves no pixel"
        );
        assert!(s.water.waves.springs.is_empty(), "springs cleared");
        assert!(s.sim.currents().is_empty(), "current map cleared");
        assert_eq!(s.sim.falling_count(), 0, "fall counters cleared");
        s.tick();
        assert!(s.water_bodies().is_none());
        assert_eq!(water(&s), total, "nothing made or lost");
        model(&mut s, WaterModel::Spike1);
        s.tick();
        assert_eq!(
            s.water_stats().builds,
            1,
            "the bodies are built once, on the first Spike 1 tick"
        );
        s.tick();
        assert_eq!(s.water_stats().builds, 0);
        assert_eq!(water(&s), total);
    }
}
