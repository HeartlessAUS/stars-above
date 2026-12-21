//! Windowless tests for the F5 rows (Spike 1 bridge, plan G-0025 T4): they read the tabs' source code, so they need
//! no window. Every key a tab names exists; no key is placed twice; every row is hand-placed or generated under More
//! (the counts are printed for the bridge report); and no tab still spells out a setting's label itself (so labels,
//! ranges and warnings can only come from the table).

use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// The source of every file that draws F5 tabs (name, text).
const SOURCES: [(&str, &str); 7] = [
    ("debug_panel.rs", include_str!("../../debug_panel.rs")),
    ("particles_tab.rs", include_str!("../particles_tab.rs")),
    ("ship_tab.rs", include_str!("../ship_tab.rs")),
    ("groundwork_tab.rs", include_str!("../groundwork_tab.rs")),
    ("water_tab.rs", include_str!("../water_tab.rs")),
    ("space_tab.rs", include_str!("../space_tab.rs")),
    ("net_window.rs", include_str!("../../net_window.rs")),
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
    // The server's settings table names the F5 tabs its rows live on. The visual bench's Look tab (G-0028) comes after
    // them: it holds YOUR window's settings, never the server's, so the table has no rows for it (and sa_server stays
    // untouched by a drawing-only change).
    let tabs = super::super::TABS;
    let server = tuning_table::F5_TABS;
    assert_eq!(&tabs[..server.len()], &server[..]);
    assert_eq!(&tabs[server.len()..], &["Look"]);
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
