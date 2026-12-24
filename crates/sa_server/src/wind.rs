//! # The server's wind (Spike 1 M4, slices 1 and 2)
//!
//! **What it's for.** `sa_sim::wind` is the formula; this file keeps the few things that aren't one: which local
//! sources there are, the shelter map of the world as it is now, and "someone just changed the weather". Everything in
//! the server that feels wind asks one field a tick ([`Server::wind_field`]).
//!
//! ```text
//!   tick start ──► wind_begin_tick: this tick's weather; the shelter map catches up with last tick's digs and builds
//!   the tick   ──► players              wind/players.rs   one look each (none in anything under a heavy storm)
//!                  bodies               wind/bodies.rs    one look each (none for one no gust could wake)
//!                  flying pixels        wind/drops.rs     one look for each small square of air
//!   any time   ──► wind_at(x, y) ──► WindSample
//!   F5 / script ─► change_tuning ──► stamp_weather_change: ease from what blows now (never a jump)
//!   Debug(Wind) ─► wind_command: add a box of blowing air, or clear them
//! ```
//!
//! **Calm costs nothing:** the shelter map is only made and kept while the weather blows. That can't change any answer,
//! because a map that catches up late is exactly the map that kept up (`sa_sim` `wind/shelter/tests.rs`).
//!
//! **Not saved:** the sources (only scripts make them), the map (made again from the loaded world), and which bodies
//! the wind woke for nothing (`wind/bodies.rs`: a load tries them once more).

use crate::{PLAYER_H, PLAYER_W, Server, Tuning};
use sa_net::{PlayerId, WindCmd};
pub use sa_sim::wind::WeatherState;
use sa_sim::wind::{ShelterMap, WeatherNow, WindField, WindSample, WindSource};
use sa_world::World;
use std::collections::BTreeMap;
use std::time::Instant;

mod bodies; // slice 2: the push on bodies
pub mod drops; // slice 2: flying pixels
pub mod laws;
pub mod on_the_wire;
pub mod players; // slices 2 and 2b: players
pub mod tuning;

pub use bodies::BlownPast;
pub use tuning::{
    Storms, WeatherForce, WeatherTuning, WindModel, WindPlayerModel, WindPlayers, WindPushes,
    WindTuning,
};

/// The most local sources at once (a script that adds more is told so).
pub const MAX_SOURCES: usize = 64;

/// What the wind did and cost, for F3, F5 and reports.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindStats {
    /// Local sources there are now.
    pub sources: u32,
    /// The shelter map last tick: chunks it had to read again, pixel columns of them where something solid moved.
    pub shelter_chunks: u32,
    pub shelter_columns: u32,
    /// The most columns in one tick since the start.
    pub shelter_columns_max: u32,
    /// This tick's weather and shelter work (µs; timing only).
    pub us: u64,
    /// Slice 2, this tick: looks at the wind (what pushing costs: one is about 0.2 µs), and the most in one tick since
    /// the start.
    pub samples: u32,
    pub samples_max: u32,
    /// This tick: bodies and players pushed, and the hardest push on a body (px/s²).
    pub bodies: u32,
    pub players: u32,
    pub hardest: f64,
    /// Sleeping bodies the wind woke, since the start.
    pub woken: u64,
    /// This tick: a body still pushed on though it already outruns the wind (detector #36; None is right).
    pub past: Option<BlownPast>,
    /// Slice 2b, this tick: a player standing still on the ground whom the wind sped up, and their speed (px/s, right
    /// +; detector #38; None is right).
    pub slid: Option<(PlayerId, f64)>,
}

impl WindStats {
    /// Count `n` looks at the wind.
    fn looked(&mut self, n: u32) {
        self.samples += n;
        self.samples_max = self.samples_max.max(self.samples);
    }
}

/// The wind at one place as F3, the flight log and the harness show it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindSeen {
    /// The world's time when it was looked at ([`Server::world_time`]).
    pub time: u64,
    pub weather: WeatherNow,
    /// The whole wind there: weather, shelter and sources.
    pub at: WindSample,
    /// How thick the air is there (0 = space, where wind has nothing to push with; 1 = at the ground).
    pub air: f64,
    /// The most the weather's own wind may change in one tick (px/s; the detector's line). None: no line (wind off, or
    /// changes set to be sudden).
    pub most_change: Option<f64>,
    pub stats: WindStats,
}

/// The wind's memory between ticks (see the file header).
#[derive(Clone, Debug)]
pub(crate) struct WindState {
    weather: WeatherNow,
    sources: Vec<WindSource>,
    next_source: u32,
    /// None until the weather first blows with shelter on.
    shelter: Option<ShelterMap>,
    /// Slice 2: the bodies the wind woke, by piece id (`wind/bodies.rs`).
    woken: BTreeMap<u32, bodies::Woken>,
    stats: WindStats,
}

impl Default for WindState {
    fn default() -> Self {
        WindState {
            weather: WeatherNow::NONE,
            sources: Vec::new(),
            next_source: 0,
            shelter: None,
            woken: BTreeMap::new(),
            stats: WindStats::default(),
        }
    }
}

impl WindState {
    /// The start of a tick, at world time `time`: its weather, and the shelter map brought up to date with `world`.
    fn begin_tick(&mut self, t: &Tuning, world: &World, time: u64) {
        let started = Instant::now();
        self.weather = t.weather_at(world.seed(), time);
        let mut work = Default::default();
        if t.wind.shelter && self.weather.base_px_s != 0.0 {
            match &mut self.shelter {
                Some(map) => work = map.update(world),
                None => self.shelter = Some(ShelterMap::of(world)),
            }
        }
        let s = &mut self.stats;
        (s.shelter_chunks, s.shelter_columns) = (work.chunks, work.columns);
        s.shelter_columns_max = s.shelter_columns_max.max(work.columns);
        s.sources = self.sources.len() as u32;
        (s.samples, s.bodies, s.players, s.hardest) = (0, 0, 0, 0.0);
        (s.past, s.slid) = (None, None);
        s.us = started.elapsed().as_micros() as u64;
    }

