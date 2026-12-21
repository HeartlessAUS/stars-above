//! # The scenario menu in the window: its key, its input and its hooks (plan G-0029, idea I-0112)
//!
//! **What Hearty sees:** F1 (the `keys.scenario_menu` setting) opens a full-screen menu of every scenario: groups on
//! the left (Recent, Favourites, All, then the categories, each with a count), the chosen group's rows on the right,
//! and the highlighted scenario's title, file, tags and description underneath. Typing searches; Up/Down choose;
//! Left/Right or Tab change group; Enter, a double-click or the Load button load it; `*` or the star on a row makes
//! it a favourite; Esc or F1 closes. With F3 on, number keys 1–9 load the favourites and 0 opens the menu (or, with
//! `menu.number_keys` = pages, the old 9-per-page keys). While the menu is open and you play alone, the game pauses
//! (`menu.pause_game`).
//!
//! **How it fits:** the menu's rules live in `sa_client` `scenario_menu.rs` (tested without a window); this file only
//! turns keys, clicks and the agent's `Menu(...)` steps into calls there, and does what it hands back. Drawing is
//! `scenario_menu_view/draw.rs` (plain rectangles and text, NOT macroquad's `ui`, so agent screenshots show it).
//! `main.rs` has four small hooks: Esc doesn't quit while it's open, `global_keys` is skipped while it's open and
//! calls [`number_key`] / [`zero_key`], `play_frame` calls [`frame`] first (and keeps game input away while open),
//! and [`draw`] last.
//!
//! **Loading** always goes through [`load_scenario`]: save the world you're leaving (`on_leave`, as the number keys
//! always did), then `Session::load_named`, the same function the number keys use.

mod draw;

use crate::{Game, input};
use macroquad::prelude::*;
use sa_client::camera::{WheelSteps, wheel_per_notch};
use sa_client::scenario_menu::{Line, MenuAction, MenuKey, ScenarioMenu};
use sa_client::session::Session;
use sa_settings::{Settings, Value};

/// How long a held arrow or Backspace waits before repeating, and then how often it repeats (seconds).
const REPEAT_DELAY_S: f32 = 0.4;
const REPEAT_EVERY_S: f32 = 0.05;

/// How many rows one notch of the mouse wheel scrolls.
const WHEEL_ROWS: i64 = 3;

/// The window's menu: the rules (`menu`), the old number-key page, and the bits of input state only a window has.
pub struct MenuView {
    pub menu: ScenarioMenu,
    /// `menu.number_keys` = pages: which page of 9 the number keys load from (0 shows the next page).
    page: usize,
    wheel: WheelSteps,
    repeat: KeyRepeat,
    /// The game is paused behind the menu this frame (see [`frame`]).
    paused: bool,
}

impl MenuView {
    /// The menu over the session's scenarios folder, with the favourites and recent list from the settings.
    pub fn new(session: &Session, settings: &Settings) -> MenuView {
        MenuView {
            menu: ScenarioMenu::from_folder(
                &session.scenario_dir,
                list(settings, "menu.favourites"),
                list(settings, "menu.recent"),
                recent_cap(settings),
            ),
            page: 0,
            wheel: WheelSteps::default(),
            repeat: KeyRepeat::default(),
            paused: false,
        }
    }

    /// Is the menu showing?
    pub fn is_open(&self) -> bool {
        self.menu.is_open()
    }

    /// Is the game paused behind the menu this frame? (Only alone, with `menu.pause_game` on, never in agent mode.)
    pub fn paused(&self) -> bool {
        self.paused
    }
}

/// A `List` setting's words (empty if it isn't one).
fn list(settings: &Settings, key: &str) -> Vec<String> {
    match settings.get(key) {
        Some(Value::List(l)) => l.clone(),
        _ => Vec::new(),
    }
}

/// `menu.recent_count`, as a length.
fn recent_cap(settings: &Settings) -> usize {
    settings.int("menu.recent_count").clamp(0, 20) as usize
}

