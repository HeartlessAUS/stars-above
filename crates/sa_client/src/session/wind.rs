//! # The session's view of the wind (Spike 1 M4, slice 1)
//!
//! **What it's for.** What F3, the F5 Wind tab, the flight log and bug reports say about the wind at the player, and a
//! scenario's starting weather. The wind is a formula, so a guest needs no message about it: its window works it out
//! from the host's settings, the planet's seed and the last tick it heard of.
//!
//! ```text
//!   host / alone ──► Server::wind_of_player ─┐
//!   a guest ───────► the window's own field ─┴─► WindSeen
//!                         │
//!                         └─► "Wind: 87 px/s right (gust x1.12, height 60%, shelter 0%) | storm, 2:13 left (auto)"
//! ```
//!
//! **The window's own wind** ([`Session::follow_wind`], [`Session::own_wind`]; slice 4). What a window draws from the
//! wind (grass, rain, streaks) asks the window's own field: the shared formula with a shelter map of the window's own
//! copy of the world. So it costs the server nothing, works the same for a guest, and shows the roofs and walls that
//! this window shows. The map is made when it is first needed after a world was loaded or joined, then kept up as
//! chunks change. Local sources (scripts) aren't in it: only the server knows those.

use super::{ME, ServerRead, Session};
use sa_scenarios::Weather;
use sa_server::wind::{WeatherForce, WindModel, WindSeen, WindStats};
use sa_server::{PLAYER_H, PLAYER_W};
use sa_sim::wind::{ShelterMap, WindField, WindSample};

/// The window's own map of what shelters (see the file header).
#[derive(Clone, Debug, Default)]
pub(super) struct OwnWind {
    /// The map, and the world (`Session::generation`) and tick it was last brought up to date for.
    map: Option<ShelterMap>,
    generation: u32,
    time: u64,
}

/// A scenario's `weather:` line as the setting it stands for.
pub(super) fn scenario_weather(w: Weather) -> WeatherForce {
    match w {
        Weather::Auto => WeatherForce::Auto,
        Weather::Calm => WeatherForce::Calm,
        Weather::Breezy => WeatherForce::Breezy,
        Weather::Windy => WeatherForce::Windy,
        Weather::Storm => WeatherForce::Storm,
        Weather::Drizzle => WeatherForce::Drizzle,
        Weather::HeavyStorm => WeatherForce::HeavyStorm,
    }
}

impl Session {
    /// The world's own clock, in ticks: `Server::world_time`. A guest: the host's tick in its last `Players` message,
    /// which is the same number today. Wind, weather and anything drawn from them (grass, rain) ask this, never the tick.
    pub fn world_time(&self) -> u64 {
        self.srv().map_or(self.last_tick, ServerRead::world_time)
    }

    /// The wind at the middle of our player (a rider: at the seat).
    pub fn wind_seen(&self) -> WindSeen {
        self.srv()
            .and_then(|s| s.wind_of_player(ME))
            .unwrap_or_else(|| self.guest_wind())
    }

    /// Bring this window's own shelter map up to date with its own copy of the world. Call it after the ticks, before
    /// [`Session::own_wind`]; it does nothing between ticks, and nothing at all while no weather blows.
    pub fn follow_wind(&mut self) {
        let (time, generation) = (self.world_time(), self.generation);
        let weather = self.tuning().weather_at(self.world.seed(), time);
        let own = &mut self.own_wind;
        if own.generation != generation {
            own.map = None; // another world: its chunks' change counters mean nothing for this map
        }
        // (Rain needs the map too, also in a drizzle with no wind.)
        if weather.base_px_s == 0.0 && weather.rain == 0.0 {
            own.generation = generation;
            return; // (a map that catches up later is exactly the map that kept up)
        }
        match &mut own.map {
            Some(_) if own.time == time => {}
            Some(map) => {
                map.update(&self.world);
            }
            None => own.map = Some(ShelterMap::of(&self.world)),
        }
        (own.generation, own.time) = (generation, time);
    }

