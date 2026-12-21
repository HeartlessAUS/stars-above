//! # Drawing the scenario menu (plan G-0029)
//!
//! Plain `draw_rectangle` / `draw_text`, NOT macroquad's `ui` widgets. WHY: macroquad draws `ui` panels inside
//! `next_frame()`, after the agent window takes its screenshot, so a `ui` menu would never show in an agent picture
//! (the F5 panel has that problem). Drawn this way, `scripts/scenario-menu.ron` can photograph it.
//!
//! ```text
//! +----------------------------------------------------------------------+
//! | Scenarios   [Search: sand_            ]   game paused            [X] |
//! | Recent (2)    | -- Sand and crumbs (11) --                           |
//! | Favourites (9)| * 7 sand-bed  A deep sand bed           spike-0 M3b  |
//! | All (58)      |   sand-burial  Buried under a heap of sand            |
//! | Start (6) ... |   ...                                                 |
//! |----------------------------------------------------------------------|
//! | A deep sand bed                                             [ Load ] |
//! | scenarios/sand-bed.ron | Sand and crumbs | spike-0 M3b               |
//! | 40 px of loose sand over stone. Stand to sink your feet in ...       |
//! | Type to search | Up/Down choose | Left/Right or Tab: group | ...     |
//! +----------------------------------------------------------------------+
//! ```
//! [`Layout`] is the one place the boxes are worked out, so clicks (`scenario_menu_view.rs`) and drawing agree.

use macroquad::prelude::*;
use sa_client::scenario_menu::{Group, Line, ScenarioMenu};
use std::f32::consts::PI;

/// Heights of one group row and one scenario row, px.
const GROUP_H: f32 = 30.0;
const ROW_H: f32 = 28.0;
/// The space at the left of each scenario row for its star and favourite number (a click there stars it).
const STAR_W: f32 = 44.0;
/// Text sizes. Chosen to read comfortably in the default 1280 x 720 window.
const TITLE_SIZE: f32 = 32.0;
const GROUP_SIZE: f32 = 22.0;
const ROW_SIZE: f32 = 21.0;
const DETAIL_SIZE: f32 = 20.0;
const HELP_SIZE: f32 = 18.0;

const PANEL: Color = Color::new(0.07, 0.08, 0.11, 0.96);
const BOX: Color = Color::new(0.12, 0.13, 0.18, 1.0);
const BORDER: Color = Color::new(0.35, 0.40, 0.55, 1.0);
const CHOSEN: Color = Color::new(0.20, 0.33, 0.58, 1.0);
const DIM: Color = Color::new(0.62, 0.65, 0.72, 1.0);
const HEADING: Color = Color::new(0.55, 0.80, 1.0, 1.0);
const STAR_ON: Color = Color::new(1.0, 0.82, 0.25, 1.0);
const LOAD: Color = Color::new(0.18, 0.50, 0.28, 1.0);

/// Where every part of the menu goes for a window `sw` x `sh` px.
pub struct Layout {
    pub panel: Rect,
    pub search: Rect,
    pub close: Rect,
    pub groups: Rect,
    pub rows: Rect,
    pub details: Rect,
    pub load: Rect,
}

impl Layout {
    /// Work the boxes out from the window size (the menu fills the window less a small margin).
    pub fn new(sw: f32, sh: f32) -> Layout {
        let m = (sw.min(sh) * 0.03).clamp(8.0, 40.0);
        let panel = Rect::new(m, m, sw - 2.0 * m, sh - 2.0 * m);
        let (head_h, details_h, help_h, gap) = (56.0, 150.0, 30.0, 8.0);
        let top = panel.y + head_h;
        let body_h = (panel.h - head_h - details_h - help_h - 2.0 * gap).max(ROW_H);
        let left_w = (panel.w * 0.24).clamp(180.0, 300.0);
        let groups = Rect::new(panel.x + 12.0, top, left_w, body_h);
        let rows_x = groups.right() + 12.0;
        let rows = Rect::new(rows_x, top, panel.right() - 12.0 - rows_x, body_h);
        let details = Rect::new(
            panel.x + 12.0,
            rows.bottom() + gap,
            panel.w - 24.0,
            details_h,
        );
        let search_w = (panel.w - 400.0).clamp(160.0, 520.0);
        Layout {
            search: Rect::new(panel.x + 190.0, panel.y + 10.0, search_w, 36.0),
            close: Rect::new(panel.right() - 48.0, panel.y + 10.0, 36.0, 36.0),
            load: Rect::new(details.right() - 132.0, details.y + 12.0, 120.0, 42.0),
            panel,
            groups,
            rows,
            details,
        }
    }

