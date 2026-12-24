//! # sa_settings — "options for everything"
//!
//! Hearty's rule: if a value could reasonably be a player's choice, it's a **setting**: in a category, with a
//! default, help text, and a ⚠ label when it could surprise you. This crate is the one place settings are
//! described, checked and saved. It knows nothing about any game engine.
//!
//! How it fits together:
//! - [`SettingDef`]: the description of one setting (what it is, its default, allowed values, help text).
//!   The game lists them in code, e.g. [`spike0_defs`].
//! - [`Settings`]: the current values. You can only set a value that fits its definition (right type, in
//!   range, an allowed choice), so a typo can't silently break the game.
//! - Saved as a small, readable text file (`settings.ron`). If the file is old, has unknown names or bad
//!   values, the game still starts: bad values fall back to their default and you get a list of warnings. A file
//!   with a typo costs only the line with the typo (`recover.rs`), settings this build doesn't know are written back
//!   unchanged, and a damaged file is copied aside before it's rewritten (outside review SV-06).
//! - `saves.rs` (M6): the Saves category (autosave on quit, continue last save, backups…).
//! - `net.rs` (M7): the Network category (port to host on, join address, inputs per message).
//! - `ships.rs` (M5): the Ships category (keys or mouse) and the ship keys (E in/out, W thrust, A/D tilt).
//! - `groundwork.rs` (Spike 1 M0): placing a block into water, far chunks' rate, the picture budget, the
//!   "nothing made or lost" F3 check.
//! - `water.rs` (Spike 1 M2): the water rules (Spike 1 or Spike 0), levelling speed, rescans, falling speed-up.
//! - `dev.rs` (report key, G-0026): category Developer: the recorder's length, the gameplay log's length, the
//!   detectors' thresholds.
//! - `menu.rs` (scenario menu, G-0029): category Scenario menu: its key (F1), pausing, what the number keys do, the
//!   favourites and recent lists (the only `List` settings).

mod background;
mod dev; // report key (G-0026): the recorder, the gameplay log, the detectors // background walls (G-0039): what right click does, back wall brightness
pub use background::RIGHT_CLICK_CHOICES;
mod display; // fix run 4 (G-0034, E-0014): frame cap, even game clock, the "uneven frames" log note
mod groundwork; // Spike 1 M0 (G-0020)
mod look; // visual bench (G-0028): the Look category, window drawing only
mod menu; // scenario menu (G-0029): the menu key, pausing, number keys, favourites and recent
pub use menu::DEFAULT_FAVOURITES;
mod net;
mod recover; // outside review SV-06: reading a damaged settings file line by line
mod reporting; // fix run 5: crash report cap, smaller screenshots, log layout, stutter auto-reports
mod saves;
mod ships;
mod sim; // G-0037: the world's own thread, its queue, the "fell behind" log note
mod space; // Spike 1 M1 run 2 (G-0022)
pub use space::SPACE_ZOOM_MINS;
mod dumby;
mod water; // Spike 1 M2 (G-0023) // Dumby (bench/dumby): the sandboxed tester window's report folder, cap, stuck detector

// Spike 1 M4 slice 4, window drawing only: grass shoots (category Grass), and the weather's looks (category Look).
mod grass;
mod weather_looks;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

/// One setting's value. `Choice` is one of a fixed list of words (e.g. "low" / "medium" / "high"). `List` (scenario
/// menu, G-0029) is a list of words the game keeps for you, like your favourite scenarios.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Choice(String),
    List(Vec<String>),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Bool(b) => write!(f, "{}", if *b { "on" } else { "off" }),
            Value::Int(i) => write!(f, "{i}"),
            Value::Float(x) => write!(f, "{x}"),
            Value::Choice(c) => write!(f, "{c}"),
            Value::List(l) => write!(f, "{}", l.join(", ")),
        }
    }
}

/// The description of one setting. Written once in code; shown in the (later) settings menu.
#[derive(Clone, Debug)]
pub struct SettingDef {
    /// Stable name used in the save file, e.g. "performance.zone_radius". Never rename without a migration.
    pub key: &'static str,
    /// Menu group, e.g. "Performance", "Controls", "Camera".
    pub category: &'static str,
    /// Short label for the menu.
    pub label: &'static str,
    /// One plain sentence: what it does. Required (a test checks every setting has one).
    pub help: &'static str,
    /// The value used when nothing is saved (or the saved value is invalid).
    pub default: Value,
    /// For numbers: the allowed range, inclusive.
    pub range: Option<(f64, f64)>,
    /// For `Choice` settings: the allowed words.
    pub choices: &'static [&'static str],
    /// Set when an option can cause unexpected results; the menu shows "⚠ may surprise you" plus this text.
    pub risk: Option<&'static str>,
}

