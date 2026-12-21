//! # The scenario menu's brain: what it shows and what each key or click does (plan G-0029, idea I-0112)
//!
//! Hearty's words: "a real menu with categorized tests should be made for spikes now". With 58 scenarios
//! the old number keys (1–9, 0 for the next page) meant flipping through 7 pages blind.
//!
//! This file is the menu **with no drawing**: the front end (`apps/mq_client/src/scenario_menu_view.rs`) draws it
//! and turns real keys and clicks into calls here. Keeping the rules here means every one of them is unit-tested
//! without a window (see the tests at the bottom).
//!
//! ```text
//!   left column (groups)            right column (lines of the chosen group)
//!   Recent (3)                      ── Water (15) ──           <- a heading (only in "All")
//!   Favourites (9)                  * sea - Sea (a beach…)     <- an item (* = favourite)
//!   All (58)                        > swim-pool - A pool…      <- the selected item
//!   Start (6) … Other (0)
//!
//!   keys/clicks ──► ScenarioMenu::key / click_* ──► MenuAction::{None, Load(name), Close, FavouritesChanged}
//! ```
//! - Typing filters every group at once (name, title, description, category and tags; all the words must match),
//!   and the first letter typed jumps to **All**, so typing "sand" shows every sand scenario.
//! - Up/Down move (and wrap round), Left/Right change group (and wrap round), Enter loads, Esc closes.
//! - The menu never loads anything itself: `Load(name)` goes back to the front end, which saves the world you're
//!   leaving and loads through the same code as the number keys.

use sa_scenarios::{CATEGORIES, OTHER, ScenarioInfo};

/// Two clicks on the same row this close together (seconds) count as a double-click (load it).
pub const DOUBLE_CLICK_S: f64 = 0.4;

/// How many rows Page Up / Page Down move.
pub const PAGE_ROWS: usize = 10;

/// One entry in the left column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Group {
    /// The scenarios loaded most recently, newest first (`menu.recent`).
    Recent,
    /// Hearty's favourites, in number-key order (`menu.favourites`).
    Favourites,
    /// Every scenario, under a heading per category.
    All,
    /// One category, e.g. "Water".
    Category(String),
}

impl Group {
    /// The name shown in the left column.
    pub fn label(&self) -> &str {
        match self {
            Group::Recent => "Recent",
            Group::Favourites => "Favourites",
            Group::All => "All",
            Group::Category(c) => c,
        }
    }
}

/// A key the menu understands (the front end maps real keys onto these).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKey {
    Up,
    Down,
    /// Previous group (Left arrow, Shift+Tab).
    Left,
    /// Next group (Right arrow, Tab).
    Right,
    PageUp,
    PageDown,
    Enter,
    Escape,
    Backspace,
    /// Star or unstar the selected scenario (the `*` key).
    ToggleFavourite,
    /// A typed character: goes into the search box.
    Char(char),
}

/// What the front end must do after a key or click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuAction {
    /// Nothing (the menu changed only itself).
    None,
    /// Save the world you're in and load this scenario (the menu has closed itself).
    Load(String),
    /// The menu closed.
    Close,
    /// The favourites list changed: save it (`menu.favourites`).
    FavouritesChanged,
}

/// One line of the right column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// A category's heading (only in the "All" group) and how many of its scenarios match the search.
    Heading { category: String, count: usize },
    /// A scenario: an index into [`ScenarioMenu::entries`].
    Item(usize),
}

/// The menu's whole state. Made once from the scenario catalogue and the saved favourites and recent list.
#[derive(Clone, Debug)]
pub struct ScenarioMenu {
    entries: Vec<ScenarioInfo>,
    groups: Vec<Group>,
    open: bool,
    filter: String,
    /// Which entry of the catalogue matches the search (worked out once per change, not per frame).
    matching: Vec<bool>,
    group: usize,
    /// The selected scenario (an index into `entries`), kept by identity so it survives the search changing.
    selected: Option<usize>,
    /// The first line shown, and whether the next layout should scroll the selection into view.
    scroll: usize,
    follow: bool,
    favourites: Vec<String>,
    recent: Vec<String>,
    recent_cap: usize,
    /// The last click on a row: (entry, time in seconds), for double-clicks.
    last_click: Option<(usize, f64)>,
}

