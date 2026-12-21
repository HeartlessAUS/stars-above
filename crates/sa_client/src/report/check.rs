//! # Checking a report folder against the issues contract (report key run 2)
//!
//! **What it's for.** The harness's `ReportWritten` check and the tests ask the same question the workspace's
//! adopter (`notes.py adopt-reports`) will: does this folder hold a `report.md` whose frontmatter has exactly the
//! contract's keys, and does every file it links exist beside it? [`check_folder`] answers in one line.

use super::REPORT_MD;
use std::path::Path;

/// The frontmatter keys, in order (the issues contract, `report.rs` header).
pub const KEYS: [&str; 13] = [
    "type", "title", "status", "summary", "project", "source", "trigger", "severity", "area",
    "found_in", "scenario", "tick", "created",
];

/// Check `folder` (see the file header). Ok: a line naming the files; Err: what's wrong.
pub fn check_folder(folder: &Path) -> Result<String, String> {
    let md = std::fs::read_to_string(folder.join(REPORT_MD))
        .map_err(|e| format!("no readable report.md in {}: {e}", folder.display()))?;
    let keys = frontmatter_keys(&md)?;
    if keys != KEYS {
        return Err(format!("frontmatter keys {keys:?}, want {KEYS:?}"));
    }
    let links = links(&md);
    for l in &links {
        if l.contains('/') || l.contains('\\') || !folder.join(l).is_file() {
            return Err(format!("report.md links {l}, which isn't a file beside it"));
        }
    }
    Ok(format!(
        "report.md has the contract's 13 keys; files: {}",
        links.join(", ")
    ))
}

/// The keys of the `---` block at the top, in order.
fn frontmatter_keys(md: &str) -> Result<Vec<&str>, String> {
    let mut lines = md.lines();
    if lines.next() != Some("---") {
        return Err("report.md doesn't start with ---".into());
    }
    let mut keys = Vec::new();
    for l in lines {
        if l == "---" {
            return Ok(keys);
        }
        keys.push(l.split(':').next().unwrap_or("").trim());
    }
    Err("report.md's frontmatter never ends".into())
}

/// Every relative link target `[x](target)` in the Files section.
fn links(md: &str) -> Vec<String> {
    let files = md.split("## Files").nth(1).unwrap_or("");
    let files = files.split("\n## ").next().unwrap_or("");
    files
        .split("](")
        .skip(1)
        .filter_map(|rest| rest.split(')').next())
        .map(str::to_string)
        .collect()
}
