//! Tests for the ring maths (Spike 1 M1, part A1). The first seven moved here from experiment
//! `spikes/001-orbit-feel` with their names kept; the flight helpers they need (fly an orbit lap by lap, fly a launch,
//! search launch plans) are below them. The experiment's README has the tables these reproduce.

use super::*;

/// The M5 ship's thruster: 1.3 × its weight at 1 g (`ship/tuning.rs`).
const SHIP_THRUST_G: f64 = 1.3;
/// Rapier pieces' top speed with the default 4 substeps: 4 × half a block (4 px) per tick × 60 = 960 px/s
/// (`physics.rs` `limit_speed`).
const PIECE_TOP_SPEED: f64 = 4.0 * 4.0 * 60.0;
/// The plan's default edge of space (px above the average ground).
const ATMOSPHERE_TOP: f64 = 1600.0;

/// What an orbit run measured, lap by lap.
#[derive(Clone, Debug, Default)]
struct OrbitRun {
    /// Seconds each lap took (x passing another world width).
    lap_times: Vec<f64>,
    /// Lowest and highest height on each lap.
    peris: Vec<f64>,
    apos: Vec<f64>,
}

impl OrbitRun {
    /// Average lap time.
    fn mean_lap(&self) -> f64 {
        self.lap_times.iter().sum::<f64>() / self.lap_times.len().max(1) as f64
    }
    /// The biggest change of the lowest point from lap 1, as a fraction of lap 1's height above the ground.
    fn peri_drift(&self) -> f64 {
        drift(&self.peris)
    }
    /// The same for the highest point.
    fn apo_drift(&self) -> f64 {
        drift(&self.apos)
    }
}

fn drift(v: &[f64]) -> f64 {
    let Some(&first) = v.first() else { return 0.0 };
    v.iter()
        .map(|x| (x - first).abs() / first.abs().max(1.0))
        .fold(0.0, f64::max)
}

/// Fly a coasting orbit that starts at height `h` moving over the ground at `vx`, for `laps` laps (or `max_s`
/// seconds), and measure every lap.
fn fly_orbit(p: &Ring, h: f64, vx: f64, m: Method, laps: usize, max_s: f64) -> OrbitRun {
    let w = p.width();
    let mut b = Body::at(p, h, vx);
    let mut run = OrbitRun::default();
    let (mut lo, mut hi) = (h, h);
    let (mut lap_start, mut t) = (0.0, 0.0);
    while run.lap_times.len() < laps && t < max_s {
        let x0 = b.x;
        tick(p, &mut b, m, (0.0, 0.0), true);
        t += DT;
        lo = lo.min(b.h);
        hi = hi.max(b.h);
        let lap = (run.lap_times.len() + 1) as f64 * w;
        if x0 < lap && b.x >= lap {
            // When exactly it crossed, between the two ticks.
            let when = t - DT + DT * (lap - x0) / (b.x - x0);
            run.lap_times.push(when - lap_start);
            lap_start = when;
            run.peris.push(lo);
            run.apos.push(hi);
            (lo, hi) = (b.h, b.h);
        }
    }
    run
}

/// Angular momentum change (as a fraction) after `seconds` of coasting (the R-0010 drift check).
fn drift_after(p: &Ring, h: f64, vx: f64, m: Method, seconds: f64) -> f64 {
    let mut b = Body::at(p, h, vx);
    let l0 = b.l;
    for _ in 0..(seconds / DT).round() as u64 {
        tick(p, &mut b, m, (0.0, 0.0), true);
    }
    (b.l - l0) / l0
}

/// A simple launch plan: thrust straight up to height `h1`, then tilt over at `tilt_rate` degrees a second up to
/// `tilt_max` degrees from vertical; cut the engine once the highest point is `margin` px above the target; coast to
/// the top; then burn sideways until the lowest point clears the target.
#[derive(Clone, Copy, Debug)]
struct LaunchPlan {
    h1: f64,
    tilt_rate: f64,
    tilt_max: f64,
    margin: f64,
}

/// What a launch did.
#[derive(Clone, Copy, Debug, Default)]
struct LaunchResult {
    ok: bool,
    /// Seconds from lift-off until the orbit's lowest point clears the target with the engine off.
    t_orbit: f64,
    /// The final orbit's lowest point.
    peri: f64,
}

/// The launch's phases.
#[derive(PartialEq)]
enum Phase {
    Climb,
    Coast,
    Circularise,
}