impl ScenarioMenu {
    /// A closed menu over `entries` (from `sa_scenarios::catalogue`), with the saved favourites and recent list.
    /// `recent_cap` is `menu.recent_count` (0 hides the Recent group).
    pub fn new(
        entries: Vec<ScenarioInfo>,
        favourites: Vec<String>,
        recent: Vec<String>,
        recent_cap: usize,
    ) -> ScenarioMenu {
        let mut m = ScenarioMenu {
            groups: Vec::new(),
            matching: vec![true; entries.len()],
            entries,
            open: false,
            filter: String::new(),
            group: 0,
            selected: None,
            scroll: 0,
            follow: true,
            favourites,
            recent,
            recent_cap: usize::MAX, // so set_recent_cap below always rebuilds
            last_click: None,
        };
        m.set_recent_cap(recent_cap);
        m
    }

    /// A closed menu over every scenario in `dir` (`sa_scenarios::catalogue`), for front ends that don't read the
    /// scenario files themselves.
    pub fn from_folder(
        dir: &std::path::Path,
        favourites: Vec<String>,
        recent: Vec<String>,
        recent_cap: usize,
    ) -> ScenarioMenu {
        ScenarioMenu::new(sa_scenarios::catalogue(dir), favourites, recent, recent_cap)
    }

    // ---- reading ----

    /// Every scenario the menu knows, in `sa_scenarios::list` order.
    pub fn entries(&self) -> &[ScenarioInfo] {
        &self.entries
    }

    /// Is the menu showing?
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The search text.
    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// The left column's groups, top to bottom.
    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    /// Which group is chosen (an index into [`ScenarioMenu::groups`]).
    pub fn group(&self) -> usize {
        self.group
    }

    /// How many scenarios in group `g` match the search (the number beside it in the left column).
    pub fn group_count(&self, g: usize) -> usize {
        self.items_of(g).len()
    }

    /// The selected scenario, if any row is selected.
    pub fn selected(&self) -> Option<&ScenarioInfo> {
        self.selected.map(|i| &self.entries[i])
    }

    /// The right column's lines for the chosen group (headings only in "All").
    pub fn lines(&self) -> Vec<Line> {
        let items = self.items_of(self.group);
        if self.groups.get(self.group) != Some(&Group::All) {
            return items.into_iter().map(Line::Item).collect();
        }
        let mut lines = Vec::new();
        let mut last: Option<&str> = None;
        for &i in &items {
            let cat = self.entries[i].group();
            if last != Some(cat) {
                let count = items
                    .iter()
                    .filter(|&&j| self.entries[j].group() == cat)
                    .count();
                lines.push(Line::Heading {
                    category: cat.to_string(),
                    count,
                });
                last = Some(cat);
            }
            lines.push(Line::Item(i));
        }
        lines
    }

    /// Which line the selection is on (an index into [`ScenarioMenu::lines`]).
    pub fn selected_line(&self) -> Option<usize> {
        let sel = self.selected?;
        self.lines().iter().position(|l| *l == Line::Item(sel))
    }

    /// The favourites as saved (`menu.favourites`), including any name no scenario has any more.
    pub fn favourites(&self) -> &[String] {
        &self.favourites
    }

    /// The favourites that exist, in order: number key 1 loads the first, 2 the second… (9 at most get a key).
    pub fn favourite_names(&self) -> Vec<String> {
        (self.favourites.iter())
            .filter(|n| self.index_of(n).is_some())
            .cloned()
            .collect()
    }

