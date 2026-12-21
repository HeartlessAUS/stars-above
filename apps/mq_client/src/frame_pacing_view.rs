//! # Frame pacing in the window (fix run 4, plan G-0034, issue E-0014)
//!
//! **What it's for.** The window side of `sa_client` `frame_pacing.rs` (read its header first: why the sea scene's
//! fps "skyrocketed past 144" and stuttered). Once a frame, `main.rs`:
//!
//! ```text
//!   get_frame_time() ──game_dt (display.smooth_frames)──► the even step the game clock moves by
//!        (the session's ticks, the player's and pieces' blending, the camera's glide all use it)
//!   end of the frame ──frame_done(ticks run)──► the record (F3 line, bug reports) + an "uneven frames" log note
//!   before next_frame ──wait_for_cap (display.max_fps)──► sleep until the next frame's deadline
//! ```
//!
//! WHY sleep then spin: `std::thread::sleep` on Windows can wake up to a millisecond late, so the cap sleeps until
//! [`SPIN_S`] before the deadline and gives up its time slice in a short loop for the rest.

use macroquad::prelude::get_time;
use sa_client::frame_pacing::{
    FrameCap, FrameRow, FrameStats, FrameSummary, GameClock, UnevenWatch, picture_budget,
};
use sa_settings::Settings;
use std::time::Duration;

/// How close to the cap's deadline (s) the window stops sleeping and spins instead.
const SPIN_S: f64 = 0.0015;
/// How often (s) the F3 and report summary is worked out again (sorting a few thousand numbers each frame is waste).
const SUMMARY_EVERY_S: f64 = 0.5;
/// The seconds of frames the F3 line sums up, and the seconds a bug report's line sums up.
const F3_SECONDS: f64 = 1.0;
const REPORT_SECONDS: f64 = 10.0;

/// Everything frame pacing keeps between frames (see the file header).
#[derive(Default)]
pub struct Pacing {
    clock: GameClock,
    stats: FrameStats,
    cap: FrameCap,
    uneven: UnevenWatch,
    /// This frame's own time and the clock's step (s), kept for the frame's row.
    raw_s: f64,
    game_s: f64,
    /// The last second's and the last 10 seconds' numbers, and how long since they were worked out.
    f3: Option<FrameSummary>,
    report: Option<FrameSummary>,
    since_summary: f64,
}

impl Pacing {
    /// This frame's step for the game clock (s): `raw` (macroquad's frame time) evened out over the last
    /// `display.smooth_frames` frames (0 = the raw time).
    pub fn game_dt(&mut self, raw: f64, s: &Settings) -> f64 {
        let frames = s.int("display.smooth_frames").max(0) as usize;
        self.raw_s = raw;
        self.game_s = self.clock.step(raw, frames);
        self.game_s
    }

    /// Call at the end of the frame with the server ticks it ran. Returns a sentence for the gameplay log when the
    /// frame times have spread past `dev.uneven_frames_ms` (at most every 10 s).
    pub fn frame_done(&mut self, ticks: u32, s: &Settings) -> Option<String> {
        self.stats.push(FrameRow {
            frame_ms: self.raw_s * 1000.0,
            game_ms: self.game_s * 1000.0,
            ticks,
        });
        self.since_summary += self.raw_s;
        if self.since_summary >= SUMMARY_EVERY_S || self.f3.is_none() {
            self.since_summary = 0.0;
            self.f3 = self.stats.summary(F3_SECONDS);
            self.report = self.stats.summary(REPORT_SECONDS);
        }
        let limit = s.float("dev.uneven_frames_ms");
        self.uneven.frame(self.raw_s, &self.stats, limit)
    }

    /// Fix run 5: the numbers of the second of frames just checked (once a second; None between checks), for the
    /// uneven-frames detector (`ReportKey::frame_second`).
    pub fn take_second(&mut self) -> Option<FrameSummary> {
        self.uneven.take_second()
    }