    /// The wind as this window works it out for itself, on its latest tick (see the file header). Without
    /// [`Session::follow_wind`] nothing shelters.
    pub fn own_wind(&self) -> WindField<'_> {
        let t = self.tuning();
        let (seed, time) = (self.world.seed(), self.world_time());
        WindField {
            rules: t.field_rules(seed, self.world.size()),
            weather: t.weather_at(seed, time),
            time,
            sources: &[],
            shelter: self.own_shelter().filter(|_| t.wind.shelter),
        }
    }

    /// The window's own map of what is solid (None before [`Session::follow_wind`] had a reason to make one).
    pub fn own_shelter(&self) -> Option<&ShelterMap> {
        let own = &self.own_wind;
        own.map
            .as_ref()
            .filter(|_| own.generation == self.generation)
    }

    /// The wind at our player as this window works it out.
    fn guest_wind(&self) -> WindSeen {
        let me = self.me();
        let (x, y) = (me.x + PLAYER_W as f64 / 2.0, me.y + PLAYER_H as f64 / 2.0);
        let field = self.own_wind();
        WindSeen {
            time: field.time,
            weather: field.weather,
            at: field.at(x, y),
            air: self.tuning().air_density_at_y(y),
            most_change: None, // a guest's ticks may skip, so a jump here proves nothing
            stats: WindStats::default(),
        }
    }

    /// The wind (`dx`, `dy`) px from the middle of our player, asked of the server (None for a guest): the harness's
    /// `WindAt` check.
    pub fn wind_from_player(&self, dx: f64, dy: f64) -> Option<WindSample> {
        let me = self.me();
        let x = me.x + PLAYER_W as f64 / 2.0 + dx;
        let y = me.y + PLAYER_H as f64 / 2.0 + dy;
        self.read(move |s| s.wind_at(x, y))
    }

    /// The sideways speeds (px/s, right +) of every pixel flying now, asked of the server (none for a guest): the
    /// harness's `FlyingSpeedX` check.
    pub fn flying_speeds_x(&self) -> Vec<f64> {
        self.read(|s| s.particles().iter().map(|p| p.vx).collect())
            .unwrap_or_default()
    }

    /// F3's and the report's wind line (see the file header).
    pub fn wind_line(&self) -> String {
        let t = self.tuning();
        if t.wind.model == WindModel::Off {
            return "Wind: off (F5 > Wind)".into();
        }
        let line = wind_words(&self.wind_seen(), t.weather.force);
        match (self.srv(), self.own_shelter()) {
            (Some(_), _) => line,
            (None, Some(_)) => format!("{line} | as this window works it out"),
            (None, None) => format!("{line} | as this window works it out, without shelter"),
        }
    }
}

/// The line itself: how hard it blows here and why, then the weather and how long it lasts.
fn wind_words(w: &WindSeen, force: WeatherForce) -> String {
    let at = &w.at;
    let mut line = match at.speed() {
        s if s < 0.05 => "Wind: none here".to_string(),
        s if at.vy.abs() > at.vx.abs() => {
            let way = if at.vy < 0.0 { "up" } else { "down" };
            format!("Wind: {s:.0} px/s {way}")
        }
        s => {
            let way = if at.vx > 0.0 { "right" } else { "left" };
            format!("Wind: {s:.0} px/s {way}")
        }
    };
    if at.base_px_s != 0.0 {
        // "sheltered 0%" = in the open, 100% = under a roof: the same way round as people say it.
        line += &format!(
            " (gust x{:.2}, height {:.0}%, sheltered {:.0}%)",
            at.gust,
            at.height * 100.0,
            (1.0 - at.shelter) * 100.0
        );
    }
    if w.air <= 0.0 {
        line += " in space: no air to push with";
    }
    line = line + " | " + &weather_words(w, force);
    let st = &w.stats;
    if st.bodies + st.players > 0 {
        // Slice 2: what it pushes this tick, and the hardest push in g (a loose block slides at about 0.7 g).
        line += &format!(
            " | pushes {} bodies (up to {:.2} g), {} players",
            st.bodies,
            st.hardest / sa_server::ONE_G_PX,
            st.players
        );
    }
    line
}