    /// Number key `digit` (1–9) in "favourites" mode: which scenario it loads, if any.
    pub fn favourite_for_key(&self, digit: usize) -> Option<String> {
        let names = self.favourite_names();
        (1..=9)
            .contains(&digit)
            .then(|| names.get(digit - 1).cloned())
            .flatten()
    }

    /// Is `name` a favourite? And if so its number key (1–9), or 0 when it's past the ninth.
    pub fn favourite_key(&self, name: &str) -> Option<usize> {
        let at = self.favourite_names().iter().position(|n| n == name)?;
        Some(if at < 9 { at + 1 } else { 0 })
    }

    /// The recent list, newest first (`menu.recent`).
    pub fn recent(&self) -> &[String] {
        &self.recent
    }

    // ---- opening and closing ----

    /// Open with the search empty and `current` (the scenario you're in) selected in its category.
    pub fn open_at(&mut self, current: &str) {
        self.open = true;
        self.set_filter(String::new());
        self.last_click = None;
        let found = self.index_of(current);
        let cat = found.map(|i| self.entries[i].group().to_string());
        let g = cat.and_then(|c| {
            let wanted = Group::Category(c);
            self.groups.iter().position(|g| *g == wanted)
        });
        self.group = g.unwrap_or_else(|| self.all_group());
        self.selected = found;
        self.fix_selection();
        self.follow = true;
    }

    /// Close (keeps the favourites and recent list, of course).
    pub fn close(&mut self) {
        self.open = false;
    }

    // ---- keys and clicks ----

    /// A key while the menu is open. See the file header for what each does.
    pub fn key(&mut self, k: MenuKey) -> MenuAction {
        self.follow = true;
        match k {
            MenuKey::Up => self.move_by(-1, true),
            MenuKey::Down => self.move_by(1, true),
            MenuKey::PageUp => self.move_by(-(PAGE_ROWS as i64), false),
            MenuKey::PageDown => self.move_by(PAGE_ROWS as i64, false),
            MenuKey::Left => self.change_group(-1),
            MenuKey::Right => self.change_group(1),
            MenuKey::Enter => return self.load_selected(),
            MenuKey::Escape => {
                self.close();
                return MenuAction::Close;
            }
            MenuKey::Backspace => {
                let mut f = self.filter.clone();
                f.pop();
                self.set_filter(f);
            }
            MenuKey::ToggleFavourite => {
                return match self.selected() {
                    Some(e) => self.toggle_favourite(&e.name.clone()),
                    None => MenuAction::None,
                };
            }
            MenuKey::Char(c) => self.type_char(c),
        }
        MenuAction::None
    }

    /// A click on group `g` in the left column.
    pub fn click_group(&mut self, g: usize) {
        if g < self.groups.len() {
            self.group = g;
            self.scroll = 0;
            self.fix_selection();
            self.follow = true;
        }
    }

    /// A click on line `line` of the right column at time `now_s` (seconds, any clock): selects it; a second click
    /// on the same row within [`DOUBLE_CLICK_S`] loads it. Headings do nothing.
    pub fn click_line(&mut self, line: usize, now_s: f64) -> MenuAction {
        let Some(Line::Item(i)) = self.lines().get(line).cloned() else {
            return MenuAction::None;
        };
        let double =
            matches!(self.last_click, Some((j, t)) if j == i && now_s - t <= DOUBLE_CLICK_S);
        self.selected = Some(i);
        if double {
            self.last_click = None;
            return self.load_selected();
        }
        self.last_click = Some((i, now_s));
        MenuAction::None
    }

    /// The Load button: load the selected scenario.
    pub fn load_selected(&mut self) -> MenuAction {
        match self.selected() {
            Some(e) => {
                let name = e.name.clone();
                self.close();
                MenuAction::Load(name)
            }
            None => MenuAction::None,
        }
    }