/// Fly the M5 ship (a point with 1.3 g of thrust) from the average ground into an orbit whose lowest point clears
/// `target` px, following `plan`, with Rapier's top speed `top` (px/s). No air.
fn launch(p: &Ring, target: f64, plan: LaunchPlan, top: f64) -> LaunchResult {
    let a = SHIP_THRUST_G * p.g0;
    let mut b = Body::at(p, 0.0, 0.0);
    let mut r = LaunchResult::default();
    let mut tilt: f64 = 0.0; // degrees from vertical, towards +x
    let mut phase = Phase::Climb;
    let mut t = 0.0;
    while t < 300.0 {
        let firing = phase != Phase::Coast;
        if phase == Phase::Climb && b.h >= plan.h1 {
            tilt = (tilt + plan.tilt_rate * DT).min(plan.tilt_max);
        }
        if phase == Phase::Circularise {
            tilt = 90.0;
        }
        let th = tilt.to_radians();
        let push = if firing {
            (a * th.cos(), a * th.sin())
        } else {
            (0.0, 0.0)
        };
        tick(p, &mut b, Method::StoredL, push, true);
        t += DT;
        // On the pad: the ground holds you up.
        if b.h < 0.0 {
            if t > 1.0 {
                return r; // fell back to the ground: failed
            }
            b.h = 0.0;
            b.vh = b.vh.max(0.0);
        }
        // Rapier's top speed (strip pixels).
        let speed = b.vx.hypot(b.vh);
        if speed > top {
            let k = top / speed;
            b.vx *= k;
            b.vh *= k;
            b.l = p.l_of(b.h, b.vx);
        }
        let Some((peri, apo)) = p.apsides(b.h, b.vh, b.l) else {
            return r; // escaping: this plan overshoots
        };
        match phase {
            Phase::Climb if apo >= target + plan.margin => phase = Phase::Coast,
            Phase::Coast if b.vh <= 0.0 => phase = Phase::Circularise,
            Phase::Circularise if peri >= target => {
                (r.ok, r.t_orbit, r.peri) = (true, t, peri);
                return r;
            }
            _ => {}
        }
    }
    r
}

/// The fastest launch to an orbit clearing `target`, searched over a grid of simple launch plans.
fn best_launch(p: &Ring, target: f64, top: f64) -> Option<(LaunchPlan, LaunchResult)> {
    let mut best: Option<(LaunchPlan, LaunchResult)> = None;
    for h1 in [
        0.0, 25.0, 50.0, 100.0, 150.0, 200.0, 300.0, 400.0, 600.0, 800.0,
    ] {
        for tilt_rate in [5.0, 10.0, 15.0, 20.0, 30.0, 45.0, 60.0, 90.0] {
            for tilt_max in [45.0, 60.0, 70.0, 80.0, 90.0] {
                for margin in [0.0, 100.0, 250.0, 500.0] {
                    let plan = LaunchPlan {
                        h1,
                        tilt_rate,
                        tilt_max,
                        margin,
                    };
                    let r = launch(p, target, plan, top);
                    if r.ok && best.as_ref().is_none_or(|(_, b)| r.t_orbit < b.t_orbit) {
                        best = Some((plan, r));
                    }
                }
            }
        }
    }
    best
}

// ---- The experiment's seven tests (names kept) ----

/// R-0010's table (hold 1,000 px) comes out of the formulas: 815 px/s and 10 s at the hold height, 475 px/s and
/// 17 s at 2,000 px, 233 px/s and 35 s at 4,000 px, 100 px/s and 82 s at 8,000 px.
#[test]
fn the_research_table_is_reproduced() {
    let p = Ring::spike0(1000.0);
    for (h, vx, lap) in [
        (1000.0, 815.0, 10.0),
        (2000.0, 475.0, 17.2),
        (4000.0, 233.0, 35.0),
        (8000.0, 100.0, 82.0),
    ] {
        let v = p.circular_vx(h);
        assert!((v - vx).abs() / vx < 0.01, "h {h}: {v}");
        let got = p.circular_lap(h);
        assert!((got - lap).abs() / lap < 0.03, "h {h}: lap {got}");
    }
}