/// `menu.number_keys` = pages: the old 1–9 + 0 paging.
fn pages_mode(settings: &Settings) -> bool {
    settings.choice("menu.number_keys") == "pages"
}

/// Playing alone: not hosting anyone and not a guest. WHY only then: a host's world keeps running for its guests,
/// and a guest can't stop the host's.
fn alone(session: &Session) -> bool {
    session.guest_status().is_none() && session.host_stats().is_none()
}

// ---- the hooks main.rs calls ----

/// Once a frame, first thing in `play_frame`: the menu key, the menu's own keys and clicks (or the agent's `Menu`
/// steps), and loading. Returns true while the menu is open, AND on the frame it closes: then no other key or click
/// may reach the game (WHY the closing frame too: the click on Load or the close button would otherwise also dig).
pub fn frame(g: &mut Game) -> bool {
    let was_open = g.menu.is_open();
    g.menu.menu.set_recent_cap(recent_cap(&g.settings));
    if g.agent.is_some() {
        // Agent mode ignores the real keyboard and mouse (agent.rs); its script drives the menu instead.
        let cmds = (g.agent.as_mut()).map_or_else(Vec::new, |a| a.take_menu_commands());
        for c in cmds {
            agent_command(g, &c);
        }
    } else if input::pressed(&g.settings, "keys.scenario_menu") {
        toggle(g);
    } else if g.menu.is_open() {
        let actions = [keyboard(&mut g.menu), mouse(&mut g.menu)].concat();
        for a in actions {
            act(g, a);
        }
    }
    if !g.menu.is_open() {
        drain_typed(); // letters typed while playing must not turn up in the search box later
    }
    g.menu.paused = g.menu.is_open()
        && g.agent.is_none()
        && g.settings.bool("menu.pause_game")
        && alone(&g.session);
    was_open || g.menu.is_open()
}

/// Last thing in `play_frame`: draw the menu over everything (when it's open).
pub fn draw(g: &mut Game) {
    if g.menu.is_open() {
        let key = input::label(&g.settings, "keys.scenario_menu");
        let show_tags = g.settings.bool("menu.show_tags");
        let paused = g.menu.paused;
        draw::menu(&mut g.menu.menu, &key, show_tags, paused);
    }
}

/// Number key 1–9 (F3 on, not in the physics lab): load that favourite, or in "pages" mode that scenario of the
/// page (the old way).
pub fn number_key(g: &mut Game, digit: usize) {
    let name = if pages_mode(&g.settings) {
        (g.session.scenario_names)
            .get(g.menu.page * 9 + digit - 1)
            .cloned()
    } else {
        g.menu.menu.favourite_for_key(digit)
    };
    match name {
        Some(n) => load_scenario(g, &n),
        None => eprintln!("no scenario on key {digit}"),
    }
}

/// Key 0 (F3 on): open the menu, or in "pages" mode show the next page of scenarios (wrapping back to the first).
pub fn zero_key(g: &mut Game) {
    if pages_mode(&g.settings) {
        let pages = g.session.scenario_names.len().div_ceil(9).max(1);
        g.menu.page = (g.menu.page + 1) % pages;
    } else {
        open(g);
    }
}

/// F3's scenario line(s): one line in favourites mode; the old page and its list in pages mode.
pub fn f3_lines(g: &Game) -> Vec<String> {
    let key = input::label(&g.settings, "keys.scenario_menu");
    if !pages_mode(&g.settings) {
        return vec![format!(
            "Scenario menu: {key} | favourites on 1-9 (F3 on), 0 opens the menu"
        )];
    }
    let names = &g.session.scenario_names;
    let list: Vec<String> = (names.iter().skip(g.menu.page * 9).take(9).enumerate())
        .map(|(i, n)| format!("{} {}", i + 1, n))
        .collect();
    vec![
        format!(
            "Scenarios page {} of {} (1-9 load, 0 next page; menu: {key}):",
            g.menu.page + 1,
            names.len().div_ceil(9).max(1)
        ),
        format!("  {}", list.join("  ")),
    ]
}

