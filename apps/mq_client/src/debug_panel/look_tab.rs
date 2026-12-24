//! # The F5 Look tab (visual bench, plan G-0028, idea I-0140)
//!
//! **What it's for.** Try the game's look live: where moving things sit (`look.snap`), how turning pieces and ships
//! look (`look.rotation`), how the camera moves (`look.camera`) and stepped angles (`look.rotation_steps`), plus one
//! button per preset (the same four the F7 key cycles). Every row shows its help text, and a (!) where the setting
//! has a warning.
//!
//! Unlike the other tabs (`rows.rs`, the server's settings table), these are YOUR window's settings (`sa_settings`
//! `look.rs`): nothing is sent to the server, so they can never change the world. The label, choices, help and
//! warning come from the setting's definition; `main.rs` saves the settings file when the look changed.
//!
//! ```text
//!   settings.ron ◄──save (main.rs)── Settings ◄──set── this tab (drop-downs, slider, preset buttons)
//!                                        └──look_from──► Screen ──► every moving thing's place and turn
//! ```

use super::rows::{FOOTER_CHARS, wrap};
use super::slider;
use crate::look_view::set_look;
use macroquad::hash;
use macroquad::ui::Ui;
use sa_client::look::PRESETS;
use sa_settings::{SettingDef, Settings, Value};

/// The choice settings the tab shows, in order (the windowless test below checks each exists with its words).
const CHOICE_KEYS: [&str; 3] = ["look.snap", "look.rotation", "look.camera"];

/// Draw the Look tab; changes go straight into `settings`.
pub(crate) fn section(ui: &mut Ui, settings: &mut Settings) {
    for key in CHOICE_KEYS {
        choice_row(ui, settings, key);
    }
    steps_row(ui, settings);
    choice_row(ui, settings, "look.ship_gaps"); // fix run 4 (E-0011)
    int_row(ui, settings, "look.air_pocket_px"); // M3 run 6a (E-0021)
    if let Some(d) = def(settings, "look.swim_gap").cloned() {
        bool_row(ui, settings, &d); // fix run 15 (E-0085/E-0086)
    }
    if let Some(d) = def(settings, "look.sand_gap").cloned() {
        bool_row(ui, settings, &d); // fix run 22
    }
    ui.separator();
    presets_row(ui, settings);
    ui.separator();
    pacing_rows(ui, settings);
    ui.separator();
    background_rows(ui, settings); // background walls (G-0039)
    performance_rows(ui, settings);
}

/// Background walls (G-0039): what right click does and how bright back walls are drawn.
fn background_rows(ui: &mut Ui, settings: &mut Settings) {
    ui.label(None, "Background walls (G-0039):");
    choice_row(ui, settings, "edit.right_click");
    let key = "look.background_shade";
    let Some(d) = def(settings, key).cloned() else {
        return;
    };
    let (lo, hi) = d.range.unwrap_or((0.1, 1.0));
    let now = settings.float(key);
    let mut v = now as f32;
    slider(ui, hash!(key), &label_of(&d), lo as f32..hi as f32, &mut v);
    // Steps of 0.05: a slider drag shouldn't rebuild every picture for each tiny move.
    let stepped = ((v as f64) * 20.0).round() / 20.0;
    if (stepped - now).abs() > 1e-9 {
        let _ = settings.set(key, Value::Float(stepped.clamp(lo, hi)));
    }
    help_lines(ui, &d);
}

/// Fix run 7 (item I): the window settings for the world's own thread (category Performance) and the stutter
/// auto-report (Developer), with the short label each shows here (the settings file's labels are longer than the
/// panel's 33 letters). WHY here: they are this window's settings like the frame pacing above, and before this they
/// could only be changed in settings.ron.
const PERFORMANCE_ROWS: [(&str, &str); 10] = [
    ("sim.own_thread", "World on its own thread"),
    ("sim.max_queued_ticks", "Most ticks waiting to draw"),
    ("dev.uneven_frames_report_s", "Report stutter after (s)"),
    // Fix run 10b (E-0048): the stutter rule, its number, and the threads that turn ship pictures.
    ("dev.uneven_frames_rule", "Stutter rule"),
    (
        "dev.uneven_frames_missed",
        "Stutter: missed refreshes per s",
    ),
    ("graphics.turn_threads", "Threads turning ship pictures"),
    ("graphics.turn_async", "Turn ships off the window"), // fix run 10c (E-0048/E-0055)
    // Fix run 12 (E-0048/E-0055): the same pictures, less window time.
    ("graphics.quick_pockets", "Quick air pockets"),
    ("graphics.reuse_piece_pictures", "Reuse piece pictures"),
    ("dev.refresh_guess_steady_pct", "Stutter: steady second (%)"), // fix run 15 (E-0083)
];

