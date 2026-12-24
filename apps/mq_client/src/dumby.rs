//! # Dumby: the sandboxed tester that plays the real game window (stage 0 bot, stage 1 local model)
//!
//! **What it is.** Hearty's idea (named after Iron Man's bot): a tester that "drives a real game … like a real human
//! would" and "just needs to see something wrong and basically press the big red button". The brain lives outside
//! the game, in `bench/dumby/dumby.py` (a random bot, or a local model through Ollama); this file is the game
//! window's side: a **localhost command channel** that takes one menu line at a time, holds the keys that action
//! needs for its ticks, and answers with a short **text view** of what's around.
//!
//! ```text
//!  stars-above-mq --agent --dumby 7810 --scenario harbour --settings target/dumby/settings.ron
//!
//!  dumby.py ──"walk right 60"──► channel.rs ──► command.rs (strict menu) ──► action.rs (keys per tick)
//!     ▲                                                                          │ (the game ticks in real time:
//!     │                                                                          ▼  recorder, gameplay log, detectors)
//!     └──"ok walk | held 60 ticks" + view.rs (text view) + "end" ◄── done after its ticks
//!  "report …" ──► report.rs (the real F9 report, after the draw) ──► target/dumby/reports/<date>/  (sandbox.rs)
//!  every frame ──► stuck.rs ("Dumby stuck" detector) ──► an auto-report in the sandbox
//! ```
//!
//! **The rules it keeps** (Hearty: "strict rules, no file editing, no code editing"):
//! - off unless the game is started with `--dumby <port>` (every other window and every harness script is untouched);
//! - listens on 127.0.0.1 only, ports 7810-7829 (`channel.rs`); lines are only ever parsed into the menu;
//! - reports go only into `target/dumby/reports/<date>/` (`sandbox.rs`, checked before every write), capped per night;
//! - with `--agent` (as the driver starts it) the window never saves the world and has its own settings file.
//!
//! **Where it hooks in.** One call in `main.rs`'s frame (`drive`: Dumby's keys replace the keyboard's), one
//! condition where the window starts (`on`: a Dumby window starts a normal real-time game, not a script), and the
//! report key's hooks (`report/dumby_hooks.rs`). Its state lives here, in a thread-local, so `main.rs`'s `Game` needs
//! no new field (other work edits `main.rs` at the same time; the merge stays one line each).

mod action;
mod channel;
pub mod command;
mod hull;
pub mod sandbox;
mod stuck;
mod view;

use crate::Game;
use action::{Here, Running};
use command::Command;
use macroquad::prelude::{get_time, request_new_screen_size};
use sa_client::detectors::{Suspicion, SuspicionKind};
use sa_net::PlayerInput;
use std::cell::RefCell;
use std::collections::VecDeque;

thread_local! {
    /// The Dumby window's state (None until the first frame, and always None without `--dumby`).
    static STATE: RefCell<Option<Dumby>> = const { RefCell::new(None) };
    /// Who is driving ("bot", "model qwen3:8b"), for every report's "dumby:" line. Apart from `STATE` so the report
    /// hooks can read it while `drive` is running.
    static LABEL: RefCell<String> = RefCell::new("driver not named yet".into());
}

/// Is this a Dumby window (`--dumby <port>` on the command line)?
pub fn on() -> bool {
    port_from_args().is_some()
}

/// Who is driving, as the driver named it (`label …`).
pub fn label() -> String {
    LABEL.with_borrow(|l| l.clone())
}

/// `--dumby <port>` or `--dumby=<port>`.
fn port_from_args() -> Option<String> {
    flag_value("--dumby")
}

/// Stage 1b: `--dumby-night YYYY-MM-DD`, the night this window's reports belong to (the driver passes the night's
/// START date, so a night that runs over midnight keeps one folder: `target/dumby/reports/<night>/`). None without
/// the flag, or with anything that isn't a plain date (then the window uses today's date, as before).
pub fn night_from_args() -> Option<String> {
    flag_value("--dumby-night").filter(|d| is_plain_date(d))
}

/// "2026-12-22": four digits, a dash, two digits, a dash, two digits (nothing else can reach a folder name).
fn is_plain_date(d: &str) -> bool {
    let b = d.as_bytes();
    b.len() == 10
        && b.iter().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                *c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
}

