//! # Saves on disk: written safely, with backups
//!
//! A world called `default` lives in `saves/default.sav` (next to `run.cmd`), with up to [`MAX_BACKUPS`] older copies
//! beside it: `default.sav.1` (the one before), `default.sav.2`, … `saves/last.txt` names the world saved last, so
//! `run.cmd` can carry on where you stopped.
//!
//! **Writing never leaves you without a good save** ([`write_save`]; outside review SV-02, 17 Dec 2026):
//!
//! ```text
//!  1. write the new save to default.sav.tmp and flush it to the disk (a crash here: the old saves are untouched)
//!  2. shift the backups: default.sav.2 → .sav.3, .sav.1 → .sav.2 (oldest beyond "keep" deleted); default.sav stays
//!  3. default.sav.1 becomes a second name for default.sav (a hard link; a copy where links aren't possible)
//!  4. rename default.sav.tmp → default.sav, which REPLACES it in one step (retried a few times if Windows says
//!     "in use": a virus scanner or the search indexer often holds a brand-new file for a moment)
//! ```
//! WHY this order: at every moment `default.sav` exists. The old order moved `default.sav` away before renaming the
//! new one in, so a failed or interrupted rename left no `.sav` at all and the game started a fresh world over it.
//! If a `.sav.tmp` is ever found without a `.sav` beside it (left by an older build, or a crash), reading or writing
//! that world first puts it back ([`recover_temp`]), so the newest save is never overwritten.
//!
//! A save that fails to *load* is moved aside, never deleted: see `unloadable.rs` (outside review SV-01).
//!
//! **Names** are plain words (letters, digits, `-` and `_`), like scenario names, so a world's name can never point
//! outside the saves folder.

use crate::format::{SaveError, SaveFile};
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The most backups the "keep backups" setting allows (older ones are deleted when a save is written).
pub const MAX_BACKUPS: u32 = 20;

/// How many times the final rename is tried when Windows says the file is in use, and the wait between tries.
/// WHY: a virus scanner or the search indexer often opens a brand-new file for a few milliseconds; five tries 50 ms
/// apart (a quarter of a second at most) rides that out without making a real failure slow to report.
const RENAME_TRIES: u32 = 5;
const RENAME_WAIT: Duration = Duration::from_millis(50);

/// The file that names the world saved last.
const LAST_FILE: &str = "last.txt";

/// Is `name` a usable world name? Letters, digits, `-` and `_`, 1 to 64 characters.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// `<dir>/<name>.sav`.
pub fn save_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.sav"))
}

/// `<dir>/<name>.sav.<n>`: the n-th backup (1 = the one before the current save).
pub fn backup_path(dir: &Path, name: &str, n: u32) -> PathBuf {
    dir.join(format!("{name}.sav.{n}"))
}

/// `<dir>/<name>.sav.tmp`: where a new save is written before it replaces the old one.
pub(crate) fn temp_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.sav.tmp"))
}

pub(crate) fn io(e: std::io::Error) -> SaveError {
    SaveError::Io(e.to_string())
}

pub(crate) fn check_name(name: &str) -> Result<(), SaveError> {
    if valid_name(name) {
        Ok(())
    } else {
        Err(SaveError::Io(format!(
            "'{name}' isn't a valid world name (use letters, digits, - and _)"
        )))
    }
}

/// Write `bytes` as world `name`'s save in `dir`, keeping `keep_backups` older copies (see the file header for the
/// order and why). The folder is made if needed. `keep_backups` above [`MAX_BACKUPS`] counts as the maximum. If it
/// fails part way, `<name>.sav` still holds the previous save.
pub fn write_save(
    dir: &Path,
    name: &str,
    bytes: &[u8],
    keep_backups: u32,
) -> Result<(), SaveError> {
    check_name(name)?;
    fs::create_dir_all(dir).map_err(io)?;
    // A newest save stranded in `.tmp` by a crash is put back first, so step 1 can't overwrite it.
    recover_temp(dir, name);
    let tmp = temp_path(dir, name);
    write_synced(&tmp, bytes)?;
    let keep = keep_backups.min(MAX_BACKUPS);
    shift_backups(dir, name, keep)?;
    if keep > 0 {
        current_becomes_first_backup(dir, name)?;
    }
    replace_with_retries(&tmp, &save_path(dir, name))?;
    sync_folder(dir);
    Ok(())
}

