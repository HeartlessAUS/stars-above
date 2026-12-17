//! # M6 measurements (plan G-0018, "Report"): not checks, a report
//!
//! Run with `cargo test --profile play -p sa_client --test save_report -- --ignored --nocapture` (play = run.cmd's
//! speed; the plain test build is slower). It prints:
//! - **save and load times and file sizes** for seed 1 untouched, after the collapse-tower dig, and for the
//!   whole-planet scenario (plus seed 1 with "Save the whole world" on, for that setting's ⚠ label);
//! - **"report, don't gate"**: after a load, run 300 more ticks: is the world the same as running those 300 ticks
//!   without the save and load? (Rapier's contact caches aren't saved, so moving pieces may differ.)
//!
//! Saves go to `target/agent/test-saves/report-*`, never `saves/`.

use sa_client::session::{SaveOptions, Session};
use sa_net::{DebugCmd, PlayerInput};
use std::path::PathBuf;
use std::time::Instant;

fn scenarios() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios")
}

/// A fresh folder for one measurement under `target/agent/test-saves/` (emptied first, one file at a time).
fn dir(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/agent/test-saves")
        .join(format!("report-{name}"));
    std::fs::create_dir_all(&d).unwrap();
    for f in std::fs::read_dir(&d).unwrap().flatten() {
        let _ = std::fs::remove_file(f.path());
    }
    d
}

fn wait(s: &mut Session, ticks: u32) {
    for _ in 0..ticks {
        s.step(PlayerInput::default());
    }
}

/// Hold dig at (dx, dy) from the scenario's start corner for `ticks` ticks (like the scripts' AimStart).
fn dig_at_start(s: &mut Session, (dx, dy): (i64, i64), ticks: u32) {
    let (ox, oy) = s.origin_px();
    let input = PlayerInput {
        dig: true,
        aim_x: (ox + dx) as f64,
        aim_y: (oy + dy) as f64,
        ..Default::default()
    };
    for _ in 0..ticks {
        s.step(input);
    }
}

/// Save, then load it back (into the same session), and print the sizes and times.
fn measure(label: &str, s: &mut Session, whole_world: bool) {
    let d = dir(label);
    let opts = SaveOptions {
        whole_world,
        ..SaveOptions::default()
    };
    let saved = s.save(&d, &opts).unwrap();
    let before = s.server_full_fingerprint();
    let name = s.world_name();
    let started = Instant::now();
    let loaded = s.load_save(&d, &name).unwrap();
    let load_ms = started.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(
        s.server_full_fingerprint(),
        before,
        "{label}: load gave back the same world"
    );
    println!(
        "MEASURE {label}: {} bytes, {} chunks, {} pieces | save {:.1} ms | load {:.0} ms (world generation {:.0} ms of it) | warnings {:?}",
        saved.bytes,
        saved.chunks,
        saved.pieces,
        saved.ms,
        load_ms,
        s.generate_time.as_secs_f64() * 1000.0,
        loaded.warnings
    );
}

#[test]
#[ignore]
fn report_save_sizes_and_times() {
    // Seed 1 untouched (the default scenario at its first tick), and the same with "Save the whole world".
    let (mut s, _) = Session::start(scenarios(), "default");
    s.step(PlayerInput::default());
    measure("seed-1-untouched", &mut s, false);
    measure("seed-1-whole-world", &mut s, true);

    // After collapse-tower: the collapse lab's tower dug out, fallen and at rest.
    let (mut s, _) = Session::start(scenarios(), "collapse-lab");
    wait(&mut s, 120);
    dig_at_start(&mut s, (28, -4), 60);
    wait(&mut s, 420);
    println!("collapse-tower: {} pieces", s.server_pieces().len());
    measure("after-collapse-tower", &mut s, false);

    // whole-planet (seed 42), as the game starts it: its own unsupported rock breaks off at load; 10 s in.
    let (mut s, _) = Session::start(scenarios(), "whole-planet");
    wait(&mut s, 600);
    println!("whole-planet: {} pieces", s.server_pieces().len());
    measure("whole-planet-10s", &mut s, false);
}

/// Every piece's pose by id: (x, y, angle).
fn poses(s: &Session) -> std::collections::BTreeMap<u32, (f64, f64, f64)> {
    s.server_pieces()
        .values()
        .map(|p| (p.id, (p.pose.x, p.pose.y, p.pose.angle)))
        .collect()
}

