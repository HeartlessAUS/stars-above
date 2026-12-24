//! The harness flag `--cargo-model today|rooms-take-grains` (plan G-0056 "room cargo").
//!
//! **What it's for.** Room cargo changes what happens to grains that reach a room's opening (they fall in instead of
//! piling up on it), with the old behaviour kept selectable (setting `cargo.model`). With `--cargo-model today` every
//! script runs with `Debug(Set(key: "cargo.model", value: Choice("Today")))` before its own first step, so every
//! script written before room cargo must print exactly main's fingerprint: the proof that the old behaviour is kept
//! whole. (Report replays get it too: the harness hands a script's settings to a replay's own server.)

use sa_harness::Step;
use sa_net::{DebugCmd, TuneValue};

/// The flag's name.
pub const FLAG: &str = "--cargo-model";

/// The step `--cargo-model <name>` asks for, if the flag is there: `today` or `rooms-take-grains` (the default). A
/// missing or unknown name is refused with the reason.
pub fn cargo_model_step(args: &[String]) -> Result<Option<Step>, String> {
    let Some(i) = args.iter().position(|a| a == FLAG) else {
        return Ok(None);
    };
    let choice = match args.get(i + 1).map(String::as_str) {
        Some("today") => "Today",
        Some("rooms-take-grains") => "RoomsTakeGrains",
        other => {
            return Err(format!(
                "{FLAG} needs today or rooms-take-grains, not {other:?}"
            ));
        }
    };
    Ok(Some(Step::Debug(DebugCmd::Set {
        key: "cargo.model".into(),
        value: TuneValue::Choice(choice.into()),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(text: &str) -> Vec<String> {
        text.split(' ').map(String::from).collect()
    }

    /// `--cargo-model today` gives one Set step; no flag, no step; a wrong or missing name is refused; and both names
    /// are real options of the real setting (the server would refuse a misspelt one).
    #[test]
    fn the_cargo_model_flag_makes_one_set_step_the_server_takes() {
        assert!(cargo_model_step(&args("--all")).unwrap().is_none());
        assert!(cargo_model_step(&args("--cargo-model sideways")).is_err());
        assert!(cargo_model_step(&args("--cargo-model")).is_err());
        for name in ["today", "rooms-take-grains"] {
            let Some(Step::Debug(DebugCmd::Set { key, value })) =
                cargo_model_step(&args(&format!("--all {FLAG} {name}"))).unwrap()
            else {
                panic!("no Set step for {name}");
            };
            let mut t = sa_server::Tuning::default();
            assert!(t.set_key(&key, value).is_ok(), "{name}");
            let today = name == "today";
            assert_eq!(t.cargo.model == sa_server::CargoModel::Today, today);
        }
    }
}
