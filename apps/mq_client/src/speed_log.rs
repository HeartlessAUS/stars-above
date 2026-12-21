//! # Speed log: frame and tick times of an agent-mode run (the Spike 0 speed check, feature P-1)
//!
//! **What it's for.** The pass rule for Spike 0 is "60 fps at the default zone on the RTX 4090; numbers logged at a
//! low setting". An agent window runs one server tick per frame, which is exactly what the real game does at 60 fps,
//! so a frame here costs what a real 60 fps frame costs: input, one tick, drawing, presenting. This file writes those
//! costs down for every frame and sums them up when the script ends:
//! - one `SPEED <script>: …` line on the console (fps average and 1% low, frame ms, work ms, and the server's tick
//!   split: sand simulation, support check, pieces, physics, particles, outboxes; since Spike 1 M0 also the chunk
//!   pictures rebuilt a frame and the most left waiting, the picture budget D1);
//! - with `--speed-out <file>`, a CSV with one row per frame (for percentiles and graphs).
//!
//! **Fix run 4 (G-0034, E-0014): frame pacing.** With `--realtime` the agent window runs ticks on the game's own clock
//! (60 a second, however fast the screen is: mostly 0 or 1 a frame on a 144 Hz screen), as Hearty's game does, so
//! the speed log can show the pacing Hearty feels. Each row therefore counts the frame's ticks (`ticks`), the game
//! clock's step (`game_ms`, after `display.smooth_frames`) and the time between frame starts (`wall_ms`); the `SPEED`
//! line ends with the frame-time spread and the ticks-a-frame shares (`sa_client` `frame_pacing.rs`).
//!
//! ```text
//!   advance() ──► frame_starts ──► runner.advance (0, 1 or more ticks) ──► tick_done each: µs + the server's split
//!   after_draw() ──► work ms (ticks + drawing commands, before the GPU/present wait)
//!   get_frame_time() ──► frame ms (everything, the present included: with V-sync off this is the true cost)
//! ```
//!
//! WHY V-sync matters when reading it: with V-sync on, a frame waits for the screen (144 Hz here), so frame ms shows
//! the screen's pace, not the cost; "work ms" still shows the cost. With V-sync off, frame ms IS the cost.
//! The first [`WARM_UP`] frames are left out of the averages (window and texture set-up), but not out of the CSV.