/// The "Performance" rows: a tick box for the on/off setting, a drop-down for a choice, sliders for the numbers,
/// each with its help.
fn performance_rows(ui: &mut Ui, settings: &mut Settings) {
    ui.label(None, "Performance:");
    for (key, short) in PERFORMANCE_ROWS {
        let Some(mut d) = def(settings, key).cloned() else {
            ui.label(None, &format!("(!) no setting called '{key}'"));
            continue;
        };
        d.label = short;
        match d.default {
            Value::Bool(_) => bool_row(ui, settings, &d),
            Value::Choice(_) => choice_row(ui, settings, key),
            _ => int_row_as(ui, settings, &d),
        }
    }
}

/// An on/off setting as a tick box with `d`'s label, then its help.
pub(super) fn bool_row(ui: &mut Ui, settings: &mut Settings, d: &SettingDef) {
    let mut on = settings.bool(d.key);
    super::tick_box::tick_box(ui, hash!(d.key), &label_of(d), &mut on);
    if on != settings.bool(d.key) {
        let _ = settings.set(d.key, Value::Bool(on));
    }
    help_lines(ui, d);
}

/// A whole-number setting as a slider over its range with `d`'s label (which may be a short one), then its help.
pub(super) fn int_row_as(ui: &mut Ui, settings: &mut Settings, d: &SettingDef) {
    let (lo, hi) = d.range.unwrap_or((0.0, 100.0));
    let now = settings.int(d.key);
    let mut v = now as f32;
    slider(ui, hash!(d.key), &label_of(d), lo as f32..hi as f32, &mut v);
    if v.round() as i64 != now {
        let _ = settings.set(d.key, Value::Int(v.round() as i64));
    }
    help_lines(ui, d);
}

/// Fix run 4 (G-0034, E-0014): the frame-pacing settings (category Display), here because they are this window's
/// drawing too. The numbers are whole-number sliders; V-sync is a tick box that applies at the next start.
const PACING_INTS: [&str; 2] = ["display.max_fps", "display.smooth_frames"];

/// The "Frame pacing" rows: V-sync, the frame cap and the even game clock, each with its help.
fn pacing_rows(ui: &mut Ui, settings: &mut Settings) {
    ui.label(None, "Frame pacing (E-0014):");
    if let Some(d) = def(settings, "display.vsync").cloned() {
        let mut on = settings.bool(d.key);
        super::tick_box::tick_box(
            ui,
            hash!(d.key),
            &format!("{} (restart to apply)", label_of(&d)),
            &mut on,
        );
        if on != settings.bool(d.key) {
            let _ = settings.set(d.key, Value::Bool(on));
        }
        help_lines(ui, &d);
    }
    for key in PACING_INTS {
        int_row(ui, settings, key);
    }
    if let Some(d) = def(settings, "display.spread_pictures").cloned() {
        let mut on = settings.bool(d.key);
        super::tick_box::tick_box(ui, hash!(d.key), &label_of(&d), &mut on);
        if on != settings.bool(d.key) {
            let _ = settings.set(d.key, Value::Bool(on));
        }
        help_lines(ui, &d);
    }
}

/// A whole-number setting as a slider over its range, then its help.
fn int_row(ui: &mut Ui, settings: &mut Settings, key: &'static str) {
    let Some(d) = def(settings, key).cloned() else {
        return;
    };
    int_row_as(ui, settings, &d);
}

