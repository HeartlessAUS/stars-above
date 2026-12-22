//! Which git commit is checked out, read straight from the `.git` folder (build stamp, idea I-0055).
//!
//! **Why not just run `git`?** On the development PC, git lives inside a sandboxed app package, and other programs
//! can't launch it (Windows refuses with "access denied"; notes T-0006), and on a player's PC git may not exist at all.
//! The files are simple, so we read them ourselves, the same trick the workspace tools use:
//! - `.git/HEAD` holds either `ref: refs/heads/main` (a branch) or a bare commit hash (a "detached" checkout).
//! - A branch's commit is in `.git/refs/heads/main`, or, after git has tidied up, a line in `.git/packed-refs`.
//! - In a git worktree or submodule, `.git` is a small FILE saying `gitdir: <path>`; we follow it. A linked worktree's
//!   folder holds only its own HEAD; its `commondir` file names the main `.git`, where the branches are, so refs are
//!   looked up there too (outside review CT-04: the stamp said "unknown" in every builder's worktree).
//!
//! **Used twice:** the game's build script (`apps/mq_client/build.rs`) includes this file to stamp the commit into
//! the program, and the running game uses it to notice newer code. So it may only use the standard library.

use std::fs;
use std::path::{Path, PathBuf};

/// Find the `.git` folder for `start`: look in `start`, then each folder above it. None = not in a git checkout.
pub fn find_git_dir(start: &Path) -> Option<PathBuf> {
    let mut dir = Some(start);
    while let Some(d) = dir {
        let candidate = d.join(".git");
        if candidate.is_dir() {
            return Some(candidate);
        }
        if candidate.is_file() {
            // A worktree or submodule: ".git" is a file pointing at the real folder.
            let text = fs::read_to_string(&candidate).ok()?;
            let target = text.trim().strip_prefix("gitdir:")?.trim();
            let path = Path::new(target);
            return Some(if path.is_absolute() {
                path.to_path_buf()
            } else {
                d.join(path)
            });
        }
        dir = d.parent();
    }
    None
}

/// The files and folders that change when the checked-out commit changes, as far as they exist. The build script
/// tells cargo to rebuild the stamp when any of them changes (for a folder, cargo looks at every file inside it).
///
/// - `HEAD`, the branch's own file and `packed-refs`, as before;
/// - `logs/HEAD`, HEAD's history (the "reflog"): git adds a line to it every time the checked-out commit moves
///   (a commit, a merge, a checkout, a reset);
/// - if the branch has no file of its own, the folder that file will appear in.
///
/// WHY the last two (fix run 9, the stale stamp): when git tidies up ("packs" its refs, which it does by itself now
/// and then after a commit), the branch's own file is deleted and its commit moves into `packed-refs`. The next
/// commit CREATES the branch file again, and a file that didn't exist at the last build was never on the watch list,
/// while `packed-refs` itself doesn't change. So the stamp stopped at the commit git packed (d32cd5f) for every
/// later build. The reflog changes on every move, and the folder catches the branch file being created.
pub fn head_files(git_dir: &Path) -> Vec<PathBuf> {
    let mut files = vec![git_dir.join("HEAD"), git_dir.join("logs").join("HEAD")];
    for dir in ref_dirs(git_dir) {
        if let Some(r) = head_ref(git_dir) {
            let own = dir.join(&r);
            if !own.is_file() {
                files.extend(nearest_folder(&own, &dir));
            }
            files.push(own);
        }
        files.push(dir.join("packed-refs"));
    }
    files.into_iter().filter(|f| f.exists()).collect()
}

/// The nearest folder above `file` that exists, no higher than `top` (None if none does).
fn nearest_folder(file: &Path, top: &Path) -> Option<PathBuf> {
    let mut dir = file.parent();
    while let Some(d) = dir {
        if d.is_dir() {
            return Some(d.to_path_buf());
        }
        if d == top {
            return None;
        }
        dir = d.parent();
    }
    None
}