/// Why a value was refused (or a saved value was ignored).
#[derive(Clone, Debug, PartialEq)]
pub enum SettingError {
    UnknownKey(String),
    WrongType { key: String, expected: &'static str },
    OutOfRange { key: String, min: f64, max: f64 },
    NotAChoice { key: String, allowed: Vec<String> },
}

impl fmt::Display for SettingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SettingError::UnknownKey(k) => write!(f, "unknown setting '{k}'"),
            SettingError::WrongType { key, expected } => write!(f, "'{key}' needs {expected}"),
            SettingError::OutOfRange { key, min, max } => {
                write!(f, "'{key}' must be between {min} and {max}")
            }
            SettingError::NotAChoice { key, allowed } => {
                write!(f, "'{key}' must be one of: {}", allowed.join(", "))
            }
        }
    }
}

impl SettingDef {
    /// Check that `v` is allowed for this setting (type, range, choices).
    pub fn check(&self, v: &Value) -> Result<(), SettingError> {
        let key = self.key.to_string();
        let type_ok = matches!(
            (&self.default, v),
            (Value::Bool(_), Value::Bool(_))
                | (Value::Int(_), Value::Int(_))
                | (Value::Float(_), Value::Float(_))
                | (Value::Choice(_), Value::Choice(_))
                | (Value::List(_), Value::List(_))
        );
        if !type_ok {
            let expected = match self.default {
                Value::Bool(_) => "on/off (true or false)",
                Value::Int(_) => "a whole number",
                Value::Float(_) => "a number",
                Value::Choice(_) => "one of a list of words",
                Value::List(_) => "a list of words, like List([\"a\", \"b\"])",
            };
            return Err(SettingError::WrongType { key, expected });
        }
        let number = match v {
            Value::Int(i) => Some(*i as f64),
            Value::Float(x) => Some(*x),
            _ => None,
        };
        if let (Some(n), Some((min, max))) = (number, self.range)
            && !(min..=max).contains(&n)
        {
            return Err(SettingError::OutOfRange { key, min, max });
        }
        if let Value::Choice(c) = v
            && !self.choices.contains(&c.as_str())
        {
            return Err(SettingError::NotAChoice {
                key,
                allowed: self.choices.iter().map(|s| s.to_string()).collect(),
            });
        }
        Ok(())
    }
}

/// The current settings: definitions + chosen values. Every defined key always has a valid value.
#[derive(Clone, Debug)]
pub struct Settings {
    defs: Vec<SettingDef>,
    values: BTreeMap<String, Value>,
    /// Entries this build read from the file but doesn't use: a newer build's settings, or values this build refuses
    /// (a newer build's wider range, say). Written back unchanged, so they aren't lost (outside review SV-06).
    unknown: BTreeMap<String, Value>,
    /// The file's original text, when part of it couldn't be read: `save` keeps a copy of it before rewriting the
    /// file, so a hand edit with a typo is never lost (outside review SV-06).
    damaged_text: Option<String>,
}

impl Settings {
    /// All settings at their defaults.
    pub fn new(defs: Vec<SettingDef>) -> Self {
        let values = defs
            .iter()
            .map(|d| (d.key.to_string(), d.default.clone()))
            .collect();
        Settings {
            defs,
            values,
            unknown: BTreeMap::new(),
            damaged_text: None,
        }
    }

    /// The definitions, in the order they were written (menu order).
    pub fn defs(&self) -> &[SettingDef] {
        &self.defs
    }

    fn def(&self, key: &str) -> Option<&SettingDef> {
        self.defs.iter().find(|d| d.key == key)
    }

    /// The current value, or `None` if no such setting exists.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }

    /// Change a setting. Refused (and nothing changes) if the value doesn't fit its definition.
    pub fn set(&mut self, key: &str, v: Value) -> Result<(), SettingError> {
        let def = self
            .def(key)
            .ok_or_else(|| SettingError::UnknownKey(key.to_string()))?;
        def.check(&v)?;
        self.values.insert(key.to_string(), v);
        self.unknown.remove(key); // the player's new choice replaces a value kept from the file
        Ok(())
    }

