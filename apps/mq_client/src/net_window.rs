//! # Two windows, one game: hosting and joining from the game window (M7 step C, plan G-0017)
//!
//! **What Hearty sees:** F5 → **Network** → "Open a second window". The game starts hosting (if it isn't already)
//! and opens a second copy of this same program that joins it over `127.0.0.1` (this PC only). You are P0 in the
//! first window and P1 in the second. WHY a button and not a second `run.cmd`: `run.cmd` runs cargo, and cargo
//! can't rebuild a program that is already running; the button skips cargo entirely.
//!
//! Command line (for scripts and agents), all optional:
//! - `--host [port]`: host from the start (the port defaults to the setting `net.port`, 7777; if it's busy the next
//!   ones are tried, setting `net.port_tries`).
//! - `--join [address][:port]`: join a game on this PC instead of starting a world (`--join 127.0.0.1:7777`,
//!   `--join 7790`, or just `--join` for the settings' address and port).
//! - `--settings <file>`: use this settings file instead of `settings.ron`. The second window uses
//!   `settings-guest.ron`, so its F3 or key changes never overwrite yours.
//!
//! The window's title says its role: `Stars Above: host`, `Stars Above: guest (P1)`. miniquad can only set a title
//! when the window opens, so a guest opens as `Stars Above: guest (joining, pid 1234)` (unique, so it can be found
//! again) and is renamed once the host has said which player it is ([`retitle`], Windows only).
//!
//! The F5 **Network** tab ([`NetWindow::section`]): a status line; Host / Stop hosting / Open a second window; one
//! line per guest (bytes now and peak, waiting chunks, oldest wait, round trip, loss); then the host's network
//! numbers (the byte budget and friends, plan "Settings"). In a guest's window they're the host's, read-only.
//!
//! A guest's window shows "Joining… 63%" while it catches up, and "The host has left" if the host closes
//! ([`draw_banner`]); Esc quits as always. A guest never saves (the world is the host's; `world_saves.rs`).

use crate::debug_panel::rows::{row, row_scaled};
use macroquad::prelude::*;
use macroquad::ui::Ui;
use sa_client::session::{GuestRow, Role, Session};
use sa_net::{DebugCmd, HostStats, PlayerId};
use sa_settings::Settings;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::process::Child;

/// The settings file the second window uses (next to `settings.ron`).
pub const GUEST_SETTINGS: &str = "settings-guest.ron";

/// This program's build name: a guest must say the same in its `Hello` (two different builds would read each
/// other's bytes wrongly). The commit the program was built from, stamped in by `build.rs`.
pub fn build_name() -> &'static str {
    env!("SA_BUILD_COMMIT")
}

/// How this window starts, from the command line.
#[derive(Clone, Debug, PartialEq)]
pub enum Launch {
    /// No network flag: alone, as before M7.
    Alone,
    /// `--host [port]`: host from the start, on this port (or the next free one).
    Host(u16),
    /// `--join …`: join the game at this address instead of starting a world.
    Join(SocketAddr),
    /// A flag that couldn't be read, and why (the window starts alone and says so).
    Bad(String),
}

impl Launch {
    /// Read `--host` / `--join` from this program's command line; missing parts come from the settings.
    pub fn from_args(settings: &Settings) -> Launch {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let port = settings.int("net.port").clamp(1, u16::MAX as i64) as u16;
        Launch::parse(&args, settings.choice("net.address"), port)
    }

    /// The same, from a list of arguments (tests).
    fn parse(args: &[String], address: &str, port: u16) -> Launch {
        let after = |flag: &str| -> Option<Option<&String>> {
            let i = args.iter().position(|a| a == flag)?;
            Some(args.get(i + 1).filter(|v| !v.starts_with("--")))
        };
        if let Some(value) = after("--join") {
            return match join_address(value.map_or("", String::as_str), address, port) {
                Ok(a) => Launch::Join(a),
                Err(e) => Launch::Bad(e),
            };
        }
        if let Some(value) = after("--host") {
            return match value.map(|v| v.parse::<u16>()) {
                None => Launch::Host(port),
                Some(Ok(p)) => Launch::Host(p),
                Some(Err(_)) => {
                    Launch::Bad(format!("--host {}: not a port number", value.unwrap()))
                }
            };
        }
        Launch::Alone
    }
}