/// HEAD's history (`logs/HEAD`, the "reflog"): for each move of the checked-out commit, when it happened (seconds
/// since 1970) and the commit it moved to, oldest first. Empty if git keeps no history here. Each line reads
/// `<old hash> <new hash> <name> <<email>> <seconds> <time zone>\t<what happened>`.
pub fn head_moves(git_dir: &Path) -> Vec<(u64, String)> {
    let Ok(text) = fs::read_to_string(git_dir.join("logs").join("HEAD")) else {
        return Vec::new();
    };
    text.lines().filter_map(parse_move).collect()
}

/// One reflog line → (seconds, new commit); None if it doesn't look like one.
fn parse_move(line: &str) -> Option<(u64, String)> {
    let head = line.split('\t').next()?;
    let mut words = head.split_whitespace();
    let _old = words.next()?;
    let new = words.next().filter(|h| is_hash(h))?;
    let mut tail = head.rsplit(' ');
    let _zone = tail.next()?;
    let secs = tail.next()?.parse().ok()?;
    Some((secs, new.to_string()))
}

/// Fix run 9 (the stale stamp's fallback): did HEAD move after the stamp was taken (`stamped_at`) and before the
/// program was built (`built`), both in seconds since 1970? Returns the newest commit it moved to in that window
/// (the commit the program was really built from, as far as git's history can tell), or None.
pub fn moved_between(git_dir: &Path, stamped_at: u64, built: u64) -> Option<String> {
    (head_moves(git_dir).into_iter())
        .filter(|(t, _)| *t > stamped_at && *t <= built)
        .map(|(_, h)| h)
        .next_back()
}

/// The full hash of the checked-out commit, or None if it can't be read (a brand-new repo with no commits, or a
/// damaged `.git`).
pub fn head_commit(git_dir: &Path) -> Option<String> {
    let head = fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let head = head.trim();
    let Some(r) = head.strip_prefix("ref:").map(str::trim) else {
        return is_hash(head).then(|| head.to_string()); // detached: HEAD is the hash itself
    };
    ref_dirs(git_dir).iter().find_map(|dir| ref_in(dir, r))
}

/// Where branches may be stored for `git_dir`: the folder itself, then, in a linked worktree, the main `.git` named
/// by its `commondir` file. WHY (outside review CT-04): a linked worktree's own folder holds only its HEAD; its
/// branches live in the main `.git`, so the stamp said "unknown" in every builder's worktree.
fn ref_dirs(git_dir: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![git_dir.to_path_buf()];
    if let Ok(text) = fs::read_to_string(git_dir.join("commondir")) {
        let common = Path::new(text.trim());
        dirs.push(if common.is_absolute() {
            common.to_path_buf()
        } else {
            git_dir.join(common)
        });
    }
    dirs
}

/// The hash branch `r` (e.g. `refs/heads/main`) points at in git folder `dir`: its own file, or a line in
/// `packed-refs` (lines are "<hash> <ref name>", written when git tidies up).
fn ref_in(dir: &Path, r: &str) -> Option<String> {
    if let Ok(text) = fs::read_to_string(dir.join(r)) {
        let hash = text.trim();
        if is_hash(hash) {
            return Some(hash.to_string());
        }
    }
    let packed = fs::read_to_string(dir.join("packed-refs")).ok()?;
    packed.lines().find_map(|line| {
        let (hash, name) = line.split_once(' ')?;
        (name.trim() == r && is_hash(hash)).then(|| hash.to_string())
    })
}

/// The first 7 characters of a hash, the short form git itself shows.
pub fn short(hash: &str) -> String {
    hash.chars().take(7).collect()
}

