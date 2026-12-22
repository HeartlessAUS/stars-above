//! # The current-format fixture (outside review SV-09): a whole save from today's build must keep loading
//!
//! `tests/fixtures/v1-drop-lab.sav` (in `sa_save`) froze the FIRST save format: `pieces` v1, no ships. Saves written
//! since then use `pieces` v3 (pieces that never settle, their motion and rest check), `sim` v2 (which crumbs may
//! fade) and `ships` v1 (ships, crates, who rides what), and nothing froze those. This file adds
//! `f1-pieces3-sim2-ships1-ship-pad.sav`: the ship-pad scenario with a crumb heap dug into the floor, the player in
//! the seat and the ship flying with its crate aboard. It is written ONCE by the ignored test below and never
//! rewritten; if loading it ever fails, the change that broke it broke every save Hearty has made since M5.
//! (`sa_save/tests/frozen_sections.rs` catches the same thing at the byte level, section by section.)
//!
//! Run: `cargo test -p sa_client --test frozen_saves`. The fixture is loaded from a COPY in `target/agent/test-saves`:
//! a save that fails to load is moved aside (SV-01), and that must never happen to a committed fixture.
//!
//! Spike 1 bridge K3 adds `f2-sky-lab.sav`: sky-lab (a platform 1,800 px up, the ship parked on it) with a dent dug
//! into the platform, so the save holds the new critical `!sky` section. Written once, never rewritten, like F1.
//!
//! Spike 1 M3 run 5b (F2, the plan's SV-09) adds `f3-float-boat-flooding.sav`: the float-boat with a hole in its bow
//! hold, 2 s into flooding, so the save holds the critical `!floating` section. Written once, never rewritten.

use sa_client::session::{SaveOptions, Session};
use sa_net::PlayerInput;
use sa_save::SaveFile;
use sa_server::PLAYER_H;
use std::path::{Path, PathBuf};

/// The fixture's world name (its file is `<name>.sav`).
const F1_FIXTURE: &str = "f1-pieces3-sim2-ships1-ship-pad";
/// Spike 1 bridge K3: the first save holding the sky (`!sky` v1).
const F2_FIXTURE: &str = "f2-sky-lab";
/// Spike 1 M3 run 5b (F2): the first save holding ships' rooms and room water (`!floating` v1).
const F3_FIXTURE: &str = "f3-float-boat-flooding";

fn scenarios() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios")
}

/// Where the committed saves live: `crates/sa_save/tests/fixtures/`.
fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../sa_save/tests/fixtures")
}

