//! The **build stamp** (idea I-0055): which build of the game is running, and whether newer code exists.
//!
//! Why: the game can't be replaced while it's running (Windows locks the .exe), so after an agent changes the code,
//! Hearty could keep testing the old build without knowing. The F3 overlay now says `build 5014735, built 12 min
//! ago`, and once a minute the game checks whether newer code has been committed since. If so, it shows a hint to
//! restart. **It never restarts by itself.**
//!
//! - The commit is stamped in when the game is compiled (`apps/mq_client/build.rs`, using [`crate::git_head`]).
//! - "Built … ago" comes from the program file's own date, so it's right even if only a library crate changed.
//! - The check reads two small files in `.git`, plus the dates of the code files (about 100), so it costs nothing
//!   noticeable once a minute.
//!
//! **A new commit only counts if code changed after this program was built** ([`CODE_PATHS`]). Agents commit notes
//! all the time, and a notes-only commit used to show the hint for nothing; so did committing code this build
//! already had (it was built before the commit). Both found in a real-window check (review V-0006). Work an agent
//! hasn't committed yet never shows the hint: it may be half done.

use crate::git_head;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// How often (seconds) to look for newer code.
pub const CHECK_EVERY_S: f64 = 60.0;

/// What counts as the game's code, relative to the project root: Rust and Cargo files in these folders, and the
/// workspace's own Cargo files. Not `data/` or `scenarios/` (the game reads those while it runs; materials reload by
/// themselves) and not `notes/`.
pub const CODE_PATHS: [&str; 5] = ["crates", "apps", "bench", "Cargo.toml", "Cargo.lock"];

/// What's known about the running build.
pub struct BuildStamp {
    /// Short commit hash stamped in at compile time ("unknown" if the build wasn't made from a git checkout).
    pub commit: String,
    /// When the program file was written (None if Windows won't say).
    pub built: Option<SystemTime>,
    /// The `.git` folder to watch for newer commits (None = not in a checkout: no hint, ever).
    git_dir: Option<PathBuf>,
    /// The project folder the code was built from (where [`CODE_PATHS`] are).
    root: PathBuf,
    /// The newer commit found by the last check, if any.
    newer: Option<String>,
    /// Seconds until the next check.
    next_check: f64,
}

impl BuildStamp {
    /// `commit`: the full or short hash stamped in at build time. `built`: the program file's date.
    /// `project_root`: where to look for `.git` (it searches upwards from there).
    pub fn new(commit: &str, built: Option<SystemTime>, project_root: &Path) -> BuildStamp {
        BuildStamp {
            commit: git_head::short(commit),
            built,
            git_dir: git_head::find_git_dir(project_root),
            root: project_root.to_path_buf(),
            newer: None,
            next_check: 0.0, // check on the first frame too
        }
    }

    /// The stamp for the running program: the commit cargo stamped in, and the .exe's own date.
    pub fn for_this_program(commit: &str, project_root: &Path) -> BuildStamp {
        let built = std::env::current_exe()
            .and_then(std::fs::metadata)
            .and_then(|m| m.modified())
            .ok();
        BuildStamp::new(commit, built, project_root)
    }

    /// One line for the overlay and the console: `build 5014735, built 12 min ago`.
    pub fn line(&self, now: SystemTime) -> String {
        match self.built.and_then(|b| now.duration_since(b).ok()) {
            Some(age) => format!("build {}, built {}", self.commit, age_text(age.as_secs())),
            None => format!("build {}", self.commit),
        }
    }

    /// Count down `dt` seconds; when a check is due, read the checked-out commit. Returns true if a check ran.
    pub fn poll(&mut self, dt: f64) -> bool {
        self.next_check -= dt;
        if self.next_check > 0.0 {
            return false;
        }
        self.next_check = CHECK_EVERY_S;
        self.check_now();
        true
    }

    /// Look at `.git` right now and remember a newer commit if there is one and the code changed after this build.
    pub fn check_now(&mut self) {
        let Some(git) = &self.git_dir else { return };
        if self.commit == "unknown" {
            return; // nothing to compare with
        }
        let new_commit = git_head::head_commit(git)
            .map(|h| git_head::short(&h))
            .filter(|h| *h != self.commit);
        self.newer = new_commit.filter(|_| match self.built {
            Some(built) => newest_code_change(&self.root).is_some_and(|t| t > built),
            None => true, // the program's date is unknown: any new commit counts, as before
        });
    }

    /// The newer commit, if the last check found one: time to restart the game.
    pub fn newer(&self) -> Option<&str> {
        self.newer.as_deref()
    }
}

/// The newest modification time of any code file under `root` ([`CODE_PATHS`]: `.rs`, `.toml` and `.lock` files,
/// skipping `target` folders). None if there are none (e.g. the game was copied away from its source).
pub fn newest_code_change(root: &Path) -> Option<SystemTime> {
    fn walk(p: &Path, newest: &mut Option<SystemTime>) {
        let Ok(meta) = std::fs::metadata(p) else {
            return;
        };
        if meta.is_dir() {
            if p.file_name().is_some_and(|n| n == "target") {
                return; // build output, not code
            }
            let Ok(entries) = std::fs::read_dir(p) else {
                return;
            };
            for e in entries.flatten() {
                walk(&e.path(), newest);
            }
        } else if p
            .extension()
            .is_some_and(|x| x == "rs" || x == "toml" || x == "lock")
            && let Ok(t) = meta.modified()
        {
            *newest = Some(newest.map_or(t, |n| n.max(t)));
        }
    }
    let mut newest = None;
    for rel in CODE_PATHS {
        walk(&root.join(rel), &mut newest);
    }
    newest
}