/// `--settings <file>`, if given.
pub fn settings_file() -> Option<PathBuf> {
    let args: Vec<String> = std::env::args().collect();
    let i = args.iter().position(|a| a == "--settings")?;
    args.get(i + 1).map(PathBuf::from)
}

/// The key that gets this window its own player number back in a game it joined before (HS-0, `sa_net` `people.rs`):
/// 32 letters and digits in a small file beside the settings file (`settings.person`; the second window's is
/// `settings-guest.person`), made the first time it is needed. Delete the file to be someone new. If it can't be read
/// or written the window plays as a stranger, and says so.
pub fn person_key() -> sa_net::PersonKey {
    let path = crate::agent::settings_path().with_extension("person");
    match read_or_make_key(&path) {
        Ok(key) => key,
        Err(e) => {
            eprintln!("{}: {e}; joining as a new player this time", path.display());
            0
        }
    }
}

/// The key in `path`, or a new one written there. A file that holds something else is left alone (an error).
fn read_or_make_key(path: &std::path::Path) -> Result<sa_net::PersonKey, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            u128::from_str_radix(text.trim(), 16).map_err(|e| format!("isn't a player key ({e})"))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let key = sa_client::session::new_person_key();
            std::fs::write(path, format!("{key:032x}\n")).map_err(|e| e.to_string())?;
            Ok(key)
        }
        Err(e) => Err(e.to_string()),
    }
}

/// `127.0.0.1:7777`, `127.0.0.1`, `7790` or nothing → an address, the missing parts from the settings.
fn join_address(text: &str, address: &str, port: u16) -> Result<SocketAddr, String> {
    let (ip, port) = match text.rsplit_once(':') {
        Some((ip, p)) => (if ip.is_empty() { address } else { ip }, p.parse().ok()),
        None if text.parse::<u16>().is_ok() => (address, text.parse().ok()),
        None => (if text.is_empty() { address } else { text }, Some(port)),
    };
    let ip: IpAddr = ip
        .parse()
        .map_err(|_| format!("--join {text}: '{ip}' isn't an address like 127.0.0.1"))?;
    let port = port.ok_or(format!("--join {text}: not a port number"))?;
    Ok(SocketAddr::new(ip, port))
}

/// The window's title for how it was started (see the file header). Agent windows keep "(agent)" in it, so nobody
/// mistakes them for Hearty's game. Fix run 12 (E-0069): a game built inside an agent's worktree copy ends with
/// " (worktree: <name>)" ([`with_worktree`]).
pub fn window_title(agent: bool) -> String {
    with_worktree(base_title(agent), env!("SA_BUILD_WORKTREE"))
}

/// Fix run 12 (E-0069): `title` with " (worktree: <name>)" added when this build came from an agent's worktree copy
/// (`worktree`: its name, stamped in by `build.rs`; empty = the main checkout, the title is unchanged).
pub fn with_worktree(title: String, worktree: &str) -> String {
    if worktree.is_empty() {
        title
    } else {
        format!("{title} (worktree: {worktree})")
    }
}

/// [`window_title`] before fix run 12's worktree note.
fn base_title(agent: bool) -> String {
    let game = if agent {
        "Stars Above (agent)"
    } else {
        "Stars Above"
    };
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--join") {
        joining_title(game)
    } else if args.iter().any(|a| a == "--host") {
        format!("{game}: host")
    } else if agent {
        game.to_string()
    } else {
        // Spike 1 bridge run 3: the title said "Spike 0" all through Spike 1 (spike-1-plan.md, tiny fix 5).
        "Stars Above: Spike 1".into()
    }
}

/// A guest window's first title: unique (the process id), so [`retitle`] finds exactly this window.
fn joining_title(game: &str) -> String {
    format!("{game}: guest (joining, pid {})", std::process::id())
}

/// Rename this program's window from `from` to `to` (Windows; elsewhere nothing happens). True if it was renamed.
/// WHY by title: miniquad keeps the window handle to itself, and a guest's first title is unique to its process.
#[cfg(windows)]
pub fn retitle(from: &str, to: &str) -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> isize;
        fn SetWindowTextW(window: isize, text: *const u16) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (from, to) = (wide(from), wide(to));
    // SAFETY: both are NUL-terminated UTF-16 strings that outlive the calls; a missing window (0) is checked first.
    unsafe {
        let window = FindWindowW(std::ptr::null(), from.as_ptr());
        window != 0 && SetWindowTextW(window, to.as_ptr()) != 0
    }
}