/// Save the world you're leaving, then load scenario `name`: THE way the menu and the number keys load. A load
/// that worked goes to the top of Recent; an agent script starts its checks again on the new world.
pub fn load_scenario(g: &mut Game, name: &str) {
    g.menu.menu.close();
    let before = g.session.generation;
    // Leaving this world saves it first, like quitting (M6).
    g.saves.on_leave(&mut g.session, &g.settings);
    if let Err(e) = g.session.load_named(name) {
        eprintln!("{e}");
    }
    // WHY the generation and not Ok: a scenario with a problem (an unknown material) still loads, with a warning.
    if g.session.generation != before {
        g.menu.menu.loaded(name);
        keep_lists(g);
        if let Some(a) = g.agent.as_mut() {
            a.world_replaced();
        }
    }
}

// ---- inside the menu ----

/// Open the menu on the scenario you're in.
fn open(g: &mut Game) {
    let current = g.session.scenario_name.clone();
    g.menu.menu.open_at(&current);
    drain_typed(); // the 0 that opened it is also a typed character
}

/// The menu key: open or close.
fn toggle(g: &mut Game) {
    if g.menu.is_open() {
        g.menu.menu.close();
    } else {
        open(g);
    }
}

/// Do what the menu asked for.
fn act(g: &mut Game, a: MenuAction) {
    match a {
        MenuAction::Load(name) => load_scenario(g, &name),
        MenuAction::FavouritesChanged => keep_lists(g),
        MenuAction::Close | MenuAction::None => {}
    }
}

/// Write the favourites and recent list into the window's settings file, so they survive a restart.
fn keep_lists(g: &mut Game) {
    let favs = Value::List(g.menu.menu.favourites().to_vec());
    let recent = Value::List(g.menu.menu.recent().to_vec());
    let changed = list(&g.settings, "menu.favourites") != g.menu.menu.favourites()
        || list(&g.settings, "menu.recent") != g.menu.menu.recent();
    if changed {
        let _ = g.settings.set("menu.favourites", favs);
        let _ = g.settings.set("menu.recent", recent);
        let _ = g.settings.save(&g.settings_path);
    }
}

/// Throw away characters typed since the last frame.
fn drain_typed() {
    while get_char_pressed().is_some() {}
}

/// This frame's keys, as menu keys, carried out in order; stops once the menu has closed (Esc, or Enter loading).
fn keyboard(v: &mut MenuView) -> Vec<MenuAction> {
    let mut keys = Vec::new();
    let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
    let pressed = [
        (KeyCode::Escape, MenuKey::Escape),
        (KeyCode::Enter, MenuKey::Enter),
        (KeyCode::KpEnter, MenuKey::Enter),
        (KeyCode::Left, MenuKey::Left),
        (KeyCode::Right, MenuKey::Right),
        (
            KeyCode::Tab,
            if shift { MenuKey::Left } else { MenuKey::Right },
        ),
    ];
    keys.extend(
        (pressed.iter())
            .filter(|(k, _)| is_key_pressed(*k))
            .map(|(_, m)| *m),
    );
    let held = [
        (KeyCode::Up, MenuKey::Up),
        (KeyCode::Down, MenuKey::Down),
        (KeyCode::PageUp, MenuKey::PageUp),
        (KeyCode::PageDown, MenuKey::PageDown),
        (KeyCode::Backspace, MenuKey::Backspace),
    ];
    let dt = get_frame_time();
    keys.extend(
        (held.iter())
            .filter(|(k, _)| v.repeat.fire(*k, dt))
            .map(|(_, m)| *m),
    );
    while let Some(c) = get_char_pressed() {
        keys.push(if c == '*' {
            MenuKey::ToggleFavourite
        } else {
            MenuKey::Char(c)
        });
    }
    let mut actions = Vec::new();
    for k in keys {
        if !v.menu.is_open() {
            break;
        }
        actions.push(v.menu.key(k));
    }
    actions
}