    /// Put one setting back to its default.
    pub fn reset(&mut self, key: &str) {
        if let Some(d) = self.def(key) {
            self.values.insert(key.to_string(), d.default.clone());
        }
    }

    /// Convenience readers, so game code never has to handle errors for a setting it defined itself: every defined
    /// setting always holds a valid value of its type. A key that isn't defined (a typo) reads as false / 0 / 0.0 /
    /// ""; the test `every_setting_the_code_reads_by_name_is_defined` (tests/broken_files.rs) catches such typos.
    pub fn bool(&self, key: &str) -> bool {
        matches!(self.get(key), Some(Value::Bool(true)))
    }
    pub fn int(&self, key: &str) -> i64 {
        match self.get(key) {
            Some(Value::Int(i)) => *i,
            _ => 0,
        }
    }
    pub fn float(&self, key: &str) -> f64 {
        match self.get(key) {
            Some(Value::Float(x)) => *x,
            Some(Value::Int(i)) => *i as f64,
            _ => 0.0,
        }
    }
    pub fn choice(&self, key: &str) -> &str {
        match self.get(key) {
            Some(Value::Choice(c)) => c,
            _ => "",
        }
    }

    /// The save-file text: only values that differ from their default, so the file stays short and
    /// changing a default later reaches everyone who never touched that setting. Entries this build doesn't use (a
    /// newer build's, or values it refuses) are written back as they were read.
    pub fn to_ron(&self) -> String {
        let mut changed: BTreeMap<&str, &Value> =
            self.unknown.iter().map(|(k, v)| (k.as_str(), v)).collect();
        for d in self
            .defs
            .iter()
            .filter(|d| self.values.get(d.key) != Some(&d.default))
        {
            changed.insert(d.key, &self.values[d.key]);
        }
        let body = ron::ser::to_string_pretty(&changed, pretty()).unwrap_or_default();
        format!(
            "// Stars Above settings: only the ones you changed. Delete a line to go back to its default.\n\
             // Lines this build doesn't use (a newer build's settings, or values it refuses) are kept as they are.\n{body}\n"
        )
    }

    /// Read a save file's text. Never fails: unreadable text, unknown names and invalid values are skipped
    /// (that setting keeps its default) and described in the returned warnings. If the file won't read as a whole,
    /// each line is read on its own, so one typo costs one setting (outside review SV-06, `recover.rs`).
    pub fn from_ron(defs: Vec<SettingDef>, text: &str) -> (Self, Vec<String>) {
        let mut s = Settings::new(defs);
        let stripped: String = text
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        if stripped.trim().is_empty() {
            return (s, Vec::new());
        }
        let read = recover::read_entries(&stripped);
        let mut warnings = read.warnings;
        if read.damaged {
            s.damaged_text = Some(text.to_string());
        }
        for (k, v) in read.entries {
            if let Err(e) = s.set(&k, v.clone()) {
                warnings.push(format!(
                    "{e}; using the default (the file's value is kept for the build that uses it)"
                ));
                s.unknown.insert(k, v);
            }
        }
        (s, warnings)
    }

    /// Load from a file. A missing file just means "all defaults".
    pub fn load(defs: Vec<SettingDef>, path: &Path) -> (Self, Vec<String>) {
        match std::fs::read_to_string(path) {
            Ok(text) => Settings::from_ron(defs, &text),
            Err(_) => (Settings::new(defs), Vec::new()),
        }
    }

    /// Save to a file (written to a temporary file first, then renamed, so a crash can't leave half a file). If the
    /// file this came from couldn't be fully read, a copy of it is kept first as `<file>.broken-<code>` (once; the
    /// same text always gets the same code), so a hand edit with a typo is never lost (outside review SV-06).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(text) = &self.damaged_text {
            keep_damaged_copy(path, text)?;
        }
        let tmp = path.with_extension("ron.tmp");
        std::fs::write(&tmp, self.to_ron())?;
        std::fs::rename(&tmp, path)
    }
}

/// How the settings file is written: one setting per line. WHY `compact_arrays`: a `List` (favourites) then stays on
/// its own line too, so a damaged file read line by line (`recover.rs`) still loses only the line with the typo.
/// (Nothing else in the file is a list, so every older settings file is written exactly as before.)
fn pretty() -> ron::ser::PrettyConfig {
    ron::ser::PrettyConfig::default().compact_arrays(true)
}

