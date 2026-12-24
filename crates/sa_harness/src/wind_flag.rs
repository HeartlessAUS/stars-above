//! The harness flag `--wind on|off` (Spike 1 M4).
//!
//! **What it's for.** `--wind off` runs every script with `Debug(Set(key: "wind.model", value: Choice("Off")))` before
//! its own first step. Calm weather must be exactly the same game as no wind at all, and every script written before
//! wind starts calm, so with the flag each of them must print exactly the line it prints without it. (Report replays
//! get it too: the harness hands a script's settings to a replay's own server.)

use sa_harness::Step;
use sa_net::{DebugCmd, TuneValue};

/// The flag's name.
pub const FLAG: &str = "--wind";

/// The step `--wind <on|off>` asks for, if the flag is there. A missing or unknown word is refused with the reason.
pub fn wind_step(args: &[String]) -> Result<Option<Step>, String> {
    let Some(i) = args.iter().position(|a| a == FLAG) else {
        return Ok(None);
    };
    let choice = match args.get(i + 1).map(String::as_str) {
        Some("on") => "On",
        Some("off") => "Off",
        other => return Err(format!("{FLAG} needs on or off, not {other:?}")),
    };
    Ok(Some(Step::Debug(DebugCmd::Set {
        key: "wind.model".into(),
        value: TuneValue::Choice(choice.into()),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_server::wind::WindModel;

    /// `--wind off` gives one Set step the real server takes; no flag, no step; a wrong or missing word is refused.
    #[test]
    fn the_wind_flag_makes_one_set_step_the_server_takes() {
        let args = |text: &str| -> Vec<String> { text.split(' ').map(String::from).collect() };
        assert!(wind_step(&args("--all")).unwrap().is_none());
        assert!(wind_step(&args("--wind sideways")).is_err());
        assert!(wind_step(&args("--wind")).is_err());
        for (word, model) in [("on", WindModel::On), ("off", WindModel::Off)] {
            let Some(Step::Debug(DebugCmd::Set { key, value })) =
                wind_step(&args(&format!("--all --wind {word}"))).unwrap()
            else {
                panic!("no Set step for {word}");
            };
            let mut t = sa_server::Tuning::default();
            assert!(t.set_key(&key, value).is_ok(), "{word}");
            assert_eq!(t.wind.model, model);
        }
    }
}