    /// This tick's wind for `flying` pixels (`wind/drops.rs`); None when none blows.
    pub(crate) fn for_drops(
        &self,
        t: &Tuning,
        world: &World,
        time: u64,
        flying: usize,
    ) -> Option<drops::DropWind<'_>> {
        drops::DropWind::new(
            self.field(t, world, time),
            t.air(),
            t.wind.particles,
            flying,
        )
    }

    /// Slice 2: count `n` looks at the wind made outside this folder (`particles.rs`).
    pub(crate) fn looked(&mut self, n: u32) {
        self.stats.looked(n);
    }

    /// The field on this tick.
    fn field(&self, t: &Tuning, world: &World, time: u64) -> WindField<'_> {
        let on = t.wind.model == WindModel::On;
        WindField {
            rules: t.field_rules(world.seed(), world.size()),
            weather: self.weather,
            time,
            sources: if on { &self.sources } else { &[] },
            shelter: self.shelter.as_ref().filter(|_| t.wind.shelter),
        }
    }
}

impl Server {
    /// The world's own clock, in ticks (60 a second): the ONE place wind, weather and later rain and sky get the time.
    /// Today it is the server's tick. WHY it has a name: once a planet nobody is on can sleep, its tick stops while its
    /// weather goes on, and only this function changes.
    pub fn world_time(&self) -> u64 {
        self.tick
    }

    /// The wind on this tick: ask it about as many places as you like ([`WindField::at`]).
    pub fn wind_field(&self) -> WindField<'_> {
        self.wind
            .field(&self.tuning, &self.world, self.world_time())
    }

    /// The wind at world pixel (x, y) this tick (px/s, y down).
    pub fn wind_at(&self, x: f64, y: f64) -> WindSample {
        self.wind_field().at(x, y)
    }

    /// The wind at (x, y) with everything F3 and the flight log say about it.
    pub fn wind_seen(&self, x: f64, y: f64) -> WindSeen {
        // Slice 4c: on the tick of a skipped change and the next, a jump is what was asked for.
        let skipped = (self.tuning.weather.change.skipped_at)
            .is_some_and(|s| self.world_time().saturating_sub(s) <= 1);
        let on = self.tuning.wind.model == WindModel::On && !skipped;
        WindSeen {
            time: self.world_time(),
            weather: self.wind.weather,
            at: self.wind_at(x, y),
            air: self.tuning.air_density_at_y(y),
            most_change: (on.then(|| self.tuning.weather_rules().most_change_a_tick())).flatten(),
            stats: self.wind.stats,
        }
    }

    /// The wind at the middle of player `id`'s box (a rider: at the seat). None: no such player.
    pub fn wind_of_player(&self, id: PlayerId) -> Option<WindSeen> {
        let p = self.players().into_iter().find(|p| p.id == id)?;
        let (w, h) = (PLAYER_W as f64, PLAYER_H as f64);
        Some(self.wind_seen(p.x + w / 2.0, p.y + h / 2.0))
    }

    /// Hook at the start of `tick` (see the file header).
    pub(crate) fn wind_begin_tick(&mut self) {
        let time = self.world_time();
        self.wind.begin_tick(&self.tuning, &self.world, time);
    }

    /// Hook in `change_tuning`: if the change (from `before`) moved the weather, ease from what is blowing now. The
    /// stamp is always the server's own: a preset's file has one too, from some other world's clock.
    pub(crate) fn stamp_weather_change(&mut self, before: &Tuning) {
        self.tuning.weather.change = before.weather.change;
        let (was, new) = (before.weather_rules(), self.tuning.weather_rules());
        if new != was {
            let (seed, time) = (self.world.seed(), self.world_time());
            let now = before.weather_at(seed, time);
            self.tuning.weather.change = was.changed(seed, time, &now, new.held);
        }
    }

    /// `Debug(Wind(…))`: add a local source or clear them all.
    pub(crate) fn wind_command(&mut self, cmd: WindCmd) {
        match cmd {
            WindCmd::ClearSources => self.wind.sources.clear(),
            // Slice 4c. Not through `change_tuning`: that would stamp it as a new change. It is in the settings, so it
            // reaches every guest and the save with them.
            WindCmd::SkipChange => {
                let time = self.world_time();
                if self.tuning.weather_at(self.world.seed(), time).change_left > 0 {
                    self.tuning.weather.change.skipped_at = Some(time);
                }
            }
            WindCmd::AddSource { .. } if self.wind.sources.len() >= MAX_SOURCES => {
                eprintln!("no more than {MAX_SOURCES} wind sources: this one is ignored");
            }
            WindCmd::AddSource {
                x0,
                y0,
                x1,
                y1,
                vx,
                vy,
                edge_px,
                strength,
            } => {
                let source = WindSource {
                    id: self.wind.next_source,
                    x0,
                    y0,
                    x1,
                    y1,
                    vx,
                    vy,
                    edge_px,
                    strength,
                };
                self.wind.next_source += 1;
                // Added at the end with the next number, so the list is always in id order.
                let width = self.world.size().width_px() as f64;
                self.wind.sources.push(source.tidied(width));
            }
        }
    }
}

#[cfg(test)]
mod changes; // slice 4b: drizzle, heavy storms, how long changes take, no swings
#[cfg(test)]
mod cost;
#[cfg(test)]
mod moon;
#[cfg(test)]
mod tests;