    /// Wait for the frame cap (`display.max_fps`, 0 = none), just before the frame is handed to the screen.
    pub fn wait_for_cap(&mut self, s: &Settings) {
        let fps = s.int("display.max_fps").clamp(0, 1000) as u32;
        let wait = self.cap.wait_s(get_time(), fps);
        if wait <= 0.0 {
            return;
        }
        let deadline = get_time() + wait;
        if wait > SPIN_S {
            std::thread::sleep(Duration::from_secs_f64(wait - SPIN_S));
        }
        while get_time() < deadline {
            std::thread::yield_now();
        }
    }

    /// Frames a second over the last second (counted, not averaged from each frame's time: the honest fps).
    pub fn fps(&self) -> Option<f64> {
        self.f3.map(|f| f.fps)
    }

    /// How many changed chunk pictures this frame may rebuild (`display.spread_pictures`, `sa_client`
    /// `frame_pacing::picture_budget`): `full` = the setting's budget, `ticked` = this frame ran a world tick.
    pub fn picture_budget(&self, full: usize, ticked: bool, s: &Settings) -> usize {
        let idle_share = self.f3.map_or(0.0, |f| f.tick_pct(0) / 100.0);
        picture_budget(full, ticked, idle_share, s.bool("display.spread_pictures"))
    }

    /// F3's frame line: the last second's numbers and the pacing settings.
    pub fn f3_line(&self, s: &Settings) -> String {
        format!(
            "Frames: {} | {}",
            self.f3.map_or("measuring".into(), |f| f.line()),
            settings_words(s)
        )
    }

    /// A bug report's frame line (the last 10 s), for its "Where and when" list.
    pub fn report_line(&self, s: &Settings) -> String {
        format!(
            "frames (last 10 s): {} | {}",
            self.report.map_or("none yet".into(), |f| f.line()),
            settings_words(s)
        )
    }
}

/// "V-sync on, cap off, even clock 8": the three pacing settings in words.
fn settings_words(s: &Settings) -> String {
    let cap = match s.int("display.max_fps") {
        0 => "off".to_string(),
        n => n.to_string(),
    };
    let smooth = match s.int("display.smooth_frames") {
        0 | 1 => "off".to_string(),
        n => n.to_string(),
    };
    format!(
        "V-sync {}, cap {cap}, even clock {smooth}, pictures {}",
        if s.bool("display.vsync") { "on" } else { "off" },
        if s.bool("display.spread_pictures") {
            "spread"
        } else {
            "every frame"
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_settings::{Value, spike0_defs};

    #[test]
    fn the_settings_read_back_in_words() {
        let mut s = Settings::new(spike0_defs());
        assert_eq!(
            settings_words(&s),
            "V-sync on, cap off, even clock 8, pictures spread"
        );
        s.set("display.max_fps", Value::Int(144)).unwrap();
        s.set("display.smooth_frames", Value::Int(0)).unwrap();
        s.set("display.vsync", Value::Bool(false)).unwrap();
        s.set("display.spread_pictures", Value::Bool(false))
            .unwrap();
        assert_eq!(
            settings_words(&s),
            "V-sync off, cap 144, even clock off, pictures every frame"
        );
    }

    #[test]
    fn the_even_clock_follows_the_setting() {
        let mut s = Settings::new(spike0_defs());
        let mut p = Pacing::default();
        for _ in 0..8 {
            p.game_dt(0.007, &s);
        }
        // A slow frame moves the even clock by an eighth of the extra time.
        assert!((p.game_dt(0.015, &s) - 0.008).abs() < 1e-9);
        s.set("display.smooth_frames", Value::Int(0)).unwrap();
        assert_eq!(p.game_dt(0.015, &s), 0.015);
        assert!(p.frame_done(1, &s).is_none());
        assert!(p.f3_line(&s).contains("ticks a frame 0: 0%, 1: 100%"));
    }
}
