//! # Saves that couldn't be loaded: moved aside, never deleted (outside review SV-01, Hearty's choice Q-0023)
//!
//! **The problem this solves.** When a save fails to load (a newer build wrote it, or it's damaged), the game starts
//! a fresh world with the same name, and every quit saves that fresh world. The old code left the unloadable file
//! where it was, so the next saves rotated it into the backups (`.sav.1`, `.sav.2`…) and the fourth quit deleted it:
//! a real world lost without anyone doing anything wrong.
//!
//! **What happens now.** The file is renamed to `<name>.unloadable-<YYYY-MM-DD>.sav` (with `-2`, `-3`… if that name
//! is taken), and a note `<same name>.txt` beside it says why. Rotation only ever touches `<name>.sav.<n>`, so these
//! files are never rotated away or deleted by the game. To try one again (in a build that can read it), rename it back
//! to `<name>.sav`.
//!
//! ```text
//!  default.sav fails to load ──► default.unloadable-2026-12-17.sav  (+ default.unloadable-2026-12-17.txt: why)
//!                                 never touched again by the game
//! ```
//!
//! The date is the UTC date (no time-zone data without an extra crate), so a file kept early in the morning in
//! Australia can carry the day before's date.
//!
//! Reads and writes only inside the saves folder it's given.

use crate::file::{check_name, io, save_path};
use crate::format::SaveError;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The most same-day copies kept apart by `-2`, `-3`… (far more than anyone will make; a guard against looping).
const MAX_SAME_DAY: u32 = 999;

/// Move world `name`'s save in `dir` aside as `<name>.unloadable-<date>.sav` (see the file header), with a note beside
/// it saying `why` it couldn't be loaded. Returns the new path. Errors if there's no such save or the disk refuses
/// (then the save is still at `<name>.sav`, untouched).
pub fn keep_unloadable(dir: &Path, name: &str, why: &str) -> Result<PathBuf, SaveError> {
    check_name(name)?;
    let from = save_path(dir, name);
    if !from.is_file() {
        return Err(SaveError::NoSave(name.to_string()));
    }
    let to = free_unloadable_path(dir, name, &utc_date(now_unix_s()))?;
    // WHY check-then-rename is safe enough: only this game writes here, one save at a time, and the name was free.
    fs::rename(&from, &to).map_err(io)?;
    // The note is a courtesy: if it can't be written, the save itself is still safe.
    let _ = fs::write(to.with_extension("txt"), note_text(name, why));
    Ok(to)
}

/// The first unused `<name>.unloadable-<day>[-n].sav` in `dir`.
fn free_unloadable_path(dir: &Path, name: &str, day: &str) -> Result<PathBuf, SaveError> {
    (1..=MAX_SAME_DAY)
        .map(|n| {
            let suffix = if n == 1 {
                String::new()
            } else {
                format!("-{n}")
            };
            dir.join(format!("{name}.unloadable-{day}{suffix}.sav"))
        })
        .find(|p| !p.exists())
        .ok_or_else(|| SaveError::Io(format!("too many unloadable copies of '{name}' today")))
}

/// What the note beside a kept save says (plain words, for whoever opens the folder).
fn note_text(name: &str, why: &str) -> String {
    format!(
        "Stars Above kept this save because it couldn't be loaded:\n  {why}\n\n\
         The game never deletes this file. To try it again (for example in the newer build that made it),\n\
         rename it back to {name}.sav (move the current {name}.sav out of the way first).\n"
    )
}

/// Seconds since 1970 now (0 if the clock is before that).
fn now_unix_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// `YYYY-MM-DD` (UTC) for a time in seconds since 1970. The calendar maths is Howard Hinnant's public-domain
/// `civil_from_days` (http://howardhinnant.github.io/date_algorithms.html): days are counted in 400-year "eras"
/// starting on 1 March, so leap days fall at the end of each year and need no special case.
pub(crate) fn utc_date(unix_s: u64) -> String {
    let z = (unix_s / 86_400) as i64 + 719_468; // days since 0000-03-01
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097); // day of the era, 0..146096
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // year of the era
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // day of the year (from 1 March)
    let mp = (5 * doy + 2) / 153; // month, March = 0
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::{backup_path, write_save};

    /// A fresh, empty folder for one test, under the workspace's `target/` (never `saves/`).
    fn test_dir(name: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/agent/test-saves")
            .join(format!("unloadable-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for f in fs::read_dir(&dir).unwrap().flatten() {
            let _ = fs::remove_file(f.path());
        }
        dir
    }

    fn done(dir: &Path) {
        for f in fs::read_dir(dir).unwrap().flatten() {
            let _ = fs::remove_file(f.path());
        }
        let _ = fs::remove_dir(dir);
    }

    #[test]
    fn dates_are_right_including_leap_days() {
        assert_eq!(utc_date(0), "1970-01-01");
        assert_eq!(utc_date(951_782_400), "2000-02-29");
        assert_eq!(utc_date(1_800_000_000), "2027-01-15");
        assert_eq!(utc_date(1_798_761_600 - 1), "2026-12-31");
        assert_eq!(utc_date(1_798_761_600), "2027-01-01");
    }

    #[test]
    fn a_kept_save_gets_a_clear_name_a_note_and_never_clashes() {
        let dir = test_dir("names");
        let today = utc_date(now_unix_s());
        let mut kept = Vec::new();
        for i in 0..3u8 {
            fs::write(save_path(&dir, "w"), [i]).unwrap();
            kept.push(keep_unloadable(&dir, "w", "a newer build made it").unwrap());
        }
        let names: Vec<String> = kept
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            [
                format!("w.unloadable-{today}.sav"),
                format!("w.unloadable-{today}-2.sav"),
                format!("w.unloadable-{today}-3.sav"),
            ]
        );
        for (i, p) in kept.iter().enumerate() {
            assert_eq!(fs::read(p).unwrap(), [i as u8], "each kept exactly");
            let note = fs::read_to_string(p.with_extension("txt")).unwrap();
            assert!(note.contains("a newer build made it") && note.contains("w.sav"));
        }
        assert!(!save_path(&dir, "w").exists(), "moved, not copied");
        done(&dir);
    }

    #[test]
    fn saving_and_rotating_never_touch_a_kept_save() {
        let dir = test_dir("rotate");
        fs::write(save_path(&dir, "w"), b"REAL WORLD").unwrap();
        let kept = keep_unloadable(&dir, "w", "damaged").unwrap();
        for i in 0..25u8 {
            write_save(&dir, "w", &[i], 3).unwrap();
        }
        assert_eq!(fs::read(&kept).unwrap(), b"REAL WORLD");
        assert!(backup_path(&dir, "w", 3).exists() && !backup_path(&dir, "w", 4).exists());
        assert_eq!(
            keep_unloadable(&dir, "nothing", "x"),
            Err(SaveError::NoSave("nothing".into()))
        );
        done(&dir);
    }
}