/// What the button that skips a change of weather says it will do, and whether there is one to skip (slice 4c; F5 >
/// Wind, right under the weather picker).
pub fn skip_words(w: &WindSeen) -> (bool, String) {
    let now = &w.weather;
    if now.change_left == 0 {
        return (false, "Nothing is changing, so nothing to skip.".into());
    }
    let (to, s) = (now.state.name(), now.change_left.div_ceil(60));
    (true, format!("Now {to} for everyone, not in {s} s."))
}

/// "storm, 2:13 left (auto)", "breezy (held)", "storm to calm 40%, done in 1:12 (held)": how far a change has got and
/// how long it still takes, so people can see that big changes take longer.
pub fn weather_words(w: &WindSeen, force: WeatherForce) -> String {
    let now = &w.weather;
    let clock = |ticks: u64| format!("{}:{:02}", ticks / 3600, ticks / 60 % 60);
    let mut out = now.state.name().to_string();
    if now.blend < 1.0 {
        let from = now.from.name();
        let (share, left) = (now.blend * 100.0, clock(now.change_left));
        out = format!("{from} to {out} {share:.0}%, done in {left}");
    }
    if let Some(left) = now.ticks_left {
        out += &format!(", {} left", clock(left));
    }
    let who = if force == WeatherForce::Auto {
        "auto"
    } else {
        "held"
    };
    out + " (" + who + ")"
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_net::{DebugCmd, TuneValue};
    use sa_sim::wind::WeatherState;
    use std::path::PathBuf;

    fn start(scenario: &str) -> Session {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        Session::start(dir, scenario).0
    }

    fn set(s: &mut Session, key: &str, value: TuneValue) {
        s.debug(DebugCmd::Set {
            key: key.into(),
            value,
        });
    }

    /// A scenario with no `weather:` line is calm; `default` says auto; a line of its own starts that weather at once.
    #[test]
    fn a_scenario_starts_in_its_own_weather() {
        let mut s = start("sand-bed");
        s.update(0.1, Default::default());
        assert_eq!(s.tuning().weather.force, WeatherForce::Calm);
        assert_eq!(s.wind_seen().at, WindSample::NONE);
        assert_eq!(s.wind_line(), "Wind: none here | calm (held)");
        assert_eq!(start("default").tuning().weather.force, WeatherForce::Auto);
        let mut sc = s.scenario.clone();
        sc.weather = Weather::HeavyStorm;
        assert!(sa_scenarios::to_text(&sc).contains("heavy_storm"));
        s.load("stormy".into(), sc);
        s.update(0.1, Default::default());
        let w = s.wind_seen();
        assert_eq!(
            (w.weather.state, w.weather.blend),
            (WeatherState::HeavyStorm, 1.0)
        );
        assert_eq!(w.weather.base_px_s.abs(), 200.0, "at once, no easing in");
    }

    /// What a guest's window works out by itself is the host's wind, less the shelter it can't know yet.
    #[test]
    fn a_window_works_out_the_same_wind_by_itself() {
        let mut s = start("sand-bed");
        set(&mut s, "wind.shelter", TuneValue::Bool(false));
        set(&mut s, "weather.force", TuneValue::Choice("Storm".into()));
        for _ in 0..30 {
            s.update(0.1, Default::default());
            let (host, own) = (s.wind_seen(), s.guest_wind());
            assert_eq!((host.at, host.weather), (own.at, own.weather));
        }
        assert!(s.wind_seen().at.vx != 0.0);
        let line = s.wind_line();
        assert!(
            line.contains("calm to storm")
                && line.contains(", done in 1:5")
                && line.contains("(held)"),
            "{line}"
        );
        set(&mut s, "wind.model", TuneValue::Choice("Off".into()));
        s.update(0.1, Default::default());
        assert_eq!(s.wind_line(), "Wind: off (F5 > Wind)");
    }
}
