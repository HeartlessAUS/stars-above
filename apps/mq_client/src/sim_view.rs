//! # The world's own thread, as the window sees it (plan G-0037, step 1 of idea I-0153)
//!
//! The session does the work (`sa_client` `session/sim_thread.rs` and `session/sim_play.rs`); this file is the
//! window's part:
//! - [`options`]: the `sim.*` settings, read every frame, so switching `sim.own_thread` in F5 takes effect at once;
//! - [`SimWatch`]: once a second, looks at how far behind the simulation thread was and how slow its ticks were, and
//!   writes one gameplay-log sentence when it fell behind (`dev.sim_behind_ticks`), so a bug report shows it next to
//!   the window's own frame times (the stutter detector reads frame times only, `frame_pacing_view.rs`).
//!
//! Agent windows use the thread only with `--realtime` (the ticks then follow the clock, as in the game). A plain
//! agent run steps one tick a frame and its checks read the world right after each tick, so it stays in plain mode.

use sa_client::session::{Session, SimThreadOptions};
use sa_settings::Settings;

/// How often (s) the watch looks, and the least time (s) between two "fell behind" notes.
const LOOK_EVERY_S: f64 = 1.0;
const NOTE_EVERY_S: f64 = 10.0;

/// The simulation thread's settings for this window (see the file header for agent windows).
pub fn options(settings: &Settings, agent: bool) -> SimThreadOptions {
    let realtime = std::env::args().any(|a| a == "--realtime");
    SimThreadOptions {
        on: settings.bool("sim.own_thread") && (!agent || realtime),
        max_queued: settings.int("sim.max_queued_ticks").clamp(1, 15) as usize,
    }
}

/// The once-a-second look at the simulation thread (see the file header).
#[derive(Debug, Default)]
pub struct SimWatch {
    /// Seconds until the next look.
    look_in: f64,
    /// Seconds since the last note (None: no note yet).
    since_note: Option<f64>,
}

impl SimWatch {
    /// Call every frame with the frame's time (s). Once a second, returns a sentence for the gameplay log if the
    /// simulation thread fell behind (more than `dev.sim_behind_ticks` ticks, or a tick had to wait for room).
    pub fn frame(&mut self, dt: f64, session: &mut Session, settings: &Settings) -> Option<String> {
        if let Some(s) = self.since_note.as_mut() {
            *s += dt;
        }
        self.look_in -= dt;
        if self.look_in > 0.0 {
            return None;
        }
        self.look_in = LOOK_EVERY_S;
        let st = session.take_sim_thread_stats();
        let limit = settings.int("dev.sim_behind_ticks");
        if !st.on || limit <= 0 {
            return None;
        }
        let behind = st.most_behind > limit as u64 || st.held_back > 0;
        let quiet = self.since_note.is_some_and(|s| s < NOTE_EVERY_S);
        if !behind || quiet {
            return None;
        }
        self.since_note = Some(0.0);
        Some(behind_text(st.most_behind, st.held_back, st.max_tick_us))
    }
}

/// The gameplay log's sentence when the simulation thread fell behind.
fn behind_text(most_behind: u64, held_back: u64, slowest_us: u64) -> String {
    format!(
        "the world thread fell behind: up to {most_behind} ticks not drawn yet, {held_back} due ticks waited for room, \
         slowest tick {:.1} ms (sim.max_queued_ticks)",
        slowest_us as f64 / 1000.0
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_behind_note_says_how_far_and_how_slow() {
        let t = behind_text(5, 2, 23_400);
        assert!(
            t.contains("up to 5 ticks") && t.contains("2 due ticks") && t.contains("23.4 ms"),
            "{t}"
        );
    }

    #[test]
    fn agent_windows_use_the_thread_only_in_realtime() {
        let (settings, _) = Settings::load(
            sa_settings::spike0_defs(),
            std::path::Path::new("no-such-file.ron"),
        );
        assert!(options(&settings, false).on, "the game: on by default");
        assert!(
            !options(&settings, true).on,
            "a test binary has no --realtime"
        );
        assert_eq!(options(&settings, false).max_queued, 4);
    }
}
