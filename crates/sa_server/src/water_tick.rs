//! # The server's water step (Spike 1 M2, parts B1–B2; plan G-0023)
//!
//! **What it's for.** Each tick, after the sand and water simulation has moved pixels, Spike 1's water does its
//! body-wide work here:
//!
//! ```text
//!   tick ─► water_before_sim(): hand the simulation this tick's WaterRules (falling speeds up inside the pixel step)
//!        ─► run_sim() (pixels fall, slide and flow; unchanged)
//!        ─► run_water(): bodies catch up with the chunks that changed (≤ water.rescans_per_tick a tick)
//!                        ─► the leveller moves a few pixels in each body that isn't level
//!                        ─► the chunks it changed join the tick's news; the numbers go to WaterStats
//! ```
//!
//! The bodies are built when a world starts or a save loads (`Server::prepare_water`, run 2: open issue 1), or on the
//! first Spike 1 tick after a switch back, and forgotten when the water model is Spike 0 or levelling is off. With F5
//! "pause" on, nothing levels (the leveller only runs on ticks the simulation runs freely). Run 2's waves and current
//! map live in `water_waves.rs` (called from [`Server::water_end_of_tick`]).
//!
//! The numbers ([`WaterStats`]) are new and separate from `SimStats`/`HostStats`, so M1's branch, which touches
//! those, doesn't clash with this one.

use crate::{Server, obstacle_of};
use sa_sim::Obstacle;
use sa_sim::water::{Bodies, gravity_q10, level};
use std::collections::BTreeSet;
use std::time::Instant;

/// What the water step did in the last tick (F5 Water tab, F3 and the harness's water checks).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WaterStats {
    /// Pixels the leveller moved this tick, and bodies that moved some.
    pub levelled_px: usize,
    pub bodies_levelling: usize,
    /// Bodies that wanted to level but whose only low spots were inside a player's box or a piece.
    pub bodies_blocked: usize,
    /// Water chunks rescanned this tick (counted against the cap), and quick looks at chunks with no water.
    pub rescans: usize,
    pub quick_looks: usize,
    /// The longest a rescanned chunk had waited this tick (ticks), and chunks still waiting.
    pub rescan_wait_max: u64,
    pub waiting_chunks: usize,
    /// Bodies of water right now, and regions over every chunk.
    pub bodies: usize,
    pub regions: usize,
    /// The fastest falling water moved this tick, px/s (one step's fall × 60).
    pub fall_speed_px_s: i64,
    /// Water pixels falling with a counter right now.
    pub falling: usize,
    /// Time this tick: rescanning, levelling (µs); and the last full build of the bodies (µs).
    pub rescan_us: u64,
    pub level_us: u64,
    pub build_us: u64,
    /// Full builds of the bodies INSIDE this tick (0 or 1). Run 2 fix: a fresh world or a loaded save builds them
    /// before its first tick ([`Server::prepare_water`]), so this is 1 only after a live switch back to Spike 1 (or
    /// to levelling on), or a materials reload. Exactly repeatable, so scripts gate on it (`BodyBuilds`).
    pub builds: usize,
    // ---- Run 2: waves and currents (`water_waves.rs`) ----
    /// The server's surface springs now, the most this tick, and the highest crest or deepest trough this tick
    /// (1/65,536 px).
    pub springs: usize,
    pub springs_peak: usize,
    pub wave_height_q16: i64,
    /// Wave kicks made this tick.
    pub wave_kicks: usize,
    /// Current-map blocks with any current now, and the strongest current this tick (px/s).
    pub current_blocks: usize,
    pub current_peak_px_s: i64,
    /// Time this tick on waves and currents (µs).
    pub waves_us: u64,
}