    /// How many scenario rows fit.
    pub fn fit(&self) -> usize {
        ((self.rows.h / ROW_H).floor() as usize).max(1)
    }

    /// The group row under the mouse, if any (`n` groups).
    pub fn group_at(&self, m: Vec2, n: usize) -> Option<usize> {
        let i = ((m.y - self.groups.y) / GROUP_H).floor() as usize;
        (self.groups.contains(m) && i < n).then_some(i)
    }

    /// The visible scenario row under the mouse (0 = the top one shown), if any.
    pub fn row_at(&self, m: Vec2, fit: usize) -> Option<usize> {
        let i = ((m.y - self.rows.y) / ROW_H).floor() as usize;
        (self.rows.contains(m) && i < fit).then_some(i)
    }

    /// Is the mouse over the star part of a row?
    pub fn on_star(&self, m: Vec2) -> bool {
        m.x < self.rows.x + STAR_W
    }
}

/// Draw the whole menu. `key` = the menu key's name (for the help line); `show_tags` = `menu.show_tags`.
pub fn menu(menu: &mut ScenarioMenu, key: &str, show_tags: bool, paused: bool) {
    let (sw, sh) = (screen_width(), screen_height());
    let l = Layout::new(sw, sh);
    draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.0, 0.0, 0.0, 0.6));
    draw_rectangle(l.panel.x, l.panel.y, l.panel.w, l.panel.h, PANEL);
    outline(l.panel, BORDER);
    header(&l, menu.filter(), paused);
    groups(&l, menu);
    rows(&l, menu, show_tags);
    details(&l, menu);
    let help = format!(
        "Type to search | Up/Down: choose | Left/Right or Tab: group | Enter or double-click: load | * or star: favourite | {key} or Esc: close"
    );
    let help = fit(&help, HELP_SIZE, l.panel.w - 24.0);
    draw_text(
        &help,
        l.panel.x + 12.0,
        l.panel.bottom() - 10.0,
        HELP_SIZE,
        DIM,
    );
}

/// The title, the search box, "game paused" and the close button.
fn header(l: &Layout, filter: &str, paused: bool) {
    draw_text(
        "Scenarios",
        l.panel.x + 16.0,
        l.panel.y + 40.0,
        TITLE_SIZE,
        WHITE,
    );
    let s = l.search;
    draw_rectangle(s.x, s.y, s.w, s.h, BOX);
    outline(s, if filter.is_empty() { BORDER } else { HEADING });
    let caret = if (get_time() * 2.0) as i64 % 2 == 0 {
        "_"
    } else {
        ""
    };
    let (text, colour) = if filter.is_empty() {
        (
            "type to search names, titles, descriptions, tags".to_string(),
            DIM,
        )
    } else {
        (format!("{filter}{caret}"), WHITE)
    };
    let text = fit(&text, GROUP_SIZE, s.w - 16.0);
    draw_text(&text, s.x + 8.0, s.y + 25.0, GROUP_SIZE, colour);
    if paused {
        draw_text(
            "game paused",
            s.right() + 16.0,
            s.y + 25.0,
            GROUP_SIZE,
            YELLOW,
        );
    }
    let c = l.close;
    draw_rectangle(c.x, c.y, c.w, c.h, BOX);
    outline(c, BORDER);
    let k = 10.0;
    draw_line(c.x + k, c.y + k, c.right() - k, c.bottom() - k, 2.0, WHITE);
    draw_line(c.right() - k, c.y + k, c.x + k, c.bottom() - k, 2.0, WHITE);
}

/// The left column: each group with its count; the chosen one highlighted.
fn groups(l: &Layout, menu: &ScenarioMenu) {
    let g = l.groups;
    draw_rectangle(g.x, g.y, g.w, g.h, BOX);
    for (i, group) in menu.groups().iter().enumerate() {
        let y = g.y + i as f32 * GROUP_H;
        if y + GROUP_H > g.bottom() {
            break;
        }
        if i == menu.group() {
            draw_rectangle(g.x, y, g.w, GROUP_H, CHOSEN);
        }
        let colour = match group {
            Group::Category(_) => WHITE,
            _ => HEADING, // Recent, Favourites and All stand out from the categories
        };
        let text = format!("{} ({})", group.label(), menu.group_count(i));
        draw_text(
            fit(&text, GROUP_SIZE, g.w - 16.0),
            g.x + 10.0,
            y + 22.0,
            GROUP_SIZE,
            colour,
        );
    }
}