#[cfg(not(windows))]
pub fn retitle(_from: &str, _to: &str) -> bool {
    false
}

/// The window's network side: its settings, the second window it opened, the F5 tab's status line.
pub struct NetWindow {
    port: u16,
    tries: u16,
    address: String,
    agent: bool,
    /// The last thing the Network tab did, in a sentence.
    status: Option<String>,
    /// The second window this one opened (it carries on if this one closes, showing "The host has left").
    second: Option<Child>,
    /// A guest's window has been renamed to its player (`guest (P1)`).
    titled: bool,
}

/// What the F5 Network tab shows (read from the session before the panel is drawn).
pub struct NetInfo {
    role: Role,
    addr: Option<SocketAddr>,
    me: PlayerId,
    rows: Vec<GuestRow>,
    host: Option<HostStats>,
    banner: Option<String>,
}

/// A button pressed on the F5 Network tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetAction {
    Host,
    StopHosting,
    OpenSecondWindow,
}

impl NetWindow {
    /// The window's network settings (Network category).
    pub fn new(settings: &Settings, agent: bool) -> NetWindow {
        NetWindow {
            port: settings.int("net.port").clamp(1, u16::MAX as i64) as u16,
            tries: settings.int("net.port_tries").clamp(1, 100) as u16,
            address: settings.choice("net.address").to_string(),
            agent,
            status: None,
            second: None,
            titled: false,
        }
    }

    /// The window has its session: `--host` starts hosting now; a guest is told how many inputs to send per
    /// message. Problems are printed and shown on the Network tab.
    pub fn begin(&mut self, session: &mut Session, launch: &Launch, settings: &Settings) {
        session.set_inputs_per_message(settings.int("net.inputs_per_message").max(1) as usize);
        match launch {
            Launch::Host(port) => self.host(session, *port),
            Launch::Bad(why) => self.say(format!("{why}; playing alone")),
            Launch::Join(addr) => println!("joining {addr}"),
            Launch::Alone => {}
        }
    }

    /// Once a frame: a guest's window takes its player's name once the host has said it.
    pub fn frame(&mut self, session: &Session) {
        if self.titled || session.role() != Role::Guest {
            return;
        }
        if session.guest_status().is_some_and(|g| g.welcomed) {
            let game = if self.agent {
                "Stars Above (agent)"
            } else {
                "Stars Above"
            };
            let to = format!("{game}: guest (P{})", session.me_id());
            self.titled = true;
            // Fix run 12 (E-0069): both titles carry the worktree note, as `window_title` gave it.
            let wt = env!("SA_BUILD_WORKTREE");
            let (from, to) = (
                with_worktree(joining_title(game), wt),
                with_worktree(to, wt),
            );
            if !retitle(&from, &to) {
                eprintln!("couldn't rename the window to '{to}'");
            }
        }
    }

    /// Read what the Network tab shows.
    pub fn info(&self, session: &Session) -> NetInfo {
        NetInfo {
            role: session.role(),
            addr: session.net_addr(),
            me: session.me_id(),
            rows: session.guest_rows(),
            host: session.host_stats(),
            banner: session.join_banner(),
        }
    }

    /// Carry out a Network tab button.
    pub fn act(&mut self, a: NetAction, session: &mut Session) {
        match a {
            NetAction::Host => self.host(session, self.port),
            NetAction::StopHosting => {
                session.stop_hosting();
                self.say("stopped hosting: guests were told the host has left".into());
            }
            NetAction::OpenSecondWindow => self.open_second_window(session),
        }
    }

    /// Start hosting on `port` (or the next free one).
    fn host(&mut self, session: &mut Session, port: u16) {
        match session.host_on_udp(build_name(), port, self.tries) {
            Ok(addr) => self.say(format!("hosting on {addr}")),
            Err(e) => self.say(format!("couldn't host: {e}")),
        }
    }

