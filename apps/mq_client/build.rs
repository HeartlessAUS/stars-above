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
}
