//! The harness flag `--loose-rules today|new` (I-0161 run 2, plan G-0058: bodies meet water, grains and debris).
//!
//! **What it's for.** Run 2 adds the missing rules for bodies meeting loose stuff, one slice at a time (S1 grains
//! give way; S2-S4 add theirs to [`TODAY`]), each with its old behaviour kept as a "today" choice. With
//! `--loose-rules today` every script runs with a `Debug(Set(..))` step per rule, putting each back to today, before
//! its own first step, so every script written before run 2 must print exactly main's fingerprint: the proof that the
//! old behaviour is kept whole. `--loose-rules new` adds nothing (the defaults are the new rules).

use sa_harness::Step;
use sa_net::{DebugCmd, TuneValue};

/// The flag's name.
pub const FLAG: &str = "--loose-rules";

/// One rule's "today" value: a choice's name, a switch's state or a number.
#[derive(Clone, Copy, Debug)]
pub enum Old {
    Choice(&'static str),
    Switch(bool),
    Number(f64),
}

/// Every run 2 rule's "today" value, in the order the slices added them. A later slice appends its rows.
pub const TODAY: &[(&str, Old)] = &[
    ("bodies.grains", Old::Choice("Today")), // S1: loose grains are solid ground to every body
    // S1 (main's decision on pillar-by-sinking-ship): heavy particles stopping in water go to the surface again.
    ("particles.heavy_sink_in_water", Old::Switch(false)),
    // S1 finish: the fastest piece anywhere sets one substep count for the whole planet again.
    ("bodies.fast_step_apart", Old::Switch(false)),
    // S1 finish: a grain underfoot lifts a player aboard 3 px into the heap on their head again.
    ("floating.aboard.lift_headroom", Old::Switch(false)),
    // S2: what has settled is ground for good again, and two bodies that meet go on together (no bounce).
    ("bodies.knock_loose", Old::Switch(false)),
    ("bodies.bounce", Old::Number(0.0)),
    // S3: water slows a fast body by the share of it under water alone, and splashes fly straight back.
    ("floating.water_meet", Old::Choice("Today")),
    ("particles.splash_way", Old::Choice("BackFan")),
];

/// The steps `--loose-rules <name>` asks for: one `Set` per row of [`TODAY`] for `today`, none for `new`. A missing
/// or unknown name is refused with the reason.
pub fn loose_rules_steps(args: &[String]) -> Result<Vec<Step>, String> {
    let Some(i) = args.iter().position(|a| a == FLAG) else {
        return Ok(Vec::new());
    };
    match args.get(i + 1).map(String::as_str) {
        Some("today") => Ok(TODAY
            .iter()
            .map(|&(key, old)| {
                let value = match old {
                    Old::Choice(name) => TuneValue::Choice(name.into()),
                    Old::Switch(on) => TuneValue::Bool(on),
                    Old::Number(n) => TuneValue::Float(n),
                };
                Step::Debug(DebugCmd::Set {
                    key: key.into(),
                    value,
                })
            })
            .collect()),
        Some("new") => Ok(Vec::new()),
        other => Err(format!("{FLAG} needs today or new, not {other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(text: &str) -> Vec<String> {
        text.split(' ').map(String::from).collect()
    }

    /// `--loose-rules today` gives one Set step per rule; `new` and no flag give none; a wrong name is refused.
    #[test]
    fn the_loose_rules_flag_makes_one_set_step_per_rule() {
        let steps = loose_rules_steps(&args("--all --loose-rules today")).unwrap();
        assert_eq!(steps.len(), TODAY.len());
        let want = Step::Debug(DebugCmd::Set {
            key: "bodies.grains".into(),
            value: TuneValue::Choice("Today".into()),
        });
        assert_eq!(format!("{:?}", steps[0]), format!("{want:?}"));
        assert!(loose_rules_steps(&args("--all")).unwrap().is_empty());
        assert!(
            loose_rules_steps(&args("--loose-rules new"))
                .unwrap()
                .is_empty()
        );
        assert!(loose_rules_steps(&args("--loose-rules sideways")).is_err());
        assert!(loose_rules_steps(&args("--loose-rules")).is_err());
    }

    /// Every row names a real option of a real setting (the server would refuse a misspelt one).
    #[test]
    fn every_row_is_a_real_setting_and_option() {
        for step in loose_rules_steps(&args("--loose-rules today")).unwrap() {
            let Step::Debug(DebugCmd::Set { key, value }) = step else {
                panic!("not a Set step");
            };
            let mut t = sa_server::Tuning::default();
            assert!(t.set_key(&key, value).is_ok(), "{key}");
        }
    }
}