    /// Host (if not already), then start this same program again joining it, with its own settings file.
    fn open_second_window(&mut self, session: &mut Session) {
        if session.role() != Role::Host {
            self.host(session, self.port);
        }
        let Some(addr) = session.net_addr().filter(|_| session.role() == Role::Host) else {
            return; // `host` has said why
        };
        let target = format!("{}:{}", self.address, addr.port());
        let started = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe)
                .args(["--join", &target, "--settings", GUEST_SETTINGS])
                .spawn()
        });
        match started {
            Ok(child) => {
                self.say(format!(
                    "opened a second window (process {}) joining {target}",
                    child.id()
                ));
                self.second = Some(child);
            }
            Err(e) => self.say(format!("couldn't open a second window: {e}")),
        }
    }

    /// Show `text` on the Network tab and print it (run.cmd's window keeps a record).
    fn say(&mut self, text: String) {
        println!("network: {text}");
        self.status = Some(text);
    }

    /// The F5 Network tab (see the file header). Returns a button press for [`NetWindow::act`].
    pub fn section(
        &self,
        ui: &mut Ui,
        info: &NetInfo,
        t: &sa_server::Tuning,
        cmds: &mut Vec<DebugCmd>,
    ) -> Option<NetAction> {
        let mut action = None;
        ui.label(None, &status_line(info));
        if let Some(s) = &self.status {
            ui.label(None, s);
        }
        if info.role != Role::Guest {
            let buttons = [
                (NetAction::Host, "Host"),
                (NetAction::StopHosting, "Stop hosting"),
                (NetAction::OpenSecondWindow, "Open a second window"),
            ];
            for (i, (a, label)) in buttons.into_iter().enumerate() {
                if i > 0 {
                    ui.same_line(0.0); // the buttons sit in one row
                }
                if ui.button(None, label) {
                    action = Some(a);
                }
            }
        }
        for r in &info.rows {
            ui.label(None, &guest_row_line(r));
        }
        if let Some(h) = &info.host {
            ui.label(None, &host_stats_line(h));
        }
        ui.separator();
        net_settings(ui, t, cmds);
        action
    }
}

/// The tab's first line: what this window is doing.
fn status_line(info: &NetInfo) -> String {
    let at = info.addr.map_or("in memory".into(), |a| a.to_string());
    match info.role {
        Role::Solo => {
            "Alone. Host, or open a second window, to play with someone on this PC.".into()
        }
        Role::Host => format!("Hosting on {at}: {} guest(s)", info.rows.len()),
        Role::Guest => match &info.banner {
            Some(b) => format!("Guest of {at}: {b}"),
            None => format!(
                "Joined {at} as P{}. These are the host's numbers (read-only).",
                info.me
            ),
        },
    }
}

/// One guest's line: bytes now and peak, waiting chunks, oldest wait, round trip, loss.
fn guest_row_line(r: &GuestRow) -> String {
    format!(
        "P{}: {:.1} KB/s (peak {:.1}) | waiting {} chunks, oldest {:.1} s | rtt {:.0} ms, loss {:.0}%",
        r.id,
        r.bytes_per_s as f64 / 1000.0,
        r.peak_per_s as f64 / 1000.0,
        r.waiting_chunks,
        r.oldest_wait_s,
        r.rtt_ms,
        r.loss_pct
    )
}

/// A guest's line about what the host is sending it.
fn host_stats_line(h: &HostStats) -> String {
    format!(
        "Host sends you {:.1} KB/s (peak {:.1}) | waiting {} chunks",
        h.sent_per_s as f64 / 1000.0,
        h.peak_per_s as f64 / 1000.0,
        h.waiting_chunks
    )
}

/// The host's network numbers (plan "Settings"), drawn from their settings-table rows (`tuning_table/network.rs`).
/// Labelled (!) where a value can surprise. WHY the budget is scaled: the row keeps bytes a second (what the server
/// uses), the slider shows KB a second as before (the old `NetBudget` command's unit).
fn net_settings(ui: &mut Ui, t: &sa_server::Tuning, cmds: &mut Vec<DebugCmd>) {
    row_scaled(ui, t, "net.budget_bytes_per_s", 1000, cmds);
    row(ui, t, "net.chunk_gap", cmds);
    row(ui, t, "net.near_radius", cmds);
    row(ui, t, "net.pose_gap", cmds);
    row(ui, t, "net.burst_share", cmds);
    row(ui, t, "net.max_players", cmds);
    row(ui, t, "net.stats_every", cmds);
    // The three either/or network settings, as drop-down lists.
    row(ui, t, "net.chunk_encoding", cmds);
    row(ui, t, "net.join_mode", cmds);
    row(ui, t, "net.guest_spawn", cmds);
    row(ui, t, "net.budget_own_view", cmds);
    row(ui, t, "net.guests_can_debug", cmds);
    // HS-0: how often a guest hears where the others are.
    row(ui, t, "net.all_players_every_tick", cmds);
    row(ui, t, "net.players_near_most", cmds);
    row(ui, t, "net.players_crowd_every", cmds);
    row(ui, t, "net.players_far_every", cmds);
}

