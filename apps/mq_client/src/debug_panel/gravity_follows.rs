//! # F5 → Movement → **Gravity follows** (gravity everywhere S3, plan G-0049)
//!
//! **What it's for.** Gravity everywhere made each system that's timed or thresholded for Earth follow the planet's
//! gravity (waves, splashes, the water drag on boats, the slosh in a hold, a detector's time window), each behind its
//! own on/off setting so the old game is always one click away. Those settings live on four different tabs (Floating,
//! Water, Sand & water, and your Developer settings). Hearty wants to switch them while changing gravity, so this
//! group shows them all in one place, right under the gravity buttons:
//!
//! ```text
//!   Movement tab:  gravity [slider]  Moon Mars Earth Heavy Crush
//!                  Gravity follows: [all on (default)] [all off (as before)]
//!                    boats and gravity (!)        real / arcade        floating.gravity_model
//!                    water drag follows gravity   [x]                  floating.drag_follows_gravity
//!                    …one row per "follows gravity" setting (LAWS in sa_server gravity_here.rs)…
//!                    detectors follow gravity (!) [x]                  dev.detectors_follow_gravity (yours)
//! ```
//!
//! WHY the rows are drawn here AND stay on their own tabs: the rows keep their keys, tabs and saved values (a
//! preset, a save and every script still name them the same way); this group is a second view of the same settings
//! ([`super::rows::also`]), so ticking a box here is exactly ticking it on its own tab.
//!
//! WHY the two buttons as well as the `gravity-today` preset (`presets/gravity-today.ron`): a preset is a whole set
//! of numbers, so loading it also puts the gravity back to 1 g; the buttons switch ONLY these rows and keep the
//! gravity you picked, which is what a side-by-side "follow / don't follow" on the Moon needs.

use super::rows::also;
use macroquad::ui::Ui;
use sa_net::{DebugCmd, TuneValue};
use sa_settings::{Settings, Value};

/// The world's "follows gravity" rows shown in the group, in order: first the boats' model (real or arcade), then
/// the on/off laws gravity everywhere added (S1, S2), then the older rows that already followed gravity before it.
/// A test checks every `Follows::Setting` row of the law table is here (or is [`DETECTORS_KEY`]).
pub(crate) const WORLD_ROWS: [&str; 9] = [
    "floating.gravity_model",
    "floating.drag_follows_gravity",
    "floating.slosh_follows_gravity",
    "water.waves_follow_gravity",
    "water.splashes_follow_gravity",
    "sim.water_follows_gravity",
    "sky.sand_gravity",
    "space.thrust_reference",
    "bodies.plough_follows_gravity", // I-0161 run 2 S1: the plough speed × √g (law row PLOUGH_SPEED)
];

/// The laws the two buttons switch: the on/off settings gravity everywhere added (on = its default; off = the game
/// before it). The older rows (water flow, sky sand, thrust) and the boats' model aren't touched: off would not be
/// "as before" for them.
pub(crate) const NEW_LAWS: [&str; 4] = [
    "floating.drag_follows_gravity",
    "floating.slosh_follows_gravity",
    "water.waves_follow_gravity",
    "water.splashes_follow_gravity",
];

/// Detector #12's window (`sa_settings` dev.rs): YOUR window's setting, not the world's, so it's drawn from the
/// settings file, not the settings table.
pub(crate) const DETECTORS_KEY: &str = "dev.detectors_follow_gravity";

/// Its label here. WHY not the settings file's: "Detectors: time windows follow gravity" plus " (!)" is 42 letters,
/// and the panel's label column holds 33.
pub(crate) const DETECTORS_LABEL: &str = "detectors follow gravity";

