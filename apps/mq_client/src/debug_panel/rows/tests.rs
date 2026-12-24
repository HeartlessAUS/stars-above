//! Windowless tests for the F5 rows (Spike 1 bridge, plan G-0025 T4): they read the tabs' source code, so they need
//! no window. Every key a tab names exists; no key is placed twice; every row is hand-placed or generated under More
//! (the counts are printed for the bridge report); and no tab still spells out a setting's label itself (so labels,
//! ranges and warnings can only come from the table).

use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// The source of every file that draws F5 tabs (name, text).
const SOURCES: [(&str, &str); 8] = [
    ("debug_panel.rs", include_str!("../../debug_panel.rs")),
    ("particles_tab.rs", include_str!("../particles_tab.rs")),
    ("ship_tab.rs", include_str!("../ship_tab.rs")),
    ("groundwork_tab.rs", include_str!("../groundwork_tab.rs")),
    ("water_tab.rs", include_str!("../water_tab.rs")),
    ("space_tab.rs", include_str!("../space_tab.rs")),
    ("net_window.rs", include_str!("../../net_window.rs")),
    ("floating_tab.rs", include_str!("../floating_tab.rs")), // M3 run 6a (F1)
];

/// The keys passed to `row(`, `row_box(` and `row_scaled(` in `text` (the first string literal after each call).
fn keys_named_in(text: &str) -> Vec<String> {
    let mut keys = Vec::new();
    for call in ["row(", "row_box(", "row_scaled("] {
        let mut from = 0;
        while let Some(at) = text[from..].find(call) {
            let start = from + at + call.len();
            from = start;
            // Only a call, not `fn row(` itself or a longer name ending in `row(` (e.g. `place_row(`).
            let before = text[..start - call.len()].chars().last().unwrap_or(' ');
            if before.is_alphanumeric()
                || before == '_'
                || text[..start].ends_with(&format!("fn {call}"))
            {
                continue;
            }
            let rest = &text[start..text.len().min(start + 120)];
            if let Some(q) = rest.find('"') {
                let key = rest[q + 1..].split('"').next().unwrap_or("");
                keys.push(key.to_string());
            }
        }
    }
    keys
}

/// Every hand-placed key in every tab file.
fn placed_keys() -> Vec<String> {
    SOURCES
        .iter()
        .flat_map(|(_, text)| keys_named_in(text))
        .collect()
}

#[test]
fn every_key_a_tab_names_exists_and_is_placed_once() {
    let mut seen = BTreeSet::new();
    for key in placed_keys() {
        assert!(
            tuning_table::row(&key).is_some(),
            "a tab names '{key}', which the table doesn't have"
        );
        assert!(seen.insert(key.clone()), "'{key}' is drawn twice");
    }
}

/// Every row is either hand-placed or generated under More; the counts per tab are printed for the report.
#[test]
fn every_row_is_hand_placed_or_generated() {
    let placed: BTreeSet<String> = placed_keys().into_iter().collect();
    let mut per_tab: BTreeMap<&str, (usize, Vec<&str>)> = BTreeMap::new();
    for r in tuning_table::rows() {
        let entry = per_tab.entry(r.tab).or_default();
        if placed.contains(r.key) {
            entry.0 += 1;
        } else {
            entry.1.push(r.key);
        }
    }
    let generated: usize = per_tab.values().map(|(_, g)| g.len()).sum();
    println!(
        "{} rows: {} hand-placed, {generated} generated under More",
        tuning_table::rows().len(),
        placed.len()
    );
    for (tab, (n, more)) in &per_tab {
        println!("  {tab}: {n} hand-placed, More: {more:?}");
    }
    assert_eq!(placed.len() + generated, tuning_table::rows().len());
}

/// No tab spells out a setting's label in its own code any more (it would be a hand-made widget the table doesn't
/// drive: its own range, its own words).
#[test]
fn no_tab_spells_out_a_settings_label() {
    for (file, text) in SOURCES {
        for r in tuning_table::rows() {
            let literal = format!("\"{}\"", r.label);
            assert!(
                !text.contains(&literal),
                "{file} still has the label of '{}': {literal}",
                r.key
            );
        }
    }
}

#[test]
fn the_panels_tabs_are_the_tables_tabs() {
    // The server's settings table names the F5 tabs its rows live on. The visual bench's Look tab (G-0028) holds YOUR
    // window's settings, never the server's, so the table has no rows for it (and sa_server stays untouched by a
    // drawing-only change). Tabs are append only (a tab's number is its place), so Look sits at 14 and M3 run 6a's
    // Floating tab, the table's 15th, comes after it: the panel's tabs without Look are exactly the table's tabs.
    let tabs = super::super::TABS;
    let server = tuning_table::F5_TABS;
    let without_look: Vec<&str> = tabs.iter().copied().filter(|t| *t != "Look").collect();
    assert_eq!(without_look, server.to_vec());
    assert_eq!(tabs[14], "Look", "Look keeps its number (append only)");
}

