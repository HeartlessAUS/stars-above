//! # The harness's water checks (Spike 1 M2, part A4; plan G-0023)
//!
//! **What it's for.** The script checks that look at Spike 1's water: whether two surfaces have levelled, how much the
//! leveller moved, what keeping the bodies up to date cost, and how fast falling water went (their meanings are on
//! the [`Check`] variants in `lib.rs`). "Since the last `Mark`" numbers are added up tick by tick in [`WaterWatch`],
//! which the runner feeds after every tick and empties at every `Mark`.
//!
//! ```text
//!   lib.rs Runner::tick ──► WaterWatch::observe (the server's WaterStats for that tick)
//!   lib.rs Runner::check ──(one of the water checks)──► check() here ──► (passed?, one line for the log)
//! ```
//!
//! WHY its own file: `lib.rs` is shared with M1's branch; keeping the new checks here keeps that file's change to one
//! match arm, one field and two calls. Every count here is exactly repeatable (the same on every PC), so scripts can
//! gate on it, like `ChunkSteps`.

use crate::Check;
use sa_client::session::Session;
use sa_world::Material;

/// What the water did since the last `Mark` (see the file header).
#[derive(Clone, Debug, Default)]
pub struct WaterWatch {
    /// Pixels the leveller moved.
    pub levelled: u64,
    /// Water chunks rescanned in all, and the most in one tick.
    pub rescans: u64,
    pub rescan_peak: usize,
    /// The longest a changed water chunk waited for its rescan (ticks).
    pub rescan_wait: u64,
    /// The fastest falling water went (px/s).
    pub fall_peak: i64,
    /// Ticks watched, the water's time over them (rescans and levelling separately, µs), its worst tick, and the
    /// slowest full build of the bodies. Times are for the PASS line only: no check decides on microseconds (they
    /// vary by PC).
    pub ticks: u64,
    pub rescan_us_total: u64,
    pub level_us_total: u64,
    pub us_max: u64,
    pub build_us: u64,
    /// Full builds of the bodies inside ticks (`BodyBuilds`).
    pub builds: u64,
    // ---- Run 2: waves and currents ----
    /// The most server springs at once, the highest crest or deepest trough (1/65,536 px), wave kicks in all.
    pub springs_peak: usize,
    pub wave_h_peak_q16: i64,
    pub kicks: u64,
    /// The strongest current (px/s), and the waves' and currents' time in all (µs; the PASS line only).
    pub current_peak: i64,
    pub waves_us_total: u64,
    /// Per client (0 = the host's window): the most springs it had at once (`SeesWaves`), its outbox's wave bytes
    /// at the first and latest tick watched (`WaveBytes`), and ticks its springs differed from the server's
    /// (`WavesMatch`).
    pub seen: Vec<usize>,
    pub wave_bytes: Vec<(u64, u64)>,
    pub mismatched: Vec<u64>,
    // ---- Gravity everywhere S2 ----
    /// The server's springs after each of the last [`LATE_KEEP`] ticks: (tick, [`springs_hash`], the gravity they
    /// stepped at in 1/2,048 g).
    pub history: std::collections::VecDeque<(u64, u64, u16)>,
    /// Per client: ticks its springs could be compared with the server's at the tick they had stepped to, how many
    /// of those differed (`WavesMatchLate`), and on how many it stepped at another gravity (`WaveGravity`).
    pub late_checked: Vec<u64>,
    pub late_mismatched: Vec<u64>,
    pub late_wrong_g: Vec<u64>,
    /// `RippleReach`: the middle x of the first springs since the mark, and the farthest (px) a spring at least 1 px
    /// high or low has been from it since.
    pub ripple_origin: Option<i64>,
    pub ripple_reach: i64,
}

/// One client's waves in one tick (from `net.rs` `Guests::wave_views`).
#[derive(Clone, Copy, Debug, Default)]
pub struct WaveView {
    pub springs: usize,
    pub wave_bytes: u64,
    pub matches: bool,
    /// Gravity everywhere S2 (`WavesMatchLate`, `WaveGravity`): the server tick this window's springs last stepped
    /// to, a short number standing for those springs ([`springs_hash`]), and the gravity it stepped at (1/2,048 g).
    pub stepped_to: u64,
    pub springs_hash: u64,
    pub g: u16,
}

/// Gravity everywhere S2: how many recent ticks of the server's springs `WavesMatchLate` remembers (a guest more
/// than this far behind is skipped, not failed).
const LATE_KEEP: usize = 64;