/// How far apart two sets of poses are: the most any piece moved (px) and turned (degrees); pieces only in one set.
fn pose_gap(
    a: &std::collections::BTreeMap<u32, (f64, f64, f64)>,
    b: &std::collections::BTreeMap<u32, (f64, f64, f64)>,
) -> String {
    let (mut px, mut deg, mut unmatched) = (0.0_f64, 0.0_f64, 0);
    for (id, pa) in a {
        match b.get(id) {
            Some(pb) => {
                px = px.max((pa.0 - pb.0).hypot(pa.1 - pb.1));
                deg = deg.max((pa.2 - pb.2).abs().to_degrees());
            }
            None => unmatched += 1,
        }
    }
    unmatched += b.keys().filter(|id| !a.contains_key(id)).count();
    format!("pieces up to {px:.2} px / {deg:.2} degrees apart, {unmatched} in only one run")
}

/// One "report, don't gate" run: play to the moment, save; play 300 ticks (A); load; play the same 300 ticks (B).
fn continuation(label: &str, s: &mut Session, input: PlayerInput) {
    let d = dir(&format!("cont-{label}"));
    s.save(&d, &SaveOptions::default()).unwrap();
    let pieces_at_save = s.server_pieces().values().filter(|p| !p.asleep).count();
    for _ in 0..300 {
        s.step(input);
    }
    let a = (
        s.server_fingerprint(),
        s.server_full_fingerprint(),
        s.material_totals(),
    );
    let poses_a = poses(s);
    let name = s.world_name();
    s.load_save(&d, &name).unwrap();
    for _ in 0..300 {
        s.step(input);
    }
    let b = (
        s.server_fingerprint(),
        s.server_full_fingerprint(),
        s.material_totals(),
    );
    println!(
        "CONTINUE {label} ({pieces_at_save} pieces moving at the save): world pixels {} | world + pieces {} | material totals {} | {}",
        if a.0 == b.0 { "SAME" } else { "DIFFERENT" },
        if a.1 == b.1 { "SAME" } else { "DIFFERENT" },
        if a.2 == b.2 { "SAME" } else { "DIFFERENT" },
        pose_gap(&poses_a, &poses(s)),
    );
}

#[test]
#[ignore]
fn report_300_ticks_after_a_load() {
    // Sand falling (the save-load-dig moment, roughly): dig, pour sand, save while it falls.
    let (mut s, _) = Session::start(scenarios(), "default");
    s.debug(DebugCmd::BreakOffAtLoad(false));
    wait(&mut s, 60);
    let me = s.me();
    let pour = PlayerInput {
        place: true,
        place_material: sa_world::Material::Sand as u8,
        place_tool: sa_net::PlaceTool::Pour,
        aim_x: me.x - 14.0,
        aim_y: me.y - 20.0,
        ..Default::default()
    };
    for _ in 0..30 {
        s.step(pour);
    }
    continuation("sand-falling", &mut s, PlayerInput::default());

    // Water sloshing: alone (the planet's own rock held still), and as the game runs it (rock breaking off too).
    let (mut s, _) = Session::start(scenarios(), "water-pool");
    s.debug(DebugCmd::BreakOffAtLoad(false));
    wait(&mut s, 40);
    continuation("water-sloshing", &mut s, PlayerInput::default());
    let (mut s, _) = Session::start(scenarios(), "water-pool");
    wait(&mut s, 40);
    continuation("water-pool-as-in-the-game", &mut s, PlayerInput::default());

    // A piece falling fast, then one tipping over a peg (drop lab).
    for (label, at) in [("piece-falling", 20), ("piece-tipping", 46)] {
        let (mut s, _) = Session::start(scenarios(), "drop-lab");
        s.debug(DebugCmd::BreakOffAtLoad(false));
        wait(&mut s, at);
        continuation(label, &mut s, PlayerInput::default());
    }

    // The collapse lab's tower toppling.
    let (mut s, _) = Session::start(scenarios(), "collapse-lab");
    s.debug(DebugCmd::BreakOffAtLoad(false));
    wait(&mut s, 120);
    dig_at_start(&mut s, (28, -4), 60);
    continuation("tower-toppling", &mut s, PlayerInput::default());

    // Nothing moving at all (the control).
    let (mut s, _) = Session::start(scenarios(), "default");
    s.debug(DebugCmd::BreakOffAtLoad(false));
    wait(&mut s, 120);
    continuation("all-still", &mut s, PlayerInput::default());
}
