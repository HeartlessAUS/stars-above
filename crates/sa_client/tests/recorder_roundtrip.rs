//! # The recorder's round trip (report key, plan G-0026 step 1)
//!
//! Record 1,200 ticks of real play (walking, getting into the ship, thrusting, digging, a particle landing, a save,
//! driftmail switched on), write the recording to bytes and read it back, replay it in a fresh session: every
//! tick's check hash and the end fingerprint must be equal. Then the plan's own pass test (F-09): change ONE input
//! in the recording (a "missed hook") and the replay must name exactly the tick after it as the first difference.
//! Also: a recording that starts from a save, a load that starts the recording again, the recorder changing
//! nothing, and the recorder refusing to start mid-game.
//!
//! Files go under `target/agent/test-saves/` (never `saves/`) and are deleted at the end.

use sa_client::recorder::{RecorderSettings, Recording, StartPoint};
use sa_client::replay::Replay;
use sa_client::session::{SaveOptions, Session};
use sa_net::{ClientMsg, DebugCmd, PlayerInput};
use std::path::{Path, PathBuf};

fn scenarios() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios")
}

/// A fresh folder for one test under `target/` (never the game's `saves/`).
fn test_dir(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/agent/test-saves")
        .join(format!("recorder-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Delete the files one test wrote, one at a time, then the empty folder.
fn tidy(dir: &Path) {
    for f in std::fs::read_dir(dir).unwrap().flatten() {
        let _ = std::fs::remove_file(f.path());
    }
    let _ = std::fs::remove_dir(dir);
}

/// The input for tick `t` (the same schedule as step 0's probe): walk right to the ship, get in, thrust with a few
/// tilts, jump now and then, dig at a fixed spot; the aim follows the player now and then, as a mouse would.
fn input_at(t: u64, origin: (i64, i64), me: (f64, f64)) -> PlayerInput {
    let phase = t % 400;
    let aim = if phase < 200 {
        (origin.0 as f64 + 20.0, origin.1 as f64 + 12.0)
    } else {
        (me.0 + 30.0, me.1 - 10.0)
    };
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
        aim_x: aim.0,
        aim_y: aim.1,
        ..Default::default()
    }
}

/// Play `ticks` ticks of the schedule (the tick count is the schedule's clock).
fn play(s: &mut Session, ticks: u64) {
    let origin = s.origin_px();
    for _ in 0..ticks {
        let me = s.me();
        let t = s.tick_count() + 1;
        s.step(input_at(t, origin, (me.x, me.y)));
    }
}

/// The ship pad, as a harness script starts it, with the recorder on from the start.
fn recorded_session() -> Session {
    let (mut s, problem) = Session::start(scenarios(), "ship-pad");
    assert!(problem.is_none(), "{problem:?}");
    s.debug(DebugCmd::BreakOffAtLoad(false));
    s.set_recorder(Some(RecorderSettings::default())).unwrap();
    s
}

/// Replay `rec` from its bytes (through the file format) with `outbox` for driftmail.
fn replay(rec: &Recording, outbox: &Path) -> sa_client::replay::ReplayResult {
    let back = Recording::from_bytes(&rec.to_bytes()).unwrap();
    let (mut r, mut s) = Replay::start(scenarios(), back, Some(outbox.to_path_buf())).unwrap();
    r.run_to_end(&mut s).unwrap()
}

/// Record 1,200 ticks with events between them and replay them: every check hash and the end fingerprint equal.
#[test]
fn a_recording_replays_exactly() {
    let dir = test_dir("exact");
    let mut s = recorded_session();
    s.post_driftmail_to(Some(&dir)); // an event: driftmail on
    play(&mut s, 400);
    s.land_all_particles(); // an event between ticks
    play(&mut s, 300);
    s.save_file(&SaveOptions::default()).unwrap(); // a save lands particles: an event
    play(&mut s, 500);
    let rec = s.recording().unwrap();
    assert_eq!((rec.ticks, rec.checks()), (1200, 1200));
    let result = replay(&rec, &dir);
    assert!(result.exact(), "{}", result.line());
    assert_eq!(Some(result.end), rec.end);
    let (entries, checks) = rec.packed_sizes();
    let bytes = rec.to_bytes().len();
    println!(
        "RECORDER 1200 ticks: file {bytes} B (entries {entries} B, check hashes {checks} B) = {:.0} B/s of play",
        bytes as f64 / 20.0
    );
    tidy(&dir);
}

/// Events between ticks (landing every particle, a save) change the world only while particles fly, so this test
/// makes them fly (crumbs fly, digging a ledge) and checks they did at both events: a replay that missed either
/// event would differ (mutation-checked: with the save's hook removed this test fails).
#[test]
fn events_between_ticks_are_replayed() {
    let dir = test_dir("events");
    let (mut s, _) = Session::start(scenarios(), "crumbs-ledge");
    s.debug(DebugCmd::BreakOff(false));
    s.debug(DebugCmd::Particles(sa_net::ParticleCmd::CrumbsFly(true)));
    s.set_recorder(Some(RecorderSettings::default())).unwrap();
    let (ox, oy) = s.origin_px();
    let dig = PlayerInput {
        dig: true,
        aim_x: ox as f64 + 28.0,
        aim_y: oy as f64 - 28.0,
        ..Default::default()
    };
    let mut flying_at_events = Vec::new();
    for event in 0..2 {
        for _ in 0..240 {
            s.step(dig);
            if s.server_particles() > 0 {
                break;
            }
        }
        flying_at_events.push(s.server_particles());
        match event {
            0 => drop(s.land_all_particles()),
            _ => drop(s.save_file(&SaveOptions::default())),
        }
        for _ in 0..30 {
            s.step(PlayerInput::default());
        }
    }
    assert!(
        flying_at_events.iter().all(|&n| n > 0),
        "particles in flight: {flying_at_events:?}"
    );
    let result = replay(&s.recording().unwrap(), &dir);
    assert!(result.exact(), "{}", result.line());
    tidy(&dir);
}

/// F-09's pass test: one input changed in the recording (as if a hook had missed it) is found, and the replay names
/// the tick right after it as the first that differs.
#[test]
fn a_changed_input_is_named_by_the_first_differing_tick() {
    let dir = test_dir("flip");
    let mut s = recorded_session();
    play(&mut s, 300);
    let rec = s.recording().unwrap();
    // Tick 51 (index 50) walks right; make it a jump to the left instead.
    let flipped = PlayerInput {
        move_x: -1,
        jump: true,
        ..Default::default()
    };
    let changed = rec.with_tick_replaced(50, ClientMsg::Input(0, flipped));
    let result = replay(&changed, &dir);
    assert_eq!(result.first_difference, Some(51), "{}", result.line());
    assert!(!result.exact());
    assert!(
        replay(&rec, &dir).exact(),
        "the untouched recording still replays"
    );
    tidy(&dir);
}

/// A session started from a save records from that save (its bytes are the start), and replays exactly; a load in
/// the middle starts the recording again from the loaded save.
#[test]
fn a_recording_from_a_save_and_a_load_restarts_it() {
    let dir = test_dir("save");
    let mut s = recorded_session();
    play(&mut s, 150);
    let world = s.save(&dir, &SaveOptions::default()).unwrap().name;
    play(&mut s, 100);
    s.load_save(&dir, &world).unwrap();
    let rec = s.recording().unwrap();
    assert!(
        matches!(rec.start.point, StartPoint::Save { .. }),
        "the load restarted it"
    );
    assert_eq!((rec.start.tick, rec.ticks), (150, 0));
    play(&mut s, 300);
    let result = replay(&s.recording().unwrap(), &dir);
    assert!(result.exact(), "{}", result.line());
    assert_eq!(result.end.tick, 450);
    let (mut c, loaded) = Session::start_from_save(scenarios(), &dir, &world);
    loaded.unwrap();
    c.set_recorder(Some(RecorderSettings::default())).unwrap();
    play(&mut c, 200);
    let result = replay(&c.recording().unwrap(), &dir);
    assert!(result.exact(), "{}", result.line());
    tidy(&dir);
}

/// The recorder only watches: the same play with it on and off ends in exactly the same world.
#[test]
fn the_recorder_changes_nothing() {
    let mut on = recorded_session();
    let (mut off, _) = Session::start(scenarios(), "ship-pad");
    off.debug(DebugCmd::BreakOffAtLoad(false));
    play(&mut on, 600);
    play(&mut off, 600);
    assert_eq!(on.server_full_fingerprint(), off.server_full_fingerprint());
    assert_eq!(on.server_players(), off.server_players());
    assert!(!off.recorder_on() && off.recording().is_none());
}

/// The recorder must start right after a load (so a replay can begin there): later it's refused with the reason.
#[test]
fn the_recorder_starts_only_at_a_load() {
    let (mut s, _) = Session::start(scenarios(), "default");
    s.step(PlayerInput::default());
    let e = s
        .set_recorder(Some(RecorderSettings::default()))
        .unwrap_err();
    assert!(e.contains("right after a load"), "{e}");
    s.load_numbered(0).unwrap();
    assert!(s.set_recorder(Some(RecorderSettings::default())).is_ok());
}