/// Step 1: the whole file written and flushed to the disk before anything else is touched.
fn write_synced(path: &Path, bytes: &[u8]) -> Result<(), SaveError> {
    let mut f = fs::File::create(path).map_err(io)?;
    f.write_all(bytes).map_err(io)?;
    f.sync_all().map_err(io)
}

/// Step 2: make room for one more backup by moving each one a number up (`.sav.1` → `.sav.2`…), deleting anything
/// past `keep` (the setting may have been lowered since those were made). `<name>.sav` itself is never touched here.
/// With `keep` = 0 every backup goes.
fn shift_backups(dir: &Path, name: &str, keep: u32) -> Result<(), SaveError> {
    // The oldest kept backup's slot is emptied for the one moving up into it, and anything past `keep` goes too.
    for n in keep.max(1)..=MAX_BACKUPS {
        let p = backup_path(dir, name, n);
        if p.exists() {
            fs::remove_file(&p).map_err(io)?;
        }
    }
    for n in (1..keep).rev() {
        let from = backup_path(dir, name, n);
        if from.exists() {
            fs::rename(&from, backup_path(dir, name, n + 1)).map_err(io)?;
        }
    }
    Ok(())
}

/// Step 3: `.sav.1` becomes the current save, while `.sav` stays where it is. WHY a hard link: it's instant and
/// takes no space, and once step 4 replaces `.sav`, the old save simply lives on under its other name. Drives
/// without hard links (FAT USB sticks) get a copy instead.
fn current_becomes_first_backup(dir: &Path, name: &str) -> Result<(), SaveError> {
    let current = save_path(dir, name);
    if !current.exists() {
        return Ok(()); // the world's first save: nothing to back up
    }
    let first = backup_path(dir, name, 1);
    if fs::hard_link(&current, &first).is_ok() {
        return Ok(());
    }
    fs::copy(&current, &first).map(|_| ()).map_err(io)
}

/// Step 4: rename `tmp` over `to` in one step (on Windows and Linux alike, a rename replaces the old file
/// atomically, so `to` always exists). Retried while Windows says the file is in use (see [`RENAME_TRIES`]).
fn replace_with_retries(tmp: &Path, to: &Path) -> Result<(), SaveError> {
    let mut tries = 1;
    loop {
        match rename_once(tmp, to) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == ErrorKind::PermissionDenied && tries < RENAME_TRIES => {
                tries += 1;
                std::thread::sleep(RENAME_WAIT);
            }
            Err(e) => return Err(io(e)),
        }
    }
}

/// One try at the final rename. (Test builds can make it fail on purpose: `tests::fail_next_renames`.)
fn rename_once(tmp: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    tests::injected_rename_failure()?;
    fs::rename(tmp, to)
}

