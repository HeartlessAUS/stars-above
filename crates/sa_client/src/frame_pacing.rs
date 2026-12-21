//! # Frame pacing: an even game clock, a frame cap and honest frame numbers (fix run 4, plan G-0034, E-0014)
//!
//! **What it's for.** Hearty's report E-0014 (sea scene, a 144 Hz monitor): "fps skyrockets past 144, causes
//! choppyness in frames (double issue, choppyness, plus fps wildly changing) only happens while physics are in play".
//! The world runs 60 ticks a second; the screen shows 144 frames a second, so most frames run no tick and about two
//! in five run one. A frame that runs a busy tick (the sea's water simulation: ~6 ms in Hearty's report) is slow, and
//! the graphics driver lets the next frames through quickly to catch up. Three things went wrong with that, and this
//! file is the engine-free maths for each fix (the window side is `apps/mq_client/src/frame_pacing_view.rs`):
//!
//! ```text
//!   frame times (CPU side):   1 ms, 13 ms, 7 ms, 1 ms, 13 ms ...   (the screen still shows one picture every 6.9 ms)
//!   1. F3's fps = average of 1/frame time ──► 1000 fps for the 1 ms frames ──► "fps skyrockets"   → [FrameSummary::fps]
//!   2. game clock moved by each frame's own time ──► moving things jump back and forth          → [GameClock]
//!   3. a driver that ignores the V-sync request really does draw past 144                         → [FrameCap]
//! ```
//!
//! 1. **Honest fps.** The fps is frames counted over a second, not the average of each frame's 1/time (which a few
//!    very quick frames blow up). [`FrameStats`] also keeps the frame times, the clock's steps and the ticks run each
//!    frame, for the F3 line, the speed log and bug reports.
//! 2. **An even game clock** (`display.smooth_frames`, default 8): the clock moves by the average of the last few
//!    frame times. Over time it adds up to exactly the real time (each frame time is counted once per frame it stays
//!    in the average, divided by how many), so nothing runs fast or slow; only the jitter goes. Prior art: Tyler
//!    Glaiel's "How to make your game run at 60fps" (Medium) names this "averaging delta time" ("some games and
//!    engines average together the previous few time deltas to smooth out any single frame spikes"), done before
//!    the time goes into the fixed-tick accumulator, exactly where we do it. His other idea, snapping each frame
//!    time to whole refreshes (also the "vsync timer" in Unarmed1000's mb-framepacing-explained), needs the
//!    monitor's refresh rate, which macroquad can't tell us; it's a possible next step.
//! 3. **A frame cap of our own** (`display.max_fps`, 0 = none): a deadline schedule; the window sleeps until the next
//!    deadline. For drivers that ignore V-sync (an NVIDIA "Vertical sync: Off" override does that).
//! 4. **Picture work off the tick frames** (`display.spread_pictures`, [`picture_budget`]): measured on E-0014's
//!    replay, the slow frames were the tick frames (the tick ~6.4 ms plus ~2.1 ms rebuilding water chunk pictures,
//!    past the 6.9 ms of a 144 Hz refresh) while the frames between ticks took 0.3 ms. The frames between ticks
//!    now rebuild the pictures.
//!
//! What the measurement found (agent window, `--realtime`, this PC's 144 Hz screen): V-sync DID hold the game at
//! 142–144 fps; the "past 144" was F3's old average of 1/frame time (it read a median of 363 fps there, Hearty's F3
//! said 379). The stutter was real: frame times from 0.3 ms to 17 ms, because tick frames were slow.
//!
//! Drawing and timing only: the world still runs whole 60 Hz ticks, so the harness's fingerprints can't change.

use std::collections::VecDeque;

/// The longest frame time the clock takes in one go (s), like the session's own cap: after a long stall (a window
/// drag, a breakpoint) the game doesn't try to catch up for ever.
pub const MAX_FRAME_S: f64 = 0.25;

/// The game clock (see the file header, point 2): frame times in, even steps out.
#[derive(Clone, Debug, Default)]
pub struct GameClock {
    /// The last frame times (s), newest at the back.
    recent: VecDeque<f64>,
}

impl GameClock {
    /// This frame's step for the game clock (s). `raw` = the time since the last frame; `frames` = how many recent
    /// frames to average (`display.smooth_frames`; 0 or 1 = off, the frame's own time).
    pub fn step(&mut self, raw: f64, frames: usize) -> f64 {
        let raw = raw.clamp(0.0, MAX_FRAME_S);
        if frames <= 1 {
            self.recent.clear();
            return raw;
        }
        self.recent.push_back(raw);
        while self.recent.len() > frames {
            self.recent.pop_front();
        }
        self.recent.iter().sum::<f64>() / self.recent.len() as f64
    }
}

/// One frame's numbers (ms), kept by [`FrameStats`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameRow {
    /// The frame's own time (macroquad's frame time), ms.
    pub frame_ms: f64,
    /// The game clock's step this frame (after smoothing), ms.
    pub game_ms: f64,
    /// Server ticks run this frame (60 Hz ticks on a 144 Hz screen: mostly 0 and 1).
    pub ticks: u32,
}