/// Keep `text` (a settings file that couldn't be fully read) beside `path` as `<file name>.broken-<code>`, unless that
/// copy already exists.
fn keep_damaged_copy(path: &Path, text: &str) -> std::io::Result<()> {
    let name = path
        .file_name()
        .map_or_else(|| "settings.ron".into(), |n| n.to_string_lossy());
    let copy = path.with_file_name(format!("{name}.broken-{}", recover::text_code(text)));
    if copy.exists() {
        return Ok(());
    }
    std::fs::write(copy, text)
}

/// Names a key binding can use (the front end turns each into a real key or mouse button).
pub const KEY_NAMES: &[&str] = &[
    "A",
    "B",
    "C",
    "D",
    "E",
    "F",
    "G",
    "H",
    "I",
    "J",
    "K",
    "L",
    "M",
    "N",
    "O",
    "P",
    "Q",
    "R",
    "S",
    "T",
    "U",
    "V",
    "W",
    "X",
    "Y",
    "Z",
    "0",
    "1",
    "2",
    "3",
    "4",
    "5",
    "6",
    "7",
    "8",
    "9",
    "Space",
    "LeftShift",
    "RightShift",
    "LeftControl",
    "RightControl",
    "LeftAlt",
    "Tab",
    "Enter",
    "Backspace",
    "Up",
    "Down",
    "Left",
    "Right",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
    "MouseLeft",
    "MouseRight",
    "MouseMiddle",
];

/// A key-binding setting: a `Choice` among [`KEY_NAMES`], in the "Controls" category.
fn key(key: &'static str, label: &'static str, help: &'static str, default: &str) -> SettingDef {
    SettingDef {
        key,
        category: "Controls",
        label,
        help,
        default: Value::Choice(default.into()),
        range: None,
        choices: KEY_NAMES,
        risk: None,
    }
}

/// The key bindings (milestone M2). Every action the player takes is a setting, so any key can be changed.
pub fn key_defs() -> Vec<SettingDef> {
    vec![
        key(
            "keys.left",
            "Move left",
            "Run to the left (hold to keep running).",
            "A",
        ),
        key(
            "keys.right",
            "Move right",
            "Run to the right (hold to keep running).",
            "D",
        ),
        key(
            "keys.jump",
            "Jump",
            "Jump. Hold for a higher jump; tap for a short hop.",
            "Space",
        ),
        key(
            "keys.jump_alt",
            "Jump (second key)",
            "A second key that also jumps.",
            "W",
        ),
        key(
            "keys.dig",
            "Dig",
            "Chip away the ground where you point (within reach). Hold to keep digging.",
            "MouseLeft",
        ),
        key(
            "keys.place",
            "Place block",
            "Put the selected block in the grid cell you point at.",
            "MouseRight",
        ),
        key(
            "keys.next_material",
            "Next block",
            "Choose the next block type to place.",
            "E",
        ),
        key(
            "keys.prev_material",
            "Previous block",
            "Choose the previous block type to place.",
            "Q",
        ),
        key(
            "keys.debug_panel",
            "Debug panel",
            "Open the developer panel: gravity, step-up, speeds and mining experiments, changed live.",
            "F5",
        ),
        key(
            "keys.free_camera",
            "Free camera",
            "Switch between following your character and a free camera for looking around.",
            "F4",
        ),
        key(
            "keys.support_view",
            "Support view",
            "Colour every block by what holds it up (M4): green held, yellow held only by half-mined blocks, red about to fall, faint tan sand resting on something, grey dot too few pixels to count.",
            "F6",
        ),
    ]
}