    /// Star or unstar `name` (the ☆ on a row, or `*`). A new favourite goes to the end of the list.
    pub fn toggle_favourite(&mut self, name: &str) -> MenuAction {
        match self.favourites.iter().position(|n| n == name) {
            Some(at) => {
                self.favourites.remove(at);
            }
            None => self.favourites.push(name.to_string()),
        }
        self.fix_selection(); // unstarring a row of the Favourites group takes it out of the list
        MenuAction::FavouritesChanged
    }

    /// The mouse wheel: scroll the right column by `lines` (+ = down) without moving the selection.
    pub fn scroll_by(&mut self, lines: i64, fit: usize) {
        let max = self.lines().len().saturating_sub(fit) as i64;
        self.scroll = (self.scroll as i64 + lines).clamp(0, max.max(0)) as usize;
        self.follow = false;
    }

    /// The first line to draw when `fit` lines fit on screen. After a key or click it scrolls so the selection
    /// shows (keeping its category heading in view when it can); after the wheel it stays where the wheel left it.
    pub fn scroll_for(&mut self, fit: usize) -> usize {
        let fit = fit.max(1);
        if self.follow
            && let Some(line) = self.selected_line()
        {
            let lines = self.lines();
            let top = match line.checked_sub(1).map(|l| &lines[l]) {
                Some(Line::Heading { .. }) => line - 1,
                _ => line,
            };
            if top < self.scroll {
                self.scroll = top;
            } else if line >= self.scroll + fit {
                self.scroll = line + 1 - fit;
            }
        }
        self.follow = false;
        let max = self.lines().len().saturating_sub(fit);
        self.scroll = self.scroll.min(max);
        self.scroll
    }

    // ---- what the front end tells it ----

    /// A scenario was loaded (through the menu or a number key): it goes to the top of Recent.
    pub fn loaded(&mut self, name: &str) {
        self.recent.retain(|n| n != name);
        self.recent.insert(0, name.to_string());
        self.recent.truncate(self.recent_cap);
    }

    /// `menu.recent_count` changed (0 hides the Recent group). Cheap to call every frame.
    pub fn set_recent_cap(&mut self, cap: usize) {
        if cap == self.recent_cap {
            return;
        }
        let chosen = self.groups.get(self.group).cloned();
        self.recent_cap = cap;
        self.recent.truncate(cap);
        self.groups = build_groups(&self.entries, cap > 0);
        self.group = (chosen.and_then(|c| self.groups.iter().position(|g| *g == c)))
            .unwrap_or_else(|| self.all_group());
        self.fix_selection();
    }

    // ---- the rules underneath ----

    /// The index of the "All" group.
    fn all_group(&self) -> usize {
        (self.groups.iter().position(|g| *g == Group::All)).unwrap_or(0)
    }

