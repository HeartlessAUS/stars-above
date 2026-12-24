//! # Flight log: the wind (Spike 1 M4)
//!
//! **What it's for.** Bug reporting is a living feature (Hearty): when something blows about oddly, a report should
//! say what the wind was at the player each tick and what it pushed ([`WindRow`], a column of the per-tick log), when
//! the weather turned, and whether a person or the seed did it:
//!
//! ```text
//!   "weather: storm to calm, to 0 px/s over 120 s (auto)"       a new weather began to blow in
//!   "weather: storm now held (F5 or a script)"                  someone took over, or let go
//!   "weather: change skipped, storm at once, 160 px/s"          slice 4c: the button under the weather picker
//!   "wind: 2 local sources"                                     their number changed
//!   "wind: woke 3 sleeping bodies"                              slice 2; added up over a second, so a storm over a
//!                                                               field of loose blocks can't fill the log
//! ```

use super::FlightLog;
use crate::session::Session;
use sa_server::wind::{WeatherForce, WindSeen};
use serde::Serialize;

/// How often (ticks) the log says what the wind woke.
const WOKE_EVERY: u64 = 60;

/// The wind at the player on one tick (px/s, y down; 32-bit: it's for reading), and what it pushed anywhere.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct WindRow {
    pub vx: f32,
    pub vy: f32,
    /// The three things the weather's own wind was multiplied by there (shelter: 0 = none gets through).
    pub gust: f32,
    pub height: f32,
    pub shelter: f32,
    /// Slice 2: the bodies and players it pushed, the hardest push on a body (px/s²), and the looks at the wind that
    /// took (all 0 on a guest's window).
    pub bodies: u32,
    pub players: u32,
    pub hardest: f32,
    pub looks: u32,
    /// Slice 4b: how hard it rains in the windows (a storm = 1).
    pub rain: f32,
}

impl WindRow {
    pub(super) fn of(w: &WindSeen) -> WindRow {
        WindRow {
            vx: w.at.vx as f32,
            vy: w.at.vy as f32,
            gust: w.at.gust as f32,
            height: w.at.height as f32,
            shelter: w.at.shelter as f32,
            bodies: w.stats.bodies,
            players: w.stats.players,
            hardest: w.stats.hardest as f32,
            looks: w.stats.samples,
            rain: w.weather.rain as f32,
        }
    }
}

/// What the log remembers between ticks: the state's name, who chose it, the sources, and which world that was in;
/// and how many bodies the wind had woken when the log last said so, and when.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct WindWatch {
    last: Option<(&'static str, WeatherForce, u32, u32)>,
    woke: (u64, u64),
    /// Slice 4c: the last skipped change it knows of.
    skipped: Option<u64>,
}

impl FlightLog {
    /// Spike 1 M4: the wind's events for this tick (see the file header). `generation`: which world this is; the first
    /// tick of each one is only remembered.
    pub(super) fn wind_events(&mut self, s: &Session, tick: u64, generation: u32) {
        let w = s.wind_seen();
        let force = s.tuning().weather.force;
        let state = w.weather.state.name();
        let skipped = s.tuning().weather.change.skipped_at;
        let skipped_before = std::mem::replace(&mut self.wind.skipped, skipped);
        let now = (state, force, w.stats.sources, generation);
        let was = self.wind.last.replace(now);
        let Some(was) = was.filter(|was| was.3 == generation) else {
            self.wind.woke = (w.stats.woken, tick);
            return;
        };
        if skipped.is_some() && skipped != skipped_before {
            let speed = w.weather.to_px_s.abs();
            let what = format!("weather: change skipped, {state} at once, {speed:.0} px/s");
            self.note(tick, what);
        }
        if was.0 != state {
            // Where it is heading and for how long, not what blows on the change's first tick (still the old wind).
            let speed = w.weather.to_px_s.abs();
            let takes = w.weather.change_ticks / 60;
            let who = if force == WeatherForce::Auto {
                "auto"
            } else {
                "held"
            };
            let what = format!(
                "weather: {} to {state}, to {speed:.0} px/s over {takes} s ({who})",
                was.0
            );
            self.note(tick, what);
        }
        if was.1 != force {
            let what = match force {
                // Slice 4b: why auto may say something else than the seed's dice.
                WeatherForce::Auto if s.tuning().weather.change.not_calm => {
                    "weather: auto again (from the seed, no calm before its next slot)".to_string()
                }
                WeatherForce::Auto => "weather: auto again (from the seed)".to_string(),
                _ => format!("weather: {state} now held (F5 or a script)"),
            };
            self.note(tick, what);
        }
        if was.2 != w.stats.sources {
            self.note(tick, format!("wind: {} local sources", w.stats.sources));
        }
        let (told, at) = self.wind.woke;
        let woken = w.stats.woken.saturating_sub(told);
        if woken > 0 && tick >= at + WOKE_EVERY {
            self.wind.woke = (w.stats.woken, tick);
            self.note(tick, format!("wind: woke {woken} sleeping bodies"));
        }
    }
}
