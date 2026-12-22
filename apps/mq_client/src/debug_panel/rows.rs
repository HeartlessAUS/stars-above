//! # F5 widgets drawn from the settings table (Spike 1 bridge, plan G-0025 T4)
//!
//! **What it's for.** Every F5 control that changes a world setting is drawn here, from that setting's row in the
//! settings table (`sa_server` `tuning_table.rs`): its label, its range, its (!) warning and its help text all come
//! from the row, and a change is sent as `DebugCmd::Set { key, value }`. The tabs keep their hand-made layout (which
//! setting goes where, separators, comments); they just name the setting:
//!
//! ```text
//!   tab code:  row(ui, t, "space.air_drag", cmds)
//!                 └─► the table's row "space.air_drag": label "air drag (x) 0 = none", 0.0 to 3.0, help, risk
//!                 └─► slider ──moved──► DebugCmd::Set { key: "space.air_drag", value: Float(…) } ──► the server
//!   end of tab: more(ui, t, "Space", cmds)   every row of that tab the code above didn't draw, generated
//!               footer(ui, "Space")          the help of the setting you changed last
//! ```
//!
//! WHY a new setting needs no UI code: [`more`] draws every row of the tab that wasn't hand-placed, so adding a row
//! to the table is enough for it to appear (at the bottom of its tab, under "More").
//!
//! WHY thread-local cells for "drawn this frame" and "changed last": the panel is drawn fresh every frame by
//! macroquad's immediate-mode UI, and the game loop is one thread, so one small cell each is the simplest home (the
//! Space tab keeps its typed boxes the same way); no new parameter has to go through every tab.
//!
//! WHY the server's range and not the old slider's: where they differed, the server clamped anyway, so the slider
//! now covers exactly what the server allows (the bridge report lists each one that changed).

use super::slider;
use macroquad::hash;
use macroquad::ui::Ui;
use sa_net::{DebugCmd, TuneValue};
use sa_server::Tuning;
use sa_server::tuning_table::{self, Kind, TuningRow};
use std::cell::{Cell, RefCell};