    /// The catalogue index of scenario `name`.
    fn index_of(&self, name: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.name == name)
    }

    /// The scenarios of group `g` that match the search, in the order they're listed.
    fn items_of(&self, g: usize) -> Vec<usize> {
        let shown = |i: &usize| self.matching[*i];
        let named = |names: &[String]| -> Vec<usize> {
            (names.iter())
                .filter_map(|n| self.index_of(n))
                .filter(shown)
                .collect()
        };
        match self.groups.get(g) {
            Some(Group::Recent) => named(&self.recent),
            Some(Group::Favourites) => named(&self.favourites),
            Some(Group::All) => {
                let mut v: Vec<usize> = (0..self.entries.len()).filter(shown).collect();
                // Grouped in the left column's order; inside a category, catalogue order (default first, A-Z).
                v.sort_by_key(|&i| (self.rank(self.entries[i].group()), i));
                v
            }
            Some(Group::Category(c)) => (0..self.entries.len())
                .filter(|&i| self.entries[i].group() == c)
                .filter(shown)
                .collect(),
            None => Vec::new(),
        }
    }

    /// Where category `c` sits in the left column (for sorting "All").
    fn rank(&self, c: &str) -> usize {
        (self.groups.iter())
            .position(|g| *g == Group::Category(c.to_string()))
            .unwrap_or(usize::MAX)
    }

    /// Move the selection `by` rows; `wrap` = past the end comes back at the top (arrows), else stop at the ends.
    fn move_by(&mut self, by: i64, wrap: bool) {
        let items = self.items_of(self.group);
        if items.is_empty() {
            self.selected = None;
            return;
        }
        let n = items.len() as i64;
        let at = (self.selected)
            .and_then(|s| items.iter().position(|&i| i == s))
            .map_or(if by > 0 { -1 } else { n }, |p| p as i64);
        let to = if wrap {
            (at + by).rem_euclid(n)
        } else {
            (at + by).clamp(0, n - 1)
        };
        self.selected = Some(items[to as usize]);
    }

    /// The next (+1) or previous (−1) group, wrapping round.
    fn change_group(&mut self, by: i64) {
        let n = self.groups.len() as i64;
        if n > 0 {
            self.group = (self.group as i64 + by).rem_euclid(n) as usize;
        }
        self.scroll = 0;
        self.fix_selection();
    }

    /// A typed character goes into the search box. WHY the first one jumps to "All": typing "sand" while Water is
    /// chosen would otherwise show almost nothing, and the left column's counts still show where the matches are.
    fn type_char(&mut self, c: char) {
        if c.is_control() {
            return;
        }
        if self.filter.is_empty() {
            self.group = self.all_group();
        }
        let mut f = self.filter.clone();
        f.push(c);
        self.set_filter(f);
    }

    /// Change the search text, work out again which scenarios match, and keep the selection sensible.
    fn set_filter(&mut self, f: String) {
        self.filter = f;
        let words: Vec<String> = (self.filter.to_lowercase())
            .split_whitespace()
            .map(String::from)
            .collect();
        self.matching = self.entries.iter().map(|e| matches(e, &words)).collect();
        self.scroll = 0;
        self.fix_selection();
    }

    /// Keep the selection if it's still listed in the chosen group, else select the group's first row (or none).
    fn fix_selection(&mut self) {
        let items = self.items_of(self.group);
        if !self.selected.is_some_and(|s| items.contains(&s)) {
            self.selected = items.first().copied();
        }
    }
}

/// Does scenario `e` match every word of the search? (Name, title, description, category and tags; any case.)
pub fn matches(e: &ScenarioInfo, words: &[String]) -> bool {
    if words.is_empty() {
        return true;
    }
    let hay = format!(
        "{} {} {} {} {}",
        e.name,
        e.title,
        e.description,
        e.group(),
        e.tags.join(" ")
    )
    .to_lowercase();
    words.iter().all(|w| hay.contains(w.as_str()))
}

/// The left column: Recent (unless switched off), Favourites, All, then the categories the scenarios use, in the
/// plan's order (`sa_scenarios::CATEGORIES`); any other category name after them A-Z, and "Other" last.
fn build_groups(entries: &[ScenarioInfo], with_recent: bool) -> Vec<Group> {
    let mut groups = Vec::new();
    if with_recent {
        groups.push(Group::Recent);
    }
    groups.extend([Group::Favourites, Group::All]);
    let used = |c: &str| entries.iter().any(|e| e.group() == c);
    for c in CATEGORIES.iter().filter(|c| used(c)) {
        groups.push(Group::Category(c.to_string()));
    }
    let mut extra: Vec<String> = (entries.iter())
        .map(|e| e.group().to_string())
        .filter(|c| !CATEGORIES.contains(&c.as_str()) && c != OTHER)
        .collect();
    extra.sort();
    extra.dedup();
    groups.extend(extra.into_iter().map(Group::Category));
    if used(OTHER) {
        groups.push(Group::Category(OTHER.to_string()));
    }
    groups
}

#[cfg(test)]
mod tests;