/// A short number standing for a set of springs (every key, height and speed, in order): equal springs give equal
/// numbers, so `WavesMatchLate` can remember 64 ticks of the server's springs cheaply.
pub fn springs_hash(sp: &sa_server::Springs) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |v: i64| {
        h ^= v as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    for (&(x, y), s) in sp.iter() {
        for v in [x, y, s.h as i64, s.v as i64] {
            eat(v);
        }
    }
    h
}

impl WaterWatch {
    /// Add one tick's numbers.
    pub fn observe(&mut self, s: &Session) {
        let st = s.water_stats();
        self.levelled += st.levelled_px as u64;
        self.rescans += st.rescans as u64;
        self.rescan_peak = self.rescan_peak.max(st.rescans);
        self.rescan_wait = self.rescan_wait.max(st.rescan_wait_max);
        self.fall_peak = self.fall_peak.max(st.fall_speed_px_s);
        let us = st.rescan_us + st.level_us;
        self.ticks += 1;
        self.rescan_us_total += st.rescan_us;
        self.level_us_total += st.level_us;
        self.us_max = self.us_max.max(us);
        self.build_us = self.build_us.max(st.build_us);
        self.builds += st.builds as u64;
        self.springs_peak = self.springs_peak.max(st.springs_peak);
        self.wave_h_peak_q16 = self.wave_h_peak_q16.max(st.wave_height_q16);
        self.kicks += st.wave_kicks as u64;
        self.current_peak = self.current_peak.max(st.current_peak_px_s);
        self.waves_us_total += st.waves_us;
    }

    /// Gravity everywhere S2: one tick's `RippleReach` and `WavesMatchLate` numbers (the host's session `s` and every
    /// window's [`WaveView`]). The server's springs are remembered as a short number per tick; each window is
    /// compared with the server's springs at the tick it had stepped to.
    pub fn observe_late(&mut self, s: &Session, views: &[WaveView]) {
        let Some(server) = s.server_springs() else {
            return;
        };
        // The gravity the server's springs stepped at this tick: the same formula as `water_waves.rs`.
        let t = s.tuning();
        let g = t
            .gravity_planet()
            .waves_g_wire(t.water.waves_follow_gravity);
        self.history
            .push_back((s.tick_count(), springs_hash(server), g));
        while self.history.len() > LATE_KEEP {
            self.history.pop_front();
        }
        if self.late_checked.len() < views.len() {
            self.late_checked.resize(views.len(), 0);
            self.late_mismatched.resize(views.len(), 0);
            self.late_wrong_g.resize(views.len(), 0);
        }
        for (c, v) in views.iter().enumerate() {
            let then = self.history.iter().find(|(t, _, _)| *t == v.stepped_to);
            if let Some(&(_, h, g)) = then.filter(|_| v.stepped_to > 0) {
                self.late_checked[c] += 1;
                self.late_mismatched[c] += u64::from(h != v.springs_hash);
                self.late_wrong_g[c] += u64::from(g != v.g);
            }
        }
        self.ripple(server, s.world.size().width_px());
    }

    /// `RippleReach` (see the check): the first springs since the mark set the origin; every spring at least 1 px
    /// high or low after that counts by its distance from it (the short way round the planet).
    fn ripple(&mut self, server: &sa_server::Springs, width: i64) {
        if server.is_empty() {
            return;
        }
        let origin = *self.ripple_origin.get_or_insert_with(|| {
            let xs = server.iter().map(|(&(x, _), _)| x);
            let (lo, hi) = xs.fold((i64::MAX, i64::MIN), |(a, b), x| (a.min(x), b.max(x)));
            (lo + hi) / 2
        });
        let px = 1 << 16; // one pixel in the springs' units (`sa_sim` `springs.rs` `PX`)
        for (&(x, _), _) in server.iter().filter(|(_, sp)| sp.h.abs() >= px) {
            let d = (x - origin).rem_euclid(width);
            self.ripple_reach = self.ripple_reach.max(d.min(width - d));
        }
    }

    /// Add one tick's look at every client's waves (see [`WaveView`]).
    pub fn observe_clients(&mut self, views: &[WaveView]) {
        let n = views.len();
        if self.seen.len() < n {
            self.seen.resize(n, 0);
            self.mismatched.resize(n, 0);
        }
        for (c, v) in views.iter().enumerate() {
            self.seen[c] = self.seen[c].max(v.springs);
            self.mismatched[c] += u64::from(!v.matches);
            match self.wave_bytes.get_mut(c) {
                Some(b) => b.1 = v.wave_bytes,
                None => self.wave_bytes.push((v.wave_bytes, v.wave_bytes)),
            }
        }
    }

