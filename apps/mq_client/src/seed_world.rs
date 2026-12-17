//! # Your settings that seed a new world (Spike 1 bridge, plan G-0025 T5)
//!
//! **What it's for.** Some of YOUR settings (`settings.ron`, `sa_settings`) are really the world's choices, owned by
//! the server: where gravity's sideways push and driftmail go (`space.*`), which water rules run and how
//! (`water.*`), what placing a block into water does, and the simulation zone (`editing.place_into_liquid`,
//! `performance.*`). When a world starts (a new world, a load, a scenario) they're sent to the server as F5 changes,
//! exactly as if you'd changed them in the F5 panel; after that, F5 changes last for this world.
//!
//! ```text
//!   settings.ron ──(new world)──► every settings-table row with a `yours` key ──► DebugCmd::Set { key, value }
//!                                  (17 today: space 5, water 9, place into water, zone size, far chunks)
//! ```
//!
//! WHY one loop: before the bridge, three files (`space_settings.rs`, `water_settings.rs`, `groundwork.rs`) each had
//! a hand-written list. Now a row's `yours` key in the table (`sa_server` `tuning_table/`) is the whole link, so a new
//! seeding setting needs no code here.
//!
//! Not for a guest (the host decides) and not in agent mode (a test script sets what it needs itself, so the window
//! plays exactly like the headless run).
//!
//! How a setting's value becomes the row's: a choice by its F5 words (the setting's words are the row's option labels;
//! a test checks they match), an on/off choice as a switch, a whole number as it is. A word the row doesn't know
//! (impossible after `sa_settings` checks the file) sends the row's default.

use sa_client::session::{Role, Session};
use sa_net::{DebugCmd, TuneValue};
use sa_server::tuning_table::{self, Kind, TuningRow};
use sa_settings::{Settings, Value};

/// What this window remembers between frames.
#[derive(Default)]
pub struct SeedWorld {
    /// The world (session generation) the settings were last sent for.
    sent_for: Option<u32>,
}

impl SeedWorld {
    /// Once per frame, before the tick: send the seeding settings if this is a new world (see the file header).
    pub fn frame(&mut self, settings: &Settings, session: &mut Session, agent: bool) {
        if agent || session.role() == Role::Guest || self.sent_for == Some(session.generation) {
            return;
        }
        self.sent_for = Some(session.generation);
        for cmd in commands(settings) {
            session.debug(cmd);
        }
    }
}

/// Every seeding setting as a `Set` command, in table order.
fn commands(settings: &Settings) -> Vec<DebugCmd> {
    (tuning_table::rows().iter())
        .filter_map(|r| {
            let yours = r.yours?;
            Some(DebugCmd::Set {
                key: r.key.to_string(),
                value: value_of(r, settings.get(yours)),
            })
        })
        .collect()
}

/// The value a row gets from your setting's value (the row's default if they don't fit together).
fn value_of(r: &TuningRow, setting: Option<&Value>) -> TuneValue {
    match (&r.kind, setting) {
        (Kind::Choice { names, labels }, Some(Value::Choice(word))) => {
            match labels.iter().position(|l| l == word) {
                Some(i) => TuneValue::Choice(names[i].clone()),
                None => r.default_value(),
            }
        }
        (Kind::Bool, Some(Value::Choice(word))) if word == "on" || word == "off" => {
            TuneValue::Bool(word == "on")
        }
        (Kind::Bool, Some(Value::Bool(on))) => TuneValue::Bool(*on),
        (Kind::Int { .. }, Some(Value::Int(n))) => TuneValue::Int(*n),
        _ => r.default_value(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_settings::spike0_defs;

    /// The rows that seed, and their settings' definitions.
    fn seeding() -> Vec<(&'static TuningRow, sa_settings::SettingDef)> {
        let defs = spike0_defs();
        (tuning_table::rows().iter())
            .filter_map(|r| {
                let yours = r.yours?;
                let def = defs.iter().find(|d| d.key == yours);
                Some((
                    r,
                    def.unwrap_or_else(|| panic!("{}: no setting '{yours}'", r.key))
                        .clone(),
                ))
            })
            .collect()
    }

    /// 17 seeding settings (space 5, water 9, place into water, zone size, far chunks).
    #[test]
    fn seventeen_settings_seed_the_world() {
        let keys: Vec<&str> = seeding().iter().map(|(r, _)| r.key).collect();
        assert_eq!(keys.len(), 17, "{keys:?}");
        assert_eq!(keys.iter().filter(|k| k.starts_with("space.")).count(), 5);
        assert_eq!(keys.iter().filter(|k| k.starts_with("water.")).count(), 9);
    }

    /// Each seeding setting's choices or range equals its row's (on/off words ↔ a switch).
    #[test]
    fn each_settings_choices_or_range_equal_its_rows() {
        for (r, def) in seeding() {
            match &r.kind {
                Kind::Choice { labels, .. } => {
                    assert_eq!(def.choices, labels.as_slice(), "{}", r.key)
                }
                Kind::Bool => assert_eq!(def.choices, ["on", "off"], "{}", r.key),
                Kind::Int { min, max } => {
                    assert_eq!(def.range, Some((*min as f64, *max as f64)), "{}", r.key)
                }
                Kind::Float { .. } => panic!("{}: no float setting seeds the world yet", r.key),
            }
        }
    }

    /// Every setting's default sends its row's default, so a world started with untouched settings is the server's
    /// default world.
    #[test]
    fn the_settings_defaults_send_the_rows_defaults() {
        let settings = Settings::new(spike0_defs());
        let mut t = sa_server::Tuning::default();
        for cmd in commands(&settings) {
            let DebugCmd::Set { key, value } = &cmd else {
                panic!("only Set");
            };
            assert_eq!(
                Some(value),
                tuning_table::row(key).map(|r| r.default_value()).as_ref(),
                "{key}"
            );
            t.apply(cmd);
        }
        assert_eq!(t, sa_server::Tuning::default());
    }

    /// A changed setting reaches its row: words, on/off and numbers.
    #[test]
    fn a_changed_setting_reaches_the_world() {
        let mut settings = Settings::new(spike0_defs());
        settings
            .set("water.waves", Value::Choice("lively".into()))
            .unwrap();
        settings
            .set("water.currents", Value::Choice("off".into()))
            .unwrap();
        settings
            .set("performance.zone_radius", Value::Int(9))
            .unwrap();
        settings
            .set("space.drag_on", Value::Choice("every piece".into()))
            .unwrap();
        let mut t = sa_server::Tuning::default();
        for cmd in commands(&settings) {
            t.apply(cmd);
        }
        assert_eq!(t.water.waves, sa_net::WavesPreset::Lively);
        assert!(!t.water.currents);
        assert_eq!(t.zone.radius_tiles, 9);
        assert_eq!(t.space.drag_on, sa_net::DragOn::EveryPiece);
    }
}
