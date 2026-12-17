//! # Save protection (outside review, 17 Dec 2026: SV-01, SV-02, SV-03): a world on disk is never destroyed
//!
//! **What this checks, in plain words.** Hearty's real worlds live in `saves/`. During Spike 1 several builds (the
//! playable one and the builders' test builds) share that folder, so a save one build can't read is a normal event,
//! not a freak accident. These tests prove that whatever goes wrong while loading, the file on disk survives:
//! - **SV-01**: a save that fails to load is moved aside to `<name>.unloadable-<date>.sav` and is never rotated away,
//!   however many times the fresh world that replaced it is saved (Hearty's choice, Q-0023 option 1).
//! - A save that couldn't be *read* at all (the disk said no) pauses saving under that name, so the fresh world can't
//!   be written over it.
//! - **SV-03**: a save that loaded with a part skipped (a newer build wrote it) is never saved over by this build.
//!
//! Run with `cargo test -p sa_client --test save_protection`. Saves go to `target/agent/test-saves/protect-*`, never
//! `saves/`.

use sa_client::session::{SaveOptions, Session};
use sa_net::PlayerInput;
use std::path::{Path, PathBuf};

fn scenarios() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios")
}

/// A fresh, empty saves folder for one test under `target/agent/test-saves/` (emptied one file at a time).
fn saves_dir(test: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/agent/test-saves")
        .join(format!("protect-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    for f in std::fs::read_dir(&d).unwrap().flatten() {
        let p = f.path();
        if p.is_dir() {
            let _ = std::fs::remove_dir(&p); // the "unreadable save" test makes an empty folder
        } else {
            let _ = std::fs::remove_file(&p);
        }
    }
    d
}

/// Every file's bytes in `dir` (to ask "are these exact bytes still anywhere on disk?").
fn all_files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            (name, std::fs::read(e.path()).unwrap())
        })
        .collect()
}

/// A real `default` world, played for a moment and saved in `dir`; returns its bytes on disk.
fn a_saved_world(dir: &Path) -> Vec<u8> {
    let (mut s, _) = Session::start(scenarios(), "default");
    for _ in 0..30 {
        s.step(PlayerInput::default());
    }
    s.save(dir, &SaveOptions::default()).unwrap();
    std::fs::read(sa_save::save_path(dir, "default")).unwrap()
}

/// Stamp "save format 2" into a save's header: what a newer build's save looks like to this one.
fn made_by_a_newer_build(dir: &Path) -> Vec<u8> {
    let path = sa_save::save_path(dir, "default");
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[8..12].copy_from_slice(&2u32.to_le_bytes());
    std::fs::write(&path, &bytes).unwrap();
    bytes
}

#[test]
fn a_save_that_wont_load_survives_any_number_of_saves() {
    // run.cmd with "continue your last save": the load fails, a fresh `default` starts, and every quit saves it.
    // With keep 3 backups the old code pushed the real world out of the backups on the 4th quit (review SV-01).
    let dir = saves_dir("unloadable");
    a_saved_world(&dir);
    let real = made_by_a_newer_build(&dir);
    let opts = SaveOptions::default();
    let mut saves = 0;
    let mut first_error = String::new();
    for run in 0..5 {
        let (mut s, loaded) = Session::start_from_save(scenarios(), &dir, "default");
        if run == 0 {
            first_error = loaded.expect_err("a newer build's save can't load here");
        }
        for _ in 0..5 {
            s.step(PlayerInput::default());
            s.save(&dir, &opts).unwrap();
            saves += 1;
            let kept = all_files(&dir).into_iter().any(|(_, b)| b == real);
            assert!(kept, "the real world was destroyed after {saves} saves");
        }
    }
    assert!(
        first_error.contains("unloadable"),
        "the player is told where it went: {first_error}"
    );
    let kept: Vec<String> = all_files(&dir)
        .into_iter()
        .filter(|(_, b)| *b == real)
        .map(|(n, _)| n)
        .collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!(
        kept[0].starts_with("default.unloadable-") && kept[0].ends_with(".sav"),
        "kept under a clear name: {kept:?}"
    );
}

#[test]
fn a_save_the_disk_wont_let_us_read_is_never_saved_over() {
    // The read itself fails (here: `default.sav` is a folder, which every OS refuses to read as a file; in real
    // life a file locked for a moment). The file may be fine, so it stays where it is, and saving under that name
    // is refused until the game is restarted, so the fresh world can't replace it.
    let dir = saves_dir("io");
    std::fs::create_dir_all(sa_save::save_path(&dir, "default")).unwrap();
    let (mut s, loaded) = Session::start_from_save(scenarios(), &dir, "default");
    assert!(loaded.is_err());
    s.step(PlayerInput::default());
    let e = s
        .save(&dir, &SaveOptions::default())
        .expect_err("saving over a save we couldn't read is refused");
    assert!(e.contains("couldn't be read"), "says why: {e}");
    assert!(
        sa_save::save_path(&dir, "default").is_dir(),
        "left exactly where it was"
    );
    let _ = std::fs::remove_dir(sa_save::save_path(&dir, "default"));
}

#[test]
fn a_save_loaded_with_a_part_skipped_is_never_saved_over() {
    // SV-03: a newer build wrote `pieces` at version 4. This build loads the rest (with a warning), but saving the
    // world here would write it WITHOUT its pieces, so saving over that file is refused, and the bytes stay as they
    // were. A part this build has never heard of counts the same.
    let dir = saves_dir("skipped");
    let saved = a_saved_world(&dir);
    let path = sa_save::save_path(&dir, "default");
    for newer in [
        sa_save::with_section_version(&saved, "pieces", 4).unwrap(),
        sa_save::with_extra_section(&saved, "water", 1, vec![1, 2, 3]).unwrap(),
    ] {
        std::fs::write(&path, &newer).unwrap();
        let (mut s, loaded) = Session::start_from_save(scenarios(), &dir, "default");
        let report = loaded.expect("loads, with a warning");
        assert!(!report.warnings.is_empty());
        s.step(PlayerInput::default());
        let e = s
            .save(&dir, &SaveOptions::default())
            .expect_err("saving over a partly read save is refused");
        assert!(e.contains("newer build"), "says why: {e}");
        assert_eq!(
            std::fs::read(&path).unwrap(),
            newer,
            "the file is untouched"
        );
        assert!(s.save_paused().is_some(), "F5 World can say so too");
    }
}

#[test]
fn a_save_with_a_critical_part_this_build_doesnt_know_is_kept_aside() {
    // SV-03 rule 1: a part tagged "!…" must not be left out, so the load is refused and the save kept aside (SV-01).
    let dir = saves_dir("critical");
    let saved = a_saved_world(&dir);
    let newer = sa_save::with_extra_section(&saved, "!rooms", 1, vec![7; 16]).unwrap();
    std::fs::write(sa_save::save_path(&dir, "default"), &newer).unwrap();
    let (mut s, loaded) = Session::start_from_save(scenarios(), &dir, "default");
    let e = loaded.expect_err("refused");
    assert!(e.contains("'!rooms'") && e.contains("unloadable"), "{e}");
    s.step(PlayerInput::default());
    s.save(&dir, &SaveOptions::default()).unwrap();
    assert!(
        all_files(&dir).into_iter().any(|(_, b)| b == newer),
        "kept, byte for byte"
    );
}
