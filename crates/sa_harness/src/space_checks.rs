//! # The harness's space checks (Spike 1 M1, plan G-0022)
//!
//! **What it's for.** The script checks that look at orbits: `ShipHeight`, `Laps`, `LapTime`, `OrbitDrift`,
//! `LostAbove` and `SeamFallbacks`; run 2 adds `Heat`, `HeatPeak`, `Exported` (driftmail), `ExitRefused`,
//! `TopSpeedTicks`, `ShipSpeed` and `OrbitLowest`; run 3 adds `SeesHeat` (the hottest the flown ship looked to one
//! client: a guest's heat comes from the server's `ShipHeat` news); run 4 adds `ShipFallSpeed` (the up-and-down part
//! of the speed alone, so a script can brake for a gentle landing) (their meanings are on the [`Check`] variants in
//! `lib.rs`; `OutboxFiles` and run 3's `BytesAverage` are in `lib.rs`, as they read the script's own folder and the
//! runner's byte counts). They look at the flown
//! ship (the one someone rides, else the scenario's first ship: `Server::flown_ship`), and its laps as the server
//! counts them (`sa_server` `space/flight.rs`). "Since the last `Mark`" compares with [`SpaceMark`], taken at the mark.
//!
//! ```text
//!   lib.rs Runner::check ──(one of the space checks)──► check() here ──► (passed?, one line for the log)
//!   lib.rs mark_now ──► mark() here: the laps finished so far
//! ```
//!
//! P5 (an orbit holds) is `OrbitDrift(max_pct: 1.0)`, `Laps(min: 10)` and `LapTime(min: 23.4, max: 25.8)` after a
//! `SetOrbit`. Put the `Mark` AFTER the `SetOrbit` (it starts the lap count again); if the count started again after
//! the mark anyway, every lap of the new count is "since the mark".
//!
//! WHY its own file: `lib.rs` is shared with other tracks (M2 water); keeping the new checks here keeps that file's
//! change to one block of variants, one match arm and one `Mark` field.

use crate::net::{Guests, heat_seen};
use crate::{Check, Mark};
use sa_client::session::Session;
use sa_server::space::{Lap, SpaceStats};

/// The laps (and, run 2, the space counters) at a `Mark`, and the hottest the flown ship has been since (see the
/// file header); run 3: also the hottest it has looked to each client (`SeesHeat`).
#[derive(Clone, Debug, Default)]
pub(crate) struct SpaceMark {
    laps: Vec<Lap>,
    stats: SpaceStats,
    heat_peak: f64,
    seen_peak: Vec<f64>,
}

/// What a `Mark` remembers for the space checks.
pub(crate) fn mark(s: &Session) -> SpaceMark {
    SpaceMark {
        laps: s.server_laps(),
        stats: s.space_stats(),
        heat_peak: flown_heat(s),
        seen_peak: Vec::new(),
    }
}

/// Every tick after a `Mark` (run 2): keep the hottest the flown ship has been, for `HeatPeak`.
pub(crate) fn observe(mark: &mut SpaceMark, s: &Session) {
    mark.heat_peak = mark.heat_peak.max(flown_heat(s));
}

/// Every tick after a `Mark` (run 3): the hottest the flown ship has looked to each client, for `SeesHeat`.
pub(crate) fn observe_clients(mark: &mut SpaceMark, s: &Session, guests: &Guests) {
    let Some(ship) = s.flown_ship() else {
        return;
    };
    let clients = guests.count() + 1;
    mark.seen_peak.resize(clients, 0.0);
    for (c, peak) in mark.seen_peak.iter_mut().enumerate() {
        *peak = peak.max(heat_seen(guests, s, c as u32, ship));
    }
}

/// The flown ship's heat now (0 with no ship), 0–1.
fn flown_heat(s: &Session) -> f64 {
    s.flown_ship().map_or(0.0, |id| s.ship_heat(id))
}

/// The laps finished since the mark: the ones after the mark's, or (if the count started again since) all of them.
fn laps_since(s: &Session, mark: &SpaceMark) -> Vec<Lap> {
    let now = s.server_laps();
    let n = mark.laps.len();
    if now.len() >= n && now[..n] == mark.laps[..] {
        now[n..].to_vec()
    } else {
        now
    }
}

/// A count in a range, as a check result.
fn counted<T: PartialOrd + std::fmt::Display>(
    min: T,
    max: T,
    n: T,
    what: &str,
    since: &str,
) -> (bool, String) {
    let ok = min <= n && n <= max;
    (ok, format!("{what} {min}..{max}: {n} {since}"))
}