use sa_client::frame_pacing::{FrameRow, FrameSummary};
use sa_client::session::Session;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Frames left out of the averages at the start (the window opening, the first upload of the world's pictures).
const WARM_UP: usize = 10;

/// One frame's numbers.
#[derive(Clone, Copy, Debug, Default)]
struct Row {
    /// The whole frame (macroquad's frame time), ms.
    frame_ms: f64,
    /// Our own work this frame: the ticks and building the drawing, ms (not the GPU or the wait for the screen).
    work_ms: f64,
    /// The script's ticks (the server's tick and the harness's bookkeeping; a guest: applying what arrived), µs.
    tick_us: u64,
    /// The server's split of those ticks, µs (all 0 in a guest's window: it has no server).
    sim_us: u64,
    support_us: u64,
    pieces_us: u64,
    physics_us: u64,
    particles_us: u64,
    net_us: u64,
    /// Pieces and flying particles now.
    pieces: usize,
    particles: usize,
    /// Chunk pictures rebuilt this frame, and still waiting after it (Spike 1 M0, D1: the picture budget).
    pictures: usize,
    pictures_waiting: usize,
    /// Fix run 4: server ticks this frame, the game clock's step (ms) and the time since the last frame started (ms).
    ticks: u32,
    game_ms: f64,
    wall_ms: f64,
}

/// Every frame's numbers so far (see the file header).
#[derive(Debug, Default)]
pub struct SpeedLog {
    rows: Vec<Row>,
    started: Option<Instant>,
    /// When the last frame started (for `wall_ms`).
    last_start: Option<Instant>,
    /// Where to write the per-frame CSV (`--speed-out <file>`), if anywhere.
    out: Option<PathBuf>,
}

impl SpeedLog {
    /// A log that writes its CSV where `--speed-out <file>` says (if given).
    pub fn from_args() -> SpeedLog {
        let args: Vec<String> = std::env::args().collect();
        let out = (args.iter())
            .position(|a| a == "--speed-out")
            .and_then(|i| args.get(i + 1))
            .map(PathBuf::from);
        SpeedLog {
            out,
            ..SpeedLog::default()
        }
    }

    /// Call as the frame's ticks start, with the frame time macroquad measured and the game clock's step (s).
    pub fn frame_starts(&mut self, frame_s: f32, game_s: f64) {
        let now = Instant::now();
        let wall_ms = self
            .last_start
            .map_or(0.0, |t| (now - t).as_secs_f64() * 1000.0);
        self.last_start = Some(now);
        self.started = Some(now);
        self.rows.push(Row {
            frame_ms: frame_s as f64 * 1000.0,
            game_ms: game_s * 1000.0,
            wall_ms,
            ..Row::default()
        });
    }

    /// Call right after each of the frame's ticks, with how long it took; `ticked` = a world tick really ran (a
    /// script's picture or end step doesn't tick).
    pub fn tick_done(&mut self, tick: Duration, s: &Session, ticked: bool) {
        let crumble = s.crumble_stats();
        let particles = s.particle_stats();
        let Some(r) = self.rows.last_mut() else {
            return;
        };
        r.ticks += ticked as u32;
        r.tick_us += tick.as_micros() as u64;
        r.sim_us += s.sim_stats().step_us;
        r.support_us += s.support_stats().last_us;
        r.pieces_us += crumble.step_us + crumble.break_us;
        r.physics_us += crumble.physics.step_us;
        r.particles_us += particles.step_us;
        r.net_us += s.net_us();
        r.pieces = crumble.pieces;
        r.particles = particles.flying;
    }

    /// Call when the frame's drawing commands are all built (before macroquad hands them to the GPU), with this
    /// frame's picture rebuilds.
    pub fn frame_built(&mut self, pictures: sa_client::picture_queue::PictureStats) {
        if let (Some(t), Some(r)) = (self.started.take(), self.rows.last_mut()) {
            r.work_ms = t.elapsed().as_secs_f64() * 1000.0;
            r.pictures = pictures.rebuilt;
            r.pictures_waiting = pictures.waiting;
        }
    }

    /// The summary line (see the file header), and the CSV written if asked for.
    pub fn finish(&self, name: &str) -> String {
        if let Some(path) = &self.out {
            let mut csv = String::from(
                "frame,frame_ms,work_ms,tick_us,sim_us,support_us,pieces_us,physics_us,particles_us,net_us,pieces,particles,pictures,pictures_waiting,ticks,game_ms,wall_ms\n",
            );
            for (i, r) in self.rows.iter().enumerate() {
                let _ = writeln!(
                    csv,
                    "{i},{:.3},{:.3},{},{},{},{},{},{},{},{},{},{},{},{},{:.3},{:.3}",
                    r.frame_ms,
                    r.work_ms,
                    r.tick_us,
                    r.sim_us,
                    r.support_us,
                    r.pieces_us,
                    r.physics_us,
                    r.particles_us,
                    r.net_us,
                    r.pieces,
                    r.particles,
                    r.pictures,
                    r.pictures_waiting,
                    r.ticks,
                    r.game_ms,
                    r.wall_ms
                );
            }
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Err(e) = std::fs::write(path, csv) {
                eprintln!("speed log: couldn't write {}: {e}", path.display());
            }
        }
        summary(name, self.rows.get(WARM_UP..).unwrap_or(&[]))
    }
}

/// Average and largest of a column.
fn avg_max(rows: &[Row], f: impl Fn(&Row) -> f64) -> (f64, f64) {
    let n = rows.len().max(1) as f64;
    let sum: f64 = rows.iter().map(&f).sum();
    let max = rows.iter().map(&f).fold(0.0, f64::max);
    (sum / n, max)
}

/// The `SPEED` line. "1% low" = the frame rate of the slowest 1% of frames (the mean of their frame times), the usual
/// way games report stutter. Fix run 4: ends with the pacing part (`sa_client` `frame_pacing.rs`).
fn summary(name: &str, rows: &[Row]) -> String {
    if rows.is_empty() {
        return format!("SPEED {name}: too few frames");
    }
    let total_s: f64 = rows.iter().map(|r| r.frame_ms).sum::<f64>() / 1000.0;
    let fps = rows.len() as f64 / total_s.max(1e-9);
    let mut times: Vec<f64> = rows.iter().map(|r| r.frame_ms).collect();
    times.sort_by(|a, b| b.total_cmp(a)); // slowest first
    let worst = &times[..(times.len() / 100).max(1)];
    let low = 1000.0 / (worst.iter().sum::<f64>() / worst.len() as f64);
    let p99 = times[(times.len() / 100).min(times.len() - 1)];
    let over = times.iter().filter(|&&t| t > 1000.0 / 60.0).count();
    let (frame_a, frame_m) = avg_max(rows, |r| r.frame_ms);
    let (work_a, work_m) = avg_max(rows, |r| r.work_ms);
    let us = |f: fn(&Row) -> u64| avg_max(rows, |r| f(r) as f64);
    let (tick_a, tick_m) = us(|r| r.tick_us);
    let (sim_a, sim_m) = us(|r| r.sim_us);
    let (sup_a, sup_m) = us(|r| r.support_us);
    let (pc_a, pc_m) = us(|r| r.pieces_us);
    let (ph_a, ph_m) = us(|r| r.physics_us);
    let (pt_a, pt_m) = us(|r| r.particles_us);
    let (net_a, net_m) = us(|r| r.net_us);
    let most_pieces = rows.iter().map(|r| r.pieces).max().unwrap_or(0);
    let most_particles = rows.iter().map(|r| r.particles).max().unwrap_or(0);
    let (pic_a, pic_m) = avg_max(rows, |r| r.pictures as f64);
    let most_waiting = rows.iter().map(|r| r.pictures_waiting).max().unwrap_or(0);
    format!(
        "SPEED {name}: {} frames | fps avg {fps:.0}, 1% low {low:.0} | frame ms avg {frame_a:.2} / p99 {p99:.2} / max {frame_m:.2} | frames over 16.7 ms: {over} | work ms avg {work_a:.2} / max {work_m:.2} | tick µs avg {tick_a:.0} / max {tick_m:.0} | sim {sim_a:.0} / {sim_m:.0} | support {sup_a:.0} / {sup_m:.0} | pieces {pc_a:.0} / {pc_m:.0} | physics {ph_a:.0} / {ph_m:.0} | particles {pt_a:.0} / {pt_m:.0} | outbox {net_a:.0} / {net_m:.0} | most pieces {most_pieces}, most particles {most_particles} | pictures rebuilt avg {pic_a:.1} / max {pic_m:.0}, most waiting {most_waiting} | pacing: {}",
        rows.len(),
        pacing(rows)
    )
}

/// The pacing part of the `SPEED` line (fix run 4): `frame_pacing`'s summary of the frames, plus the spread of the
/// time between frame starts (what the screen's pace looked like from here).
fn pacing(rows: &[Row]) -> String {
    let frames: Vec<FrameRow> = rows
        .iter()
        .map(|r| FrameRow {
            frame_ms: r.frame_ms,
            game_ms: r.game_ms,
            ticks: r.ticks,
        })
        .collect();
    let wall: Vec<FrameRow> = rows
        .iter()
        .map(|r| FrameRow {
            frame_ms: r.wall_ms,
            ..FrameRow::default()
        })
        .collect();
    match (FrameSummary::of(&frames), FrameSummary::of(&wall)) {
        (Some(f), Some(w)) => format!(
            "{} | frame starts p1 {:.1} / p99 {:.1} ms",
            f.line(),
            w.p1_ms,
            w.p99_ms
        ),
        _ => "no frames".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_counts_fps_the_one_percent_low_and_slow_frames() {
        // 99 frames of 2 ms and one of 20 ms: 100 frames in 0.218 s.
        let mut rows = vec![
            Row {
                frame_ms: 2.0,
                ticks: 1,
                ..Row::default()
            };
            99
        ];
        rows.push(Row {
            frame_ms: 20.0,
            tick_us: 900,
            ticks: 2,
            ..Row::default()
        });
        let line = summary("x", &rows);
        assert!(line.contains("fps avg 459, 1% low 50"), "{line}");
        assert!(line.contains("frames over 16.7 ms: 1"), "{line}");
        assert!(line.contains("tick µs avg 9 / max 900"), "{line}");
        // Fix run 4: the pacing part.
        assert!(
            line.contains("ticks a frame 0: 0%, 1: 99%, 2: 1%, 3+: 0%"),
            "{line}"
        );
        // p99 of 100 frames is still a 2 ms frame (one slow frame is the slowest 1%); `worst` catches it.
        assert!(line.contains("worst 20.0, spread 0.0"), "{line}");
    }
}