/// The value after `name` on the command line (`name value` or `name=value`).
fn flag_value(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    let eq = format!("{name}=");
    args.iter().enumerate().find_map(|(i, a)| {
        if a == name {
            args.get(i + 1).cloned()
        } else {
            a.strip_prefix(eq.as_str()).map(str::to_string)
        }
    })
}

/// THE hook in `main.rs`'s frame: in a Dumby window, run the channel and the current action and return Dumby's keys
/// instead of `keyboard`'s; anywhere else, return `keyboard` unchanged.
pub fn drive(g: &mut Game, keyboard: PlayerInput) -> PlayerInput {
    if !on() {
        return keyboard;
    }
    STATE.with_borrow_mut(|st| {
        if st.is_none() {
            *st = Some(Dumby::start(g));
        }
        st.as_mut().map_or(keyboard, |d| d.frame(g))
    })
}

/// Everything a Dumby window keeps between frames.
struct Dumby {
    channel: channel::Channel,
    /// Lines received but not started yet (the driver sends one at a time; this only matters if it doesn't).
    queue: VecDeque<String>,
    running: Option<Running>,
    /// A report press waiting for its folder (written after the draw).
    reporting: bool,
    /// The scenario `reset` loads again.
    focus: String,
    resets: u32,
    started_s: f64,
    stuck: stuck::Stuck,
    max_ticks: u32,
    /// Stage 1b: the hull pixel a running `dig_hull` digs (the body's id and the pixel in the body's own frame), and
    /// the ships' dug-pixel count when it started (the reply says how many pixels came out).
    hull: Option<(hull::Target, u64)>,
    /// Stage 1b: no new action starts before this tick (`RELEASE_TICKS` after the last one ended), so every key is
    /// let go between two actions, as a person's fingers would.
    idle_until: u64,
}

/// Stage 1b: ticks with every key up between two actions. WHY: the bot's night of 22-23 Dec filed 18 auto-reports
/// from detector #11 ("the place key's tool changed while it was held"): a `mine_back_at` ended and a `drop_block`
/// began on the SAME tick, so the place key never went up and its tool changed under it (tick 8912-8913 in
/// 2026-12-22-234741-auto). A person can't do that; it was Dumby's instant key swap, not the game's bug.
const RELEASE_TICKS: u64 = 2;

impl Dumby {
    /// Open the channel (or quit with the reason: a Dumby window nobody can drive is useless) and shrink the window.
    fn start(g: &mut Game) -> Dumby {
        let port = port_from_args().unwrap_or_default();
        let channel = match port.parse().map_err(|_| format!("'{port}' isn't a port")) {
            Ok(p) => channel::Channel::open(p),
            Err(e) => Err(e),
        };
        let channel = channel.unwrap_or_else(|e| {
            eprintln!("dumby: {e}");
            std::process::exit(2);
        });
        let w = g.settings.int("dev.dumby_window_width").clamp(320, 1920) as f32;
        request_new_screen_size(w, (w * 9.0 / 16.0).round());
        println!("dumby: listening on 127.0.0.1:{port}");
        let tick = g.session.tick_count();
        let focus = g.session.scenario_name.clone();
        (g.report).note(tick, format!("dumby window: listening, focus {focus}"));
        Dumby {
            channel,
            queue: VecDeque::new(),
            running: None,
            reporting: false,
            focus,
            resets: 0,
            started_s: get_time(),
            stuck: stuck::Stuck::default(),
            max_ticks: g.settings.int("dev.dumby_max_action_ticks").clamp(60, 3600) as u32,
            hull: None,
            idle_until: 0,
        }
    }

    /// One frame: new lines, the running action (finished? reply), the next line, the stuck detector; Dumby's keys.
    fn frame(&mut self, g: &mut Game) -> PlayerInput {
        self.queue.extend(self.channel.poll());
        let mut here = here(g);
        here.hull_aim = self.hull_aim(g, &here);
        self.watch_stuck(g, &here);
        self.finish_report(g);
        if let Some(note) = self.running.as_ref().and_then(|r| r.finished(&here)) {
            let r = self.running.take().expect("checked above");
            let verb = r.cmd.verb();
            let note = match self.hull.take() {
                Some((t, dug_from)) => hull_note(
                    &note,
                    body_word(g, t.id),
                    &t,
                    g.session.ship_dig_stats().px.saturating_sub(dug_from),
                ),
                None => note,
            };
            (g.report).note(here.tick, format!("dumby {verb} done: {note}"));
            self.reply_ok(g, verb, &note);
            self.idle_until = here.tick + RELEASE_TICKS;
        }
        while self.running.is_none() && !self.reporting && self.may_start(here.tick) {
            let Some(line) = self.queue.pop_front() else {
                break;
            };
            self.begin(g, &line, &here);
        }
        match self.running.as_mut() {
            Some(r) => r.input(&here),
            None => idle(&here),
        }
    }

