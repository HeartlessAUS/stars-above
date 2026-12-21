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
    ui.separator();
    presets_row(ui, settings);
    ui.separator();
    pacing_rows(ui, settings);
}

/// Fix run 4 (G-0034, E-0014): the frame-pacing settings (category Display), here because they are this window's
/// drawing too. The numbers are whole-number sliders; V-sync is a tick box that applies at the next start.
const PACING_INTS: [&str; 2] = ["display.max_fps", "display.smooth_frames"];

/// The "Frame pacing" rows: V-sync, the frame cap and the even game clock, each with its help.
fn pacing_rows(ui: &mut Ui, settings: &mut Settings) {
    ui.label(None, "Frame pacing (E-0014):");
    if let Some(d) = def(settings, "display.vsync").cloned() {
        let mut on = settings.bool(d.key);
        ui.checkbox(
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
        ui.checkbox(hash!(d.key), &label_of(&d), &mut on);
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
    let (lo, hi) = d.range.unwrap_or((0.0, 100.0));
    let now = settings.int(key);
    let mut v = now as f32;
    slider(ui, hash!(key), &label_of(&d), lo as f32..hi as f32, &mut v);
    if v.round() as i64 != now {
        let _ = settings.set(key, Value::Int(v.round() as i64));
    }
    help_lines(ui, &d);
}

/// The definition of `key` (one of ours, so it exists; the windowless test checks).
fn def<'a>(settings: &'a Settings, key: &str) -> Option<&'a SettingDef> {
    settings.defs().iter().find(|d| d.key == key)
}

/// The label beside a widget, with "(!)" when the setting has a warning (macroquad's font has no ⚠).
fn label_of(d: &SettingDef) -> String {
    match d.risk {
        Some(_) => format!("{} (!)", d.label),
        None => d.label.to_string(),
    }
}

/// The help (and warning) under a row, wrapped to the panel's width.
fn help_lines(ui: &mut Ui, d: &SettingDef) {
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
}