    /// The PASS line's water part (whole run), or "" if Spike 1's water did no work (Spike 0, or nothing changed),
    /// so Spike 0 runs print exactly the line they printed before M2. The averages are per tick; the worst tick
    /// includes the full build of the bodies after a load.
    pub fn text(&self) -> String {
        if self.levelled == 0 && self.rescans == 0 && self.build_us == 0 && self.fall_peak == 0 {
            return String::new();
        }
        let avg = |total: u64| total as f64 / self.ticks.max(1) as f64;
        // Run 2: waves and currents, only when they happened (so run 1's lines stay as they were otherwise).
        let waves = if self.springs_peak > 0 || self.current_peak > 0 {
            format!(
                ", waves: {} springs peak, {:.1} px highest, {} kicks, current peak {} px/s, waves avg {:.0} µs",
                self.springs_peak,
                self.wave_h_peak_q16 as f64 / 65536.0,
                self.kicks,
                self.current_peak,
                avg(self.waves_us_total)
            )
        } else {
            String::new()
        };
        format!(
            ", water: {} px levelled, {} rescans (peak {} a tick, longest wait {} ticks), fall peak {} px/s, \
             rescans avg {:.0} µs, levelling avg {:.0} µs, water max {} µs, bodies built in {} µs{waves}",
            self.levelled,
            self.rescans,
            self.rescan_peak,
            self.rescan_wait,
            self.fall_peak,
            avg(self.rescan_us_total),
            avg(self.level_us_total),
            self.us_max,
            self.build_us
        )
    }
}

/// The highest water surface in a rectangle (x0, y0, x1, y1; ends included): the smallest y holding water, if any.
fn top_water(s: &Session, (x0, y0, x1, y1): (i64, i64, i64, i64)) -> Option<i64> {
    let water = Material::Water as u8;
    (y0..=y1).find(|&y| (x0..=x1).any(|x| s.world.get_cell(x, y) & sa_world::ID_MASK == water))
}

/// `SurfaceDiff`: how much higher rectangle a's highest water is than rectangle b's, px (positive = a is higher).
/// `a` and `b` are already worked out into world rectangles by the runner (they're measured like `CountAround`).
pub fn surface_diff(
    s: &Session,
    a: (i64, i64, i64, i64),
    b: (i64, i64, i64, i64),
    min: i64,
    max: i64,
) -> (bool, String) {
    match (top_water(s, a), top_water(s, b)) {
        (Some(ya), Some(yb)) => {
            let diff = yb - ya;
            (
                (min..=max).contains(&diff),
                format!(
                    "SurfaceDiff {min}..{max}: a's water is {diff} px higher than b's (a at y {ya}, b at y {yb})"
                ),
            )
        }
        (ta, tb) => (
            false,
            format!("SurfaceDiff: no water in a ({ta:?}) or b ({tb:?})"),
        ),
    }
}

/// The other water checks (everything but `SurfaceDiff`, which needs the runner's rectangles). `since` = "since mark
/// '…'" for the log line.
pub fn check(c: &Check, s: &Session, w: &WaterWatch, since: &str) -> (bool, String) {
    let range = |n: u64, min: u64, max: u64| (min..=max).contains(&n);
    match *c {
        Check::Levelled { min, max } => (
            range(w.levelled, min, max),
            format!(
                "Levelled {min}..{max}: the leveller moved {} px {since}",
                w.levelled
            ),
        ),
        Check::BodyRescans { min, max } => (
            range(w.rescans, min, max),
            format!(
                "BodyRescans {min}..{max}: {} water chunks rescanned {since}",
                w.rescans
            ),
        ),
        Check::RescanPeak { max } => (
            w.rescan_peak <= max,
            format!(
                "RescanPeak ≤ {max}: at most {} water chunks rescanned in one tick {since}",
                w.rescan_peak
            ),
        ),
        Check::RescanWait { max } => (
            w.rescan_wait <= max,
            format!(
                "RescanWait ≤ {max}: a changed water chunk waited at most {} ticks {since}",
                w.rescan_wait
            ),
        ),
        Check::Bodies { min, max } => {
            let n = s.water_stats().bodies;
            (
                (min..=max).contains(&n),
                format!("Bodies {min}..{max}: {n} bodies of water now"),
            )
        }
        Check::FallSpeedPeak { min, max } => (
            (min..=max).contains(&w.fall_peak),
            format!(
                "FallSpeedPeak {min}..{max}: falling water went up to {} px/s {since}",
                w.fall_peak
            ),
        ),
        Check::BodyBuilds { min, max } => (
            range(w.builds, min, max),
            format!(
                "BodyBuilds {min}..{max}: the bodies of water were built {} times inside a tick {since}",
                w.builds
            ),
        ),
        _ => wave_check(c, s, w, since),
    }
}