/// The last frames' numbers, newest at the back, at most `keep` of them.
#[derive(Clone, Debug)]
pub struct FrameStats {
    rows: VecDeque<FrameRow>,
    keep: usize,
}

impl Default for FrameStats {
    /// Room for 10 s at 400 fps.
    fn default() -> Self {
        FrameStats::new(4000)
    }
}

impl FrameStats {
    /// An empty record keeping at most `keep` frames.
    pub fn new(keep: usize) -> FrameStats {
        FrameStats {
            rows: VecDeque::new(),
            keep: keep.max(1),
        }
    }

    /// Add a frame (dropping the oldest past `keep`).
    pub fn push(&mut self, row: FrameRow) {
        if self.rows.len() >= self.keep {
            self.rows.pop_front();
        }
        self.rows.push_back(row);
    }

    /// The numbers for the newest frames that add up to `secs` seconds (all of them if there's less), or None with
    /// no frames yet.
    pub fn summary(&self, secs: f64) -> Option<FrameSummary> {
        let mut total = 0.0;
        let mut n = 0;
        for r in self.rows.iter().rev() {
            if total >= secs * 1000.0 {
                break;
            }
            total += r.frame_ms;
            n += 1;
        }
        let start = self.rows.len() - n;
        let rows: Vec<FrameRow> = self.rows.iter().skip(start).copied().collect();
        FrameSummary::of(&rows)
    }
}

/// What a run of frames looked like (see [`FrameSummary::of`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameSummary {
    pub frames: usize,
    /// Frames counted over the time they took (the honest fps, header point 1).
    pub fps: f64,
    pub avg_ms: f64,
    /// Frame time percentiles and the slowest frame, ms.
    pub p1_ms: f64,
    pub p50_ms: f64,
    pub p99_ms: f64,
    pub worst_ms: f64,
    /// How far the frame times spread: the slowest 1% minus the fastest 1% (p99 − p1), ms.
    pub spread_ms: f64,
    /// The same spread for the game clock's steps (small = movement looks even), ms.
    pub game_spread_ms: f64,
    /// Frames that ran 0, 1, 2 and 3 or more ticks.
    pub ticks: [usize; 4],
}

impl FrameSummary {
    /// The summary of `rows` (None if empty).
    pub fn of(rows: &[FrameRow]) -> Option<FrameSummary> {
        if rows.is_empty() {
            return None;
        }
        let frame: Vec<f64> = sorted(rows.iter().map(|r| r.frame_ms));
        let game: Vec<f64> = sorted(rows.iter().map(|r| r.game_ms));
        let total: f64 = frame.iter().sum();
        let mut ticks = [0; 4];
        for r in rows {
            ticks[(r.ticks as usize).min(3)] += 1;
        }
        let (p1, p99) = (percentile(&frame, 0.01), percentile(&frame, 0.99));
        Some(FrameSummary {
            frames: rows.len(),
            fps: rows.len() as f64 / (total / 1000.0).max(1e-9),
            avg_ms: total / rows.len() as f64,
            p1_ms: p1,
            p50_ms: percentile(&frame, 0.5),
            p99_ms: p99,
            worst_ms: *frame.last().unwrap_or(&0.0),
            spread_ms: p99 - p1,
            game_spread_ms: percentile(&game, 0.99) - percentile(&game, 0.01),
            ticks,
        })
    }

    /// Share of frames (percent) that ran `i` ticks (3 = three or more).
    pub fn tick_pct(&self, i: usize) -> f64 {
        100.0 * self.ticks[i.min(3)] as f64 / self.frames.max(1) as f64
    }

    /// One line for F3, the speed log and bug reports: "144 fps | frame ms p1 6.5 / p50 6.9 / p99 7.4 / worst 13.9,
    /// spread 0.9 | game step spread 0.1 | ticks a frame 0: 58%, 1: 42%, 2: 0%, 3+: 0%".
    pub fn line(&self) -> String {
        format!(
            "{:.0} fps | frame ms p1 {:.1} / p50 {:.1} / p99 {:.1} / worst {:.1}, spread {:.1} | game step spread {:.1} | ticks a frame 0: {:.0}%, 1: {:.0}%, 2: {:.0}%, 3+: {:.0}%",
            self.fps,
            self.p1_ms,
            self.p50_ms,
            self.p99_ms,
            self.worst_ms,
            self.spread_ms,
            self.game_spread_ms,
            self.tick_pct(0),
            self.tick_pct(1),
            self.tick_pct(2),
            self.tick_pct(3)
        )
    }
}

/// The values sorted, smallest first.
fn sorted(values: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut v: Vec<f64> = values.collect();
    v.sort_by(f64::total_cmp);
    v
}

/// The value at fraction `p` (0..=1) of a sorted list (nearest rank).
fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let i = (p * (sorted.len() - 1) as f64).round() as usize;
    sorted[i.min(sorted.len() - 1)]
}

