//! # Settings for saving the world (M6, plan G-0018)
//!
//! Category **Saves**. Hearty chose the model (Q-0018): autosave when you quit, `run.cmd` continues your last save,
//! one save per world with 3 backups. Each of those is a setting here, so it can be switched off or changed.
//! The game (`apps/mq_client/src/world_saves.rs`) reads them; the saving itself is in `sa_client` and `sa_save`.

use crate::{SettingDef, Value};

/// The Saves settings (chained into [`crate::spike0_defs`]).
pub(crate) fn save_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "saves.autosave_on_quit",
            category: "Saves",
            label: "Save when you quit",
            help: "Closing the window (or pressing Esc) saves the world first, into saves/<world>.sav next to run.cmd.",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: Some("Off: quitting throws away everything since your last Save now."),
        },
        SettingDef {
            key: "saves.continue_last",
            category: "Saves",
            label: "Continue your last save",
            help: "Starting the game without a scenario carries on the world you saved last (saves/last.txt). Off: every start is a fresh world. Starting with --new always starts fresh.",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "saves.keep_backups",
            category: "Saves",
            label: "Keep backups",
            help: "How many older copies of each save to keep beside it (<world>.sav.1 is the one before the last save, .sav.2 the one before that…). Rename one to <world>.sav to go back to it.",
            default: Value::Int(3),
            range: Some((0.0, 20.0)),
            choices: &[],
            risk: Some("At 0 a bad save can't be undone: the old one is replaced straight away."),
        },
        SettingDef {
            key: "saves.autosave_minutes",
            category: "Saves",
            label: "Autosave every N minutes",
            help: "Also save while you play, every this many minutes (0 = only when you quit or press Save now). Each save takes a few milliseconds.",
            default: Value::Int(0),
            range: Some((0.0, 120.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "saves.whole_world",
            category: "Saves",
            label: "Save the whole world",
            help: "Save every chunk, not just the ones that changed since the world was made. The save then doesn't depend on world generation staying the same.",
            default: Value::Bool(false),
            range: None,
            choices: &[],
            risk: Some(
                "Much bigger saves (about half a megabyte instead of a few KB) that take longer to write.",
            ),
        },
    ]
}