/// This frame's mouse: the wheel scrolls the rows; a click picks a group, a row (twice quickly: load), a row's star,
/// the Load button or the close button.
fn mouse(v: &mut MenuView) -> Vec<MenuAction> {
    let l = draw::Layout::new(screen_width(), screen_height());
    let m = Vec2::from(mouse_position());
    let fit = l.fit();
    let notches = (v.wheel).add(mouse_wheel().1 as f64, wheel_per_notch(cfg!(windows)));
    if notches != 0 && l.rows.contains(m) {
        v.menu.scroll_by(-(notches as i64) * WHEEL_ROWS, fit);
    }
    if !is_mouse_button_pressed(MouseButton::Left) {
        return Vec::new();
    }
    if l.close.contains(m) {
        v.menu.close();
        return vec![MenuAction::Close];
    }
    if l.load.contains(m) {
        return vec![v.menu.load_selected()];
    }
    if let Some(group) = l.group_at(m, v.menu.groups().len()) {
        v.menu.click_group(group);
        return Vec::new();
    }
    let Some(row) = l.row_at(m, fit) else {
        return Vec::new();
    };
    let line = v.menu.scroll_for(fit) + row;
    if l.on_star(m)
        && let Some(Line::Item(i)) = v.menu.lines().get(line).cloned()
    {
        let name = v.menu.entries()[i].name.clone();
        return vec![v.menu.toggle_favourite(&name)];
    }
    vec![v.menu.click_line(line, get_time())]
}

/// An agent script's `Menu("...")` step (see `sa_harness` `Step::Menu` for the commands).
fn agent_command(g: &mut Game, cmd: &str) {
    let (verb, rest) = cmd.split_once(' ').unwrap_or((cmd, ""));
    let m = &mut g.menu.menu;
    let key = match verb {
        "open" => return open(g),
        "close" => return m.close(),
        "type" => {
            rest.chars().for_each(|c| _ = m.key(MenuKey::Char(c)));
            return;
        }
        "clear" => {
            while !m.filter().is_empty() {
                m.key(MenuKey::Backspace);
            }
            return;
        }
        "group" => {
            match (m.groups().iter()).position(|gr| gr.label().eq_ignore_ascii_case(rest)) {
                Some(i) => m.click_group(i),
                None => eprintln!("Menu(\"{cmd}\"): no group called '{rest}'"),
            }
            return;
        }
        "up" => MenuKey::Up,
        "down" => MenuKey::Down,
        "left" => MenuKey::Left,
        "right" => MenuKey::Right,
        "pageup" => MenuKey::PageUp,
        "pagedown" => MenuKey::PageDown,
        "enter" => MenuKey::Enter,
        "escape" => MenuKey::Escape,
        "favourite" => MenuKey::ToggleFavourite,
        _ => return eprintln!("Menu(\"{cmd}\"): unknown command"),
    };
    let action = m.key(key);
    act(g, action);
}

/// A held key that repeats: fires when pressed, then after [`REPEAT_DELAY_S`] every [`REPEAT_EVERY_S`] while held
/// (macroquad's `is_key_pressed` fires once per press, and scrolling 58 rows one press at a time is tiring).
#[derive(Default)]
struct KeyRepeat {
    key: Option<KeyCode>,
    held: f32,
}

impl KeyRepeat {
    /// Should key `k` act this frame (`dt` = this frame's seconds)?
    fn fire(&mut self, k: KeyCode, dt: f32) -> bool {
        if is_key_pressed(k) {
            self.key = Some(k);
            self.held = 0.0;
            return true;
        }
        if self.key != Some(k) {
            return false;
        }
        if !is_key_down(k) {
            self.key = None;
            return false;
        }
        self.held += dt;
        if self.held < REPEAT_DELAY_S {
            return false;
        }
        self.held -= REPEAT_EVERY_S;
        true
    }
}