/// A guest's "Joining… 63%" or "The host has left" (with "Esc quits"), big in the middle of the window.
pub fn draw_banner(session: &Session) {
    let Some(text) = session.join_banner() else {
        return;
    };
    let lines = if session.guest_status().is_some_and(|g| g.problem.is_some()) {
        vec![text, "Esc quits".to_string()]
    } else {
        vec![text]
    };
    let (cx, cy) = (screen_width() / 2.0, screen_height() / 2.0);
    for (i, line) in lines.iter().enumerate() {
        let size = if i == 0 { 40 } else { 24 };
        let w = measure_text(line, None, size, 1.0).width;
        let y = cy + i as f32 * 40.0;
        draw_rectangle(
            cx - w / 2.0 - 12.0,
            y - size as f32,
            w + 24.0,
            size as f32 + 12.0,
            Color::new(0.0, 0.0, 0.0, 0.6),
        );
        draw_text(line, cx - w / 2.0, y, size as f32, WHITE);
    }
}

/// A guest that couldn't even start joining (a bad address, no socket): say why and stop.
pub fn join_or_exit(scenario_dir: PathBuf, addr: SocketAddr) -> Session {
    match Session::join_udp(scenario_dir, build_name(), person_key(), addr) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("couldn't join {addr}: {e}");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// HS-0: the key is made once and stays; a file that isn't one is never overwritten.
    #[test]
    fn a_window_keeps_its_player_key() {
        let name = format!("sa-person-test-{}.person", std::process::id());
        let path = std::env::temp_dir().join(name);
        let first = read_or_make_key(&path).unwrap();
        assert_ne!(first, 0);
        assert_eq!(read_or_make_key(&path), Ok(first));
        std::fs::write(&path, "my notes").unwrap();
        assert!(read_or_make_key(&path).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "my notes");
        std::fs::remove_file(&path).unwrap();
    }

    /// Fix run 12 (E-0069): a build from an agent's worktree copy says so at the end of its title; the main
    /// checkout's title is unchanged.
    #[test]
    fn a_worktree_build_says_so_in_the_title() {
        assert_eq!(
            with_worktree("Stars Above: Spike 1".into(), ""),
            "Stars Above: Spike 1"
        );
        assert_eq!(
            with_worktree("Stars Above: Spike 1".into(), "dumby"),
            "Stars Above: Spike 1 (worktree: dumby)"
        );
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn addr(s: &str) -> SocketAddr {
        s.parse().unwrap()
    }

    #[test]
    fn the_command_line_says_how_the_window_starts() {
        let parse = |list: &[&str]| Launch::parse(&args(list), "127.0.0.1", 7777);
        assert_eq!(parse(&[]), Launch::Alone);
        assert_eq!(parse(&["--host"]), Launch::Host(7777));
        assert_eq!(parse(&["--host", "7790"]), Launch::Host(7790));
        assert_eq!(parse(&["--host", "--agent"]), Launch::Host(7777));
        assert!(matches!(parse(&["--host", "abc"]), Launch::Bad(_)));
        assert_eq!(parse(&["--join"]), Launch::Join(addr("127.0.0.1:7777")));
        assert_eq!(
            parse(&["--join", "127.0.0.1:7790"]),
            Launch::Join(addr("127.0.0.1:7790"))
        );
        assert_eq!(
            parse(&["--join", "127.0.0.1"]),
            Launch::Join(addr("127.0.0.1:7777"))
        );
        assert_eq!(
            parse(&["--join", "7791"]),
            Launch::Join(addr("127.0.0.1:7791"))
        );
        assert_eq!(
            parse(&["--join", ":7792"]),
            Launch::Join(addr("127.0.0.1:7792"))
        );
        assert!(matches!(parse(&["--join", "nowhere"]), Launch::Bad(_)));
        // --join wins over --host: a window can't be both.
        assert!(matches!(parse(&["--host", "--join"]), Launch::Join(_)));
    }
}
