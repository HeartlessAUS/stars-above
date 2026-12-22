//! Build script for the game: stamps the git commit into the program (build stamp, idea I-0055).
//!
//! Cargo runs this before compiling the game. It reads the checked-out commit from the `.git` folder (without
//! launching git: see `crates/sa_client/src/git_head.rs`, which this file borrows so the logic lives in one place)
//! and hands it to the game as the `SA_BUILD_COMMIT` value, read with `env!("SA_BUILD_COMMIT")`.
//!
//! It asks cargo to run it again only when the checked-out commit changes (HEAD or the branch's file), so it costs
//! nothing on an ordinary rebuild. Outside a git checkout the stamp says "unknown".

#[allow(dead_code)] // only some of the shared functions are needed here
#[path = "../../crates/sa_client/src/git_head.rs"]
mod git_head;

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let commit = match git_head::find_git_dir(&manifest) {
        Some(git) => {
            for f in git_head::head_files(&git) {
                println!("cargo:rerun-if-changed={}", f.display());
            }
            git_head::head_commit(&git).unwrap_or_else(|| "unknown".into())
        }
        None => "unknown".into(),
    };
    println!("cargo:rustc-env=SA_BUILD_COMMIT={commit}");
    // Fix run 12 (E-0069): built inside an agent's worktree copy (`.worktrees/<name>`)? Then its name and branch, so
    // the window title, F3, the console and every report say so (empty in the main checkout). The worktree's own HEAD
    // is already watched above, so switching branch there stamps again.
    let (worktree, branch) = git_head::linked_worktree(&manifest).unwrap_or_default();
    println!("cargo:rustc-env=SA_BUILD_WORKTREE={worktree}");
    println!("cargo:rustc-env=SA_BUILD_BRANCH={branch}");
    // Fix run 9 (the stale stamp's fallback): when this script ran, in seconds since 1970. The game compares it with
    // HEAD's history (`git_head::moved_between`): if HEAD moved after this and before the program file was written,
    // this stamp missed a commit, and the F3 line and bug reports say so instead of naming the wrong commit quietly.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    println!("cargo:rustc-env=SA_BUILD_STAMPED_AT={now}");
    // Fix run 4: an 8 MB main-thread stack on Windows (the MSVC default is 1 MB; Linux gives a main thread 8 MB). WHY:
    // a `Session` is about 35 KB, and the optimised build can keep several copies in one frame while a replay or a
    // scenario load swaps the session. An agent-window `--replay` of any report overflowed the 1 MB stack after a
    // small, unrelated change in the agent loop (fix run 4's field note #12), so the margin was nearly gone.
    // Fix run 5: the root fix is in `sa_client`'s `session.rs`: the server and the network ends are boxed, so a
    // `Session` is ~4.5 KB wherever it's moved. This 8 MB stays as a safety margin (cheap: it's only reserved).
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/STACK:8388608");
    }
}