/// Fix run 12 (E-0069): if `start` is inside a LINKED git worktree (an agent's copy of the workspace, made with
/// `git worktree add`, e.g. `.worktrees/dumby`), its name and branch: `("dumby", "fix-run-12")` (a detached checkout:
/// `"detached at 1234abc"`). None in the main checkout or outside git. WHY: Hearty once played a game built from an
/// agent's worktree by accident; its bug reports went into that copy and named main's commit, so nobody could tell.
///
/// The name is the folder just under `.worktrees` when there is one, else the worktree's own git folder's name
/// (git names it after the worktree's folder). Read from files only, like everything here (no git process).
pub fn linked_worktree(start: &Path) -> Option<(String, String)> {
    let git = find_git_dir(start)?;
    if !git.join("commondir").is_file() {
        return None; // the main checkout: its .git is the common folder itself
    }
    let under_worktrees = start
        .ancestors()
        .find(|p| p.parent().and_then(Path::file_name) == Some(std::ffi::OsStr::new(".worktrees")));
    let name = under_worktrees
        .or(Some(git.as_path()))
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().into_owned())?;
    let branch = match head_ref(&git) {
        Some(r) => r.strip_prefix("refs/heads/").unwrap_or(&r).to_string(),
        None => format!(
            "detached at {}",
            head_commit(&git).map_or("?".into(), |h| short(&h))
        ),
    };
    Some((name, branch))
}

/// The branch HEAD points at (e.g. `refs/heads/main`), if it points at one.
fn head_ref(git_dir: &Path) -> Option<String> {
    let head = fs::read_to_string(git_dir.join("HEAD")).ok()?;
    head.trim()
        .strip_prefix("ref:")
        .map(|r| r.trim().to_string())
}

