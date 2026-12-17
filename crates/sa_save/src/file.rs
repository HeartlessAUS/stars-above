//! # Saves on disk: written safely, with backups
//!
//! A world called `default` lives in `saves/default.sav` (next to `run.cmd`), with up to [`MAX_BACKUPS`] older copies
//! beside it: `default.sav.1` (the one before), `default.sav.2`, … `saves/last.txt` names the world saved last, so
//! `run.cmd` can carry on where you stopped.
//!
//! **Writing never leaves you without a good save** ([`write_save`]):
//!
//! ```text
//!  1. write the new save to default.sav.tmp (a crash here: the old saves are untouched)
//!  2. rotate: default.sav.2 → .sav.3, .sav.1 → .sav.2, default.sav → .sav.1 (oldest beyond "keep" deleted)
//!  3. rename default.sav.tmp → default.sav
//! ```
//! A crash between 2 and 3 leaves the newest save in `.sav.tmp` and the previous one in `.sav.1`: nothing is lost.
//!
//! **Names** are plain words (letters, digits, `-` and `_`), like scenario names, so a world's name can never point
//! outside the saves folder.

use crate::format::SaveError;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The most backups the "keep backups" setting allows (older ones are deleted when a save is written).
pub const MAX_BACKUPS: u32 = 20;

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
fn temp_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.sav.tmp"))
}

fn io(e: std::io::Error) -> SaveError {
    SaveError::Io(e.to_string())
}

fn check_name(name: &str) -> Result<(), SaveError> {
    if valid_name(name) {
        Ok(())
    } else {
        Err(SaveError::Io(format!(
            "'{name}' isn't a valid world name (use letters, digits, - and _)"
        )))
    }
}

/// Write `bytes` as world `name`'s save in `dir`, keeping `keep_backups` older copies (see the file header). The
/// folder is made if needed. `keep_backups` above [`MAX_BACKUPS`] counts as the maximum.
pub fn write_save(
    dir: &Path,
    name: &str,
    bytes: &[u8],
    keep_backups: u32,
) -> Result<(), SaveError> {
    check_name(name)?;
    fs::create_dir_all(dir).map_err(io)?;
    let tmp = temp_path(dir, name);
    {
        // Written and flushed to the disk before anything else is touched.
        let mut f = fs::File::create(&tmp).map_err(io)?;
        f.write_all(bytes).map_err(io)?;
        f.sync_all().map_err(io)?;
    }
    rotate(dir, name, keep_backups.min(MAX_BACKUPS))?;
    fs::rename(&tmp, save_path(dir, name)).map_err(io)
}

/// Step 2 of writing: make room for the new save by moving each backup one number up and the current save to
/// `.sav.1`, deleting anything past `keep`. With `keep` = 0 nothing is kept (the new save simply replaces the old).
fn rotate(dir: &Path, name: &str, keep: u32) -> Result<(), SaveError> {
    // The oldest kept backup's slot is emptied for the one moving up into it, and anything past `keep` goes too (the
    // setting may have been lowered since those were made).
    for n in keep.max(1)..=MAX_BACKUPS {
        let p = backup_path(dir, name, n);
        if p.exists() {
            fs::remove_file(&p).map_err(io)?;
        }
    }
    if keep == 0 {
        return Ok(());
    }
    for n in (1..keep).rev() {
        let from = backup_path(dir, name, n);
        if from.exists() {
            fs::rename(&from, backup_path(dir, name, n + 1)).map_err(io)?;
        }
    }
    let current = save_path(dir, name);
    if current.exists() {
        fs::rename(&current, backup_path(dir, name, 1)).map_err(io)?;
    }
    Ok(())
}

/// Read world `name`'s save from `dir` (just the bytes; [`crate::SaveFile::from_bytes`] reads them).
pub fn read_save(dir: &Path, name: &str) -> Result<Vec<u8>, SaveError> {
    check_name(name)?;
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
