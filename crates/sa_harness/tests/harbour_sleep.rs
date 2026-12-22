//! # Why the harbour never falls asleep (M3 run 6a, E-0026): a measurement, not a pass mark (`#[ignore]`)
//!
//! **What it's for.** Run 5a found that in the `harbour` scenario, after 60 s, the sea's surface springs (75-124 of
//! them) and one floating piece are still moving, and which piece depends on the order the boats are listed in. This
//! plays the harbour for 60 s and prints, once a second, what is still awake and what keeps waking it: the pieces
//! Rapier has awake (with their kind and how far they moved that second), the surface springs, the wave kicks and
//! falling water, the floating step's wakes, the simulation's moved pixels and active chunks. Read it next to the
//! scenario's map (`scenarios/harbour.ron`).
//!
//! ```text
//! cargo test --target-dir target/agent -p sa_harness --test harbour_sleep -- --ignored --nocapture
//! ```
//!
//! It reads `scenarios/` and writes nothing.

use sa_harness::{Advance, Runner, parse, start_session};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Play `scenario` for `ticks` ticks with `extra` steps first (e.g. a setting), printing one line a second from tick
/// `from` on. Returns the last second's (pieces awake, springs).
fn watch(scenario: &str, extra: &str, ticks: u64, from: u64) -> (usize, usize) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text =
        format!("(title: \"probe\", scenario: \"{scenario}\", steps: [{extra} Wait({ticks})])");
    let script = parse(&text).expect("the probe script reads");
    let mut s = start_session(&script, &root.join("scenarios")).expect("the session starts");
    let mut runner = Runner::new(script);
    let mut last_pose: BTreeMap<u32, (f64, f64, f64)> = BTreeMap::new();
    let (mut woken_was, mut kicks, mut moved_px, mut falling_peak) = (0u64, 0usize, 0usize, 0usize);
    let mut deck_peak = 0u64; // fix run 8: water standing on the boats' decks (`floating/deck_water.rs`)
    let mut last = (0, 0);
    loop {
        let step = runner.advance(&mut s);
        if step == Advance::Done {
            break;
        }
        if step != Advance::Ticked {
            continue;
        }
        let w = s.water_stats();
        kicks += w.wave_kicks;
        falling_peak = falling_peak.max(w.falling);
        moved_px += s.sim_stats().moved_px;
        deck_peak = deck_peak.max(s.floating_stats().deck_water_px);
        let tick = s.tick_count();
        if tick < from || !tick.is_multiple_of(60) {
            continue;
        }
        let mut awake = Vec::new();
        for (id, p) in s.server_pieces() {
            let now = (p.pose.x, p.pose.y, p.pose.angle.to_degrees());
            let was = last_pose.insert(*id, now).unwrap_or(now);
            let moved = ((now.0 - was.0).powi(2) + (now.1 - was.1).powi(2)).sqrt();
            if !p.asleep {
                awake.push(format!(
                    "{id}(moved {moved:.3} px, turned {:.3} deg)",
                    now.2 - was.2
                ));
            }
        }
        let woken = s.floating_stats().woken;
        let springs = s.water_stats().springs;
        let spring_xs: Vec<i64> = s
            .server_springs()
            .map(|sp| sp.iter().map(|((x, _), _)| *x).collect())
            .unwrap_or_default();
        let span = match (spring_xs.iter().min(), spring_xs.iter().max()) {
            (Some(a), Some(b)) => format!("x {a}..{b}"),
            _ => "none".to_string(),
        };
        println!(
            "t {tick:5}: awake {} [{}] | springs {springs} ({span}), kicks {kicks}, falling peak {falling_peak} | float wakes {} | moved px {moved_px}, active chunks {} | deck water {} px (peak {deck_peak} this second)",
            awake.len(),
            awake.join(", "),
            woken - woken_was,
            s.sim_stats().active_chunks,
            s.floating_stats().deck_water_px,
        );
        last = (awake.len(), springs);
        woken_was = woken;
        (kicks, moved_px, falling_peak, deck_peak) = (0, 0, 0, 0);
    }
    last
}

/// The harbour as built, 60 s.
#[test]
#[ignore]
fn harbour_60_s() {
    let (awake, springs) = watch("harbour", "", 3600, 600);
    println!("END harbour: {awake} awake, {springs} springs");
}

/// What each link of the loop does: the harbour for 40 s with one thing switched off at a time (the last 10 s are
/// printed). Waves off = no springs for the waterline to read; currents off = no current kicks; a higher kick speed
/// = slow falling water (a pixel pushed aside dropping back) no longer kicks the surface.
#[test]
#[ignore]
fn harbour_links() {
    for (name, extra) in [
        ("own splash 0 (the default; before run 6a)", ""),
        (
            "own splash 8",
            r#"Debug(Set(key: "floating.own_splash_px", value: Int(8))),"#,
        ),
        (
            "own splash 16 (as harbour-drops)",
            r#"Debug(Set(key: "floating.own_splash_px", value: Int(16))),"#,
        ),
        (
            "waves off",
            r#"Debug(Set(key: "water.waves", value: Choice("Off"))),"#,
        ),
        (
            "currents off",
            r#"Debug(Set(key: "water.currents", value: Bool(false))),"#,
        ),
        (
            "kick speed 180",
            r#"Debug(Set(key: "water.kick_speed", value: Int(180))),"#,
        ),
        (
            "kick speed 600",
            r#"Debug(Set(key: "water.kick_speed", value: Int(600))),"#,
        ),
        (
            "kick share 0",
            r#"Debug(Set(key: "water.kick_share", value: Int(0))),"#,
        ),
        (
            "drag 3",
            r#"Debug(Set(key: "floating.water_drag", value: Float(3.0))),"#,
        ),
    ] {
        println!("--- {name}");
        let (awake, springs) = watch("harbour", extra, 2400, 1800);
        println!("END harbour, {name}: {awake} awake, {springs} springs");
    }
}

/// The float-lab basin's test boat alone (no sea, no quay), for comparison.
#[test]
#[ignore]
fn float_boat_60_s() {
    let (awake, springs) = watch("float-boat", "", 3600, 600);
    println!("END float-boat: {awake} awake, {springs} springs");
}

/// Fix run 8 (E-0041): the harbour for 60 s with the water a resting boat pushes aside going out beside it (on, the
/// default) or up through it (off), each with and without run 6a's quiet splash. Prints every second from 1 s.
#[test]
#[ignore]
fn harbour_beside() {
    for (name, extra) in [
        ("beside on (the default)", ""),
        (
            "beside off (before fix run 8)",
            r#"Debug(Set(key: "floating.water_out_beside", value: Bool(false))),"#,
        ),
        (
            "beside on + own splash 16",
            r#"Debug(Set(key: "floating.own_splash_px", value: Int(16))),"#,
        ),
    ] {
        println!("--- {name}");
        let (awake, springs) = watch("harbour", extra, 3600, 60);
        println!("END harbour, {name}: {awake} awake, {springs} springs");
    }
}