/// Run 2's wave and current checks (see the `Check` variants in `lib.rs`).
fn wave_check(c: &Check, s: &Session, w: &WaterWatch, since: &str) -> (bool, String) {
    let st = s.water_stats();
    let client = |c: u32| c as usize;
    match *c {
        Check::Springs { min, max } => (
            (min..=max).contains(&st.springs),
            format!(
                "Springs {min}..{max}: {} surface springs moving now",
                st.springs
            ),
        ),
        Check::SpringsPeak { min, max } => (
            (min..=max).contains(&w.springs_peak),
            format!(
                "SpringsPeak {min}..{max}: at most {} springs moving at once {since}",
                w.springs_peak
            ),
        ),
        Check::WaveHeightPeak { min, max } => {
            let px = w.wave_h_peak_q16 as f64 / 65536.0;
            (
                px >= min && px <= max,
                format!(
                    "WaveHeightPeak {min}..{max}: the biggest crest or trough was {px:.2} px {since}"
                ),
            )
        }
        Check::CurrentBlocks { min, max } => (
            (min..=max).contains(&st.current_blocks),
            format!(
                "CurrentBlocks {min}..{max}: {} blocks have a current now",
                st.current_blocks
            ),
        ),
        Check::CurrentPeak { min, max } => (
            (min..=max).contains(&w.current_peak),
            format!(
                "CurrentPeak {min}..{max}: the strongest current was {} px/s {since}",
                w.current_peak
            ),
        ),
        Check::SeesWaves { client: c, min } => {
            let n = w.seen.get(client(c)).copied().unwrap_or(0);
            (
                n >= min,
                format!("SeesWaves client {c} ≥ {min}: it had up to {n} springs moving {since}"),
            )
        }
        Check::WaveBytes {
            client: c,
            max_per_s,
        } => {
            let (first, last) = w.wave_bytes.get(client(c)).copied().unwrap_or_default();
            let per_s = (last - first) as f64 / (w.ticks.max(1) as f64 / 60.0);
            (
                per_s <= max_per_s as f64,
                format!(
                    "WaveBytes client {c} ≤ {max_per_s} B/s: {} B of wave kicks, {per_s:.0} B/s on average {since}",
                    last - first
                ),
            )
        }
        Check::WavesMatch { client: c } => {
            let bad = w.mismatched.get(client(c)).copied().unwrap_or(u64::MAX);
            (
                bad == 0,
                format!(
                    "WavesMatch client {c}: its springs differed from the server's on {bad} ticks {since}"
                ),
            )
        }
        // Gravity everywhere S2.
        Check::RippleReach { min_px, max_px } => (
            (min_px..=max_px).contains(&w.ripple_reach),
            format!(
                "RippleReach {min_px}..{max_px}: a ripple 1 px or more got {} px from where it started {since}",
                w.ripple_reach
            ),
        ),
        Check::WavesMatchLate { client: c } => {
            let n = w.late_checked.get(client(c)).copied().unwrap_or(0);
            let bad = w.late_mismatched.get(client(c)).copied().unwrap_or(0);
            (
                n > 0 && bad == 0,
                format!(
                    "WavesMatchLate client {c}: compared with the server's at the tick it had stepped to on {n} \
                     ticks, {bad} differed {since}"
                ),
            )
        }
        Check::WaveGravity { client: c } => {
            let n = w.late_checked.get(client(c)).copied().unwrap_or(0);
            let bad = w.late_wrong_g.get(client(c)).copied().unwrap_or(0);
            (
                n > 0 && bad == 0,
                format!(
                    "WaveGravity client {c}: on {n} ticks it stepped its springs, {bad} at another gravity than the \
                     server's {since}"
                ),
            )
        }
        _ => (false, format!("not a water check: {c:?}")),
    }
}

#[cfg(test)]
mod tests {
    //! One test per check on a hand-made state (plan A4): a session on the u-bend scenario for the checks that read
    //! the world, and a hand-filled `WaterWatch` for the "since mark" counts.
    use super::*;
    use std::path::PathBuf;

    /// A session on the u-bend scenario (no ticks run, so nothing has moved yet).
    fn u_bend() -> Session {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        Session::start(root.join("scenarios"), "u-bend").0
    }

