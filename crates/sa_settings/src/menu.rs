//! # Scenario menu settings (plan G-0029, idea I-0112)
//!
//! Category **Scenario menu**: window settings only (they change what THIS window shows and which keys do what, never
//! the world, the server or a save). The menu itself is `apps/mq_client/src/scenario_menu_view.rs` (drawing and keys)
//! and `sa_client` `scenario_menu.rs` (its rules). Favourites and recent are kept here so they survive a restart; the
//! ☆ on each row and every load change them for you.

use crate::{SettingDef, Value};

/// The favourites a fresh settings file starts with: the 9 Hearty is most likely to want (plan G-0029). Number keys
/// 1–9 load them in this order while F3 is on.
pub const DEFAULT_FAVOURITES: [&str; 9] = [
    "default",
    "visual-bench",
    "launch-pad",
    "orbit-lab",
    "float-boat",
    "sea",
    "sand-bed",
    "test-bench",
    "whole-planet",
];

/// The Scenario menu settings and its key (chained into [`crate::spike0_defs`]).
pub(crate) fn menu_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "keys.scenario_menu",
            category: "Scenario menu",
            label: "Open the scenario menu",
            help: "Opens and closes the scenario menu: every scenario by category, with search, favourites and recent. While it's open, typing goes to its search box, not to the game.",
            default: Value::Choice("F1".into()),
            range: None,
            choices: crate::KEY_NAMES,
            risk: Some(
                "A letter here can't be typed into the menu's search (it closes the menu instead), and it still does its game job while the menu is shut.",
            ),
        },
        SettingDef {
            key: "menu.pause_game",
            category: "Scenario menu",
            label: "Pause while the menu is open",
            help: "Stops the world while you choose (only when you play alone: a world you host keeps running for your guests, and a guest can't pause the host).",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "menu.number_keys",
            category: "Scenario menu",
            label: "Number keys (with F3 on)",
            help: "favourites: 1-9 load your 9 favourites (the star in the menu), 0 opens the menu. pages: the old way, 1-9 load from a page of 9 scenarios and 0 shows the next page.",
            default: Value::Choice("favourites".into()),
            range: None,
            choices: &["favourites", "pages"],
            risk: Some("pages: what each key loads changes whenever a scenario is added."),
        },
        SettingDef {
            key: "menu.favourites",
            category: "Scenario menu",
            label: "Favourite scenarios",
            help: "Your favourites, in number-key order (1 = the first). Changed by the star on each row of the menu.",
            default: Value::List(DEFAULT_FAVOURITES.iter().map(|s| s.to_string()).collect()),
            range: None,
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "menu.recent",
            category: "Scenario menu",
            label: "Recently loaded scenarios",
            help: "The scenarios you loaded last, newest first (the menu's Recent group). Kept for you; there's no need to edit it.",
            default: Value::List(Vec::new()),
            range: None,
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "menu.recent_count",
            category: "Scenario menu",
            label: "How many recent scenarios to keep",
            help: "How many scenarios the Recent group remembers (0 hides it).",
            default: Value::Int(5),
            range: Some((0.0, 20.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "menu.show_tags",
            category: "Scenario menu",
            label: "Show tags beside each row",
            help: "Shows each scenario's tags (which spike or milestone it came from, like spike-1 M2) beside its name. They're searchable either way.",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: None,
        },
    ]
}

#[cfg(test)]
mod tests {
    use crate::{Settings, Value, spike0_defs};

    /// The keys the window reads directly, not through a setting (`apps/mq_client/src/main.rs`): they can never be
    /// changed, so no key setting may default to one of them.
    const FIXED_KEYS: &[&str] = &[
        "F3", "Tab", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9",
    ];

    /// Plan G-0029: the menu key is F1, and F1 isn't any other key setting's default nor a fixed key, so it can't
    /// clash. (Ships share E, W, A and D with walking on purpose; this checks only the menu key.)
    #[test]
    fn the_menu_key_is_f1_and_nothing_else_uses_f1() {
        let s = Settings::new(spike0_defs());
        assert_eq!(s.choice("keys.scenario_menu"), "F1");
        let others: Vec<&str> = (s.defs().iter())
            .filter(|d| d.key.starts_with("keys.") && d.key != "keys.scenario_menu")
            .filter(|d| s.choice(d.key) == "F1")
            .map(|d| d.key)
            .collect();
        assert!(others.is_empty(), "F1 is also {others:?}");
        assert!(!FIXED_KEYS.contains(&"F1"));
    }

    /// No two KEY settings that open something (F-key defaults) share a default, and none of them is a fixed key.
    #[test]
    fn no_function_key_default_is_used_twice_or_fixed() {
        let s = Settings::new(spike0_defs());
        let mut seen = std::collections::BTreeMap::new();
        for d in s.defs().iter().filter(|d| d.key.starts_with("keys.")) {
            let k = s.choice(d.key);
            assert!(
                !FIXED_KEYS.contains(&k),
                "{} defaults to the fixed key {k}",
                d.key
            );
            if k.starts_with('F')
                && k.len() > 1
                && let Some(other) = seen.insert(k.to_string(), d.key)
            {
                panic!("{} and {other} both default to {k}", d.key);
            }
        }
    }

    /// Favourites and recent are lists that survive the settings file, on one line each; a wrong type is refused.
    #[test]
    fn favourites_and_recent_round_trip_through_the_file() {
        let mut s = Settings::new(spike0_defs());
        match s.get("menu.favourites") {
            Some(Value::List(l)) => assert_eq!(l.len(), 9),
            other => panic!("{other:?}"),
        }
        let favs = Value::List(vec!["sea".into(), "u-bend".into()]);
        s.set("menu.favourites", favs.clone()).unwrap();
        s.set("menu.recent", Value::List(vec!["tanks".into()]))
            .unwrap();
        assert!(s.set("menu.recent", Value::Int(3)).is_err());
        let text = s.to_ron();
        assert!(
            text.lines()
                .any(|l| l.contains("menu.favourites") && l.contains("u-bend")),
            "one line per setting:\n{text}"
        );
        let (back, warnings) = Settings::from_ron(spike0_defs(), &text);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(back.get("menu.favourites"), Some(&favs));
        assert_eq!(
            back.get("menu.recent"),
            Some(&Value::List(vec!["tanks".into()]))
        );
        // A damaged file still keeps the favourites line (read line by line, `recover.rs`).
        let damaged = text.replace("\"menu.recent\"", "\"menu.recent");
        let (d, w) = Settings::from_ron(spike0_defs(), &damaged);
        assert_eq!(w.len(), 1, "{w:?}");
        assert_eq!(d.get("menu.favourites"), Some(&favs));
    }
}
