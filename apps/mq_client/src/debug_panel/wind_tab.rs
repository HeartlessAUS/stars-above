//! # The F5 Wind tab (Spike 1 M4, slice 1)
//!
//! **What it's for.** The weather (let the planet's seed decide, or hold one kind), each weather's wind, and the shape
//! of the wind: gusts, height, shelter. Each control is drawn from its settings-table row (`sa_server`
//! `tuning_table/wind.rs`: label, range, (!) warning and help) and sends `DebugCmd::Set`, so the server stays the
//! authority. The last lines say what blows at you now.
//!
//! ```text
//!   Wind tab ──Set "weather.…" / "wind.…"──► server Tuning.weather, Tuning.wind ──► sa_sim::wind (the formula)
//!   last lines ◄── Session::wind_line, wind_seen
//! ```
//!
//! Slice 2 added "What the wind pushes": bodies, players in the air, flying pixels; slice 2b players on foot.
//!
//! **"This window"** (slice 4) is the grass and the weather's looks. Those are YOUR window's settings (`sa_settings`
//! `grass.rs`, `weather_looks.rs`), not the server's: nothing is sent, and `main.rs` saves the settings file when one
//! changed, as it does for the Look tab.

use super::look_tab::{bool_row, def, help_lines, int_row_as, label_of};
use super::rows::row;
use super::slider;
use super::tick_box::button_if;
use macroquad::hash;
use macroquad::ui::Ui;
use sa_client::session::Session;
use sa_client::session::skip_words;
use sa_net::{DebugCmd, WindCmd};
use sa_server::Tuning;
use sa_settings::{Settings, Value};

/// This window's rows, in order.
const WINDOW_ROWS: [&str; 17] = [
    "grass.shoots",
    "grass.long_share",
    "grass.long_min_px",
    "grass.long_max_px",
    "grass.short_min_px",
    "grass.short_max_px",
    "grass.density",
    "grass.flower_chance",
    "grass.stiffness",
    "grass.knock",
    "grass.shine",
    "grass.nodes",
    "grass.max_shoots",
    "look.rain",
    "look.wind_streaks",
    "look.storm_sky",
    "look.ship_spray", // fix run 22
];

/// Draw the tab: the weather first, then each weather's numbers, then the wind's shape, then what blows now.
pub(super) fn section(
    ui: &mut Ui,
    t: &Tuning,
    session: &Session,
    settings: &mut Settings,
    cmds: &mut Vec<DebugCmd>,
) {
    row(ui, t, "weather.force", cmds);
    skip_button(ui, session, cmds);
    row(ui, t, "wind.model", cmds);
    row(ui, t, "wind.strength", cmds);
    ui.label(
        None,
        "Grass, rain and sky settings: at the bottom of this tab.",
    );
    for line in session.wind_line().split(" | ") {
        ui.label(None, line);
    }
    let w = session.wind_seen().stats;
    ui.label(
        None,
        &format!(
            "local winds {} | shelter columns changed {} (most {}) | {} us",
            w.sources, w.shelter_columns, w.shelter_columns_max, w.us
        ),
    );
    ui.label(
        None,
        &format!(
            "looks at the wind {} a tick (most {}) | bodies woken {}",
            w.samples, w.samples_max, w.woken
        ),
    );
    ui.separator();
    ui.label(None, "What the wind pushes");
    ui.label(
        None,
        "A full ship is blown like an empty one, until cargo has real mass.",
    );
    for key in [
        "wind.pushes",
        "wind.body_push",
        "wind.players",
        "wind.player_from", // slice 2b: from which wind on, and on foot
        "wind.player_full",
        "wind.walk_against",
        "wind.walk_with",
        "wind.player_model",
        "wind.player_share",
        "wind.particles",
        "wind.wake_accel",
        "wind.wake_afloat",
    ] {
        row(ui, t, key, cmds);
    }
    ui.separator();
    ui.label(None, "Weather");
    for key in [
        "weather.storms",
        "weather.heavy_share",
        "weather.drizzle_share",
        "weather.slot_s",
        "weather.change_s",
    ] {
        row(ui, t, key, cmds);
    }
    ui.label(None, "How hard each weather blows");
    for key in [
        "weather.calm",
        "weather.breezy",
        "weather.windy",
        "weather.drizzle_least",
        "weather.drizzle_most",
        "weather.storm",
        "weather.heavy",
    ] {
        row(ui, t, key, cmds);
    }
    ui.label(None, "How much each weather gusts");
    for key in [
        "weather.calm_gusts",
        "weather.breezy_gusts",
        "weather.windy_gusts",
        "weather.drizzle_gusts",
        "weather.storm_gusts",
        "weather.heavy_gusts",
    ] {
        row(ui, t, key, cmds);
    }
    ui.label(None, "Rain and dark sky (only a picture)");
    for key in [
        "weather.drizzle_rain",
        "weather.storm_rain",
        "weather.heavy_rain",
        "weather.drizzle_dark",
        "weather.storm_dark",
        "weather.heavy_dark",
    ] {
        row(ui, t, key, cmds);
    }
    ui.separator();
    ui.label(None, "The wind's shape");
    for key in [
        "wind.ground_share",
        "wind.full_height",
        "wind.gust_big",
        "wind.gust_small",
        "wind.shelter",
        "wind.shelter_reach",
    ] {
        row(ui, t, key, cmds);
    }
    ui.separator();
    ui.label(None, "This window: grass, rain and sky (only a picture)");
    for key in WINDOW_ROWS {
        window_row(ui, settings, key);
    }
}