thread_local! {
    /// The keys drawn by hand so far this frame (so [`more`] draws only the others).
    static DRAWN: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    /// The setting changed last (its help shows at the foot of its tab).
    static LAST: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// Start a new frame of the panel: nothing drawn yet.
pub(crate) fn start_frame() {
    DRAWN.with(|d| d.borrow_mut().clear());
}

/// Draw setting `key`'s widget: a slider for a number, a tick box for a switch, a drop-down for a choice. If it
/// changed, queue `DebugCmd::Set`.
pub(crate) fn row(ui: &mut Ui, t: &Tuning, key: &'static str, cmds: &mut Vec<DebugCmd>) {
    if let Some(r) = placed(ui, key) {
        draw(ui, t, r, Style::Slider, cmds);
    }
}

/// Draw setting `key` (a number) as a whole-number box instead of a slider: for numbers too big for a slider's 50 px
/// value box (it showed "20000.0" cut off). Drag it sideways to nudge it, or hold Ctrl and click it to type a number
/// (Enter to finish).
pub(crate) fn row_box(ui: &mut Ui, t: &Tuning, key: &'static str, cmds: &mut Vec<DebugCmd>) {
    if let Some(r) = placed(ui, key) {
        draw(ui, t, r, Style::Box, cmds);
    }
}

/// Draw whole-number setting `key` as a slider in bigger units: it shows the value divided by `per` (e.g. bytes as
/// KB with `per` = 1000) and sends the chosen number times `per`.
pub(crate) fn row_scaled(
    ui: &mut Ui,
    t: &Tuning,
    key: &'static str,
    per: i64,
    cmds: &mut Vec<DebugCmd>,
) {
    if let Some(r) = placed(ui, key) {
        draw(ui, t, r, Style::Scaled(per), cmds);
    }
}

/// Gravity everywhere S3 (G-0049): draw setting `key` a SECOND time, on a tab that isn't its own (F5 → Movement →
/// "Gravity follows" gathers rows from four tabs). The same widget, the same key and the same `Set` command as on its
/// own tab; it still has its hand-made place there. WHY a separate name from [`row`]: the windowless tests count each
/// `row(` call as a key's one home ("placed once"); this is a view, not a home. The help of a row changed here shows
/// at the foot of this tab too ([`footer`]).
pub(crate) fn also(ui: &mut Ui, t: &Tuning, key: &'static str, cmds: &mut Vec<DebugCmd>) {
    if let Some(r) = placed(ui, key) {
        draw(ui, t, r, Style::Slider, cmds);
    }
}

/// Every row of `tab` not drawn by hand this frame, under a "More" heading (nothing if there are none). Numbers
/// whose range is too wide for a slider get the whole-number box.
pub(crate) fn more(ui: &mut Ui, t: &Tuning, tab: &str, cmds: &mut Vec<DebugCmd>) {
    let drawn = DRAWN.with(|d| d.borrow().clone());
    let rest: Vec<&TuningRow> = (tuning_table::rows().iter())
        .filter(|r| r.tab == tab && !drawn.contains(&r.key))
        .collect();
    if rest.is_empty() {
        return;
    }
    ui.separator();
    ui.label(None, "More");
    for r in rest {
        let wide = matches!(r.kind, Kind::Int { min, max } if max - min > 10_000);
        let style = if wide { Style::Box } else { Style::Slider };
        draw(ui, t, r, style, cmds);
    }
}

/// The help of the setting changed last, if it's on `tab`: its label, then its help (and its warning) wrapped to the
/// panel's width. WHY "changed last" rather than "under the mouse": macroquad's UI can't tell which widget the mouse
/// is over.
pub(crate) fn footer(ui: &mut Ui, tab: &str) {
    let Some(r) = LAST.with(Cell::get).and_then(tuning_table::row) else {
        return;
    };
    if r.tab != tab && !DRAWN.with(|d| d.borrow().contains(&r.key)) {
        return; // gravity S3: a row drawn on this tab by `also` shows its help here too
    }
    ui.separator();
    ui.label(None, &format!("{}:", r.label));
    let mut text = r.help.to_string();
    if let Some(risk) = r.risk {
        text.push_str(&format!(" (!) {risk}"));
    }
    for line in wrap(&text, FOOTER_CHARS) {
        ui.label(None, &line);
    }
}

/// How many characters of the help fit on one line of the panel (macroquad's font: 7 px a letter, 540 px wide).
pub(crate) const FOOTER_CHARS: usize = 74;

/// The widget a row is drawn with.
#[derive(Clone, Copy)]
enum Style {
    Slider,
    Box,
    Scaled(i64),
}

/// Look up `key`'s row and note it as drawn by hand. A key the table doesn't have shows a warning line instead (the
/// windowless test `every_key_a_tab_names_exists` keeps this from happening).
fn placed(ui: &mut Ui, key: &'static str) -> Option<&'static TuningRow> {
    DRAWN.with(|d| d.borrow_mut().push(key));
    let r = tuning_table::row(key);
    if r.is_none() {
        ui.label(None, &format!("(!) no setting called '{key}'"));
    }
    r
}

/// The words beside a row's widget: its label, with "(!)" added if the row has a warning and the label doesn't say
/// so yet.
fn label_of(r: &TuningRow) -> String {
    match r.risk {
        Some(_) if !r.label.contains("(!)") => format!("{} (!)", r.label),
        _ => r.label.to_string(),
    }
}

/// Draw one row with `style`; queue `Set` if it changed.
fn draw(ui: &mut Ui, t: &Tuning, r: &'static TuningRow, style: Style, cmds: &mut Vec<DebugCmd>) {
    let id = hash!(r.key);
    let label = label_of(r);
    let changed = match (&r.kind, r.get(t)) {
        (Kind::Float { min, max }, TuneValue::Float(now)) => match style {
            Style::Box => float_box(ui, id, &label, (*min, *max), now),
            _ => float_slider(ui, id, &label, (*min, *max), now),
        },
        (Kind::Int { min, max }, TuneValue::Int(now)) => match style {
            Style::Box => int_box(ui, id, &label, (*min, *max), now),
            Style::Scaled(per) => int_slider(ui, id, &label, (*min / per, *max / per), now / per)
                .map(|v| match v {
                    TuneValue::Int(n) => TuneValue::Int(n * per),
                    other => other,
                }),
            Style::Slider => int_slider(ui, id, &label, (*min, *max), now),
        },
        (Kind::Bool, TuneValue::Bool(now)) => tick_box(ui, id, &label, now),
        (Kind::Choice { names, labels }, TuneValue::Choice(now)) => {
            drop_down(ui, id, &label, (names, labels), &now)
        }
        _ => None, // a row whose kind and value disagree: the table's tests rule this out
    };
    if let Some(value) = changed {
        LAST.with(|l| l.set(Some(r.key)));
        cmds.push(DebugCmd::Set {
            key: r.key.to_string(),
            value,
        });
    }
}

/// A number slider; the new value if it moved more than a hair (one part in a thousand, as before the table).
fn float_slider(
    ui: &mut Ui,
    id: u64,
    label: &str,
    (lo, hi): (f64, f64),
    now: f64,
) -> Option<TuneValue> {
    let mut v = now as f32;
    slider(ui, id, label, lo as f32..hi as f32, &mut v);
    ((v as f64 - now).abs() > 1e-3 * now.abs().max(1.0)).then_some(TuneValue::Float(v as f64))
}

/// A whole-number slider; the new value if it moved to another whole number.
fn int_slider(
    ui: &mut Ui,
    id: u64,
    label: &str,
    (lo, hi): (i64, i64),
    now: i64,
) -> Option<TuneValue> {
    let mut v = now as f32;
    slider(ui, id, label, lo as f32..hi as f32, &mut v);
    (v.round() as i64 != now).then_some(TuneValue::Int(v.round() as i64))
}

/// A whole-number box for a whole-number setting; the new value (held to the range) if it changed.
fn int_box(ui: &mut Ui, id: u64, label: &str, (lo, hi): (i64, i64), now: i64) -> Option<TuneValue> {
    let (lo, hi) = (lo.max(0) as u32, hi.clamp(0, u32::MAX as i64) as u32);
    let now = now.clamp(0, u32::MAX as i64) as u32;
    let mut v = now;
    ui.drag(id, label, Some((lo, hi)), &mut v);
    (v != now).then_some(TuneValue::Int(v.clamp(lo, hi) as i64))
}

/// A whole-number box for a number setting (its fraction is dropped while shown); the new value if it changed.
fn float_box(
    ui: &mut Ui,
    id: u64,
    label: &str,
    (lo, hi): (f64, f64),
    now: f64,
) -> Option<TuneValue> {
    let (lo, hi) = (lo.max(0.0) as u32, hi.max(0.0) as u32);
    let now = now.max(0.0) as u32;
    let mut v = now;
    ui.drag(id, label, Some((lo, hi)), &mut v);
    (v != now).then_some(TuneValue::Float(v.clamp(lo, hi) as f64))
}

/// A tick box; the new value if it was clicked.
fn tick_box(ui: &mut Ui, id: u64, label: &str, now: bool) -> Option<TuneValue> {
    let mut v = now;
    super::tick_box::tick_box(ui, id, label, &mut v);
    (v != now).then_some(TuneValue::Bool(v))
}

/// A drop-down of a choice's options (their F5 words); the chosen option's RON name if it changed.
fn drop_down(
    ui: &mut Ui,
    id: u64,
    label: &str,
    (names, labels): (&[String], &[&'static str]),
    now: &str,
) -> Option<TuneValue> {
    let was = names.iter().position(|n| n == now).unwrap_or(0);
    let mut i = was;
    ui.combo_box(id, label, labels, &mut i);
    let i = i.min(names.len().saturating_sub(1));
    (i != was).then(|| TuneValue::Choice(names[i].clone()))
}

/// Cut `text` into lines of at most `width` characters, at spaces (also the Look tab's help lines).
pub(crate) fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("never empty");
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
            lines.push(word.to_string());
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines
}

#[cfg(test)]
mod tests;