/// The right column: the chosen group's rows from the scroll position, a scroll bar, or a line saying why it's empty.
fn rows(l: &Layout, menu: &mut ScenarioMenu, show_tags: bool) {
    let r = l.rows;
    draw_rectangle(r.x, r.y, r.w, r.h, BOX);
    let fit_rows = l.fit();
    let top = menu.scroll_for(fit_rows);
    let lines = menu.lines();
    if lines.is_empty() {
        draw_text(empty_text(menu), r.x + 12.0, r.y + 22.0, ROW_SIZE, DIM);
        return;
    }
    for (i, line) in lines.iter().skip(top).take(fit_rows).enumerate() {
        let y = r.y + i as f32 * ROW_H;
        match line {
            Line::Heading { category, count } => heading_row(r, y, category, *count),
            Line::Item(e) => item_row(r, y, menu, *e, show_tags),
        }
    }
    if lines.len() > fit_rows {
        let bar_h = r.h * fit_rows as f32 / lines.len() as f32;
        let bar_y = r.y + r.h * top as f32 / lines.len() as f32;
        draw_rectangle(r.right() - 6.0, bar_y, 4.0, bar_h, BORDER);
    }
}

/// Why the chosen group shows nothing.
fn empty_text(menu: &ScenarioMenu) -> &'static str {
    match (menu.filter().is_empty(), menu.groups().get(menu.group())) {
        (false, _) => {
            "Nothing here matches the search (Backspace to change it; the counts show where matches are)."
        }
        (true, Some(Group::Recent)) => "No scenarios loaded yet: the ones you load show up here.",
        (true, Some(Group::Favourites)) => {
            "No favourites yet: click a row's star (or press *) to add one."
        }
        _ => "No scenarios here.",
    }
}

/// A category heading inside "All".
fn heading_row(r: Rect, y: f32, category: &str, count: usize) {
    let text = format!("-- {category} ({count}) --");
    draw_text(&text, r.x + 12.0, y + 21.0, ROW_SIZE, HEADING);
}

/// One scenario row: star, favourite number, name, title, tags.
fn item_row(r: Rect, y: f32, menu: &ScenarioMenu, e: usize, show_tags: bool) {
    let info = &menu.entries()[e];
    if menu.selected().is_some_and(|s| s.name == info.name) {
        draw_rectangle(r.x, y, r.w - 8.0, ROW_H, CHOSEN);
    }
    let fav = menu.favourite_key(&info.name);
    draw_star(r.x + 14.0, y + ROW_H / 2.0, 8.0, fav.is_some());
    if let Some(k) = fav.filter(|k| *k > 0) {
        draw_text(k.to_string(), r.x + 27.0, y + 20.0, 18.0, STAR_ON);
    }
    let x = r.x + STAR_W;
    let mut right = r.right() - 14.0;
    if show_tags && !info.tags.is_empty() {
        let tags = info.tags.join(" ");
        let w = measure_text(&tags, None, 18, 1.0).width;
        draw_text(&tags, right - w, y + 20.0, 18.0, DIM);
        right -= w + 16.0;
    }
    let name_w = measure_text(&info.name, None, ROW_SIZE as u16, 1.0).width;
    draw_text(
        fit(&info.name, ROW_SIZE, right - x),
        x,
        y + 20.0,
        ROW_SIZE,
        WHITE,
    );
    let title_x = x + name_w + 14.0;
    if title_x < right - 40.0 {
        let title = fit(&info.title, ROW_SIZE, right - title_x);
        draw_text(&title, title_x, y + 20.0, ROW_SIZE, DIM);
    }
}

/// The highlighted scenario: title, where it comes from, its description, and the Load button.
fn details(l: &Layout, menu: &ScenarioMenu) {
    let d = l.details;
    draw_rectangle(d.x, d.y, d.w, d.h, BOX);
    let Some(info) = menu.selected() else {
        draw_text(
            "Nothing selected.",
            d.x + 12.0,
            d.y + 28.0,
            DETAIL_SIZE,
            DIM,
        );
        return;
    };
    let text_w = l.load.x - d.x - 24.0;
    draw_text(
        fit(&info.title, 24.0, text_w),
        d.x + 12.0,
        d.y + 28.0,
        24.0,
        WHITE,
    );
    let mut from = format!("scenarios/{}.ron | {}", info.name, info.group());
    if !info.tags.is_empty() {
        from.push_str(&format!(" | tags: {}", info.tags.join(", ")));
    }
    draw_text(
        fit(&from, 18.0, text_w),
        d.x + 12.0,
        d.y + 52.0,
        18.0,
        HEADING,
    );
    let lines = wrap(&info.description, d.w - 24.0, &|t| {
        measure_text(t, None, DETAIL_SIZE as u16, 1.0).width
    });
    for (i, line) in lines.iter().take(4).enumerate() {
        let y = d.y + 78.0 + i as f32 * 22.0;
        draw_text(
            line,
            d.x + 12.0,
            y,
            DETAIL_SIZE,
            Color::new(0.9, 0.9, 0.92, 1.0),
        );
    }
    let b = l.load;
    draw_rectangle(b.x, b.y, b.w, b.h, LOAD);
    outline(b, WHITE);
    draw_text("Load", b.x + 32.0, b.y + 29.0, 26.0, WHITE);
}