/// Slice 4c, for quick testing: don't wait for the change of weather that is going on. It goes to the server like any
/// setting, so everybody sees it, and a guest who may use F5 can press it too. Grey while nothing is changing.
fn skip_button(ui: &mut Ui, session: &Session, cmds: &mut Vec<DebugCmd>) {
    let (changing, words) = skip_words(&session.wind_seen());
    if button_if(ui, changing, "Skip the weather change") {
        cmds.push(DebugCmd::Wind(WindCmd::SkipChange));
    }
    ui.label(None, &words);
}

/// One of this window's own settings: a tick box or a slider, then its help.
fn window_row(ui: &mut Ui, settings: &mut Settings, key: &'static str) {
    let Some(d) = def(settings, key).cloned() else {
        ui.label(None, &format!("(!) no setting called '{key}'"));
        return;
    };
    match d.default {
        Value::Bool(_) => bool_row(ui, settings, &d),
        Value::Int(_) => int_row_as(ui, settings, &d),
        _ => {
            let (lo, hi) = d.range.unwrap_or((0.0, 1.0));
            let now = settings.float(key);
            let mut v = now as f32;
            slider(ui, hash!(key), &label_of(&d), lo as f32..hi as f32, &mut v);
            // Whole hundredths, so the settings file and the slider say the same number.
            let stepped = (v as f64 * 100.0).round() / 100.0;
            if (stepped - now).abs() > 1e-9 {
                let _ = settings.set(key, Value::Float(stepped.clamp(lo, hi)));
            }
            help_lines(ui, &d);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_settings::spike0_defs;

    /// Every grass and weather-look setting is on the tab, and every row's label fits the panel's 33 letters.
    #[test]
    fn every_window_look_of_the_wind_is_on_the_tab_and_fits() {
        let s = Settings::new(spike0_defs());
        for key in WINDOW_ROWS {
            let d = def(&s, key).unwrap_or_else(|| panic!("no setting {key}"));
            let label = label_of(d);
            assert!(label.chars().count() <= 33, "{key}: '{label}' is too long");
            assert!(d.help.len() > 30, "{key}: help text");
        }
        for d in s.defs().iter().filter(|d| d.category == "Grass") {
            assert!(WINDOW_ROWS.contains(&d.key), "{} isn't on the tab", d.key);
        }
    }
}
