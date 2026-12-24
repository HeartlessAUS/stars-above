//! # Presets: a whole set of F5 numbers in one file (Spike 1 M1 run 2, plan G-0022 C9, I-0049)
//!
//! **What it's for.** In the slider session Hearty tries many F5 numbers; a preset keeps a set that felt right (or a
//! test set like "thick air") so it can be loaded again with one click, or named by a scenario. A preset is the
//! server's whole [`Tuning`] as RON text. Every field is optional (`#[serde(default)]` on `Tuning` and each part), so
//! a hand-written preset may hold only what it changes: `(space: (air_drag: 2.0))` is thick air, everything else
//! default.
//!
//! ```text
//!   presets/<name>.ron ──load()──► Tuning ──Session::use_tuning──► ClientMsg::SetTuning ──► the server (host)
//!   F5 "Save preset…" ──save()──► presets/<name>.ron   (a .tmp first, then renamed; never in agent runs)
//!   a scenario's `preset: "thick-air"` ──► loaded when the world starts (Session::apply_scenario_preset)
//! ```
//!
//! Engine-free (no drawing), so it's tested here; the F5 buttons are in `mq_client` `debug_panel/space_tab.rs`.
//! A preset never holds the planet's shape (`Tuning.planet` isn't saved): that always comes from the world.

use sa_server::Tuning;
use std::path::{Path, PathBuf};

/// The `presets/` folder next to `scenarios/` (both in the project folder).
pub fn presets_dir(scenario_dir: &Path) -> PathBuf {
    scenario_dir.with_file_name("presets")
}

/// The presets in `dir`, by name (file name without `.ron`), sorted. An empty list if the folder isn't there.
pub fn list(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "ron"))
                .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// Is `name` a safe preset name (letters, digits, - and _; 1–40 of them)? Nothing else may become a file name.