    /// A watch as if the water had done some work since the mark.
    fn busy() -> WaterWatch {
        WaterWatch {
            levelled: 40,
            rescans: 12,
            rescan_peak: 5,
            rescan_wait: 3,
            fall_peak: 480,
            ..WaterWatch::default()
        }
    }

    /// The u-bend's left arm stands 24 px higher than its right; the gap closes when the right arm gets water higher
    /// up; an empty rectangle fails with a clear line.
    #[test]
    fn surface_diff_measures_the_gap_between_two_arms() {
        let mut s = u_bend();
        let (sx, sy) = s.origin_px();
        let left = (sx - 48, sy, sx - 33, sy + 110);
        let right = (sx + 32, sy, sx + 47, sy + 110);
        assert!(surface_diff(&s, left, right, 24, 24).0);
        assert!(!surface_diff(&s, left, right, -2, 2).0);
        // Put water in the right arm 24 px higher up (just over where the plug starts): now level.
        s.world.set_cell(sx + 40, sy + 8, Material::Water as u8);
        assert!(surface_diff(&s, left, right, 0, 0).0);
        let dry = (sx - 20, sy - 30, sx - 10, sy - 20);
        let (ok, line) = surface_diff(&s, dry, right, -99, 99);
        assert!(!ok && line.contains("no water"), "{line}");
    }

    /// Every "since mark" check reads its own count, inside and outside its range.
    #[test]
    fn each_count_check_reads_its_own_number() {
        let s = u_bend();
        let w = busy();
        let cases = [
            (
                Check::Levelled { min: 40, max: 40 },
                Check::Levelled { min: 0, max: 39 },
            ),
            (
                Check::BodyRescans { min: 12, max: 12 },
                Check::BodyRescans { min: 0, max: 0 },
            ),
            (Check::RescanPeak { max: 5 }, Check::RescanPeak { max: 4 }),
            (Check::RescanWait { max: 3 }, Check::RescanWait { max: 2 }),
            (
                Check::FallSpeedPeak { min: 450, max: 600 },
                Check::FallSpeedPeak { min: 481, max: 600 },
            ),
        ];
        for (pass, fail) in cases {
            assert!(check(&pass, &s, &w, "since mark 't'").0, "{pass:?}");
            assert!(!check(&fail, &s, &w, "since mark 't'").0, "{fail:?}");
        }
        // A quiet watch (just after a Mark) passes the "nothing happened" gates.
        let quiet = WaterWatch::default();
        assert!(check(&Check::Levelled { min: 0, max: 0 }, &s, &quiet, "").0);
        assert!(check(&Check::BodyRescans { min: 0, max: 0 }, &s, &quiet, "").0);
    }

    /// `Bodies` reads the server's count now (0 before the first tick: nothing has been built yet), and a check
    /// that isn't a water check is refused rather than passed.
    #[test]
    fn bodies_reads_now_and_other_checks_are_refused() {
        let s = u_bend();
        let n = s.water_stats().bodies;
        assert!(
            check(
                &Check::Bodies { min: n, max: n },
                &s,
                &WaterWatch::default(),
                ""
            )
            .0
        );
        assert!(
            !check(
                &Check::Bodies {
                    min: n + 1,
                    max: n + 9
                },
                &s,
                &WaterWatch::default(),
                ""
            )
            .0
        );
        assert!(!check(&Check::WaterTotal, &s, &WaterWatch::default(), "").0);
    }

    /// `observe` adds levelled pixels and rescans up, and keeps the peaks.
    #[test]
    fn observe_adds_up_and_keeps_peaks() {
        let mut s = u_bend();
        let mut w = WaterWatch::default();
        for _ in 0..3 {
            s.step(sa_net::PlayerInput::default());
            w.observe(&s);
        }
        let st = s.water_stats();
        assert!(w.rescans >= st.rescans as u64);
        assert!(w.rescan_peak >= st.rescans);
        assert_eq!(w.levelled, 0, "nothing levels before the plug is dug");
    }

    /// Run 1's open issue 1: a fresh world builds its bodies of water when it starts, not inside its first tick (the
    /// whole build was a 4–23 ms hitch there). Failed before `install_server` called `Server::prepare_water`.
    #[test]
    fn a_fresh_world_builds_its_bodies_before_the_first_tick() {
        let mut s = u_bend();
        let mut w = WaterWatch::default();
        for _ in 0..3 {
            s.step(sa_net::PlayerInput::default());
            w.observe(&s);
        }
        assert_eq!(w.builds, 0, "no full build inside a tick");
        assert!(s.water_stats().bodies > 0, "the bodies exist");
    }
}
