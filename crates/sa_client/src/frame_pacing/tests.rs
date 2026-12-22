//! Tests for the frame-pacing maths (fix run 4, E-0014): drawing and timing only, no window needed.

use super::*;

/// The pattern behind Hearty's report: a 144 Hz screen where a frame with a busy tick takes 13 ms and the driver
/// lets the next one through in 1 ms (the two still average one picture every ~6.9 ms).
fn uneven(frames: usize) -> Vec<f64> {
    (0..frames)
        .map(|i| match i % 3 {
            0 => 13.0,
            1 => 1.0,
            _ => 6.8,
        })
        .collect()
}

#[test]
fn tick_frames_leave_the_picture_work_to_the_frames_between_ticks() {
    // 144 Hz: 58% of frames run no tick, so a tick frame rebuilds the minimum and the others the full budget.
    assert_eq!(picture_budget(32, true, 0.58, true), MIN_PICTURES);
    assert_eq!(picture_budget(32, false, 0.58, true), 32);
    // 60 Hz: every frame ticks; the work stays where it is, or the pictures would fall behind.
    assert_eq!(picture_budget(32, true, 0.0, true), 32);
    // Switched off: today's rule. A budget below the floor is raised to it.
    assert_eq!(picture_budget(32, true, 0.58, false), 32);
    assert_eq!(picture_budget(1, false, 0.58, true), MIN_PICTURES);
}

#[test]
fn honest_fps_counts_frames_where_the_old_average_of_one_over_time_skyrocketed() {
    let ms = uneven(300);
    let rows: Vec<FrameRow> = ms
        .iter()
        .map(|&m| FrameRow {
            frame_ms: m,
            game_ms: m,
            ticks: 0,
            ..FrameRow::default()
        })
        .collect();
    let s = FrameSummary::of(&rows).expect("frames");
    // 300 frames in 300 × 6.93 ms: 144 fps, as the screen showed them.
    assert!((s.fps - 144.2).abs() < 0.5, "{}", s.fps);
    // The old F3 number: the average of 1000 / frame ms. One frame in three at 1 ms puts it near 400 fps, Hearty's
    // "fps skyrockets past 144" (the report's F3 said 379 fps).
    let old: f64 = ms.iter().map(|m| 1000.0 / m).sum::<f64>() / ms.len() as f64;
    assert!(old > 380.0, "{old}");
    assert!((s.spread_ms - 12.0).abs() < 1e-9, "{}", s.spread_ms);
    assert_eq!(s.worst_ms, 13.0);
}

#[test]
fn the_even_clock_takes_the_jitter_out_and_keeps_the_total_time() {
    let ms = uneven(600);
    let mut clock = GameClock::default();
    let steps: Vec<f64> = ms
        .iter()
        .map(|m| clock.step(m / 1000.0, 8) * 1000.0)
        .collect();
    // After the first 8 frames fill the average, every step is within 1.5 ms of the true 6.93 ms (raw: 1 to 13 ms).
    for (i, s) in steps.iter().enumerate().skip(8) {
        assert!((s - 6.933).abs() < 1.5, "frame {i}: {s}");
    }
    // The clock's total differs from the real total by less than one window's worth of frames (no drift).
    let real: f64 = ms.iter().sum();
    let game: f64 = steps.iter().sum();
    assert!((real - game).abs() < 8.0 * 13.0, "real {real} game {game}");
}

#[test]
fn the_even_clock_off_is_each_frames_own_time() {
    let mut clock = GameClock::default();
    assert_eq!(clock.step(0.013, 0), 0.013);
    assert_eq!(clock.step(0.001, 1), 0.001);
    // A huge stall is capped like the session's own catch-up limit.
    assert_eq!(clock.step(3.0, 0), MAX_FRAME_S);
}