/// The server's water memory between ticks.
#[derive(Default)]
pub(crate) struct WaterState {
    /// Every body of water (None until first needed, and while the model is Spike 0 or levelling is off).
    pub bodies: Option<Bodies>,
    pub stats: WaterStats,
    /// Chunks that changed after the bodies last looked (the rest of last tick's changed-chunk news, filled at the
    /// end of every tick): with this tick's news so far, the only chunks the bodies look at (run 2, open issue 3).
    pub changed: BTreeSet<(i64, i64)>,
    /// Run 2: surface waves and the current map's server side (`water_waves.rs`).
    pub waves: crate::water_waves::WaveState,
}

/// Every this many ticks the bodies look at EVERY chunk's change counter instead of only the changed-chunk news: a
/// safety net, so a change that somehow missed the news can't leave the bodies stale for more than about a second.
/// (A whole look costs about 10 µs on the Spike 0 planet; the news is a handful of chunks.)
const FULL_LOOK_TICKS: u64 = 64;

impl Server {
    /// Start of the simulation part of a tick: the simulation gets this tick's water rules.
    pub(crate) fn water_before_sim(&mut self) {
        self.sim.set_water(self.tuning.water.rules());
    }

    /// After the simulation: bodies catch up, then the leveller runs (see the file header).
    pub(crate) fn run_water(&mut self) {
        let rules = self.tuning.water.rules();
        let fall_px = self.sim.take_fall_peak_px();
        self.water.stats = WaterStats {
            fall_speed_px_s: fall_px * 60,
            falling: self.sim.falling_count(),
            build_us: self.water.stats.build_us,
            ..WaterStats::default()
        };
        if !rules.levels() {
            self.water.bodies = None;
            // Bodies built at load are forgotten too: a Spike 0 run prints exactly main's PASS line.
            self.water.stats.build_us = 0;
            return;
        }
        if self.tuning.sim_paused {
            return;
        }
        self.rescan_bodies(rules.rescans_per_tick);
        self.level_bodies(&rules);
    }

    /// Build the bodies of water now, outside any tick, if Spike 1's leveller will want them and they aren't built
    /// yet. The front end calls it when a world starts or a save has loaded (`sa_client` `install_server`).
    /// WHY (run 1's open issue 1): built lazily, the whole build (4–23 ms on the sea planets) landed in the first tick
    /// after a load, a visible hitch; at load time it hides inside the load, which already takes longer than that.
    pub fn prepare_water(&mut self) {
        if !self.tuning.water.rules().levels() || self.water.bodies.is_some() {
            return;
        }
        let started = Instant::now();
        self.water.bodies = Some(Bodies::water(&self.world, &self.materials));
        self.water.stats.build_us = started.elapsed().as_micros() as u64;
    }

    /// Bring the bodies up to date (building them first if needed), at most `cap` water chunks this tick.
    fn rescan_bodies(&mut self, cap: usize) {
        let started = Instant::now();
        // Only the chunks in the news can have changed (see `WaterState::changed`), except on full-look ticks.
        let mut listed = std::mem::take(&mut self.water.changed);
        listed.extend(self.dirty.iter().copied());
        let bodies = match self.water.bodies.as_mut() {
            Some(b) => b,
            None => {
                let b = Bodies::water(&self.world, &self.materials);
                self.water.stats.build_us = started.elapsed().as_micros() as u64;
                self.water.stats.builds = 1;
                self.water.bodies.insert(b)
            }
        };
        if self.tick.is_multiple_of(FULL_LOOK_TICKS) {
            bodies.note_changes(&self.world, self.tick);
        } else {
            bodies.note_changes_in(&self.world, listed, self.tick);
        }
        let r = bodies.rescan(&self.world, cap, self.tick);
        let st = &mut self.water.stats;
        (st.rescans, st.quick_looks, st.rescan_wait_max) = (r.counted, r.quick, r.wait_max);
        st.waiting_chunks = bodies.waiting_chunks();
        st.bodies = bodies.infos().len();
        st.regions = bodies.region_count();
        st.rescan_us = started.elapsed().as_micros() as u64;
    }

