//! # A broken settings file never costs more than the broken line (outside review SV-06)
//!
//! **The bug.** `settings.ron` was read in one go: one typo (a missing quote, say) and EVERY setting fell back to
//! its default, and the next F3 press rewrote the file with only that one change, so all of the player's
//! customisations were gone for good. A setting from a newer build (unknown here) was dropped the same way.
//!
//! **What these tests hold the settings to:**
//! - one bad entry costs that entry only; every good one is kept, and the warning names the bad one;
//! - a setting this build doesn't know (a newer build's) is written back unchanged;
//! - before a file that couldn't be fully read is rewritten, the original is kept beside it
//!   (`settings.ron.broken-<code>`), so a hand edit is never lost;
//! - every setting the game's code reads by name is defined (a typo'd key would silently read 0 or off).
//!
//! Run: `cargo test -p sa_settings --test broken_files`. Files go to `target/agent/test-settings/`.

use sa_settings::{Settings, Value, spike0_defs};
use std::path::PathBuf;

/// A user's file with three changes, and one line missing its closing quote (the review's example).
const TYPO: &str = r#"// Stars Above settings
{
    "keys.jump": Choice("W"),
    "saves.keep_backups": Int(10),
    "camera.pan_speed: Int(2000),
    "camera.look_ahead": Float(0.5),
}"#;

/// A fresh folder for one test (emptied one file at a time).
fn test_dir(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/agent/test-settings")
        .join(format!("{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    for f in std::fs::read_dir(&d).unwrap().flatten() {
        let _ = std::fs::remove_file(f.path());
    }
    d
}

#[test]
fn one_typo_keeps_every_other_setting() {
    let (mut s, warnings) = Settings::from_ron(spike0_defs(), TYPO);
    assert_eq!(s.choice("keys.jump"), "W", "{warnings:?}");
    assert_eq!(s.int("saves.keep_backups"), 10);
    assert_eq!(s.float("camera.look_ahead"), 0.5);
    assert_eq!(
        warnings.len(),
        1,
        "one warning, for the broken line: {warnings:?}"
    );
    assert!(
        warnings[0].contains("camera.pan_speed"),
        "names it: {warnings:?}"
    );
    // What pressing F3 then writes back still holds every good change.
    s.set("debug.show_overlay", Value::Bool(false)).unwrap();
    let text = s.to_ron();
    for kept in [
        "keys.jump",
        "saves.keep_backups",
        "camera.look_ahead",
        "debug.show_overlay",
    ] {
        assert!(text.contains(kept), "{kept} lost:\n{text}");
    }
}

#[test]
fn a_newer_builds_setting_survives_a_round_trip() {
    // A key no build defines. (Merge with Spike 1 M2: this used "water.waves", which was unknown on main, but M2
    // added a real `water.waves` setting, so it no longer stood for "a newer build's setting".)
    let newer = r#"{ "keys.jump": Choice("W"), "zz_test.from_a_newer_build": Choice("lively") }"#;
    let (s, warnings) = Settings::from_ron(spike0_defs(), newer);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let text = s.to_ron();
    assert!(
        text.contains("\"zz_test.from_a_newer_build\"") && text.contains("lively"),
        "dropped:\n{text}"
    );
    let (back, _) = Settings::from_ron(spike0_defs(), &text);
    assert_eq!(back.choice("keys.jump"), "W");
    assert!(
        back.to_ron().contains("zz_test.from_a_newer_build"),
        "and again"
    );
}

#[test]
fn a_value_this_build_refuses_is_kept_for_the_build_that_wrote_it() {
    // Out of this build's range (a newer build's slider may go further): the default is used here, but the
    // player's value is written back as it was, not lost.
    let text = r#"{ "performance.zone_radius": Int(40) }"#;
    let (mut s, warnings) = Settings::from_ron(spike0_defs(), text);
    assert_eq!(s.int("performance.zone_radius"), 4, "{warnings:?}");
    assert!(s.to_ron().contains("Int(40)"), "{}", s.to_ron());
    // Unless the player sets it here: then the new value wins.
    s.set("performance.zone_radius", Value::Int(8)).unwrap();
    let out = s.to_ron();
    assert!(out.contains("Int(8)") && !out.contains("Int(40)"), "{out}");
}

#[test]
fn a_broken_file_is_backed_up_before_it_is_rewritten() {
    let dir = test_dir("backup");
    let path = dir.join("settings.ron");
    std::fs::write(&path, TYPO).unwrap();
    let (mut s, _) = Settings::load(spike0_defs(), &path);
    s.set("debug.show_overlay", Value::Bool(false)).unwrap();
    s.save(&path).unwrap();
    s.save(&path).unwrap(); // a second save makes no second copy
    let backups: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().contains("settings.ron.broken-"))
        .collect();
    assert_eq!(backups.len(), 1, "{backups:?}");
    assert_eq!(
        std::fs::read_to_string(&backups[0]).unwrap(),
        TYPO,
        "the original, exactly"
    );
    let (back, warnings) = Settings::load(spike0_defs(), &path);
    assert!(
        warnings.is_empty(),
        "the rewritten file is clean: {warnings:?}"
    );
    assert_eq!(back.int("saves.keep_backups"), 10);
    // A clean file is rewritten without any backup.
    let clean = dir.join("clean.ron");
    Settings::new(spike0_defs()).save(&clean).unwrap();
    let (c, _) = Settings::load(spike0_defs(), &clean);
    c.save(&clean).unwrap();
    let count = std::fs::read_dir(&dir).unwrap().count();
    assert_eq!(count, 3, "settings.ron, its one backup, clean.ron");
    for f in std::fs::read_dir(&dir).unwrap().flatten() {
        let _ = std::fs::remove_file(f.path());
    }
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn every_setting_the_code_reads_by_name_is_defined() {
    // A typo'd key at a call site (say "saves.keep_backup" for "saves.keep_backups") silently reads 0 or "off". Scan
    // every Rust file in crates/ and apps/ for the four readers with a literal key, and check each key is defined.
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let defined: Vec<&str> = spike0_defs().iter().map(|d| d.key).collect();
    let mut found = 0;
    for file in rust_files(&[root.join("crates"), root.join("apps")]) {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        for key in keys_read_in(&text) {
            found += 1;
            assert!(
                defined.contains(&key.as_str()),
                "{} reads setting '{key}', which isn't defined (a typo?)",
                file.display()
            );
        }
    }
    assert!(found > 20, "the scan found the game's reads ({found})");
}

/// Every `.rs` file under `dirs` (skipping `target` folders).
fn rust_files(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut todo: Vec<PathBuf> = dirs.to_vec();
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() && p.file_name().is_some_and(|n| n != "target") {
                todo.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    out
}

/// The keys in `.bool("…")`, `.int("…")`, `.float("…")` and `.choice("…")` calls in `text` that look like setting
/// keys (they have a dot, as every setting's "category.name" does).
fn keys_read_in(text: &str) -> Vec<String> {
    let mut keys = Vec::new();
    for reader in ["bool", "int", "float", "choice"] {
        let opening = format!(".{reader}(\u{22}");
        for (at, _) in text.match_indices(&opening) {
            let rest = &text[at + opening.len()..];
            if let Some(end) = rest.find('"') {
                let key = &rest[..end];
                if key.contains('.') && !key.contains(' ') {
                    keys.push(key.to_string());
                }
            }
        }
    }
    keys
}
