//! Tests for the view from orbit (`orbit_view.rs`, Spike 1 M1 slice D): the sky's colour ramp, the placeholder
//! planet's place on screen, the path line against the ring maths, and the glow's leading side.

use super::*;
use sa_server::Tuning;

/// The Spike 0 planet's ring with the default space settings.
fn ring() -> Ring {
    Tuning::default().ring()
}

/// D1: full air colour at and below the average ground, exactly space at and above the edge of space, and in
/// between it only ever darkens going up, a little at a time (no visible bands or steps).
#[test]
fn the_sky_fades_from_air_to_space_by_air_density() {
    let ramp = SkyRamp::for_height(2048);
    assert!((ramp.ground_y - 614.4).abs() < 1e-9, "{}", ramp.ground_y);
    assert_eq!(ramp.rgb(ramp.ground_y), AIR_RGB);
    assert_eq!(
        ramp.rgb(1500.0),
        AIR_RGB,
        "below the ground line: thickest air"
    );
    assert_eq!(ramp.rgb(ramp.edge_y()), SPACE_RGB);
    assert_eq!(ramp.rgb(ramp.edge_y() - 5000.0), SPACE_RGB);
    let mut last = ramp.rgb(ramp.ground_y);
    let mut y = ramp.ground_y;
    while y > ramp.edge_y() {
        y -= 1.0;
        let c = ramp.rgb(y);
        for i in 0..3 {
            assert!(
                c[i] <= last[i],
                "darker going up at y {y}: {last:?} → {c:?}"
            );
            assert!(last[i] - c[i] <= 2, "a step at y {y}: {last:?} → {c:?}");
        }
        last = c;
    }
}

/// D1: the thinning is e^(−x) closely enough for a colour, without `exp` (P-05 rule 1).
#[test]
fn thin_is_close_to_exp() {
    for i in 0..=200 {
        let x = i as f64 * 0.05;
        assert!(
            (thin(x) - (-x).exp()).abs() < 0.009,
            "x {x}: {} vs {}",
            thin(x),
            (-x).exp()
        );
    }
}

/// D1: the live ramp follows the F5 numbers (the edge-of-space line moves with them).
#[test]
fn the_live_ramp_follows_the_tuning() {
    let mut t = Tuning::default();
    t.space.atmosphere_top_px = 3000.0;
    let ramp = SkyRamp::of_tuning(&t);
    assert_eq!(ramp.edge_y(), t.planet.ground_y_px - 3000.0);
    assert!(ramp.air_left(ramp.edge_y() + 1.0) > 0.0);
}

/// D2: invisible low down; fades in over the 600 px below the edge of space; its top is the ground line on screen,
/// never lower than 85% of the screen; it turns as the camera moves sideways.
#[test]
fn the_placeholder_planet_sinks_and_fades_in_below_the_edge_of_space() {
    let r = ring();
    let screen = (1920.0, 1080.0);
    let at = |h: f64| (100.0, r.y_at(h));
    assert_eq!(planet_disc(&r, 1600.0, at(900.0), 0.5, screen), None);
    let half = planet_disc(&r, 1600.0, at(1300.0), 0.5, screen).unwrap();
    assert!((half.alpha - 0.5).abs() < 1e-9, "{}", half.alpha);
    let full = planet_disc(&r, 1600.0, at(1600.0), 0.25, screen).unwrap();
    assert_eq!(full.alpha, 1.0);
    // 1,600 px up at 1/4 zoom: the ground is 400 screen px below the middle (540 + 400 = 940 > 85% = 918).
    assert!((full.cy - full.r - 1080.0 * PLANET_TOP_LOWEST).abs() < 1e-9);
    let low = planet_disc(&r, 1600.0, at(1500.0), 0.25, screen).unwrap();
    assert!(
        (low.cy - low.r - (540.0 + 375.0)).abs() < 1e-9,
        "the ground line"
    );
    assert!(full.r >= 1920.0 * 2.0, "wide: only a gentle curve shows");
    let moved = planet_disc(&r, 1600.0, (200.0, r.y_at(1600.0)), 0.25, screen).unwrap();
    assert!(moved.turn > full.turn, "it turns as you fly right");
    // Higher up the edge-of-space line comes on screen: the planet stays under it, not lifted above it.
    let high = planet_disc(&r, 1600.0, at(2745.0), 0.25, screen).unwrap();
    let edge_sy = (r.ground_y - 1600.0 - r.y_at(2745.0)) * 0.25 + 540.0;
    assert!(
        high.cy - high.r >= edge_sy + PLANET_BELOW_EDGE_PX - 1e-9,
        "top {} vs edge line {edge_sy}",
        high.cy - high.r
    );
}

