//! # Keeping private things out of bug reports (fix run 5)
//!
//! **What it's for.** A bug report copies the window's `settings.ron`, and a crash report holds a backtrace. Both can
//! carry things that say where Hearty is or how their PC is laid out:
//! - **settings that point somewhere**: the join address (`net.address`), and any later setting whose name says it's
//!   an address, a host, a path or a folder on disk ([`private_key`]);
//! - **the home folder**: `C:\Users\<name>\...` in a backtrace or an error message ([`strip_home`]).
//!
//! ```text
//!  settings.ron ──settings_copy──► every private line becomes a comment saying what was removed
//!                                  (the copy still loads as a settings file: comments are skipped)
//!  backtrace / error text ──strip_home──► C:\Users\<name>\... becomes ~\...
//! ```
//!
//! Reports live in the private repo today, but they are meant to be shared with agents and may one day travel
//! further, so the rule is "never write it" rather than "remember not to publish it".

use std::path::{Path, PathBuf};

/// Settings whose value is private by name (a join address today). Matching is exact on the whole key.
pub const PRIVATE_KEYS: [&str; 1] = ["net.address"];

/// The ends of a key's last part that mark it private too (`net.host`, `saves.backup_path`, `dev.export_dir`): a
/// setting added later with such a name is kept out without anyone remembering this file.
const PRIVATE_ENDINGS: [&str; 4] = ["address", "host", "_path", "_dir"];

/// Is this settings key private (see the file header)?
pub fn private_key(key: &str) -> bool {
    let last = key.rsplit('.').next().unwrap_or(key);
    PRIVATE_KEYS.contains(&key) || PRIVATE_ENDINGS.iter().any(|end| last.ends_with(end))
}

/// The settings file's text as a report keeps it: each line naming a private key, or holding an absolute path, is
/// replaced by a comment saying what was removed. WHY line by line and not parse-and-rewrite: the settings file is
/// one entry a line (`sa_settings` writes it that way), a damaged file still gets redacted, and every other line
/// stays exactly as Hearty's file has it.
pub fn settings_copy(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        match removed_reason(line) {
            Some(why) => out.push_str(&format!("    // (removed from the bug report: {why})\n")),
            None => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out
}

/// Why a settings line must not be copied, if it mustn't.
fn removed_reason(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    if trimmed.starts_with("//") {
        return None;
    }
    if let Some(key) = quoted_key(trimmed).filter(|k| private_key(k)) {
        return Some(format!("{key}, a private setting"));
    }
    looks_like_absolute_path(trimmed).then(|| "a line holding a path on this PC".to_string())
}

/// The quoted key a settings line starts with (`"look.snap": …` gives `look.snap`), if it does.
fn quoted_key(line: &str) -> Option<&str> {
    let rest = line.strip_prefix('"')?;
    rest.split('"').next()
}

/// Does the text hold an absolute path: a drive (`C:\…`, `C:/…`), a network path (two backslashes), or a Unix
/// `/home/…` or `/Users/…`? (In a settings file a backslash is written doubled, so `C:\\` counts too.)
fn looks_like_absolute_path(text: &str) -> bool {
    let drive = text
        .as_bytes()
        .windows(3)
        .any(|w| w[0].is_ascii_alphabetic() && w[1] == b':' && (w[2] == b'\\' || w[2] == b'/'));
    drive || text.contains(r"\\") || text.contains("/home/") || text.contains("/Users/")
}

/// The home folder of whoever runs the game (`USERPROFILE` on Windows, `HOME` elsewhere), if known.
pub fn home_dir() -> Option<PathBuf> {
    ["USERPROFILE", "HOME"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .find(|p| p.as_os_str().len() > 3) // never a bare drive or "/": stripping that would mangle every path
}

/// `text` with the home folder replaced by `~`, written either way round (backslashes or forward slashes) and in any
/// letter case (Windows paths ignore case, so a backtrace may spell it differently).
pub fn strip_home(text: &str, home: Option<&Path>) -> String {
    let Some(home) = home.map(|h| {
        h.to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_string()
    }) else {
        return text.to_string();
    };
    if home.len() <= 3 {
        return text.to_string();
    }
    let mut out = text.to_string();
    for form in [home.replace('/', "\\"), home.replace('\\', "/")] {
        out = replace_ignoring_case(&out, &form, "~");
    }
    out
}

/// Replace every `from` in `text` with `to`, ignoring ASCII letter case.
fn replace_ignoring_case(text: &str, from: &str, to: &str) -> String {
    if from.is_empty() {
        return text.to_string();
    }
    let (lower_text, lower_from) = (text.to_ascii_lowercase(), from.to_ascii_lowercase());
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    // ASCII lower-casing keeps every byte where it was, so the positions found in the lower-case copy are
    // positions in `text` too (and on character boundaries, since `from` starts and ends on whole characters).
    while let Some(i) = lower_text[at..].find(&lower_from) {
        out.push_str(&text[at..at + i]);
        out.push_str(to);
        at += i + from.len();
    }
    out.push_str(&text[at..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The join address (and any later address / host / path / folder setting) never reaches a report's copy.
    #[test]
    fn private_settings_are_left_out() {
        let text = r#"// Stars Above settings
{
    "net.address": Choice("192.168.1.20"),
    "look.snap": Choice("all"),
    "net.host": Choice("pc-name"),
    "saves.backup_path": Choice("D:/Backups"),
    "menu.recent": List(["C:\\Users\\example\\x"]),
}
"#;
        let copy = settings_copy(text);
        for gone in ["192.168", "pc-name", "D:/Backups", "Users"] {
            assert!(!copy.contains(gone), "{gone} left in:\n{copy}");
        }
        assert!(copy.contains(r#""look.snap": Choice("all")"#), "{copy}");
        assert!(copy.contains("(removed from the bug report: net.address, a private setting)"));
        assert!(
            !private_key("dev.report_folder"),
            "a choice of words, not a path"
        );
        assert!(private_key("net.address") && private_key("export.save_dir"));
    }

    /// The home folder goes, either slash and any case; other paths stay.
    #[test]
    fn the_home_folder_is_stripped() {
        let home = Path::new(r"C:\Users\example");
        let text =
            r"at C:\Users\example\.cargo\x.rs:3 and c:/users/EXAMPLE/projects/y.rs, not D:\Games";
        let out = strip_home(text, Some(home));
        assert_eq!(out, r"at ~\.cargo\x.rs:3 and ~/projects/y.rs, not D:\Games");
        assert_eq!(
            strip_home(r"C:\x", Some(Path::new(r"C:\"))),
            r"C:\x",
            "a drive alone is never stripped"
        );
        assert_eq!(strip_home("same", None), "same");
    }
}