/// P5: with no thrust above the atmosphere, the lowest and highest points stay within 1% over 10 orbits, and the
/// orbit time is within 5% of the maths (Kepler, as the whole orbit is above the hold height).
#[test]
fn ten_orbits_hold_within_one_percent_and_match_kepler() {
    for hold in [500.0, 1000.0, 2000.0] {
        let p = Ring::spike0(hold);
        // An eccentric orbit whose lowest point is 1,000 px above the hold height (10% faster than circular).
        let h = hold + 1000.0;
        let run = fly_orbit(&p, h, 1.1 * p.circular_vx(h), Method::StoredL, 10, 3000.0);
        assert_eq!(run.lap_times.len(), 10, "hold {hold}");
        assert!(
            run.peri_drift() < 0.01,
            "hold {hold}: lowest drifted {}",
            run.peri_drift()
        );
        assert!(
            run.apo_drift() < 0.01,
            "hold {hold}: highest drifted {}",
            run.apo_drift()
        );
        let (peri, apo) = p
            .apsides(h, 0.0, p.l_of(h, 1.1 * p.circular_vx(h)))
            .unwrap();
        let kepler = p.kepler_period(peri, apo);
        let err = (run.mean_lap() - kepler).abs() / kepler;
        assert!(
            err < 0.05,
            "hold {hold}: lap {} vs Kepler {kepler}",
            run.mean_lap()
        );
    }
}

/// Circular orbits (also BELOW the hold height, where Kepler doesn't apply) stay circular and take W ÷ vx a lap.
#[test]
fn circular_orbits_stay_circular_at_every_height() {
    for hold in [500.0, 1000.0, 2000.0] {
        let p = Ring::spike0(hold);
        for h in [300.0, 1000.0, 2000.0, 4000.0] {
            let run = fly_orbit(&p, h, p.circular_vx(h), Method::StoredL, 10, 3000.0);
            assert!(
                run.peri_drift() < 0.01 && run.apo_drift() < 0.01,
                "hold {hold} h {h}"
            );
            let err = (run.mean_lap() - p.circular_lap(h)).abs() / p.circular_lap(h);
            assert!(
                err < 0.05,
                "hold {hold} h {h}: {} vs {}",
                run.mean_lap(),
                p.circular_lap(h)
            );
        }
    }
}

/// The 1% check can fail: the same 10 orbits with a plain Coriolis force once a tick drift far past it (the
/// mutation check for the test above).
#[test]
fn a_plain_coriolis_force_fails_the_ten_orbit_check() {
    let p = Ring::spike0(1000.0);
    let h = 2000.0;
    let run = fly_orbit(
        &p,
        h,
        1.1 * p.circular_vx(h),
        Method::Coriolis(1),
        10,
        3000.0,
    );
    assert!(run.peri_drift() > 0.01, "drift {}", run.peri_drift());
}

/// Stored angular momentum never drifts (exactly conserved when nothing pushes); a plain Coriolis force does.
#[test]
fn stored_angular_momentum_does_not_drift_but_a_plain_force_does() {
    let p = Ring::spike0(1000.0);
    let h = 2000.0;
    let vx = 1.1 * p.circular_vx(h);
    let dl_a = drift_after(&p, h, vx, Method::StoredL, 600.0);
    let dl_b = drift_after(&p, h, vx, Method::Coriolis(1), 600.0);
    assert!(dl_a.abs() < 1e-12, "stored L drifted {dl_a}");
    assert!(dl_b.abs() > 1e-4, "a plain force should drift: {dl_b}");
}

/// The apsides solver agrees with a flown orbit.
#[test]
fn apsides_match_a_flown_orbit() {
    let p = Ring::spike0(1000.0);
    let h = 1500.0;
    let vx = 1.15 * p.circular_vx(h);
    let (peri, apo) = p.apsides(h, 0.0, p.l_of(h, vx)).unwrap();
    let run = fly_orbit(&p, h, vx, Method::StoredL, 3, 3000.0);
    assert!(
        (run.peris[1] - peri).abs() < 2.0,
        "{} vs {peri}",
        run.peris[1]
    );
    assert!((run.apos[1] - apo).abs() < 2.0, "{} vs {apo}", run.apos[1]);
}

/// The M5 ship (1.3 g, Rapier's 960 px/s top speed) can reach an orbit above the atmosphere top (fastest of 1,600
/// launch plans: 5.2 s, as in the experiment; about 0.5 s to search in a debug build, so it runs every time).
#[test]
fn the_m5_ship_reaches_orbit_above_the_atmosphere() {
    let p = Ring::spike0(1000.0);
    let best = best_launch(&p, ATMOSPHERE_TOP, PIECE_TOP_SPEED);
    let (_, r) = best.expect("some launch plan reaches orbit");
    assert!(r.ok && r.peri >= ATMOSPHERE_TOP);
    assert!(
        (4.0..12.0).contains(&r.t_orbit),
        "orbit after {:.1} s",
        r.t_orbit
    );
}