/// M3 run 6a (F1): every floating, flooding, digging and sinking row has a hand-made place on the Floating tab, none
/// is left under "More" or shown on another tab.
#[test]
fn every_floating_row_is_on_the_floating_tab() {
    let floating_tab = keys_named_in(include_str!("../floating_tab.rs"));
    for r in tuning_table::rows() {
        if r.key.starts_with("floating.") {
            assert_eq!(r.tab, "Floating", "{} is on the {} tab", r.key, r.tab);
            assert!(
                floating_tab.iter().any(|k| k == r.key),
                "{} has no place on the Floating tab",
                r.key
            );
        }
    }
}

/// Plan G-0045 slice 5 (the F5 rows' final pass): every "one kind of body" row (`bodies.*`) has a hand-made place on
/// the Floating tab, in its own group ("Rafts, chunks and other bodies"), none left under "More" at the tab's bottom.
#[test]
fn every_bodies_row_is_in_the_floating_tabs_bodies_group() {
    let text = include_str!("../floating_tab.rs");
    let group = text
        .split("fn bodies_rows(")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .expect("floating_tab.rs has a bodies_rows group");
    let placed = keys_named_in(group);
    for r in tuning_table::rows() {
        if r.key.starts_with("bodies.") {
            assert_eq!(r.tab, "Floating", "{} is on the {} tab", r.key, r.tab);
            assert!(
                placed.iter().any(|k| k == r.key),
                "{} isn't in the Floating tab's bodies group",
                r.key
            );
        }
    }
}

/// M3 run 6a (F1): the tab rows fit the panel: at most three rows, and every tab's name, at the default UI font's
/// 7 px a letter (16 px ProggyClean, see `TABS`' comment), fits its button with room to spare.
#[test]
fn every_tab_label_fits_its_button() {
    let rows = super::super::TABS
        .len()
        .div_ceil(super::super::TABS_PER_ROW);
    assert!(rows <= 3, "{rows} rows of tabs: the panel has room for 3");
    let button = (super::super::PANEL_SIZE.x - 12.0) / super::super::TABS_PER_ROW as f32;
    for name in super::super::TABS {
        let width = name.chars().count() as f32 * 7.0;
        assert!(
            width + 2.0 <= button,
            "{name}: {width} px in a {button} px button"
        );
    }
}

/// M3 run 6a (F1): every Floating tab label (with its "(!)") fits the label column ([`LABEL_W`]: 255 px, less the
/// slider's start and the scrollbar: 33 letters at 7 px), so none is cut off on the right (thirteen were longer
/// before run 6a and were shortened; the first limit, 36, was too generous when checked in a real window).
#[test]
fn floating_labels_fit_the_label_column() {
    // M3 run 6a (F1), measured in a real window: a slider's label starts about 20 px into the column, and the
    // Floating tab is taller than the panel, so its scrollbar takes the column's last few px too: 236 px are left,
    // 33 letters at 7 px (16 px ProggyClean).
    let most = ((super::super::LABEL_W - 20.0) / 7.0) as usize;
    for r in tuning_table::rows().iter().filter(|r| r.tab == "Floating") {
        let label = label_of(r);
        assert!(
            label.chars().count() <= most,
            "{}: '{label}' is {} letters (room for {most})",
            r.key,
            label.chars().count()
        );
    }
}

/// Fix run 8 (E-0040): the same limit as [`floating_labels_fit_the_label_column`] on EVERY tab's settings (run 6a
/// saw Water tab labels run past the column and get cut off). Tick boxes put their label at the same column (half
/// the panel), so one limit covers sliders, tick boxes and drop-downs. Every label too long is listed at once.
#[test]
fn every_tab_label_fits_the_label_column() {
    let most = ((super::super::LABEL_W - 20.0) / 7.0) as usize;
    let long: Vec<String> = (tuning_table::rows().iter())
        .map(|r| (r.key, r.tab, label_of(r)))
        .filter(|(_, _, label)| label.chars().count() > most)
        .map(|(key, tab, label)| format!("{tab} {key}: '{label}' ({})", label.chars().count()))
        .collect();
    assert!(
        long.is_empty(),
        "{} labels longer than {most} letters:\n{}",
        long.len(),
        long.join("\n")
    );
}

#[test]
fn a_risky_row_always_shows_its_mark_once() {
    for r in tuning_table::rows() {
        let label = label_of(r);
        assert_eq!(
            label.contains("(!)"),
            r.risk.is_some() || r.label.contains("(!)"),
            "{}",
            r.key
        );
        assert!(label.matches("(!)").count() <= 1, "{}: {label}", r.key);
    }
}

#[test]
fn help_wraps_at_spaces_within_the_width() {
    let lines = wrap("one two three four five six seven", 9);
    assert_eq!(lines, vec!["one two", "three", "four five", "six seven"]);
    for r in tuning_table::rows() {
        assert!(
            wrap(r.help, FOOTER_CHARS)
                .iter()
                .all(|l| l.chars().count() <= FOOTER_CHARS || !l.contains(' '))
        );
    }
}