/// Does this look like a commit hash (40 hex digits for SHA-1, 64 for SHA-256)?
fn is_hash(s: &str) -> bool {
    (s.len() == 40 || s.len() == 64) && s.chars().all(|c| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "0123456789abcdef0123456789abcdef01234567";
    const B: &str = "89abcdef0123456789abcdef0123456789abcdef";

    /// A fresh fake checkout in the temp folder: `<tmp>/<name>/.git` plus a sub-folder to search from.
    fn fake_repo(name: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("sa-git-head-{name}-{}", std::process::id()));
        let git = root.join(".git");
        fs::create_dir_all(git.join("refs/heads")).unwrap();
        let inner = root.join("projects/game");
        fs::create_dir_all(&inner).unwrap();
        (git, inner)
    }

    #[test]
    fn a_branch_commit_is_found_from_a_folder_deep_inside_the_checkout() {
        let (git, inner) = fake_repo("branch");
        fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(git.join("refs/heads/main"), format!("{A}\n")).unwrap();
        let found = find_git_dir(&inner).expect("finds .git above");
        assert_eq!(found, git);
        assert_eq!(head_commit(&found).as_deref(), Some(A));
        assert_eq!(short(A), "0123456");
        assert_eq!(
            head_files(&found).len(),
            2,
            "HEAD + refs/heads/main (no packed-refs)"
        );
    }

    #[test]
    fn packed_refs_and_detached_heads_work_too() {
        let (git, _) = fake_repo("packed");
        fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(
            git.join("packed-refs"),
            format!("# pack-refs with: peeled\n{B} refs/heads/other\n{A} refs/heads/main\n"),
        )
        .unwrap();
        assert_eq!(head_commit(&git).as_deref(), Some(A), "from packed-refs");
        fs::write(git.join("HEAD"), format!("{B}\n")).unwrap();
        assert_eq!(head_commit(&git).as_deref(), Some(B), "detached");
    }

    #[test]
    fn no_commit_yet_or_no_checkout_gives_none() {
        let (git, _) = fake_repo("empty");
        fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        assert_eq!(head_commit(&git), None, "a repo with no commits");
        fs::write(git.join("HEAD"), "garbage\n").unwrap();
        assert_eq!(head_commit(&git), None);
    }

    /// A linked worktree as `git worktree add` lays it out: `<wt>/.git` is a file naming
    /// `<main>/.git/worktrees/<name>`, which holds the worktree's own HEAD and a `commondir` file ("../..") naming the
    /// main `.git`, where the branches are. (Builders work this way: outside review CT-04.)
    fn fake_worktree(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let (main_git, _) = fake_repo(&format!("wt-{name}"));
        let own = main_git.join("worktrees").join(name);
        fs::create_dir_all(&own).unwrap();
        fs::write(own.join("commondir"), "../..\n").unwrap();
        fs::write(own.join("HEAD"), "ref: refs/heads/fix\n").unwrap();
        let wt = main_git.parent().unwrap().join("linked");
        let inner = wt.join("projects/game");
        fs::create_dir_all(&inner).unwrap();
        fs::write(wt.join(".git"), format!("gitdir: {}\n", own.display())).unwrap();
        (main_git, own, inner)
    }

    #[test]
    fn a_linked_worktree_finds_its_branch_in_the_main_git_folder() {
        let (main_git, own, inner) = fake_worktree("loose");
        fs::write(main_git.join("refs/heads/fix"), format!("{B}\n")).unwrap();
        let found = find_git_dir(&inner).expect("follows the .git file");
        assert_eq!(found, own);
        assert_eq!(
            head_commit(&found).as_deref(),
            Some(B),
            "the branch is in the main .git"
        );
        let branch_file = main_git.join("refs/heads/fix").canonicalize().unwrap();
        assert!(
            head_files(&found)
                .iter()
                .any(|f| f.canonicalize().ok().as_ref() == Some(&branch_file)),
            "a new commit on the branch rebuilds the stamp: {:?}",
            head_files(&found)
        );
        // Packed refs live in the main .git too.
        fs::remove_file(main_git.join("refs/heads/fix")).unwrap();
        fs::write(
            main_git.join("packed-refs"),
            format!("{A} refs/heads/fix\n"),
        )
        .unwrap();
        assert_eq!(head_commit(&found).as_deref(), Some(A));
    }

    /// What cargo does with the build script's watch list (`rerun-if-changed`): run it again if a watched file, or
    /// any file inside a watched folder, is newer than the last run (`since`). A missing path is simply skipped here
    /// (head_files only lists paths that exist).
    fn cargo_would_rerun(watched: &[PathBuf], since: std::time::SystemTime) -> bool {
        fn newer(p: &Path, since: std::time::SystemTime) -> bool {
            if p.is_dir() {
                return fs::read_dir(p)
                    .unwrap()
                    .flatten()
                    .any(|e| newer(&e.path(), since));
            }
            fs::metadata(p)
                .and_then(|m| m.modified())
                .is_ok_and(|t| t > since)
        }
        watched.iter().any(|p| newer(p, since))
    }

    /// Date a file `secs_ago` seconds in the past (the state of a checkout at its last build).
    fn age(file: &Path, secs_ago: u64) {
        let t = std::time::SystemTime::now() - std::time::Duration::from_secs(secs_ago);
        fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(t)
            .unwrap();
    }

    /// A checkout whose refs git has just packed (fix run 9, the stale stamp): `main` lives only in `packed-refs`, and
    /// HEAD's history has one line. Returns the .git folder and the time of the "last build".
    fn packed_checkout(name: &str, with_reflog: bool) -> (PathBuf, std::time::SystemTime) {
        let (git, _) = fake_repo(name);
        fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(git.join("packed-refs"), format!("{A} refs/heads/main\n")).unwrap();
        age(&git.join("HEAD"), 100);
        age(&git.join("packed-refs"), 100);
        if with_reflog {
            fs::create_dir_all(git.join("logs")).unwrap();
            let line =
                format!("{B} {A} Example <example@example.com> 1766300000 +1100\tcommit: one\n");
            fs::write(git.join("logs/HEAD"), line).unwrap();
            age(&git.join("logs/HEAD"), 100);
        }
        let _ = fs::remove_file(git.join("refs/heads/main"));
        (
            git,
            std::time::SystemTime::now() - std::time::Duration::from_secs(50),
        )
    }

    #[test]
    fn a_commit_after_git_packed_its_refs_reruns_the_stamp() {
        // The fix run 9 bug: the next commit CREATES refs/heads/main, which wasn't on the old watch list (HEAD and
        // packed-refs only), so cargo never reran the build script and the stamp stayed at the packed commit.
        for with_reflog in [true, false] {
            let (git, built) = packed_checkout(&format!("packed-rerun-{with_reflog}"), with_reflog);
            let watched = head_files(&git);
            assert!(!cargo_would_rerun(&watched, built), "nothing changed yet");
            fs::write(git.join("refs/heads/main"), format!("{B}\n")).unwrap(); // a commit
            if with_reflog {
                let mut log = fs::read_to_string(git.join("logs/HEAD")).unwrap();
                log.push_str(&format!(
                    "{A} {B} Example <example@example.com> 1766300100 +1100\tcommit: two\n"
                ));
                fs::write(git.join("logs/HEAD"), log).unwrap();
            }
            assert!(
                cargo_would_rerun(&watched, built),
                "reflog {with_reflog}: the new commit must rerun the stamp; watched {watched:?}"
            );
            assert_eq!(head_commit(&git).as_deref(), Some(B));
        }
    }

    #[test]
    fn head_history_says_whether_head_moved_between_the_stamp_and_the_build() {
        let (git, _) = fake_repo("reflog");
        fs::create_dir_all(git.join("logs")).unwrap();
        fs::write(
            git.join("logs/HEAD"),
            format!(
                "{B} {A} Example Person <example@example.com> 1000 +1100\tcommit: a\n\
                 {A} {B} Example Person <example@example.com> 2000 -0500\tmerge: b\n\
                 not a reflog line\n"
            ),
        )
        .unwrap();
        assert_eq!(
            head_moves(&git),
            vec![(1000, A.to_string()), (2000, B.to_string())]
        );
        assert_eq!(
            moved_between(&git, 1000, 3000).as_deref(),
            Some(B),
            "moved after the stamp"
        );
        assert_eq!(
            moved_between(&git, 2000, 3000),
            None,
            "stamped after the last move"
        );
        assert_eq!(moved_between(&git, 500, 1500).as_deref(), Some(A));
        let (none, _) = fake_repo("no-reflog");
        assert!(head_moves(&none).is_empty());
    }

    /// Fix run 12 (E-0069): a game built inside an agent's `.worktrees/<name>` copy knows that copy's name and branch;
    /// one built in the main checkout, or outside git, knows it isn't in one.
    #[test]
    fn a_linked_worktree_is_named_by_its_folder_and_branch() {
        let (main_git, own, _) = fake_worktree("named");
        fs::write(main_git.join("refs/heads/fix"), format!("{A}\n")).unwrap();
        // Like Hearty's workspace: the copy lives in `<workspace>/.worktrees/dumby`.
        let wt = main_git.parent().unwrap().join(".worktrees").join("dumby");
        let inner = wt.join("projects/game/apps/x");
        fs::create_dir_all(&inner).unwrap();
        fs::write(wt.join(".git"), format!("gitdir: {}\n", own.display())).unwrap();
        assert_eq!(
            linked_worktree(&inner),
            Some(("dumby".to_string(), "fix".to_string()))
        );
        // Not under `.worktrees` (fake_worktree's own `linked` folder): git's name for it.
        let other = main_git.parent().unwrap().join("linked/projects/game");
        assert_eq!(
            linked_worktree(&other),
            Some(("named".to_string(), "fix".to_string()))
        );
        // A detached checkout says so, with its commit.
        fs::write(own.join("HEAD"), format!("{B}\n")).unwrap();
        assert_eq!(
            linked_worktree(&inner).map(|w| w.1).as_deref(),
            Some("detached at 89abcde")
        );
        // The main checkout itself, and no checkout at all.
        let (_, main_inner) = fake_repo("not-linked");
        assert_eq!(linked_worktree(&main_inner), None);
        assert_eq!(linked_worktree(Path::new("/no/such/folder")), None);
    }

    #[test]
    fn this_checkout_has_a_readable_commit() {
        // Run from wherever this code is checked out (Hearty's copy, or a builder's linked worktree): if it is a git
        // checkout, the commit must be readable, never "unknown". (A tarball with no .git skips the check.)
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        if let Some(git) = find_git_dir(here) {
            let commit = head_commit(&git);
            assert!(
                commit.as_deref().is_some_and(is_hash),
                "{} gave {commit:?}",
                git.display()
            );
        }
    }
}