    /// Stage 1b: may a new action start at `tick` (every key has been up for `RELEASE_TICKS`)? A wait further off than
    /// that is stale (the world was loaded again and its ticks started from 0), so it no longer counts.
    fn may_start(&mut self, tick: u64) -> bool {
        if self.idle_until.saturating_sub(tick) > RELEASE_TICKS {
            self.idle_until = 0;
        }
        tick >= self.idle_until
    }

    /// Start one line: parse it strictly, log it, and either run it at once (reset, view, label, report, quit) or
    /// make it the running action.
    fn begin(&mut self, g: &mut Game, line: &str, here: &Here) {
        let cmd = match command::parse(line, self.max_ticks) {
            Ok(c) => c,
            Err(e) => {
                (g.report).note(here.tick, format!("dumby refused: {e}"));
                self.channel.reply(&format!("error {e}"));
                return;
            }
        };
        if !matches!(cmd, Command::View) {
            (g.report).note(here.tick, format!("dumby {}: {}", cmd.verb(), line.trim()));
        }
        match cmd {
            Command::View => self.reply_ok(g, "view", ""),
            Command::Label { text } => {
                LABEL.with_borrow_mut(|l| *l = text.clone());
                self.reply_ok(g, "label", &text);
            }
            Command::Reset => {
                self.reset(g);
                // Gravity S3: say the flag's gravity here, because the view below is drawn before the first tick of
                // the fresh world, when the change is still on its way to the server (it shows the scenario's).
                let at = crate::gravity_flag::from_args().map_or(String::new(), |v| {
                    format!(" at {}", sa_server::gravity_label(v))
                });
                self.reply_ok(g, "reset", &format!("loaded {} again{at}", self.focus));
            }
            Command::Report { words } => {
                g.report.dumby_press(format!("[dumby {}] {words}", label()));
                self.reporting = true;
            }
            Command::Quit => {
                self.channel.reply("ok quit");
                g.session.leave_game();
                std::process::exit(0);
            }
            Command::DigHull { ticks } => self.begin_dig_hull(g, ticks, here),
            cmd => self.running = Some(Running::start(cmd, here, self.max_ticks)),
        }
    }

    /// Stage 1b: `dig_hull`. Find the nearest boat hull pixel under the water within reach (`hull.rs`) and dig it for
    /// the line's ticks or the `dev.dumby_dig_hull_ticks` setting. Nothing in reach: answer at once with where the
    /// nearest hull is ("walk_to …"), without holding any key.
    fn begin_dig_hull(&mut self, g: &mut Game, ticks: Option<u32>, here: &Here) {
        let setting = g
            .settings
            .int("dev.dumby_dig_hull_ticks")
            .clamp(1, self.max_ticks as i64) as u32;
        match find_hull(g, here) {
            Ok(t) => {
                self.hull = Some((t, g.session.ship_dig_stats().px));
                let cmd = Command::DigHull {
                    ticks: Some(ticks.unwrap_or(setting)),
                };
                self.running = Some(Running::start(cmd, here, self.max_ticks));
            }
            Err(nearest) => {
                let note = match nearest {
                    Some(t) => {
                        let x = action::wrap_delta(here.centre.0 + t.dx - here.start.0, here.width);
                        format!(
                            "nothing dug: no hull under the water within reach; the nearest is {} {} at dx {:+.0} dy {:+.0} (walk_to {:.0} first)",
                            body_word(g, t.id),
                            t.id,
                            t.dx,
                            t.dy,
                            x
                        )
                    }
                    None => {
                        "nothing dug: no floating boat or raft with a hull under the water nearby"
                            .to_string()
                    }
                };
                (g.report).note(here.tick, format!("dumby dig_hull done: {note}"));
                self.reply_ok(g, "dig_hull", &note);
            }
        }
    }