#[test]
fn ticks_a_frame_on_a_144_hz_screen_are_even_with_the_clock_and_bunch_up_without_it() {
    // The session's accumulator (`Session::update`): ticks of 1/60 s out of the clock's steps.
    let ticks = |smooth: usize| -> [usize; 4] {
        let mut clock = GameClock::default();
        let mut left = 0.0;
        let mut hist = [0; 4];
        // The uneven pattern plus a 30 ms hitch every 50th frame (a frame that missed two refreshes).
        for (i, m) in uneven(1440).into_iter().enumerate() {
            let m = if i % 50 == 49 { 30.0 } else { m };
            left += clock.step(m / 1000.0, smooth);
            let mut n = 0;
            while left >= 1.0 / 60.0 {
                left -= 1.0 / 60.0;
                n += 1;
            }
            hist[n.min(3)] += 1;
        }
        hist
    };
    let raw = ticks(0);
    let even = ticks(8);
    // Both run the same number of ticks overall (to within the last window's few), so the world runs at the same speed.
    let total = |h: [usize; 4]| h[1] + 2 * h[2] + 3 * h[3];
    assert!(total(raw).abs_diff(total(even)) <= 3, "{raw:?} {even:?}");
    // Even: never two ticks in one frame. Raw: the hitches make the next frame run two ticks at once (a visible jump).
    assert_eq!(even[2] + even[3], 0, "{even:?}");
    assert!(raw[2] > 0, "{raw:?}");
}

#[test]
fn the_summary_keeps_only_the_last_seconds() {
    let mut stats = FrameStats::new(100);
    for _ in 0..50 {
        stats.push(FrameRow {
            frame_ms: 100.0,
            game_ms: 100.0,
            ticks: 6,
            ..FrameRow::default()
        });
    }
    for _ in 0..50 {
        stats.push(FrameRow {
            frame_ms: 10.0,
            game_ms: 10.0,
            ticks: 1,
            ..FrameRow::default()
        });
    }
    let s = stats.summary(0.25).expect("frames");
    assert_eq!(s.frames, 25); // 25 × 10 ms = 0.25 s
    assert_eq!(s.ticks, [0, 25, 0, 0]);
    let all = stats.summary(100.0).expect("frames");
    assert_eq!(all.frames, 100); // `keep` is 100
    assert_eq!(all.ticks[3], 50);
    assert!(
        all.line().contains("ticks a frame 0: 0%, 1: 50%"),
        "{}",
        all.line()
    );
    assert!(FrameStats::new(5).summary(1.0).is_none());
}

#[test]
fn the_frame_cap_keeps_a_steady_schedule() {
    let mut cap = FrameCap::default();
    assert_eq!(cap.wait_s(0.0, 0), 0.0); // no cap: never waits
    // 100 fps: frames whose work takes 2 ms wait 8 ms each, so they start every 10 ms.
    let mut now = 0.0;
    let mut starts = vec![];
    for _ in 0..5 {
        now += cap.wait_s(now, 100);
        starts.push(now);
        now += 0.002;
    }
    for w in starts.windows(2) {
        assert!((w[1] - w[0] - 0.010).abs() < 1e-9, "{starts:?}");
    }
    // A frame that runs 50 ms over doesn't make the next ones rush: a fresh schedule starts.
    now += 0.050;
    assert_eq!(cap.wait_s(now, 100), 0.0);
    let start = now;
    now += 0.002;
    assert!((cap.wait_s(now, 100) - 0.008).abs() < 1e-9);
    assert!(start > 0.0);
}