/// "just now", "45 s ago", "12 min ago", "3 h ago", "2 days ago".
pub fn age_text(secs: u64) -> String {
    match secs {
        0..=4 => "just now".to_string(),
        5..=59 => format!("{secs} s ago"),
        60..=3599 => format!("{} min ago", secs / 60),
        3600..=172_799 => format!("{} h ago", secs / 3600),
        _ => format!("{} days ago", secs / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    const A: &str = "0123456789abcdef0123456789abcdef01234567";
    const B: &str = "89abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn ages_read_naturally() {
        assert_eq!(age_text(2), "just now");
        assert_eq!(age_text(45), "45 s ago");
        assert_eq!(age_text(12 * 60 + 30), "12 min ago");
        assert_eq!(age_text(3 * 3600), "3 h ago");
        assert_eq!(age_text(3 * 86_400), "3 days ago");
    }

    #[test]
    fn the_line_shows_the_short_commit_and_the_age() {
        let built = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let s = BuildStamp::new(A, Some(built), Path::new("/no/such/folder"));
        assert_eq!(
            s.line(built + Duration::from_secs(600)),
            "build 0123456, built 10 min ago"
        );
        assert_eq!(
            BuildStamp::new(A, None, Path::new("/x")).line(built),
            "build 0123456"
        );
    }

    #[test]
    fn a_newer_commit_is_noticed_only_when_the_check_is_due() {
        let root = std::env::temp_dir().join(format!("sa-build-stamp-{}", std::process::id()));
        let git = root.join(".git");
        fs::create_dir_all(git.join("refs/heads")).unwrap();
        fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(git.join("refs/heads/main"), format!("{A}\n")).unwrap();

        let mut s = BuildStamp::new(A, None, &root);
        assert!(s.poll(0.016), "the first frame checks");
        assert_eq!(s.newer(), None, "same commit as the build");

        fs::write(git.join("refs/heads/main"), format!("{B}\n")).unwrap(); // an agent commits
        assert!(!s.poll(30.0), "not due yet");
        assert_eq!(s.newer(), None);
        assert!(s.poll(30.0), "due after a minute");
        assert_eq!(s.newer(), Some("89abcde"));
    }

    /// A checkout in a temp folder: `.git` on commit A, and one code file dated `code_age` before `built`.
    fn checkout(name: &str, built: SystemTime, code_age: Duration) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("sa-build-stamp-{name}-{}", std::process::id()));
        let git = root.join(".git");
        fs::create_dir_all(git.join("refs/heads")).unwrap();
        fs::create_dir_all(root.join("crates/sa_x/src")).unwrap();
        fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(git.join("refs/heads/main"), format!("{A}\n")).unwrap();
        set_date(&root.join("crates/sa_x/src/lib.rs"), built - code_age);
        root
    }

    fn set_date(file: &Path, t: SystemTime) {
        fs::write(file, "// code\n").unwrap();
        fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(t)
            .unwrap();
    }

    #[test]
    fn a_notes_only_commit_does_not_show_the_hint() {
        let built = SystemTime::now() - Duration::from_secs(3600);
        let root = checkout("notes", built, Duration::from_secs(600));
        let mut s = BuildStamp::new(A, Some(built), &root);
        fs::write(root.join(".git/refs/heads/main"), format!("{B}\n")).unwrap(); // an agent commits notes
        fs::create_dir_all(root.join("notes")).unwrap();
        fs::write(root.join("notes/handoff.md"), "# notes\n").unwrap(); // dated now, after the build
        s.check_now();
        assert_eq!(s.newer(), None, "no code changed after the build");
    }

    #[test]
    fn committing_code_the_build_already_has_does_not_show_the_hint() {
        // Built from not-yet-committed code at `built`; the commit comes later, but the code files are older.
        let built = SystemTime::now() - Duration::from_secs(3600);
        let root = checkout("same-code", built, Duration::from_secs(5));
        let mut s = BuildStamp::new(A, Some(built), &root);
        fs::write(root.join(".git/refs/heads/main"), format!("{B}\n")).unwrap();
        s.check_now();
        assert_eq!(s.newer(), None);
    }

    #[test]
    fn a_commit_with_code_changed_after_the_build_shows_the_hint() {
        let built = SystemTime::now() - Duration::from_secs(3600);
        let root = checkout("code", built, Duration::from_secs(600));
        let mut s = BuildStamp::new(A, Some(built), &root);
        set_date(
            &root.join("crates/sa_x/src/lib.rs"),
            built + Duration::from_secs(60),
        );
        s.check_now();
        assert_eq!(
            s.newer(),
            None,
            "edited but not committed yet: may be half done"
        );
        fs::write(root.join(".git/refs/heads/main"), format!("{B}\n")).unwrap();
        s.check_now();
        assert_eq!(s.newer(), Some("89abcde"));
    }

    #[test]
    fn a_build_from_outside_git_never_shows_the_hint() {
        let mut s = BuildStamp::new("unknown", None, Path::new("/no/such/folder"));
        s.check_now();
        assert_eq!(s.newer(), None);
        assert_eq!(s.commit, "unknown");
    }
}
