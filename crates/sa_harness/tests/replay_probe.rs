//! # Step 0 of the report key (plan G-0026): does a loaded save play on exactly the same every time?
//!
//! **What it's for.** A replay (F9's report, `sa_harness --replay`) starts from the save the session itself began
//! from and feeds it the recorded inputs. That only works if two loads of the SAME save, given the same inputs, give
//! exactly the same world, tick for tick. This test measures it on five scenarios with ships, water and falling
//! pieces: save at tick 150, load the save twice, run 600 more ticks with the same inputs, and compare both copies
//! every 60 ticks (world and pieces fingerprint, every player's state, every material's total).
//!
//! It also MEASURES (prints, doesn't assert) how often the uninterrupted run still equals a loaded one. The plan
//! says it shouldn't (Rapier's contact memory isn't saved, `sa_server/src/save.rs`), which is why replays never
//! start from the end save. Run it with `--nocapture` to see the numbers:
//!
//! ```text
//! cargo test -p sa_harness --target-dir target/agent --test replay_probe -- --nocapture
//! ```
//!
//! The saves go into `target/agent/test-saves/` (never `saves/`) and are deleted at the end.

use sa_client::session::{SaveOptions, Session};
use sa_net::{DebugCmd, PlayerInput, PlayerState};
use std::path::{Path, PathBuf};

/// The five worlds: a ship that flies, a boat afloat, deep water, a slab falling onto a peg, the sea's waves.
const SCENARIOS: [&str; 5] = [
    "ship-pad",
    "float-boat",
    "big-pool",
    "drop-lab",
    "dive-pool",
];

/// The tick the save is made at, the ticks played after it, and how often the copies are compared.
const SAVE_AT: u64 = 150;
const PLAY_ON: u64 = 600;
const CHECK_EVERY: u64 = 60;

fn scenarios() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios")
}

/// A fresh folder for this test's saves, under `target/` (never the game's `saves/`).
fn saves_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/agent/test-saves")
        .join(format!("replay-probe-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Delete the files this test wrote, one at a time, then the empty folder.
fn tidy(dir: &Path) {
    for f in std::fs::read_dir(dir).unwrap().flatten() {
        let _ = std::fs::remove_file(f.path());
    }
    let _ = std::fs::remove_dir(dir);
}

/// The input for tick `t`: the same in every run (it depends only on the tick and the start corner). Walk right, get
/// in a ship if one is near, thrust with a few tilts, jump now and then, dig at a fixed spot below the start.
fn input_at(t: u64, origin: (i64, i64)) -> PlayerInput {
    let phase = t % 400;
    PlayerInput {
        move_x: if (30..90).contains(&phase) {
            1
        } else if (300..330).contains(&phase) {
            -1
        } else {
            0
        },
        jump: phase % 97 < 6,
        interact: phase == 91 || phase == 290,
        thrust: (95..200).contains(&phase),
        tilt: if phase % 50 < 2 { -1 } else { 0 },
        dig: (330..345).contains(&phase),
        aim_x: origin.0 as f64 + 20.0,
        aim_y: origin.1 as f64 + 12.0,
        ..Default::default()
    }
}

/// Everything compared at a check: world + pieces fingerprint, every player's state and every material's total.
fn state(s: &Session) -> (u64, Vec<PlayerState>, Vec<u64>) {
    (
        s.server_full_fingerprint(),
        s.server_players(),
        s.material_totals().to_vec(),
    )
}

/// Play `ticks` ticks from tick `from` (the input schedule's clock), returning the state at every check.
fn play(
    s: &mut Session,
    from: u64,
    ticks: u64,
    origin: (i64, i64),
) -> Vec<(u64, Vec<PlayerState>, Vec<u64>)> {
    let mut checks = Vec::new();
    for i in 1..=ticks {
        s.step(input_at(from + i, origin));
        if i % CHECK_EVERY == 0 {
            checks.push(state(s));
        }
    }
    checks
}

/// One scenario: (checks where the two loaded copies agree, checks where the uninterrupted run equals them, checks).
fn probe(name: &str, dir: &Path) -> (usize, usize, usize) {
    let (mut s, problem) = Session::start(scenarios(), name);
    assert!(problem.is_none(), "{name}: {problem:?}");
    s.debug(DebugCmd::BreakOffAtLoad(false)); // like every harness script
    // M3 run 4 (D4): flooding off. float-boat's drop splashes 5 px of water into its cabin since run 4, and saves
    // don't hold room water until slice F2 (run 5, wrap-up finding 5; `save-load-room-water` is its XFAIL script), so
    // a load would give back 5 px less water. This test is about loads playing on identically, not about room water.
    s.debug(DebugCmd::Set {
        key: "floating.leak_speed".into(),
        value: sa_net::TuneValue::Float(0.0),
    });
    let origin = s.origin_px();
    for t in 1..=SAVE_AT {
        s.step(input_at(t, origin));
    }
    let world = s.save(dir, &SaveOptions::default()).unwrap().name;
    let (mut a, ra) = Session::start_from_save(scenarios(), dir, &world);
    let (mut b, rb) = Session::start_from_save(scenarios(), dir, &world);
    assert!(ra.is_ok() && rb.is_ok(), "{name}: {ra:?} {rb:?}");
    assert_eq!(
        state(&a),
        state(&s),
        "{name}: a load gives back the saved moment"
    );
    let ca = play(&mut a, SAVE_AT, PLAY_ON, origin);
    let cb = play(&mut b, SAVE_AT, PLAY_ON, origin);
    let cs = play(&mut s, SAVE_AT, PLAY_ON, origin);
    let same_loads = ca.iter().zip(&cb).filter(|(x, y)| x == y).count();
    let same_as_run = ca.iter().zip(&cs).filter(|(x, y)| x == y).count();
    println!(
        "PROBE {name}: loaded A = loaded B at {same_loads}/{} checks; uninterrupted = loaded at {same_as_run}/{} \
         (first differing check: {:?})",
        ca.len(),
        ca.len(),
        ca.iter()
            .zip(&cs)
            .position(|(x, y)| x != y)
            .map(|i| SAVE_AT + (i as u64 + 1) * CHECK_EVERY)
    );
    (same_loads, same_as_run, ca.len())
}

/// Two loads of the same save, given the same inputs, stay identical for 600 ticks on every probed scenario. This
/// is what every replay rests on (plan G-0026 step 0).
#[test]
fn two_loads_of_one_save_play_on_identically() {
    let dir = saves_dir();
    let results: Vec<_> = SCENARIOS.iter().map(|n| (n, probe(n, &dir))).collect();
    tidy(&dir);
    for (name, (same, _, checks)) in results {
        assert_eq!(same, checks, "{name}: the two loaded copies drifted apart");
    }
}