#[test]
fn uneven_frames_are_noted_at_most_every_ten_seconds() {
    let mut stats = FrameStats::default();
    let mut watch = UnevenWatch::default();
    let mut notes = vec![];
    // 20 s of the uneven pattern (spread 12 ms) against a limit of 8 ms.
    for (i, m) in uneven(20 * 144).into_iter().enumerate() {
        stats.push(FrameRow {
            frame_ms: m,
            game_ms: m,
            ticks: 0,
            ..FrameRow::default()
        });
        if let Some(text) = watch.frame(m / 1000.0, &stats, 8.0) {
            notes.push((i, text));
        }
    }
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(notes[0].1.starts_with("uneven frames"), "{}", notes[0].1);
    // Even frames are never noted, and 0 switches it off.
    let mut calm = FrameStats::default();
    let mut w2 = UnevenWatch::default();
    let mut w3 = UnevenWatch::default();
    for _ in 0..2000 {
        calm.push(FrameRow {
            frame_ms: 6.94,
            game_ms: 6.94,
            ticks: 0,
            ..FrameRow::default()
        });
        assert!(w2.frame(0.00694, &calm, 8.0).is_none());
        assert!(w3.frame(0.00694, &stats, 0.0).is_none());
    }
}

/// Run `seconds` of frames through the window's whole chain (frame starts → record → once-a-second watch → the
/// uneven-frames detector #9 at 8 ms / 10 s) and return how many auto-report events it made. `start_gap_ms(i)` =
/// the time between frame i's start and the previous one's; `work_ms(i)` = frame i's own work. Fix run 7, E-0038.
fn detector_events(
    seconds: usize,
    start_gap_ms: impl Fn(usize) -> f64,
    work_ms: impl Fn(usize) -> f64,
) -> usize {
    let mut starts = FrameStarts::default();
    let mut stats = FrameStats::default();
    let mut watch = UnevenWatch::default();
    let mut d = crate::detectors::Detectors::default();
    let mut now = 0.0;
    let mut events = 0;
    let mut i = 0;
    while now < seconds as f64 {
        now += start_gap_ms(i) / 1000.0;
        let wall = starts.start(now, 0.00694);
        stats.push(FrameRow {
            frame_ms: wall * 1000.0,
            work_ms: work_ms(i),
            game_ms: 6.94,
            ticks: (i % 5 < 2) as u32,
        });
        watch.frame(wall, &stats, 8.0);
        if let Some(s) = watch.take_second()
            && d.frame_second(i as u64, s.spread_ms, 8.0, 10, &s.line())
                .is_some()
        {
            events += 1;
        }
        i += 1;
    }
    events
}

/// E-0038: Hearty's 144 Hz screen with frames STARTING every 6.94 ms while their work alternates 1 ms / 13 ms (the
/// macroquad frame time that used to feed the detector) is smooth: no auto-report in 30 s. Real stutter (frames that
/// really start 1 ms then 13 ms apart) still reports, so the detector still does its job.
#[test]
fn even_frame_starts_with_alternating_work_make_no_stutter_report() {
    let alternating = |i: usize| if i.is_multiple_of(2) { 1.0 } else { 13.0 };
    assert_eq!(detector_events(30, |_| 6.94, alternating), 0);
    assert_eq!(detector_events(30, alternating, |_| 1.0), 1);
    // The work is still on the line, so a slow window shows up in reports as work, not as stutter.
    let rows: Vec<FrameRow> = (0..144)
        .map(|i| FrameRow {
            frame_ms: 6.94,
            work_ms: alternating(i),
            ..FrameRow::default()
        })
        .collect();
    let line = FrameSummary::of(&rows).expect("frames").line();
    assert!(line.contains("spread 0.0"), "{line}");
    assert!(line.contains("work ms p50 13.0 / p99 13.0"), "{line}");
}

#[test]
fn frame_starts_measure_the_gap_and_cap_a_stall() {
    let mut s = FrameStarts::default();
    assert_eq!(s.start(10.0, 0.007), 0.007); // the first frame: the fallback
    assert!((s.start(10.010, 0.5) - 0.010).abs() < 1e-9);
    assert_eq!(s.started_at(), Some(10.010));
    assert_eq!(s.start(20.0, 0.0), MAX_FRAME_S); // a 10 s window drag counts as one capped frame
}