    /// Where the running dig_hull's pixel is this frame (px from the player's middle): it moves with its boat.
    fn hull_aim(&self, g: &Game, here: &Here) -> Option<(f64, f64)> {
        let (t, _) = self.hull.as_ref()?;
        let p = g.session.pieces.get(&t.id)?;
        let (wx, wy) = hull::to_world((p.pose.x, p.pose.y, p.pose.angle), t.local);
        Some((
            action::wrap_delta(wx - here.centre.0, here.width),
            wy - here.centre.1,
        ))
    }

    /// The reset button: the focus scenario again, fresh (the recorder starts again from the load; the detectors
    /// see a new world and forget the old one). Camera and seeded settings at once, as the scenario menu does.
    fn reset(&mut self, g: &mut Game) {
        if let Err(e) = g.session.load_named(&self.focus) {
            eprintln!("dumby reset: {e}");
        }
        crate::camera_to_new_world(&mut g.cam, &mut g.seen_generation, &g.session);
        (g.seed).frame(&g.settings, &mut g.session, false);
        // Gravity everywhere S3 (G-0049): a Moon night stays on the Moon after a reset (`--gravity`), before the reply.
        crate::gravity_flag::frame(&mut g.session);
        self.resets += 1;
        self.stuck.forget();
        self.hull = None;
    }

    /// A report press that has been written (or refused) since the last frame: reply.
    fn finish_report(&mut self, g: &mut Game) {
        if !self.reporting {
            return;
        }
        if let Some(result) = g.report.dumby_take_result() {
            self.reporting = false;
            match result {
                Ok(folder) => self.reply_ok(g, "report", &format!("saved {folder}")),
                Err(e) => self.channel.reply(&format!("error report not saved: {e}")),
            }
        }
    }

    /// The "Dumby stuck" detector, once a frame (`stuck.rs`).
    fn watch_stuck(&mut self, g: &mut Game, here: &Here) {
        let limit = g.settings.int("dev.dumby_stuck_s").max(0) as f64;
        let px = g.settings.float("dev.dumby_stuck_px");
        let Some((seconds, moved)) = self.stuck.observe(here.centre, get_time(), limit, px) else {
            return;
        };
        let text = format!(
            "Dumby's player stayed within {px:.0} px of one place for {seconds:.0} s (moved {moved:.0} px; last action: {})",
            self.running.as_ref().map_or("none", |r| r.cmd.verb())
        );
        let kind = SuspicionKind::DumbyStuck {
            seconds: seconds as u32,
            px: moved,
        };
        let tick = here.tick;
        g.report.dumby_suspicion(Suspicion { tick, kind, text });
    }

    /// "ok <verb> | <note>", the text view, "end".
    fn reply_ok(&mut self, g: &Game, verb: &str, note: &str) {
        let extras = view::Extras {
            resets: self.resets,
            seconds: get_time() - self.started_s,
            events: recent_events(g),
            suspicion: g.report.last_suspicion(),
            start: g.session.start_position(),
        };
        let head = if note.is_empty() {
            format!("ok {verb}")
        } else {
            format!("ok {verb} | {note}")
        };
        let text = format!("{head}\n{}", view::view(&g.session, &extras));
        self.channel.reply(&text);
    }
}

/// The last 5 gameplay-log events worth a tester's eye. WHY the filter: a fresh world logs a burst of "F5 change"
/// lines (the seeded settings), and Dumby's own action lines are already known to the driver; both would push the
/// game's own news (landings, swims, pieces settling) out of the view.
fn recent_events(g: &Game) -> Vec<String> {
    let all = g.report.recent_events(60);
    let worth: Vec<String> = all
        .into_iter()
        .filter(|e| {
            !e.contains(": F5 change") && !e.contains(": F# change") && !e.contains(": dumby ")
        })
        .collect();
    let skip = worth.len().saturating_sub(5);
    worth.into_iter().skip(skip).collect()
}

/// Where the player is this frame (for the running action and the stuck detector).
fn here(g: &Game) -> Here {
    let (px, py) = g.session.player_draw_pos();
    Here {
        centre: (
            px + sa_server::PLAYER_W as f64 / 2.0,
            py + sa_server::PLAYER_H as f64 / 2.0,
        ),
        start: g.session.start_position(),
        width: g.session.world.size().width_px() as f64,
        tick: g.session.tick_count(),
        riding: g.session.me().riding.is_some(),
        hull_aim: None, // filled by `Dumby::hull_aim` while a dig_hull runs
    }
}