/// The definition of `key` (one of ours, so it exists; the windowless test checks).
pub(super) fn def<'a>(settings: &'a Settings, key: &str) -> Option<&'a SettingDef> {
    settings.defs().iter().find(|d| d.key == key)
}

/// The label beside a widget, with "(!)" when the setting has a warning (macroquad's font has no ⚠). Uses the
/// tab's short label (`SHORT_LABELS`) when the settings file's label is too long for the panel.
pub(super) fn label_of(d: &SettingDef) -> String {
    let label = SHORT_LABELS
        .iter()
        .find(|(key, _)| *key == d.key)
        .map_or(d.label, |(_, short)| *short);
    match d.risk {
        Some(_) => format!("{label} (!)"),
        None => label.to_string(),
    }
}

/// Fix run 8 (E-0040): shorter labels for the rows whose settings-file label runs past the panel's 33-letter label
/// column (and was cut off). WHY here and not in the settings: the settings file has room for the longer words.
const SHORT_LABELS: [(&str, &str); 4] = [
    ("look.rotation_steps", "Turning steps (0 = any angle)"),
    ("look.air_pocket_px", "Air pockets by floaters (px)"),
    ("display.smooth_frames", "Even game clock (0 = off)"),
    ("display.spread_pictures", "Redraw water/sand between ticks"),
];

/// The help (and warning) under a row, wrapped to the panel's width.
pub(super) fn help_lines(ui: &mut Ui, d: &SettingDef) {
    let mut text = d.help.to_string();
    if let Some(risk) = d.risk {
        text.push_str(&format!(" (!) {risk}"));
    }
    for line in wrap(&text, FOOTER_CHARS) {
        ui.label(None, &line);
    }
}

/// A drop-down of a choice setting's words, then its help.
fn choice_row(ui: &mut Ui, settings: &mut Settings, key: &'static str) {
    let Some(d) = def(settings, key).cloned() else {
        ui.label(None, &format!("(!) no setting called '{key}'"));
        return;
    };
    let was = d
        .choices
        .iter()
        .position(|c| *c == settings.choice(key))
        .unwrap_or(0);
    let mut i = was;
    ui.combo_box(hash!(key), &label_of(&d), d.choices, &mut i);
    if i != was
        && let Some(word) = d.choices.get(i)
    {
        let _ = settings.set(key, Value::Choice((*word).into()));
    }
    help_lines(ui, &d);
}

/// `look.rotation_steps` as a whole-number slider, then its help.
fn steps_row(ui: &mut Ui, settings: &mut Settings) {
    let key = "look.rotation_steps";
    let Some(d) = def(settings, key).cloned() else {
        return;
    };
    let (lo, hi) = d.range.unwrap_or((0.0, 360.0));
    let now = settings.int(key);
    let mut v = now as f32;
    slider(ui, hash!(key), &label_of(&d), lo as f32..hi as f32, &mut v);
    if v.round() as i64 != now {
        let _ = settings.set(key, Value::Int(v.round() as i64));
    }
    help_lines(ui, &d);
}