// ---- New for the game ----

/// Below the average ground the ring is flat: the radius stays R, so the ring push is vx² ÷ R and L = R × vx at any
/// depth (no Coriolis down there), and gravity is the planet's own.
#[test]
fn below_the_average_ground_the_ring_is_flat() {
    let p = Ring::spike0(1000.0);
    for h in [0.0, -100.0, -1300.0, -1434.0] {
        assert_eq!(p.radius(h), p.r, "h {h}");
        assert_eq!(p.gravity(h), 900.0);
        let l = p.l_of(h, 200.0);
        assert!((l - p.r * 200.0).abs() < 1e-9);
        assert!((p.vx_of(h, l) - 200.0).abs() < 1e-9);
        assert!((p.ring_push(h, l) - 200.0 * 200.0 / p.r).abs() < 1e-9);
    }
    // Climbing above it, the same L means a slower ground speed (the Coriolis effect).
    let l = p.l_of(0.0, 200.0);
    assert!(p.vx_of(100.0, l) < 200.0 * 0.87);
}

/// `orbit_through(low, high)` is the orbit the experiment flew: 2,000 px at 1.1 × circular speed reaches 3,756 px,
/// and a circular one is `circular_vx`. The harness's `SetOrbit(2000, 3756)` uses it.
#[test]
fn orbit_through_gives_the_experiment_s_orbit() {
    let p = Ring::spike0(1000.0);
    let l = p.orbit_through(2000.0, 3756.0).unwrap();
    let want = p.l_of(2000.0, 1.1 * p.circular_vx(2000.0));
    assert!((l - want).abs() / want < 1e-3, "{l} vs {want}");
    let (peri, apo) = p.apsides(2000.0, 0.0, l).unwrap();
    assert!(
        (peri - 2000.0).abs() < 0.01 && (apo - 3756.0).abs() < 0.01,
        "{peri} / {apo}"
    );
    let kepler = p.kepler_period(peri, apo);
    assert!((kepler - 24.59).abs() < 0.01, "Kepler {kepler}");
    let c = p.orbit_through(1600.0, 1600.0).unwrap();
    assert!((p.vx_of(1600.0, c) - p.circular_vx(1600.0)).abs() < 1e-9);
    assert!(p.orbit_through(3000.0, 2000.0).is_none());
}

/// `predict` flies exactly what `tick` flies, and its lowest and highest points are the apsides.
#[test]
fn the_path_ahead_reaches_the_apsides() {
    let p = Ring::spike0(1000.0);
    let l = p.orbit_through(2000.0, 3756.0).unwrap();
    let b = Body {
        h: 2000.0,
        vx: p.vx_of(2000.0, l),
        l,
        ..Body::default()
    };
    let path = p.predict(b, 30.0);
    assert_eq!(path.len(), 1800);
    let lo = path.iter().map(|q| q.h).fold(f64::MAX, f64::min);
    let hi = path.iter().map(|q| q.h).fold(f64::MIN, f64::max);
    assert!(
        (lo - 2000.0).abs() < 2.0 && (hi - 3756.0).abs() < 2.0,
        "{lo} / {hi}"
    );
}

/// The three gravity shapes: distance² is a quarter where R + h doubles; the straight line reaches 0 at hold + fade;
/// never fades is constant; all equal g0 at and below the hold height.
#[test]
fn the_three_gravity_shapes() {
    let mut p = Ring::spike0(1000.0);
    let twice = 2.0 * (p.r + 1000.0) - p.r; // the height where R + h is twice R + hold
    assert!((p.gravity(twice) - 225.0).abs() < 1e-9);
    p.fade = Fade::Straight(6000.0);
    assert_eq!(p.gravity(1000.0), 900.0);
    assert!((p.gravity(4000.0) - 450.0).abs() < 1e-9);
    assert_eq!(p.gravity(7000.0), 0.0);
    assert_eq!(p.gravity(50_000.0), 0.0);
    // Potential is continuous at the hold height and at the top of the straight line.
    for h in [1000.0, 7000.0] {
        assert!(
            (p.potential(h - 1e-6) - p.potential(h + 1e-6)).abs() < 1e-2,
            "h {h}"
        );
    }
    p.fade = Fade::Never;
    assert_eq!(p.gravity(50_000.0), 900.0);
    assert!(
        p.apsides(2000.0, 0.0, p.l_of(2000.0, 600.0)).is_some(),
        "never escapes"
    );
}