/// Stage 1b: every floating body (a boat, a raft: anything the water holds up, plus any body with rooms) as
/// `hull.rs` needs it, and its answer for the player at `here`.
fn find_hull(g: &Game, here: &Here) -> Result<hull::Target, Option<hull::Target>> {
    let s = &g.session;
    let wet: Vec<(u32, Option<Vec<bool>>, f64)> = (s.pieces.values())
        .filter_map(|p| {
            let info = s.float_info(p.id)?;
            let rooms = (s.ship_room_pixels(p.id))
                .filter(|(w, h, _)| (*w, *h) == (p.w, p.h))
                .map(|r| r.2);
            (info.afloat || rooms.is_some()).then_some((p.id, rooms, info.waterline))
        })
        .collect();
    let bodies: Vec<hull::Body> = (wet.iter())
        .filter_map(|(id, rooms, waterline)| {
            let p = s.pieces.get(id)?;
            Some(hull::Body {
                id: *id,
                w: p.w,
                h: p.h,
                cells: &p.cells,
                rooms: rooms.as_deref(),
                pose: (p.pose.x, p.pose.y, p.pose.angle),
                waterline: *waterline,
            })
        })
        .collect();
    hull::find(here.centre, &bodies, |d| action::wrap_delta(d, here.width))
}

/// "ship" for a body with rooms, else "piece" (the words the view's `near:` line uses).
fn body_word(g: &Game, id: u32) -> &'static str {
    if g.session.bodies_with_rooms().contains(&id) {
        "ship"
    } else {
        "piece"
    }
}

/// dig_hull's reply: where it dug ("ship 1's hull") and how many pixels came out of ships (0 = the hull didn't
/// give; a raft isn't a ship, so its pixels aren't counted here).
fn hull_note(held: &str, word: &str, t: &hull::Target, dug_px: u64) -> String {
    format!(
        "{held} at {word} {}'s hull (dx {:+.0} dy {:+.0}, {:.0} px under the waterline, room behind: {}); {dug_px} px dug out of ships",
        t.id,
        t.dx,
        t.dy,
        t.below,
        if t.room_behind { "yes" } else { "no" }
    )
}

/// No action running: no keys, aim at the player (so the cursor sits on them).
fn idle(here: &Here) -> PlayerInput {
    PlayerInput {
        aim_x: here.centre.0,
        aim_y: here.centre.1,
        ..Default::default()
    }
}

/// Fix run 12 (item C): where Dumby "points" this frame, for the drawn cursor and the camera's lean (looks only).
/// Returns the screen position of its aim (`to_screen`: world pixel → screen, e.g. `Screen::at`) and the aim itself.
/// WHY: Dumby's keys came from its actions but the cursor and the lean still followed the real mouse, so a
/// recording or screenshot of a Dumby window showed a cursor far from where it was digging.
pub fn pointer(
    input: &PlayerInput,
    to_screen: impl Fn(f64, f64) -> (f32, f32),
) -> ((f32, f32), (f64, f64)) {
    (
        to_screen(input.aim_x, input.aim_y),
        (input.aim_x, input.aim_y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_date_names_the_night_folder() {
        assert!(is_plain_date("2026-12-22"));
        for bad in [
            "2026-12-2",
            "2026/12/22",
            "../../etc!!",
            "2026-12-22x",
            "abcd-ef-gh",
            "",
        ] {
            assert!(!is_plain_date(bad), "{bad}");
        }
    }

    /// Fix run 12 (item C): the pointer is Dumby's aim, put on screen the way it's given.
    #[test]
    fn the_pointer_follows_dumbys_aim() {
        let input = PlayerInput {
            aim_x: 1008.0,
            aim_y: 120.0,
            ..Default::default()
        };
        // A made-up camera: 2× zoom, world (1000, 100) at the middle of an 800 × 600 window.
        let to_screen = |x: f64, y: f64| {
            (
                ((x - 1000.0) * 2.0 + 400.0) as f32,
                ((y - 100.0) * 2.0 + 300.0) as f32,
            )
        };
        assert_eq!(
            pointer(&input, to_screen),
            ((416.0, 340.0), (1008.0, 120.0))
        );
    }
}