/// A copy of fixture `name` in a fresh folder under `target/agent/test-saves/` (see the file header for why).
fn copy_of_fixture(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/agent/test-saves")
        .join(format!("frozen-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(
        sa_save::save_path(&fixtures(), name),
        sa_save::save_path(&dir, name),
    )
    .expect("the committed fixture exists");
    dir
}

/// Hold `input` for `ticks` ticks.
fn hold(s: &mut Session, input: PlayerInput, ticks: u32) {
    for _ in 0..ticks {
        s.step(input);
    }
}

/// Dig the floor just in front of our feet for `ticks` ticks (mining makes crumbs, some of which may fade).
fn dig_at_feet(s: &mut Session, ticks: u32) {
    let me = s.me();
    let input = PlayerInput {
        dig: true,
        aim_x: me.x - 6.0,
        aim_y: me.y + PLAYER_H as f64 + 3.0,
        ..Default::default()
    };
    hold(s, input, ticks);
}

/// The ship-pad world as the fixture freezes it: a dug crumb heap, then into the ship and up.
fn ship_pad_in_flight() -> Session {
    let (mut s, _) = Session::start(scenarios(), "ship-pad");
    hold(&mut s, PlayerInput::default(), 30);
    dig_at_feet(&mut s, 30);
    let right = PlayerInput {
        move_x: 1,
        ..Default::default()
    };
    hold(&mut s, right, 60);
    let press_e = PlayerInput {
        interact: true,
        ..Default::default()
    };
    hold(&mut s, press_e, 1);
    hold(&mut s, PlayerInput::default(), 1);
    let thrust = PlayerInput {
        thrust: true,
        ..Default::default()
    };
    hold(&mut s, thrust, 30);
    s
}

/// What the fixture must hold to be worth anything: every newer section with something in it.
fn assert_covers_every_newer_section(file: &SaveFile) {
    assert!(
        !file.ships.ships.is_empty() && !file.ships.crates.is_empty(),
        "a ship and its crate"
    );
    assert!(!file.ships.riders.is_empty(), "someone riding");
    assert!(
        file.pieces
            .pieces
            .iter()
            .any(|p| p.keep_body && p.motion.is_some()),
        "pieces v3: a piece that never settles, with its motion"
    );
    assert!(!file.sim.fades.is_empty(), "sim v2: crumbs that may fade");
}

#[test]
fn the_committed_current_format_save_still_loads_and_plays_on() {
    let dir = copy_of_fixture(F1_FIXTURE);
    let bytes = std::fs::read(sa_save::save_path(&dir, F1_FIXTURE)).unwrap();
    let (file, _) = SaveFile::from_bytes(&bytes).expect("today's format must keep loading");
    assert_covers_every_newer_section(&file);
    let (mut s, _) = Session::start(scenarios(), "default");
    let loaded = s.load_save(&dir, F1_FIXTURE).unwrap();
    // The only warning allowed is a newer world generator (untouched ground may then differ).
    assert!(
        loaded.warnings.iter().all(|w| w.contains("generator")),
        "{:?}",
        loaded.warnings
    );
    assert_eq!(s.tick_count(), file.sim.tick);
    assert_eq!(s.server_pieces().len(), file.pieces.pieces.len());
    assert!(s.riding(s.me().id).is_some(), "still in the seat");
    // And it plays on: nothing made or lost (every material but air, as in the v1 fixture's test).
    let totals = s.material_totals();
    hold(&mut s, PlayerInput::default(), 300);
    assert_eq!(s.material_totals()[1..], totals[1..]);
    sa_save::remove_save_files(&dir, F1_FIXTURE);
    let _ = std::fs::remove_dir(&dir);
}

/// Not a check: writes the current-format fixture (once). It refuses to overwrite it: a fixture rewritten by a newer
/// game proves nothing. Run with `cargo test -p sa_client --test frozen_saves -- --ignored write_the_f1_fixture`.
#[test]
#[ignore]
fn write_the_f1_fixture() {
    let path = sa_save::save_path(&fixtures(), F1_FIXTURE);
    assert!(
        !path.exists(),
        "{} exists: never rewrite a fixture",
        path.display()
    );
    let mut s = ship_pad_in_flight();
    let opts = SaveOptions {
        game_build: "fixture".into(),
        ..SaveOptions::default()
    };
    let file = s.save_file(&opts).unwrap();
    assert_covers_every_newer_section(&file);
    let bytes = file.to_bytes().unwrap();
    write_new(&path, &bytes);
    println!("wrote {} ({} bytes)", path.display(), bytes.len());
}

/// Spike 1 bridge K3: sky-lab with a dent dug into its platform, 1,800 px above the ground (so `!sky` holds it).
fn sky_lab_dug() -> Session {
    let (mut s, problems) = Session::start(scenarios(), "sky-lab");
    assert!(problems.is_none(), "{problems:?}");
    hold(&mut s, PlayerInput::default(), 30);
    dig_at_feet(&mut s, 20);
    hold(&mut s, PlayerInput::default(), 30);
    s
}

/// The sky fixture must hold the sky: a `!sky` section with the dug platform chunk in it.
fn assert_holds_the_sky(file: &SaveFile) {
    assert!(!file.sky.chunks.is_empty(), "!sky: the dug platform");
    assert!(
        file.sky
            .chunks
            .iter()
            .all(|c| c.cy < 0 && c.cells.len() == 4096)
    );
}

#[test]
fn the_committed_sky_save_still_loads_and_plays_on() {
    let dir = copy_of_fixture(F2_FIXTURE);
    let bytes = std::fs::read(sa_save::save_path(&dir, F2_FIXTURE)).unwrap();
    let (file, _) = SaveFile::from_bytes(&bytes).expect("the sky's format must keep loading");
    assert_holds_the_sky(&file);
    let (mut s, _) = Session::start(scenarios(), "default");
    let loaded = s.load_save(&dir, F2_FIXTURE).unwrap();
    assert!(
        loaded.warnings.iter().all(|w| w.contains("generator")),
        "{:?}",
        loaded.warnings
    );
    assert_eq!(s.tick_count(), file.sim.tick);
    assert!(s.sky_chunks_stored() >= file.sky.chunks.len());
    let totals = s.material_totals();
    hold(&mut s, PlayerInput::default(), 300);
    assert_eq!(s.material_totals()[1..], totals[1..]);
    sa_save::remove_save_files(&dir, F2_FIXTURE);
    let _ = std::fs::remove_dir(&dir);
}

/// Not a check: writes the sky fixture (once; it refuses to overwrite it). Run with
/// `cargo test -p sa_client --test frozen_saves -- --ignored write_the_f2_fixture`.
#[test]
#[ignore]
fn write_the_f2_fixture() {
    let path = sa_save::save_path(&fixtures(), F2_FIXTURE);
    assert!(
        !path.exists(),
        "{} exists: never rewrite a fixture",
        path.display()
    );
    let mut s = sky_lab_dug();
    let opts = SaveOptions {
        game_build: "fixture".into(),
        ..SaveOptions::default()
    };
    let file = s.save_file(&opts).unwrap();
    assert_holds_the_sky(&file);
    let bytes = file.to_bytes().unwrap();
    write_new(&path, &bytes);
    println!("wrote {} ({} bytes)", path.display(), bytes.len());
}

/// Spike 1 M3 run 5b (F2, the plan's SV-09 fixture): the float-boat settled in its basin, a hole cut in the bow
/// hold's wall, flooding for 2 s, so the save holds the critical `!floating` section (room water, a dug hole, water
/// still flowing).
fn float_boat_flooding() -> Session {
    use sa_net::{DebugCmd, FloatingCmd};
    let (mut s, problems) = Session::start(scenarios(), "float-boat");
    assert!(problems.is_none(), "{problems:?}");
    hold(&mut s, PlayerInput::default(), 600);
    let hole = FloatingCmd::OpenHole {
        ship: 0,
        bx: 0,
        by: 7,
    };
    s.debug(DebugCmd::Floating(hole));
    hold(&mut s, PlayerInput::default(), 120);
    s
}

/// The floating fixture must hold a ship's rooms with water in them.
fn assert_holds_room_water(file: &SaveFile) {
    let ship = file.floating.ships.first().expect("!floating: the boat");
    assert!(ship.water.iter().sum::<u32>() > 0, "room water");
    assert!(!ship.kinds.is_empty() && !ship.rooms.is_empty());
}

#[test]
fn the_committed_floating_save_still_loads_and_plays_on() {
    let dir = copy_of_fixture(F3_FIXTURE);
    let bytes = std::fs::read(sa_save::save_path(&dir, F3_FIXTURE)).unwrap();
    let (file, _) = SaveFile::from_bytes(&bytes).expect("the floating format must keep loading");
    assert_holds_room_water(&file);
    let (mut s, _) = Session::start(scenarios(), "default");
    let loaded = s.load_save(&dir, F3_FIXTURE).unwrap();
    assert!(
        loaded.warnings.iter().all(|w| w.contains("generator")),
        "{:?}",
        loaded.warnings
    );
    assert_eq!(s.tick_count(), file.sim.tick);
    let totals = s.material_totals(); // room water included (`Server::material_totals`)
    hold(&mut s, PlayerInput::default(), 300);
    assert_eq!(s.material_totals()[1..], totals[1..]);
    sa_save::remove_save_files(&dir, F3_FIXTURE);
    let _ = std::fs::remove_dir(&dir);
}

/// Not a check: writes the floating fixture (once; it refuses to overwrite it). Run with
/// `cargo test -p sa_client --test frozen_saves -- --ignored write_the_f3_fixture`.
#[test]
#[ignore]
fn write_the_f3_fixture() {
    let path = sa_save::save_path(&fixtures(), F3_FIXTURE);
    assert!(
        !path.exists(),
        "{} exists: never rewrite a fixture",
        path.display()
    );
    let mut s = float_boat_flooding();
    let opts = SaveOptions {
        game_build: "fixture".into(),
        ..SaveOptions::default()
    };
    let file = s.save_file(&opts).unwrap();
    assert_holds_room_water(&file);
    let bytes = file.to_bytes().unwrap();
    write_new(&path, &bytes);
    println!("wrote {} ({} bytes)", path.display(), bytes.len());
}

/// Write `bytes` to a file that must not exist yet.
fn write_new(path: &Path, bytes: &[u8]) {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .expect("a new file");
    f.write_all(bytes).unwrap();
}