/// The worst change (%) of any lap's lowest or highest point from the first lap's.
fn worst_drift(laps: &[Lap]) -> f64 {
    let Some(first) = laps.first() else {
        return 0.0;
    };
    let pct = |v: f64, v0: f64| 100.0 * (v - v0).abs() / v0.abs().max(1.0);
    (laps.iter())
        .map(|l| pct(l.low, first.low).max(pct(l.high, first.high)))
        .fold(0.0, f64::max)
}

/// Evaluate one space check. `since` is the "since mark '…'" phrase.
pub(crate) fn check(c: &Check, s: &Session, mark: &Mark, since: &str) -> (bool, String) {
    let laps = laps_since(s, &mark.space);
    match c {
        Check::ShipHeight { min, max } => {
            let Some(p) = s.flown_ship().and_then(|id| s.server_pieces().get(&id)) else {
                return (false, "ShipHeight: there's no ship".into());
            };
            let h = s.ring().height(p.pose.y);
            (
                (*min..=*max).contains(&h),
                format!("ShipHeight {min}..{max}: {h:.1} px above the average ground"),
            )
        }
        Check::Laps { min, max } => counted(*min, *max, laps.len(), "Laps", since),
        Check::LapTime { min, max } => {
            if laps.is_empty() {
                return (
                    false,
                    format!("LapTime {min}..{max}: no lap finished {since}"),
                );
            }
            let avg = laps.iter().map(|l| l.seconds).sum::<f64>() / laps.len() as f64;
            let what = format!(
                "LapTime {min}..{max}: {avg:.3} s on average over {} laps {since}",
                laps.len()
            );
            ((*min..=*max).contains(&avg), what)
        }
        Check::OrbitDrift { max_pct } => {
            if laps.is_empty() {
                return (
                    false,
                    format!("OrbitDrift ≤ {max_pct}%: no lap finished {since}"),
                );
            }
            let worst = worst_drift(&laps);
            let (lo, hi) = (laps[0].low, laps[0].high);
            let what = format!(
                "OrbitDrift ≤ {max_pct}%: worst {worst:.4}% over {} laps (lap 1: lowest {lo:.1}, highest {hi:.1}) {since}",
                laps.len()
            );
            (worst <= *max_pct, what)
        }
        Check::LostAbove { min, max } => {
            let n = s.crumble_stats().lost_above - mark.crumble.lost_above;
            counted(
                *min,
                *max,
                n,
                "LostAbove: pieces frozen at the lost-above line",
                since,
            )
        }
        Check::SeamFallbacks { min, max } => {
            let n = s.crumble_stats().physics.seam_fallbacks - mark.crumble.physics.seam_fallbacks;
            counted(
                *min,
                *max,
                n,
                "SeamFallbacks: ghost-terrain fallbacks",
                since,
            )
        }
        _ => run2_check(c, s, &mark.space, since),
    }
}