pub fn valid_name(name: &str) -> bool {
    (1..=40).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Read preset `name` from `dir`. A missing file, or one that isn't a tuning at all, gives the reason (the caller
/// keeps today's numbers). Spike 1 bridge (T3): otherwise the text is read leniently, so a preset with one unreadable
/// or out-of-range number still loads, that number reset or held to its range; the warnings say which. Returns the
/// tuning and those warnings.
pub fn load(dir: &Path, name: &str) -> Result<(Tuning, Vec<String>), String> {
    if !valid_name(name) {
        return Err(format!(
            "'{name}' isn't a preset name (letters, digits, - and _)"
        ));
    }
    let path = dir.join(format!("{name}.ron"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let (tuning, dropped, warnings) = Tuning::read_lenient(&text);
    if dropped.iter().any(|k| k == "*") {
        return Err(format!("{}: {}", path.display(), warnings.join("; ")));
    }
    let warnings = (warnings.into_iter())
        .map(|w| format!("{}: {w}", path.display()))
        .collect();
    Ok((tuning, warnings))
}

/// Write `t` as preset `name` into `dir` (made if missing): a .tmp first, then renamed, so a crash never leaves half
/// a preset. Returns the file's path.
pub fn save(dir: &Path, name: &str, t: &Tuning) -> Result<PathBuf, String> {
    if !valid_name(name) {
        return Err(format!(
            "'{name}' isn't a preset name (letters, digits, - and _)"
        ));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(format!("{name}.ron"));
    let tmp = path.with_extension("ron.tmp");
    let pretty = ron::ser::PrettyConfig::new().depth_limit(3);
    let body = ron::ser::to_string_pretty(t, pretty).map_err(|e| e.to_string())?;
    let text = format!(
        "// A Stars Above F5 preset (Spike 1 M1, I-0049): load it from the F5 Space tab. Every field is optional.\n{body}\n"
    );
    std::fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder of its own under `target/agent/test-presets/` (never the real `presets/`).
    fn test_dir(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/agent/test-presets")
            .join(format!("{name}-{}", std::process::id()))
    }

    /// Remove the files a test wrote (by name, then the empty folder: never anything recursive).
    fn tidy(dir: &Path, names: &[&str]) {
        for n in names {
            let _ = std::fs::remove_file(dir.join(format!("{n}.ron")));
        }
        let _ = std::fs::remove_dir(dir);
    }

    /// Save → load gives back the same numbers; the list shows it.
    #[test]
    fn a_saved_preset_loads_back_the_same() {
        let dir = test_dir("round-trip");
        let mut t = Tuning::default();
        t.space.air_drag = 2.0;
        t.planet_g = 0.38;
        save(&dir, "thick", &t).unwrap();
        let (back, warnings) = load(&dir, "thick").unwrap();
        let names = list(&dir);
        tidy(&dir, &["thick"]);
        assert_eq!(back, t);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(names, vec!["thick".to_string()]);
    }

    /// A preset that only names what it changes loads the defaults for everything else (the shipped thick-air one is
    /// one line), and one without `space` at all gives the space defaults.
    #[test]
    fn a_preset_without_space_loads_the_defaults() {
        let dir = test_dir("partial");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("thin.ron"), "(space: (air_drag: 2.0))").unwrap();
        std::fs::write(dir.join("none.ron"), "(planet_g: 0.5)").unwrap();
        let thin = load(&dir, "thin");
        let none = load(&dir, "none");
        tidy(&dir, &["thin", "none"]);
        let thin = thin.unwrap().0;
        assert_eq!(thin.space.air_drag, 2.0);
        assert_eq!(
            thin.space.hold_height_px,
            sa_server::space::SpaceTuning::default().hold_height_px, // 2,500 since the flight track (G-0027 C)
            "the rest of space: defaults"
        );
        assert_eq!(
            none.unwrap().0.space,
            sa_server::space::SpaceTuning::default()
        );
    }

    /// A missing file, or one that isn't a tuning at all, says why and changes nothing; a bad name is refused before
    /// touching the disk. Spike 1 bridge (T3): a preset with ONE unreadable number loads, that number at its default,
    /// with a warning naming it (before the bridge the whole preset was refused).
    #[test]
    fn a_broken_preset_says_why() {
        let dir = test_dir("broken");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("bad.ron"),
            "(space: (air_drag: \"lots\"), planet_g: 0.5)",
        )
        .unwrap();
        std::fs::write(dir.join("junk.ron"), "this isn't a preset").unwrap();
        let bad = load(&dir, "bad");
        let junk = load(&dir, "junk");
        tidy(&dir, &["bad", "junk"]);
        let (bad, warnings) = bad.unwrap();
        assert_eq!((bad.planet_g, bad.space.air_drag), (0.5, 1.0));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("bad.ron") && warnings[0].contains("space.air_drag"));
        assert!(junk.unwrap_err().contains("junk.ron"));
        assert!(load(&dir, "missing").is_err());
        assert!(load(&dir, "../x").is_err());
        assert!(save(&dir, "a b", &Tuning::default()).is_err());
    }

    /// Spike 1 bridge T3 (fail-first: before the bridge the preset's 9.0 went straight to the server): a preset's
    /// number outside its F5 range loads held to the range, with a warning.
    #[test]
    fn a_preset_number_outside_its_range_is_held_to_it() {
        let dir = test_dir("wild");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("wild.ron"), "(space: (air_drag: 9.0))").unwrap();
        let wild = load(&dir, "wild");
        tidy(&dir, &["wild"]);
        let (t, warnings) = wild.unwrap();
        assert_eq!(t.space.air_drag, 3.0);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
    }

    /// The shipped presets read: defaults is the defaults, spike1-defaults is the defaults with Spike 1's atmosphere
    /// (the flight track, G-0027 C, made the default one taller), thick-air is 2× air drag.
    #[test]
    fn the_shipped_presets_read() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../presets");
        assert_eq!(load(&dir, "defaults").unwrap(), (Tuning::default(), vec![]));
        let mut spike1 = Tuning::default();
        spike1.space.hold_height_px = 1000.0;
        spike1.space.atmosphere_top_px = 1600.0;
        spike1.space.scale_height_px = 400.0;
        assert_eq!(load(&dir, "spike1-defaults").unwrap(), (spike1, vec![]));
        assert_eq!(load(&dir, "thick-air").unwrap().0.space.air_drag, 2.0);
    }

    /// Gravity everywhere S3 (G-0049): the shipped `gravity-today` preset is the defaults with every law switch the
    /// law table names (`Follows::Setting`, world rows only) OFF: the game before gravity everywhere, for comparing.
    #[test]
    fn the_gravity_today_preset_switches_every_law_off() {
        use sa_server::gravity_here::{Follows, LAWS};
        use sa_server::tuning_table;
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../presets");
        let (t, warnings) = load(&dir, "gravity-today").unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let mut keys = 0;
        for row in LAWS {
            let Follows::Setting(text) = row.follows else {
                continue;
            };
            let key = text.split_whitespace().next().unwrap_or("");
            let Some(r) = tuning_table::row(key) else {
                continue; // a window setting (dev.detectors_follow_gravity): no preset can hold it
            };
            assert_eq!(r.get(&t), sa_net::TuneValue::Bool(false), "{key}");
            keys += 1;
        }
        assert!(keys >= 4, "only {keys} law switches found");
        // Everything else is the defaults (gravity 1 g included: load it before pressing Moon).
        let mut expected = Tuning::default();
        expected.water.waves_follow_gravity = false;
        expected.water.splashes_follow_gravity = false;
        expected.floating.drag_follows_gravity = false;
        expected.floating.slosh_follows_gravity = false;
        expected.bodies.plough_follows_gravity = false; // I-0161 run 2 S1: the plough speed's law
        assert_eq!(t, expected);
    }
}