/// D3: on an orbit through 1,700 and 2,700 px, the path line's turning points are the ring maths' apsides (within
/// 2 px), all of it is above the air, and it stops after one lap.
#[test]
fn the_path_line_marks_the_orbits_lowest_and_highest_points() {
    let r = ring();
    let l = r.orbit_through(1700.0, 2700.0).unwrap();
    let vx = r.vx_of(1700.0, l);
    let (lo, hi) = r.apsides(1700.0, 0.0, l).unwrap();
    // Start a little after the lowest point, climbing, so both turning points come up on the way round.
    let start = Body {
        x: 0.0,
        h: 1700.0,
        vh: 0.0,
        vx,
        l,
    };
    let b = r.predict(start, 1.0).pop().unwrap();
    let path = path_ahead(
        &r,
        1600.0,
        (b.x, r.y_at(b.h)),
        (b.vx, -b.vh),
        60.0,
        8192.0,
        &|_, _| false,
    );
    let (_, high) = path.highest.expect("a highest point");
    let (_, low) = path.lowest.expect("a lowest point");
    assert!((high - hi).abs() <= 2.0, "highest {high} vs {hi}");
    assert!((low - lo).abs() <= 2.0, "lowest {low} vs {lo}");
    assert!(path.points.iter().all(|p| !p.in_air), "above the air");
    let last = path.points.last().unwrap();
    assert!(
        last.x - b.x < 8192.0 && !path.hits_ground,
        "stopped after one lap"
    );
}

/// D3: a path aimed at the ground stops at the first solid pixel of the world copy, inside the air.
#[test]
fn a_path_aimed_at_the_ground_stops_at_the_first_solid_pixel() {
    let r = ring();
    let ground_y = 600.0;
    let solid = |_x: f64, y: f64| y >= ground_y;
    let path = path_ahead(&r, 1600.0, (0.0, 0.0), (200.0, 300.0), 20.0, 8192.0, &solid);
    assert!(path.hits_ground);
    let last = path.points.last().unwrap();
    assert!(
        last.y < ground_y && last.y > ground_y - 20.0,
        "last point {last:?}"
    );
    assert!(path.points.iter().all(|p| p.in_air));
}

/// D4: the glow faces the way the ship moves; a ship at rest has no leading side.
#[test]
fn the_glow_leads_along_the_motion() {
    let (x, y) = leading_side((300.0, -400.0)).unwrap();
    assert!((x - 0.6).abs() < 1e-12 && (y + 0.8).abs() < 1e-12);
    assert_eq!(leading_side((0.5, 0.0)), None);
}

/// D3 cost (measured, `--ignored`): a 40 s path (2,400 ticks of the ring maths) in this build.
#[test]
#[ignore]
fn path_line_cost() {
    let r = ring();
    let start = std::time::Instant::now();
    let n = 100;
    for _ in 0..n {
        let p = path_ahead(
            &r,
            1600.0,
            (0.0, r.y_at(1700.0)),
            (600.0, 0.0),
            40.0,
            8192.0,
            &|_, _| false,
        );
        assert!(!p.points.is_empty());
    }
    let us = start.elapsed().as_micros() as f64 / n as f64;
    println!("PROBE path line: {us:.1} µs a frame (40 s ahead)");
}
