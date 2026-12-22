//! The harness flag `--body-model today|by-shape` (plan G-0045 "one kind of body").
//!
//! **What it's for.** G-0045 moves "which bodies get rooms, walking aboard and digging" from "made as a ship" to
//! "what the body is", one slice at a time, with the old answers kept selectable (setting `bodies.model`). With
//! `--body-model today` every script runs with `Debug(Set(key: "bodies.model", value: Choice("Today")))` before its
//! own first step, so every script written before G-0045 must print exactly main's fingerprint: the proof that the
//! old behaviour is kept whole. (In slice 1 both models give the same answers, so both flags give main's
//! fingerprints.)

use sa_harness::Step;
use sa_net::{DebugCmd, TuneValue};

/// The flag's name.
pub const FLAG: &str = "--body-model";

/// The step `--body-model <name>` asks for, if the flag is there: `today` or `by-shape` (the default model). A
/// missing or unknown name is refused with the reason.
pub fn body_model_step(args: &[String]) -> Result<Option<Step>, String> {
    let Some(i) = args.iter().position(|a| a == FLAG) else {
        return Ok(None);
    };
    let name = args.get(i + 1).map(String::as_str);
    let choice = match name {
        Some("today") => "Today",
        Some("by-shape") => "ByShape",
        other => return Err(format!("{FLAG} needs today or by-shape, not {other:?}")),
    };
    Ok(Some(Step::Debug(DebugCmd::Set {
        key: "bodies.model".into(),
        value: TuneValue::Choice(choice.into()),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(text: &str) -> Vec<String> {
        text.split(' ').map(String::from).collect()
    }

    /// `--body-model today` gives the Set step with the model's RON name; no flag, no step; a wrong name is refused.
    #[test]
    fn the_body_model_flag_makes_one_set_step() {
        let step = body_model_step(&args("--all --body-model today")).unwrap();
        let want = Step::Debug(DebugCmd::Set {
            key: "bodies.model".into(),
            value: TuneValue::Choice("Today".into()),
        });
        assert_eq!(format!("{step:?}"), format!("{:?}", Some(want)));
        assert!(body_model_step(&args("--all")).unwrap().is_none());
        assert!(body_model_step(&args("--body-model sideways")).is_err());
        assert!(body_model_step(&args("--body-model")).is_err());
    }

    /// The step's value names a real option of the real setting (the server would refuse a misspelt one).
    #[test]
    fn the_names_are_the_settings_options() {
        for name in ["today", "by-shape"] {
            let Some(Step::Debug(DebugCmd::Set { key, value })) =
                body_model_step(&args(&format!("{FLAG} {name}"))).unwrap()
            else {
                panic!("no Set step for {name}");
            };
            let mut t = sa_server::Tuning::default();
            assert!(t.set_key(&key, value).is_ok(), "{name}");
        }
    }
}