/// After the rename, tell the disk to keep the folder's new list of names too (Linux and macOS need this for the
/// rename itself to survive a power cut; Windows can't open a folder this way and doesn't need it). Best effort.
fn sync_folder(dir: &Path) {
    #[cfg(unix)]
    if let Ok(d) = fs::File::open(dir) {
        let _ = d.sync_all();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

/// If world `name` has no `<name>.sav` but a `<name>.sav.tmp` holding a whole save (a crash or power cut in the
/// middle of saving left it, or an older build's write order did), rename it to `<name>.sav` and return a sentence
/// saying so. A `.tmp` that is only half written (damaged, or not a save at all) is left alone and None returned.
/// [`read_save`] and [`write_save`] call this first, so the newest save is never lost or overwritten.
pub fn recover_temp(dir: &Path, name: &str) -> Option<String> {
    let (sav, tmp) = (save_path(dir, name), temp_path(dir, name));
    if !valid_name(name) || sav.exists() || !tmp.is_file() {
        return None;
    }
    let bytes = fs::read(&tmp).ok()?;
    // WHY "complete" and not "loads": a newer build's save in `.tmp` is whole but this build can't read it. It's
    // still put back, so the load fails and keeps it aside (`unloadable.rs`) instead of the next save overwriting it.
    if let Err(SaveError::Damaged(_) | SaveError::NotASave) = SaveFile::from_bytes(&bytes) {
        return None;
    }
    fs::rename(&tmp, &sav).ok()?;
    Some(format!(
        "world '{name}' was found in an unfinished save ({name}.sav.tmp, left by a crash or power cut while saving) and put back as {name}.sav"
    ))
}

/// Read world `name`'s save from `dir` (just the bytes; [`crate::SaveFile::from_bytes`] reads them). A newest save
/// stranded in `.sav.tmp` is put back first ([`recover_temp`]).
pub fn read_save(dir: &Path, name: &str) -> Result<Vec<u8>, SaveError> {
    check_name(name)?;
    recover_temp(dir, name);
    let path = save_path(dir, name);
    if !path.exists() {
        return Err(SaveError::NoSave(name.to_string()));
    }
    fs::read(&path).map_err(io)
}

/// The size and date of world `name`'s save, if there is one (for the F5 World tab).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveFileInfo {
    pub bytes: u64,
    pub modified: SystemTime,
}

/// Size and date of `<dir>/<name>.sav`; None if there's no such save.
pub fn file_info(dir: &Path, name: &str) -> Option<SaveFileInfo> {
    let m = fs::metadata(save_path(dir, name)).ok()?;
    Some(SaveFileInfo {
        bytes: m.len(),
        modified: m.modified().ok()?,
    })
}

/// The world saved last (`<dir>/last.txt`), if it names a valid world.
pub fn read_last(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(dir.join(LAST_FILE)).ok()?;
    let name = text.trim().to_string();
    valid_name(&name).then_some(name)
}

/// Remember `name` as the world saved last.
pub fn write_last(dir: &Path, name: &str) -> Result<(), SaveError> {
    check_name(name)?;
    fs::create_dir_all(dir).map_err(io)?;
    fs::write(dir.join(LAST_FILE), format!("{name}\n")).map_err(io)
}

/// Delete world `name`'s save, its temp file and every backup (one file at a time; the folder stays). For tests and
/// the harness, which save into their own folders; the game itself never deletes a save.
pub fn remove_save_files(dir: &Path, name: &str) {
    if !valid_name(name) {
        return;
    }
    let _ = fs::remove_file(save_path(dir, name));
    let _ = fs::remove_file(temp_path(dir, name));
    for n in 1..=MAX_BACKUPS {
        let _ = fs::remove_file(backup_path(dir, name, n));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::SaveFile;
    use crate::format::tests::sample;

    /// A fresh, empty folder for one test, under the workspace's `target/` (never `saves/`).
    fn test_dir(name: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/agent/test-saves")
            .join(format!("{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for f in fs::read_dir(&dir).unwrap().flatten() {
            let _ = fs::remove_file(f.path());
        }
        dir
    }

    /// Every file in `dir`, by name, sorted.
    fn files(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    fn done(dir: &Path) {
        for f in fs::read_dir(dir).unwrap().flatten() {
            let _ = fs::remove_file(f.path());
        }
        let _ = fs::remove_dir(dir);
    }

    #[test]
    fn rotation_keeps_exactly_n_backups_newest_first() {
        let dir = test_dir("rotate");
        for i in 0..6u8 {
            write_save(&dir, "w", &[i], 3).unwrap();
        }
        assert_eq!(files(&dir), ["w.sav", "w.sav.1", "w.sav.2", "w.sav.3"]);
        assert_eq!(fs::read(save_path(&dir, "w")).unwrap(), [5]);
        for n in 1..=3 {
            assert_eq!(
                fs::read(backup_path(&dir, "w", n)).unwrap(),
                [5 - n as u8],
                "backup {n} is the save {n} before"
            );
        }
        // Lowering "keep" deletes the backups past it on the next save.
        write_save(&dir, "w", &[6], 1).unwrap();
        assert_eq!(files(&dir), ["w.sav", "w.sav.1"]);
        assert_eq!(fs::read(backup_path(&dir, "w", 1)).unwrap(), [5]);
        // 0 = no backups at all.
        write_save(&dir, "w", &[7], 0).unwrap();
        assert_eq!(files(&dir), ["w.sav"]);
        assert_eq!(fs::read(save_path(&dir, "w")).unwrap(), [7]);
        done(&dir);
    }

    #[test]
    fn a_save_written_and_read_back_is_the_same() {
        let dir = test_dir("roundtrip");
        let s = sample();
        write_save(&dir, "collapse-lab", &s.to_bytes().unwrap(), 3).unwrap();
        let bytes = read_save(&dir, "collapse-lab").unwrap();
        assert_eq!(SaveFile::from_bytes(&bytes).unwrap().0, s);
        let info = file_info(&dir, "collapse-lab").unwrap();
        assert_eq!(info.bytes, bytes.len() as u64);
        assert_eq!(
            files(&dir),
            ["collapse-lab.sav"],
            "no temp file left behind"
        );
        assert_eq!(
            read_save(&dir, "nothing-here"),
            Err(SaveError::NoSave("nothing-here".into()))
        );
        done(&dir);
    }

    #[test]
    fn last_txt_names_the_world_saved_last() {
        let dir = test_dir("last");
        assert_eq!(read_last(&dir), None);
        write_last(&dir, "test-bench").unwrap();
        assert_eq!(read_last(&dir).as_deref(), Some("test-bench"));
        fs::write(dir.join("last.txt"), "../../evil\n").unwrap();
        assert_eq!(read_last(&dir), None, "a bad name is ignored");
        done(&dir);
    }

    // --- SV-02 (outside review, 17 Dec 2026): the write path must never leave the folder without a `.sav` ---------

    thread_local! {
        /// Test hook: how many of this thread's next final renames (`.sav.tmp` → `.sav`) fail, and with which kind
        /// of error. WHY thread-local: tests run in parallel threads, and each must only break its own saves.
        static FAIL_RENAMES: std::cell::Cell<(u32, std::io::ErrorKind)> =
            const { std::cell::Cell::new((0, std::io::ErrorKind::Other)) };
    }

    /// Make this thread's next `times` final renames fail with `kind` (`PermissionDenied` is what Windows gives
    /// while a virus scanner or the search indexer holds the new file for a moment).
    fn fail_next_renames(times: u32, kind: std::io::ErrorKind) {
        FAIL_RENAMES.with(|f| f.set((times, kind)));
    }

    /// Called by the final rename (test builds only): fails if a test asked for it.
    pub(super) fn injected_rename_failure() -> std::io::Result<()> {
        FAIL_RENAMES.with(|f| {
            let (left, kind) = f.get();
            if left == 0 {
                return Ok(());
            }
            f.set((left - 1, kind));
            Err(std::io::Error::new(kind, "test: rename refused"))
        })
    }

    #[test]
    fn a_file_held_open_for_a_moment_is_waited_for() {
        // Windows says "access denied" while a virus scanner looks at the new file: two refusals are ridden out.
        let dir = test_dir("rename-retry");
        write_save(&dir, "w", b"PREVIOUS", 3).unwrap();
        fail_next_renames(2, std::io::ErrorKind::PermissionDenied);
        write_save(&dir, "w", b"NEWEST", 3).unwrap();
        assert_eq!(read_save(&dir, "w").unwrap(), b"NEWEST");
        assert_eq!(fs::read(backup_path(&dir, "w", 1)).unwrap(), b"PREVIOUS");
        done(&dir);
    }

    #[test]
    fn a_half_written_temp_file_is_never_promoted() {
        // A crash in the middle of step 1 leaves half a save in `.tmp`: it must not replace anything.
        let dir = test_dir("half-tmp");
        let whole = sample_bytes(b"WHOLE");
        fs::write(temp_path(&dir, "w"), &whole[..whole.len() / 2]).unwrap();
        assert_eq!(recover_temp(&dir, "w"), None);
        assert_eq!(read_save(&dir, "w"), Err(SaveError::NoSave("w".into())));
        // And with a good `.sav` beside a whole `.tmp`, the `.sav` wins (only a missing `.sav` is replaced).
        write_save(&dir, "w", &sample_bytes(b"CURRENT"), 3).unwrap();
        fs::write(temp_path(&dir, "w"), &whole).unwrap();
        assert_eq!(recover_temp(&dir, "w"), None);
        assert_eq!(read_save(&dir, "w").unwrap(), sample_bytes(b"CURRENT"));
        done(&dir);
    }

    #[test]
    fn a_failed_final_rename_leaves_the_previous_save_in_place() {
        // The rename that puts the new save in place fails (and keeps failing, so no retry can save it): the
        // folder must still hold a `.sav`, and it must be the previous save, so the game can load it next time.
        let dir = test_dir("rename-fails");
        write_save(&dir, "w", b"PREVIOUS", 3).unwrap();
        fail_next_renames(100, std::io::ErrorKind::Other);
        assert!(
            write_save(&dir, "w", b"NEWEST", 3).is_err(),
            "the save says it failed"
        );
        fail_next_renames(0, std::io::ErrorKind::Other);
        assert_eq!(
            read_save(&dir, "w").unwrap(),
            b"PREVIOUS",
            "{:?}",
            files(&dir)
        );
        done(&dir);
    }

    #[test]
    fn a_crash_before_the_final_rename_keeps_the_newest_save() {
        // The state a crash (or power cut) between writing `.sav.tmp` and renaming it leaves with the OLD write
        // order: the newest save only in `.sav.tmp`, no `.sav`. Reading must find it, not start a fresh world.
        let dir = test_dir("crash");
        write_save(&dir, "w", &sample_bytes(b"OLDER"), 3).unwrap();
        write_save(&dir, "w", &sample_bytes(b"PREVIOUS"), 3).unwrap();
        let newest = sample_bytes(b"NEWEST");
        fs::write(temp_path(&dir, "w"), &newest).unwrap();
        fs::rename(backup_path(&dir, "w", 1), backup_path(&dir, "w", 2)).unwrap();
        fs::rename(save_path(&dir, "w"), backup_path(&dir, "w", 1)).unwrap();
        assert_eq!(read_save(&dir, "w").unwrap(), newest, "{:?}", files(&dir));
        assert!(save_path(&dir, "w").exists(), "promoted back to w.sav");
        // And the next save keeps it as the first backup instead of overwriting it.
        write_save(&dir, "w", &sample_bytes(b"FRESH"), 3).unwrap();
        assert_eq!(fs::read(backup_path(&dir, "w", 1)).unwrap(), newest);
        done(&dir);
    }

    /// A real (readable) save whose build name is `tag`, so tests can tell saves apart by their bytes.
    fn sample_bytes(tag: &[u8]) -> Vec<u8> {
        let mut s = sample();
        s.info.game_build = String::from_utf8_lossy(tag).into_owned();
        s.to_bytes().unwrap()
    }

    #[test]
    fn names_can_never_leave_the_folder() {
        assert!(valid_name("default") && valid_name("seam-tower") && valid_name("a_b9"));
        for bad in ["", "../x", "a/b", "a\\b", "c:", "x.sav", "with space"] {
            assert!(!valid_name(bad), "{bad}");
        }
        let dir = test_dir("names");
        assert!(write_save(&dir, "../oops", &[1], 3).is_err());
        assert!(files(&dir).is_empty());
        done(&dir);
    }
}