/// Run 2's space checks (slice C and driftmail): heat, driftmail sent, exits refused, ticks at top speed.
fn run2_check(c: &Check, s: &Session, mark: &SpaceMark, since: &str) -> (bool, String) {
    let (now, then) = (s.space_stats(), mark.stats);
    match c {
        Check::Heat { min, max } => {
            let h = flown_heat(s);
            let ok = (*min..=*max).contains(&h);
            (
                ok,
                format!("Heat {min}..{max}: the flown ship's heat {h:.4}"),
            )
        }
        Check::HeatPeak { min, max } => {
            let h = mark.heat_peak;
            let ok = (*min..=*max).contains(&h);
            (ok, format!("HeatPeak {min}..{max}: hottest {h:.4} {since}"))
        }
        Check::Exported { min, max } => counted(
            *min,
            *max,
            now.exported - then.exported,
            "Exported: pieces sent off as driftmail",
            since,
        ),
        Check::ExitRefused { min, max } => counted(
            *min,
            *max,
            now.exit_refused - then.exit_refused,
            "ExitRefused: tries to get out above the edge of space",
            since,
        ),
        Check::TopSpeedTicks { min, max } => counted(
            *min,
            *max,
            now.top_speed_ticks - then.top_speed_ticks,
            "TopSpeedTicks: ticks the flown ship spent at the pieces' top speed",
            since,
        ),
        Check::ShipSpeed { min, max } => {
            let Some((_, v)) = flown_motion(s) else {
                return (false, "ShipSpeed: there's no ship".into());
            };
            let speed = v.0.hypot(v.1);
            let ok = (*min..=*max).contains(&speed);
            (ok, format!("ShipSpeed {min}..{max}: {speed:.1} px/s"))
        }
        Check::OrbitLowest { min, max } => {
            let Some((y, v)) = flown_motion(s) else {
                return (false, "OrbitLowest: there's no ship".into());
            };
            let ring = s.ring();
            let h = ring.height(y);
            let low = ring.apsides(h, -v.1, ring.l_of(h, v.0)).map(|a| a.0);
            let ok = low.is_none_or(|l| (*min..=*max).contains(&l));
            let what = low.map_or("it escapes".into(), |l| format!("{l:.1} px"));
            (
                ok,
                format!("OrbitLowest {min}..{max}: the path's lowest point {what}"),
            )
        }
        Check::SeesHeat { client, min, max } => {
            let h = mark.seen_peak.get(*client as usize).copied().unwrap_or(0.0);
            let ok = (*min..=*max).contains(&h);
            (
                ok,
                format!("SeesHeat(client {client}) {min}..{max}: hottest it saw {h:.4} {since}"),
            )
        }
        // Run 4: only the up-and-down part of the speed (world y points down, so + is falling), so a script can brake
        // until the ship falls slowly whatever its sideways speed (run 3 found `ShipSpeed` can't tell the two apart).
        Check::ShipFallSpeed { min, max } => {
            let Some((_, v)) = flown_motion(s) else {
                return (false, "ShipFallSpeed: there's no ship".into());
            };
            let ok = (*min..=*max).contains(&v.1);
            (
                ok,
                format!(
                    "ShipFallSpeed {min}..{max}: falling at {:.1} px/s (rising −)",
                    v.1
                ),
            )
        }
        _ => (false, format!("{c:?} isn't a space check")),
    }
}

/// The flown ship's middle (world y) and velocity (px/s, y down), if there is one.
fn flown_motion(s: &Session) -> Option<(f64, (f64, f64))> {
    let p = s
        .flown_ship()
        .and_then(|id| s.server_pieces().get(&id).cloned())?;
    let (vx, vy, _spin) = p.velocity();
    Some((p.pose.y, (vx, vy)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Runner, parse, start_session};
    use std::path::PathBuf;

    /// Run 4: play `steps` on `scenario` headless and return the runner (its log and failures).
    fn run(scenario: &str, steps: &str) -> Runner {
        let scenarios = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let script = parse(&format!(r#"(scenario: "{scenario}", steps: [{steps}])"#)).unwrap();
        let mut s = start_session(&script, &scenarios).unwrap();
        let mut r = Runner::new(script);
        r.run_to_end(&mut s);
        r
    }

    /// Run 4: `ShipFallSpeed` is the up-and-down part of the flown ship's speed only (down +, rising −), whatever it
    /// does sideways. WHY it matters: run 3 found a "thrust until slow" landing can't use `ShipSpeed`, which mixes in
    /// the sideways speed. The ship is put 1,400 px up moving right at 400 px/s and rising at 300 px/s: on the next
    /// tick it reads about −300 (while `ShipSpeed` reads about 500), a "falling" range fails, and 1.5 s later,
    /// past the top of its climb, it is falling.
    #[test]
    fn ship_fall_speed_is_the_up_and_down_part_of_the_speed_only() {
        let r = run(
            "orbit-lab",
            "Wait(30), Debug(Space(PlaceShip(1400.0, 400.0, -300.0))), Wait(1),
             Check(ShipFallSpeed(min: -320, max: -270)),
             Check(ShipSpeed(min: 450, max: 520)),
             Check(ShipFallSpeed(min: 0, max: 9999)),
             Wait(90),
             Check(ShipFallSpeed(min: 50, max: 2000))",
        );
        assert_eq!(r.failures.len(), 1, "{:?}", r.log);
        assert!(
            r.failures[0].starts_with("ShipFallSpeed 0..9999: falling at -"),
            "{:?}",
            r.failures
        );
    }

    /// The drift is the worst change of any lap's lowest or highest point from lap 1's, in %.
    #[test]
    fn drift_is_the_worst_change_from_the_first_lap() {
        let lap = |low, high| Lap {
            seconds: 24.6,
            low,
            high,
        };
        assert_eq!(worst_drift(&[]), 0.0);
        let d = worst_drift(&[
            lap(2000.0, 3756.0),
            lap(1990.0, 3756.0),
            lap(2000.0, 3793.56),
        ]);
        assert!((d - 1.0).abs() < 1e-9, "{d}");
    }
}