    /// Run the leveller over every body; the chunks it changed join this tick's news.
    fn level_bodies(&mut self, rules: &sa_sim::WaterRules) {
        let Some(bodies) = self.water.bodies.as_ref() else {
            return;
        };
        let started = Instant::now();
        let places = self.crumble.places();
        let boxes: Vec<Obstacle> = self
            .players
            .iter()
            .map(|p| obstacle_of(p, places))
            .collect();
        // Gravity everywhere (S0): the planet's g from the one source (exactly `planet_g`; per body in the sky: S2).
        let g = gravity_q10(self.tuning.gravity_planet().g);
        let r = level(
            &mut self.sim,
            &mut self.world,
            bodies,
            rules,
            g,
            &boxes,
            self.tick,
        );
        self.dirty.extend(r.changed.iter().copied());
        let st = &mut self.water.stats;
        (st.levelled_px, st.bodies_levelling, st.bodies_blocked) =
            (r.moved, r.bodies_moving, r.blocked);
        st.level_us = started.elapsed().as_micros() as u64;
    }

    /// What the water step did in the last tick.
    pub fn water_stats(&self) -> WaterStats {
        self.water.stats
    }

    /// The very end of a tick, after everything that moves pixels and just before the news goes out (run 2): the
    /// bodies remember this tick's changed chunks for their next look (`WaterState::changed`), and the waves step
    /// (`water_waves.rs`).
    pub(crate) fn water_end_of_tick(&mut self) {
        self.run_waves();
        if self.water.bodies.is_some() {
            self.water.changed.extend(self.dirty.iter().copied());
        } else {
            self.water.changed.clear(); // the next build reads the whole world anyway
        }
    }

    /// The bodies of water (None while the model is Spike 0 or levelling is off). For tests and M3's floating.
    pub fn water_bodies(&self) -> Option<&Bodies> {
        self.water.bodies.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use crate::Server;
    use sa_net::{ClientMsg, DebugCmd, WaterCmd, WaterModel};
    use sa_world::{Material, World, WorldSize};

    /// A U-bend on a small planet: arms at x 40..50 and 150..160, a tunnel at the bottom; left arm full to y 30.
    fn u_bend() -> World {
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 2,
        };
        let mut w = World::new_filled(size, 0, Material::Stone);
        let mut fill = |x0, y0, x1, y1, m| {
            for y in y0..y1 {
                for x in x0..x1 {
                    w.set(x, y, m);
                }
            }
        };
        fill(40, 10, 50, 120, Material::Air);
        fill(150, 10, 160, 120, Material::Air);
        fill(50, 110, 150, 120, Material::Water);
        fill(40, 30, 50, 120, Material::Water);
        fill(150, 100, 160, 120, Material::Water);
        w
    }

    fn top_water(s: &Server, x0: i64, x1: i64) -> i64 {
        (0..128)
            .find(|&y| (x0..x1).any(|x| s.world().get(x, y) == Material::Water))
            .unwrap()
    }

    /// The server levels a U-bend on Spike 1's defaults, keeps every pixel, and leaves it untouched on Spike 0.
    #[test]
    fn the_server_levels_a_u_bend_only_on_spike_1() {
        for (model, levels) in [(WaterModel::Spike1, true), (WaterModel::Spike0, false)] {
            let mut s = Server::new(u_bend());
            s.handle(ClientMsg::Debug(DebugCmd::Water(WaterCmd::Model(model))));
            s.wake_rect(0, 0, 256, 128);
            let water = |s: &Server| s.world().material_counts()[Material::Water as usize];
            let before = water(&s);
            for _ in 0..600 {
                s.tick();
            }
            let diff = (top_water(&s, 40, 50) - top_water(&s, 150, 160)).abs();
            assert_eq!(water(&s), before, "nothing made or lost");
            assert_eq!(diff <= 2, levels, "{model:?}: arms {diff} px apart");
            assert_eq!(s.water_bodies().is_some(), levels);
        }
    }
}
