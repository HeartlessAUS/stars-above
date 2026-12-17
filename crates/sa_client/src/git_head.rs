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

/// The files that change when the checked-out commit changes (HEAD, the branch's ref file, packed-refs), as far as
/// they exist. The build script tells cargo to rebuild the stamp when any of them changes.
pub fn head_files(git_dir: &Path) -> Vec<PathBuf> {
    let mut files = vec![git_dir.join("HEAD")];
    for dir in ref_dirs(git_dir) {
        if let Some(r) = head_ref(git_dir) {
            files.push(dir.join(r));
        }
        files.push(dir.join("packed-refs"));
    }
    files.into_iter().filter(|f| f.is_file()).collect()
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