/// One button per preset (the F7 key's four), in one row: buttons may share a row (`same_line` only between
/// buttons; tick boxes and sliders span the panel).
fn presets_row(ui: &mut Ui, settings: &mut Settings) {
    ui.label(None, "Presets (the preset key cycles them):");
    for (i, p) in PRESETS.iter().enumerate() {
        if i > 0 {
            ui.same_line(0.0);
        }
        if ui.button(None, p.name) {
            set_look(settings, &p.look);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_client::look::{Look, words};
    use sa_settings::spike0_defs;

    /// Every row the tab draws is a real setting, with help, and its drop-down words are exactly the words the look
    /// maths reads (`Look::from_words`), so no choice silently falls back to the default.
    #[test]
    fn every_look_row_is_a_setting_whose_words_the_maths_knows() {
        let s = Settings::new(spike0_defs());
        for key in CHOICE_KEYS.iter().chain(&["look.rotation_steps"]) {
            let d = def(&s, key).unwrap_or_else(|| panic!("no setting {key}"));
            assert_eq!(d.category, "Look", "{key}");
            assert!(d.help.len() > 40, "{key}: help text");
        }
        // Fix run 4: the frame-pacing rows are real Display settings with help, and their sliders' ranges.
        for key in PACING_INTS
            .iter()
            .chain(&["display.vsync", "display.spread_pictures"])
        {
            let d = def(&s, key).unwrap_or_else(|| panic!("no setting {key}"));
            assert_eq!(d.category, "Display", "{key}");
            assert!(d.help.len() > 40, "{key}: help text");
        }
        for key in PACING_INTS {
            assert!(def(&s, key).and_then(|d| d.range).is_some(), "{key}: range");
        }
        for (i, key) in CHOICE_KEYS.iter().enumerate() {
            let d = def(&s, key).expect("checked above");
            for word in d.choices {
                let mut probe = ["today", "smooth", "smooth"];
                probe[i] = word;
                let look = Look::from_words(probe[0], probe[1], probe[2], 0);
                let back = words(&look);
                assert_eq!(
                    [back.0, back.1, back.2][i],
                    *word,
                    "{key}: '{word}' isn't read back"
                );
            }
        }
    }

    /// Fix run 7 (item I): the world-thread and stutter auto-report settings are on the Look tab: real settings of
    /// the right category with help, an on/off or a ranged number, and a short label that fits the panel (33 letters,
    /// with the "(!)" a warning adds).
    #[test]
    fn the_performance_rows_are_on_the_look_tab() {
        let s = Settings::new(spike0_defs());
        let keys: Vec<&str> = PERFORMANCE_ROWS.iter().map(|(k, _)| *k).collect();
        assert_eq!(
            keys,
            [
                "sim.own_thread",
                "sim.max_queued_ticks",
                "dev.uneven_frames_report_s",
                "dev.uneven_frames_rule",
                "dev.uneven_frames_missed",
                "graphics.turn_threads",
                "graphics.turn_async",
                "graphics.quick_pockets",
                "graphics.reuse_piece_pictures",
                "dev.refresh_guess_steady_pct"
            ]
        );
        for (key, short) in PERFORMANCE_ROWS {
            let d = def(&s, key).unwrap_or_else(|| panic!("no setting {key}"));
            let want = if key.starts_with("sim.") {
                "Performance"
            } else if key.starts_with("graphics.") {
                "Graphics"
            } else {
                "Developer"
            };
            assert_eq!(d.category, want, "{key}");
            assert!(d.help.len() > 40, "{key}: help text");
            assert!(
                matches!(d.default, Value::Bool(_) | Value::Choice(_)) || d.range.is_some(),
                "{key}: a tick box, a drop-down or a ranged slider"
            );
            let mut shown = d.clone();
            shown.label = short;
            let label = label_of(&shown);
            assert!(label.chars().count() <= 33, "{key}: '{label}' is too long");
        }
    }

    /// Fix run 8 (E-0040): every other row the Look tab draws fits the 33-letter label column too, as shown (with
    /// "(!)" and, for V-sync, "(restart to apply)"). The Performance rows are checked above with their short labels.
    #[test]
    fn every_look_tab_label_fits_the_label_column() {
        let s = Settings::new(spike0_defs());
        let keys = CHOICE_KEYS.iter().chain(&[
            "look.rotation_steps",
            "look.ship_gaps",
            "look.air_pocket_px",
            "look.swim_gap", // fix run 15
            "look.sand_gap", // fix run 22
            "display.max_fps",
            "display.smooth_frames",
            "display.spread_pictures",
        ]);
        let mut long = Vec::new();
        for key in keys {
            let d = def(&s, key).unwrap_or_else(|| panic!("no setting {key}"));
            long.extend(too_long(label_of(d), key));
        }
        let vsync = def(&s, "display.vsync").expect("V-sync is a setting");
        long.extend(too_long(
            format!("{} (restart to apply)", label_of(vsync)),
            "display.vsync",
        ));
        assert!(long.is_empty(), "labels too long:\n{}", long.join("\n"));
    }

    /// `Some("key: 'label' (n)")` when `label` is longer than the panel's 33-letter label column.
    fn too_long(label: String, key: &str) -> Option<String> {
        let n = label.chars().count();
        (n > 33).then(|| format!("{key}: '{label}' ({n})"))
    }
}