/// The settings Spike 0 needs. More arrive with each milestone.
pub fn spike0_defs() -> Vec<SettingDef> {
    vec![
        // ACTIVE since Spike 1 M0 (G-0020, I-0075): the simulation zone (`sa_server/src/zone.rs`), with
        // `performance.far_chunks` (`groundwork.rs`). Physics detail is still NOT active: no code reads it, and its
        // help text says so plainly, so nobody tunes a setting that does nothing.
        SettingDef {
            key: "performance.zone_radius",
            category: "Performance",
            label: "Simulation zone size",
            help: "How far to each side of each player (in render tiles of 512 pixels, 8 chunks each) falling sand and flowing water are worked out every tick, at any height above or below them (whole columns, so a falling column is never cut in two). Further away they move less often (see 'Sand and water far from everyone'). Every player has a zone, guests too.",
            default: Value::Int(4),
            range: Some((1.0, 16.0)),
            choices: &[],
            risk: Some("Small zones: sand just off the screen can move slowly (at the far rate)."),
        },
        SettingDef {
            key: "performance.physics_detail",
            category: "Performance",
            label: "Physics detail",
            help: "Not active yet: changing it does nothing. Will set how finely falling sand, water and breaking structures are simulated.",
            default: Value::Choice("high".into()),
            range: None,
            choices: &["low", "medium", "high"],
            risk: None,
        },
        SettingDef {
            key: "camera.zoom_scroll_buffer",
            category: "Camera",
            label: "Zoom-out buffer",
            help: "Extra mouse-wheel clicks needed past the furthest zoom before jumping to the next map level, so you don't leave by accident.",
            default: Value::Int(3),
            range: Some((0.0, 10.0)),
            choices: &[],
            risk: Some("At 0, one extra wheel click jumps straight to the next level."),
        },
        SettingDef {
            key: "camera.look_ahead",
            category: "Camera",
            label: "Look toward the mouse",
            help: "How far the camera leans toward your mouse pointer as you zoom out (0 = stays centred on you).",
            default: Value::Float(0.35),
            range: Some((0.0, 1.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "camera.pan_speed",
            category: "Camera",
            label: "Camera pan speed",
            help: "How fast the free camera moves with the keyboard, in screen pixels per second (hold Shift for 3x).",
            default: Value::Int(900),
            range: Some((100.0, 5000.0)),
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "display.vsync",
            category: "Display",
            label: "V-sync",
            help: "Limits the frame rate to your monitor's refresh rate. Off shows the game's true speed (useful for benchmarks) but can cause tearing.",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: Some("Off can make the picture tear and the PC work harder than needed."),
        },
        SettingDef {
            key: "debug.show_overlay",
            category: "Debug",
            label: "Show debug overlay",
            help: "Shows frame time and other numbers in the corner. Toggle in game with F3.",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: None,
        },
        SettingDef {
            key: "debug.reload_data",
            category: "Debug",
            label: "Reload data files when they change",
            help: "Once a second, checks data/materials.ron. Save it and the running game uses the new colours, weights and flow straight away. A broken file keeps the old values and shows the error. (F5 > Sand & water also has a reload button.)",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: Some(
                "Changing how a material moves (making dirt fall, say) wakes everything around you at once and can drop a lot of pixels in one go.",
            ),
        },
        SettingDef {
            key: "debug.update_hint",
            category: "Debug",
            label: "Say when a newer build is ready",
            help: "Once a minute, checks whether newer code has been committed since this build. If so, a line at the bottom of the screen says to restart. The game never restarts by itself.",
            default: Value::Bool(true),
            range: None,
            choices: &[],
            risk: None,
        },
    ]
    .into_iter()
    .chain(key_defs())
    .chain(saves::save_defs())
    .chain(net::net_defs())
    .chain(ships::ship_defs()) // M5
    .chain(groundwork::groundwork_defs()) // Spike 1 M0
    .chain(water::water_defs()) // Spike 1 M2
    .chain(space::space_defs()) // Spike 1 M1 run 2
    .chain(dev::dev_defs()) // report key (G-0026)
    .chain(look::look_defs()) // visual bench (G-0028)
    .chain(menu::menu_defs()) // scenario menu (G-0029)
    .chain(display::display_defs()) // fix run 4 (G-0034): frame pacing
    .chain(reporting::reporting_defs()) // fix run 5: sturdier bug reports
    .chain(sim::sim_defs()) // G-0037: the world ticks on its own thread
    .chain(background::background_defs()) // background walls (G-0039): right click, back wall look
    .chain(dumby::dumby_defs()) // Dumby (bench/dumby): the sandboxed tester window
    .chain(grass::grass_defs()) // Spike 1 M4 slice 4: grass shoots that show the wind
    .chain(weather_looks::weather_look_defs()) // Spike 1 M4 slice 4: rain, streaks, storm sky
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_used_until_changed() {
        let s = Settings::new(spike0_defs());
        assert_eq!(s.int("performance.zone_radius"), 4);
        assert_eq!(s.choice("performance.physics_detail"), "high");
        assert!(s.bool("debug.show_overlay"));
        assert!((s.float("camera.look_ahead") - 0.35).abs() < 1e-9);
    }

    #[test]
    fn every_setting_follows_the_options_rule() {
        // Hearty's rule: category, label and help text on every setting; valid defaults; unique keys.
        let defs = spike0_defs();
        let mut keys = std::collections::HashSet::new();
        for d in &defs {
            assert!(
                !d.category.is_empty() && !d.label.is_empty(),
                "{}: needs a category and label",
                d.key
            );
            assert!(d.help.len() > 10, "{}: needs real help text", d.key);
            assert!(
                d.check(&d.default).is_ok(),
                "{}: default not allowed by its own rules",
                d.key
            );
            assert!(keys.insert(d.key), "{}: duplicate key", d.key);
        }
    }

    #[test]
    fn key_bindings_are_settings_and_validated() {
        let mut s = Settings::new(spike0_defs());
        assert_eq!(s.choice("keys.jump"), "Space");
        assert!(s.set("keys.jump", Value::Choice("F5".into())).is_ok());
        assert!(matches!(
            s.set("keys.jump", Value::Choice("Banana".into())),
            Err(SettingError::NotAChoice { .. })
        ));
        let keys: Vec<_> = spike0_defs()
            .into_iter()
            .filter(|d| d.category == "Controls")
            .collect();
        assert!(keys.len() >= 9);
    }

    #[test]
    fn bad_values_are_refused_and_change_nothing() {
        let mut s = Settings::new(spike0_defs());
        assert!(matches!(
            s.set("performance.zone_radius", Value::Int(99)),
            Err(SettingError::OutOfRange { .. })
        ));
        assert!(matches!(
            s.set("performance.zone_radius", Value::Bool(true)),
            Err(SettingError::WrongType { .. })
        ));
        assert!(matches!(
            s.set("performance.physics_detail", Value::Choice("ultra".into())),
            Err(SettingError::NotAChoice { .. })
        ));
        assert!(matches!(
            s.set("no.such.thing", Value::Int(1)),
            Err(SettingError::UnknownKey(_))
        ));
        assert_eq!(s.int("performance.zone_radius"), 4);
        s.set("performance.zone_radius", Value::Int(8)).unwrap();
        assert_eq!(s.int("performance.zone_radius"), 8);
    }

    #[test]
    fn save_file_round_trip_keeps_only_changes() {
        let mut s = Settings::new(spike0_defs());
        s.set("performance.physics_detail", Value::Choice("low".into()))
            .unwrap();
        s.set("debug.show_overlay", Value::Bool(false)).unwrap();
        let text = s.to_ron();
        assert!(
            text.contains("physics_detail") && !text.contains("zone_radius"),
            "only changed settings saved:\n{text}"
        );
        let (back, warnings) = Settings::from_ron(spike0_defs(), &text);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(back.choice("performance.physics_detail"), "low");
        assert!(!back.bool("debug.show_overlay"));
        assert_eq!(back.int("performance.zone_radius"), 4);
    }

    #[test]
    fn broken_or_old_files_never_stop_the_game() {
        let text = r#"{ "performance.zone_radius": Int(500), "old.removed_setting": Bool(true), "camera.look_ahead": Float(0.5) }"#;
        let (s, warnings) = Settings::from_ron(spike0_defs(), text);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert_eq!(s.int("performance.zone_radius"), 4); // bad value → default
        assert!((s.float("camera.look_ahead") - 0.5).abs() < 1e-9); // good value kept
        let (s2, w2) = Settings::from_ron(spike0_defs(), "this is not ron {{{");
        assert_eq!(w2.len(), 1);
        assert_eq!(s2.int("performance.zone_radius"), 4);
    }

    #[test]
    fn save_and_load_through_a_real_file() {
        let dir = std::env::temp_dir().join(format!("sa_settings_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.ron");
        let mut s = Settings::new(spike0_defs());
        s.set("camera.zoom_scroll_buffer", Value::Int(5)).unwrap();
        s.save(&path).unwrap();
        let (back, w) = Settings::load(spike0_defs(), &path);
        assert!(w.is_empty());
        assert_eq!(back.int("camera.zoom_scroll_buffer"), 5);
        let (missing, w) = Settings::load(spike0_defs(), &dir.join("nope.ron"));
        assert!(w.is_empty());
        assert_eq!(missing.int("camera.zoom_scroll_buffer"), 3);
        std::fs::remove_dir_all(&dir).ok();
    }
}
