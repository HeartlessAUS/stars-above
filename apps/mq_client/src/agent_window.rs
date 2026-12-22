//! # Agent windows open behind your work (fix run 10b, idea I-0070)
//!
//! **What it's for.** Agents run the game in agent mode (`--agent --script …`) many times a day while Hearty uses the
//! PC. Hearty: "the agent test window should load behind everything else", and later "agent window opens constantly
//! now, push to todo, with checks to ensure it doesnt effect work". With `dev.agent_window_behind` on (the default),
//! an agent window:
//!
//! 1. notes which window had the keyboard before the game's window existed ([`remember_foreground`], called from
//!    `window_conf`, which macroquad runs before it opens the window);
//! 2. on its first frames, goes to the BOTTOM of the window stack without taking the keyboard, and gives the keyboard
//!    back to that window ([`AgentWindow::frame`]);
//! 3. keeps checking for its first [`WATCH_FRAMES`] frames, and prints one line saying how long it held the keyboard
//!    (the "check that it doesn't affect work": `agent window: behind your windows; held the keyboard 4 ms`).
//!
//! ```text
//!   window_conf ──► remember_foreground (the window you were using)
//!   macroquad opens the window (Windows shows it in front: miniquad's ShowWindow, out of our hands)
//!   first frame ──► our window to the bottom (no activation) ──► SetForegroundWindow(yours) ──► print the check line
//! ```
//!
//! WHY behind and not minimised: a minimised window has no picture to draw into (its size drops to nothing), so the
//! agent's screenshots would come out empty. A window behind others still draws in full: Windows keeps a copy of
//! every window's picture for the desktop compositor, and the screenshot reads the game's own picture, not the screen.
//! WHY a Windows-only module with plain Win32 calls: macroquad has no option for this. `winapi` is the exact crate and
//! version macroquad's window layer (miniquad) already uses, with the same features, so nothing new is built.
//! On other systems these functions do nothing.

use sa_settings::Settings;

/// Frames after the window opens during which it is kept behind (and the keyboard handed back) if it comes forward.
pub const WATCH_FRAMES: u32 = 30;

/// What the agent window has done about staying behind (kept by `main.rs` between frames).
#[derive(Debug, Default)]
pub struct AgentWindow {
    frames: u32,
    /// Seconds since the first frame during which our window held the keyboard (measured at each frame).
    held_s: f64,
    started: Option<std::time::Instant>,
    reported: bool,
}

impl AgentWindow {
    /// Call once a frame in agent mode. For the first [`WATCH_FRAMES`] frames (with `dev.agent_window_behind` on):
    /// push our window to the back and hand the keyboard back whenever we have it; then print the check line once.
    pub fn frame(&mut self, settings: &Settings, agent: bool) {
        if !agent || !settings.bool("dev.agent_window_behind") || self.frames > WATCH_FRAMES {
            return;
        }
        let now = std::time::Instant::now();
        let started = *self.started.get_or_insert(now);
        self.frames += 1;
        if os::we_have_the_keyboard() {
            self.held_s = (now - started).as_secs_f64().max(self.held_s);
            os::send_behind();
        } else if self.frames == 1 {
            os::send_behind(); // behind even when Windows didn't give us the keyboard
        }
        if self.frames > WATCH_FRAMES && !self.reported {
            self.reported = true;
            println!("{}", check_line(self.held_s, os::we_have_the_keyboard()));
        }
    }
}

/// The check line printed after the first frames (agents read it from the run's output).
fn check_line(held_s: f64, still_in_front: bool) -> String {
    if still_in_front {
        "agent window: STILL HAS THE KEYBOARD after its first frames (dev.agent_window_behind could not hand it back)"
            .to_string()
    } else {
        format!(
            "agent window: behind your windows; held the keyboard {:.0} ms",
            held_s * 1000.0
        )
    }
}

/// Note the window that has the keyboard now, before the game's window opens (call from `window_conf`).
pub fn remember_foreground() {
    os::remember_foreground();
}

/// Call once at the very start of `main` (the window exists by then): in agent mode with the setting on, go behind at
/// once, before the slow start (building the world), not only on the first frame.
pub fn early(settings: &Settings, agent: bool) {
    if agent && settings.bool("dev.agent_window_behind") {
        os::send_behind();
    }
}

#[cfg(windows)]
mod os {
    use std::sync::atomic::{AtomicIsize, Ordering};
    use winapi::shared::minwindef::{BOOL, LPARAM, TRUE};
    use winapi::shared::windef::HWND;
    use winapi::um::winuser::{
        EnumWindows, GetForegroundWindow, GetWindowThreadProcessId, HWND_BOTTOM, IsWindowVisible,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetWindowPos,
    };

    /// The window that had the keyboard before ours opened (0 = none noted).
    static BEFORE: AtomicIsize = AtomicIsize::new(0);

    pub fn remember_foreground() {
        // SAFETY: a plain Win32 query with no arguments; it returns a handle or null.
        let w = unsafe { GetForegroundWindow() };
        BEFORE.store(w as isize, Ordering::Relaxed);
    }

    /// Is the window with the keyboard one of ours (this process's)?
    pub fn we_have_the_keyboard() -> bool {
        // SAFETY: Win32 queries on a window handle Windows just gave us; a stale handle only returns 0.
        unsafe {
            let w = GetForegroundWindow();
            !w.is_null() && owner_pid(w) == std::process::id()
        }
    }

    /// Our visible windows to the bottom of the stack (without activating them), then the keyboard back to the
    /// window noted before ours opened.
    pub fn send_behind() {
        // SAFETY: EnumWindows calls `each` with every top-level window and our own pid as the context; the calls
        // inside only read or move windows of this process.
        unsafe {
            EnumWindows(Some(each), std::process::id() as LPARAM);
            let before = BEFORE.load(Ordering::Relaxed) as HWND;
            if !before.is_null() && owner_pid(before) != std::process::id() {
                SetForegroundWindow(before);
            }
        }
    }

    unsafe extern "system" fn each(w: HWND, pid: LPARAM) -> BOOL {
        // SAFETY: `w` comes from EnumWindows; both calls accept any window handle.
        unsafe {
            if owner_pid(w) == pid as u32 && IsWindowVisible(w) != 0 {
                let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
                SetWindowPos(w, HWND_BOTTOM, 0, 0, 0, 0, flags);
            }
        }
        TRUE
    }

    unsafe fn owner_pid(w: HWND) -> u32 {
        let mut pid = 0u32;
        // SAFETY: `pid` is a valid place for the answer; a bad handle leaves it 0.
        unsafe { GetWindowThreadProcessId(w, &mut pid) };
        pid
    }
}

#[cfg(not(windows))]
mod os {
    pub fn remember_foreground() {}
    pub fn we_have_the_keyboard() -> bool {
        false
    }
    pub fn send_behind() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_check_line_says_how_long_the_keyboard_was_held() {
        assert_eq!(
            check_line(0.004, false),
            "agent window: behind your windows; held the keyboard 4 ms"
        );
        assert!(check_line(0.0, true).contains("STILL HAS THE KEYBOARD"));
    }

    #[test]
    fn nothing_happens_outside_agent_mode_or_with_the_setting_off() {
        let mut s = Settings::new(sa_settings::spike0_defs());
        assert!(s.bool("dev.agent_window_behind"), "on by default");
        let mut w = AgentWindow::default();
        w.frame(&s, false);
        assert_eq!(w.frames, 0);
        s.set("dev.agent_window_behind", sa_settings::Value::Bool(false))
            .unwrap();
        w.frame(&s, true);
        assert_eq!(w.frames, 0);
    }
}
