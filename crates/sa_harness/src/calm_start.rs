//! # Scripts start calm (Spike 1 M4)
//!
//! **What it's for.** The game gives a new `default` world and every save from before M4 the seed's own weather. A test
//! script written before there was wind must not get any: once wind pushes things, a storm the seed happened to roll
//! would move its results. So the harness starts EVERY script calm, whatever its scenario or save says, and a script
//! that wants wind asks for it: `Debug(Set(key: "weather.force", value: Choice("Storm")))`.
//!
//! ```text
//!   start_session ──► the scenario or save says auto? ──► "calm, at once" (three settings, on the first tick)
//!   Preset("…")   ──► a whole tuning, weather included ──► the script's own choice again right after it
//!   Load("…")     ──► the save says auto, the script never picked ──► calm again
//!   Replay        ──► a save from before the wind pushed anything ──► the wind pushes nothing in it (slice 2)
//! ```
//!
//! WHY as settings messages and not by reaching into the server: the recorder keeps messages, so a recording made by a
//! script replays with the same calm. (A `Replay` step's own session is left alone: it must have the weather it was
//! recorded with.)

use crate::Runner;
use sa_client::recorder::{Recording, StartPoint};
use sa_client::session::Session;
use sa_net::{DebugCmd, TuneValue};
use sa_server::wind::WeatherForce;

/// The setting that picks the weather.
const FORCE: &str = "weather.force";
const CHANGE: &str = "weather.change_s";

fn set(key: &str, value: TuneValue) -> DebugCmd {
    DebugCmd::Set {
        key: key.into(),
        value,
    }
}

/// Hook in `start_session`: calm from the first tick. Most scenarios say calm already: nothing is sent then.
pub(crate) fn start_calm(s: &mut Session) {
    let weather = s.tuning().weather;
    if weather.force == WeatherForce::Calm {
        return;
    }
    // With no change time the calm comes at once; then the change time is put back.
    s.debug(set(CHANGE, TuneValue::Float(0.0)));
    s.debug(set(FORCE, TuneValue::Choice("Calm".into())));
    s.debug(set(CHANGE, TuneValue::Float(weather.change_s)));
}

/// What a replay of a save from before the wind pushed anything needs (Spike 1 M4 slice 2): its wind blew the grass
/// about and nothing else, so it must push nothing now either, or an older report would no longer show its bug. Empty
/// for a newer save (whose storm may BE the bug), and for a recording that began from a scenario (nothing in it says
/// how old it is; only `default` has weather of its own).
pub(crate) fn as_before_the_push(rec: &Recording) -> Vec<DebugCmd> {
    let StartPoint::Save { bytes, .. } = &rec.start.point else {
        return Vec::new();
    };
    // The save's settings are text with every name in it, so a save that has never heard of a setting is older than it.
    let old = sa_save::SaveFile::from_bytes(bytes)
        .is_ok_and(|(file, _)| !file.tuning_ron.contains("player_model"));
    if !old {
        return Vec::new();
    }
    vec![
        set("wind.pushes", TuneValue::Choice("Nothing".into())),
        set("wind.players", TuneValue::Choice("Never".into())),
        set("wind.particles", TuneValue::Float(0.0)),
    ]
}

/// The weather a debug command picks, if it picks one.
pub(crate) fn weather_of(cmd: &DebugCmd) -> Option<TuneValue> {
    match cmd {
        DebugCmd::Set { key, value } if key == FORCE => Some(value.clone()),
        _ => None,
    }
}

impl Runner {
    /// Hook after a `Load` step (Spike 1 M4 slice 2): a save made before the calm above had reached the server (a
    /// script that starts from an older save and saves first thing) says auto again. Calm once more, unless the script
    /// itself picked a weather.
    pub(crate) fn calm_after_load(&self, s: &mut Session) {
        if self.weather.is_none() && s.tuning().weather.force == WeatherForce::Auto {
            start_calm(s);
        }
    }

    /// Hook after a `Preset` step: the preset's numbers, but the weather the script chose last (calm if it never did).
    pub(crate) fn keep_weather(&self, s: &mut Session) {
        let chosen = self.weather.clone();
        s.debug(set(
            FORCE,
            chosen.unwrap_or(TuneValue::Choice("Calm".into())),
        ));
    }
}

#[cfg(test)]
mod tests {
    use crate::{Runner, parse, start_session};
    use sa_server::wind::WeatherForce;
    use std::path::PathBuf;

    /// Run `script` and return the weather it ends in and the most wind there was at the player on any tick.
    fn run(script: &str) -> (WeatherForce, f64, Vec<String>) {
        let scenarios = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let script = parse(script).unwrap();
        let mut s = start_session(&script, &scenarios).unwrap();
        let mut runner = Runner::new(script);
        let mut most = 0.0f64;
        while runner.advance(&mut s) != crate::Advance::Done {
            most = most.max(s.wind_seen().weather.base_px_s.abs());
        }
        (s.tuning().weather.force, most, runner.report(&s).failures)
    }

    /// The `default` scenario says auto: a script on it is calm from its first tick to its last, also when it loads a
    /// preset before or during the run, and a preset doesn't take away a weather the script picked. (The seed is
    /// windy: with the harness's calm taken out, the first two cases see wind.)
    #[test]
    fn a_script_is_calm_unless_it_asks_for_wind() {
        for steps in [
            "Wait(120)",
            "Preset(\"defaults\"), Wait(60), Preset(\"defaults\"), Wait(3000)",
        ] {
            let (force, most, failures) =
                run(&format!("(scenario: \"default\", steps: [{steps}])"));
            assert_eq!((force, most), (WeatherForce::Calm, 0.0), "{steps}");
            assert!(failures.is_empty(), "{failures:?}");
        }
        let storm = "Debug(Set(key: \"weather.force\", value: Choice(\"Storm\")))";
        let steps = format!("{storm}, Wait(60), Preset(\"defaults\"), Wait(120)");
        let (force, most, _) = run(&format!("(scenario: \"default\", steps: [{steps}])"));
        assert_eq!(force, WeatherForce::Storm);
        assert!(most > 0.0);
    }
}