/// The frame cap's schedule (header point 3): when the next frame may start.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameCap {
    /// The next frame's deadline (s, on the caller's clock), once a cap is on.
    next: Option<f64>,
}

impl FrameCap {
    /// How long to wait (s) before starting the next frame, at time `now` (s), for a cap of `max_fps` (0 = none:
    /// never wait). WHY a deadline schedule and not "sleep 1/fps after each frame": the frame's own work then
    /// doesn't add to the wait, so 144 means 144. A frame that ran over a whole period starts a fresh schedule
    /// instead of rushing several frames out to catch up.
    pub fn wait_s(&mut self, now: f64, max_fps: u32) -> f64 {
        if max_fps == 0 {
            self.next = None;
            return 0.0;
        }
        let period = 1.0 / max_fps as f64;
        let target = self.next.unwrap_or(now);
        let wait = (target - now).max(0.0);
        let start = now + wait;
        self.next = Some(if start - target > period {
            start + period
        } else {
            target + period
        });
        wait
    }
}

/// The smallest chunk-picture budget a frame gets (the floor `graphics.chunk_pictures_per_frame` allows).
pub const MIN_PICTURES: usize = 4;

/// The share of frames with no tick (over the last second) at or above which [`picture_budget`] moves picture work
/// off tick frames. WHY one in four: on a 144 Hz screen 58% of frames run no tick (E-0014's replay); at 60 Hz none
/// do, and the work must then stay where it is or the pictures would fall behind the world.
pub const SPREAD_IDLE_SHARE: f64 = 0.25;

/// How many changed chunk pictures this frame may rebuild (fix run 4, E-0014, setting `display.spread_pictures`).
/// `full` = `graphics.chunk_pictures_per_frame`; `ticked` = this frame ran a world tick; `idle_share` = the share
/// of the last second's frames that ran none.
///
/// WHY: in the sea replay a frame that runs a tick spends ~6.4 ms on the tick and ~2.1 ms rebuilding 32 water
/// pictures: 8.5 ms, more than a 144 Hz refresh (6.9 ms), so every tick frame was shown late (the stutter). The
/// frames between ticks spent 0.3 ms. With spreading on (and enough tick-free frames to take the work) a tick frame
/// rebuilds only [`MIN_PICTURES`] and the tick-free frames the full budget; the pictures still keep up (a changed
/// chunk waits one frame, ~7 ms) and the picture queue's own rule still serves any chunk that waited too long first.
pub fn picture_budget(full: usize, ticked: bool, idle_share: f64, spread: bool) -> usize {
    let full = full.max(MIN_PICTURES);
    if spread && ticked && idle_share >= SPREAD_IDLE_SHARE {
        MIN_PICTURES
    } else {
        full
    }
}

/// When to note "uneven frames" in the gameplay log (setting `dev.uneven_frames_ms`): once a second of frames, if
/// that second's spread is over the limit, and at most once every [`UNEVEN_NOTE_EVERY_S`] seconds. Fix run 5: it
/// also keeps each second's numbers for the uneven-frames detector ([`UnevenWatch::take_second`]).
#[derive(Clone, Copy, Debug)]
pub struct UnevenWatch {
    since_check: f64,
    since_note: f64,
    /// The last whole second's numbers, until [`UnevenWatch::take_second`] takes them.
    second: Option<FrameSummary>,
}

/// The quietest the "uneven frames" note gets (s): a stuttering scene notes it once every 10 s, not every second.
pub const UNEVEN_NOTE_EVERY_S: f64 = 10.0;

impl Default for UnevenWatch {
    fn default() -> Self {
        UnevenWatch {
            since_check: 0.0,
            since_note: UNEVEN_NOTE_EVERY_S, // the first uneven second may be noted at once
            second: None,
        }
    }
}

impl UnevenWatch {
    /// Call once a frame with its time (s), the record so far and the limit (ms, 0 = never). Returns the sentence
    /// for the log when it's time to note it.
    pub fn frame(&mut self, frame_s: f64, stats: &FrameStats, limit_ms: f64) -> Option<String> {
        self.since_check += frame_s;
        self.since_note += frame_s;
        if limit_ms <= 0.0 || self.since_check < 1.0 {
            return None;
        }
        self.since_check = 0.0;
        let s = stats.summary(1.0)?;
        self.second = Some(s);
        if s.spread_ms <= limit_ms || self.since_note < UNEVEN_NOTE_EVERY_S {
            return None;
        }
        self.since_note = 0.0;
        Some(format!(
            "uneven frames (spread over {limit_ms:.0} ms in the last second): {}",
            s.line()
        ))
    }

    /// The numbers of the second just checked, once (None until the next check: once a second, and never while
    /// `dev.uneven_frames_ms` is 0). Fix run 5: the window hands them to the uneven-frames detector.
    pub fn take_second(&mut self) -> Option<FrameSummary> {
        self.second.take()
    }
}

#[cfg(test)]
mod tests;