/// A 1 px frame round `r`.
fn outline(r: Rect, colour: Color) {
    draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.5, colour);
}

/// A five-pointed star (the default font has no star character): filled gold for a favourite, a grey outline if not.
fn draw_star(cx: f32, cy: f32, r: f32, filled: bool) {
    let points: Vec<Vec2> = (0..10)
        .map(|k| {
            let a = -PI / 2.0 + k as f32 * PI / 5.0;
            let rr = if k % 2 == 0 { r } else { r * 0.45 };
            vec2(cx + rr * a.cos(), cy + rr * a.sin())
        })
        .collect();
    for k in 0..10 {
        let (a, b) = (points[k], points[(k + 1) % 10]);
        if filled {
            draw_triangle(vec2(cx, cy), a, b, STAR_ON);
        } else {
            draw_line(a.x, a.y, b.x, b.y, 1.5, DIM);
        }
    }
}

/// `text` cut to fit `max_w` px at `size`, ending in "..." when cut.
fn fit(text: &str, size: f32, max_w: f32) -> String {
    fit_with(text, max_w, &|t| {
        measure_text(t, None, size as u16, 1.0).width
    })
}

/// [`fit`] with any way of measuring (so it can be tested without a window). Finds the longest start that fits by
/// halving, so long descriptions don't cost a measurement per character every frame.
pub fn fit_with(text: &str, max_w: f32, measure: &dyn Fn(&str) -> f32) -> String {
    if measure(text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let candidate: String = chars[..mid].iter().collect::<String>() + "...";
        if measure(&candidate) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo]
        .iter()
        .collect::<String>()
        .trim_end()
        .to_string()
        + "..."
}

/// `text` broken into lines no wider than `max_w` (whole words; a word longer than a line gets a line of its own).
pub fn wrap(text: &str, max_w: f32, measure: &dyn Fn(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let candidate = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if measure(&candidate) <= max_w || line.is_empty() {
            line = candidate;
        } else {
            lines.push(std::mem::replace(&mut line, word.to_string()));
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pretend font: every character 10 px wide.
    fn ten(t: &str) -> f32 {
        t.chars().count() as f32 * 10.0
    }

    #[test]
    fn fit_keeps_short_text_and_cuts_long_text_with_dots() {
        assert_eq!(fit_with("sea", 100.0, &ten), "sea");
        assert_eq!(fit_with("abcdefghijkl", 100.0, &ten), "abcdefg...");
        assert!(ten(&fit_with("a very long title indeed", 120.0, &ten)) <= 120.0);
    }

    #[test]
    fn wrap_breaks_at_words_within_the_width() {
        let lines = wrap("one two three four five", 100.0, &ten);
        assert_eq!(lines, ["one two", "three four", "five"]);
        assert!(lines.iter().all(|l| ten(l) <= 100.0));
        assert_eq!(wrap("", 100.0, &ten), Vec::<String>::new());
    }

    #[test]
    fn the_layout_fits_the_default_window_and_clicks_land_where_drawn() {
        let l = Layout::new(1280.0, 720.0);
        assert!(l.fit() >= 12, "{} rows", l.fit());
        assert!(l.groups.h >= 12.0 * GROUP_H, "12 groups fit");
        assert!(l.details.bottom() <= l.panel.bottom());
        let first_row = vec2(l.rows.x + 100.0, l.rows.y + 5.0);
        assert_eq!(l.row_at(first_row, l.fit()), Some(0));
        assert!(!l.on_star(first_row));
        assert_eq!(
            l.group_at(vec2(l.groups.x + 5.0, l.groups.y + 35.0), 12),
            Some(1)
        );
        assert_eq!(
            l.group_at(vec2(l.groups.x + 5.0, l.groups.y + 35.0), 1),
            None
        );
    }
}