/// Draw the group: a heading, the two buttons, one row per setting.
pub(crate) fn section(
    ui: &mut Ui,
    t: &sa_server::Tuning,
    settings: &mut Settings,
    cmds: &mut Vec<DebugCmd>,
) {
    ui.label(None, "Gravity follows (each row is on its own tab too)");
    if ui.button(None, "all on (default)") {
        switch_all(settings, cmds, true);
    }
    ui.same_line(0.0); // two buttons in one row (never after a tick box: V-0006)
    if ui.button(None, "all off (as before)") {
        switch_all(settings, cmds, false);
    }
    for key in WORLD_ROWS {
        also(ui, t, key, cmds);
    }
    detectors_row(ui, settings);
}

/// The two buttons: every new law on (the default) or off (the game before gravity everywhere), detector window too.
fn switch_all(settings: &mut Settings, cmds: &mut Vec<DebugCmd>, on: bool) {
    for key in NEW_LAWS {
        cmds.push(DebugCmd::Set {
            key: key.to_string(),
            value: TuneValue::Bool(on),
        });
    }
    let _ = settings.set(DETECTORS_KEY, Value::Bool(on));
}

/// Detector #12's window: a tick box for your setting. It works at once (the report key reads it every frame,
/// `report.rs` `keys`) for this window's session; like the F5 world rows it isn't written to your settings file.
fn detectors_row(ui: &mut Ui, settings: &mut Settings) {
    let Some(d) = settings.defs().iter().find(|d| d.key == DETECTORS_KEY) else {
        return; // impossible: the windowless test checks the setting exists
    };
    let label = match d.risk {
        Some(_) => format!("{DETECTORS_LABEL} (!)"),
        None => DETECTORS_LABEL.to_string(),
    };
    let mut on = settings.bool(DETECTORS_KEY);
    super::tick_box::tick_box(ui, macroquad::hash!(DETECTORS_KEY), &label, &mut on);
    if on != settings.bool(DETECTORS_KEY) {
        let _ = settings.set(DETECTORS_KEY, Value::Bool(on));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_server::gravity_here::{Follows, LAWS};
    use sa_server::tuning_table;

    /// The setting keys the law table names as switching a law
    /// (`Follows::Setting("floating.drag_follows_gravity (S1)")` → "floating.drag_follows_gravity"), each once.
    fn law_setting_keys() -> Vec<&'static str> {
        let mut keys: Vec<&'static str> = (LAWS.iter())
            .filter_map(|r| match r.follows {
                Follows::Setting(text) => text.split_whitespace().next(),
                _ => None,
            })
            .collect();
        keys.sort_unstable();
        keys.dedup();
        keys
    }

    /// Every setting the law table says switches a law is in the group, so a slice that adds one can't forget it.
    #[test]
    fn every_law_setting_is_in_the_group() {
        let keys = law_setting_keys();
        assert!(keys.len() >= 5, "{keys:?}");
        for key in keys {
            assert!(
                WORLD_ROWS.contains(&key) || key == DETECTORS_KEY,
                "{key} switches a law but isn't in F5 → Movement → Gravity follows"
            );
        }
    }

    /// Every world row exists in the settings table and still lives on its own tab (the group is a second view).
    #[test]
    fn every_world_row_exists_and_keeps_its_own_tab() {
        for key in WORLD_ROWS {
            let r = tuning_table::row(key).unwrap_or_else(|| panic!("no setting '{key}'"));
            assert_ne!(r.tab, "Movement", "{key}");
        }
        for key in NEW_LAWS {
            assert!(WORLD_ROWS.contains(&key), "{key}");
            let r = tuning_table::row(key).expect("checked above");
            assert_eq!(
                r.default_value(),
                TuneValue::Bool(true),
                "{key}: on by default"
            );
        }
    }

    /// The detector row is a real setting, on by default, and its label (with its "(!)") fits the 33-letter column.
    #[test]
    fn the_detector_row_is_a_setting_and_fits() {
        let defs = sa_settings::spike0_defs();
        let d = (defs.iter().find(|d| d.key == DETECTORS_KEY)).expect("the setting exists");
        assert_eq!(d.default, Value::Bool(true));
        let label = format!("{DETECTORS_LABEL} (!)");
        assert!(label.chars().count() <= 33, "{label}");
    }
}
