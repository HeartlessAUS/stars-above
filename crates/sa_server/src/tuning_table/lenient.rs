//! # Reading a tuning that doesn't fully read (Spike 1 bridge, plan G-0025 T3; outside review SV-05)
//!
//! **What it's for.** Saves and presets keep the whole tuning as RON text. Before the bridge, ONE field that
//! couldn't be read (a renamed choice, a number where text was expected, a hand-edit typo) threw the whole text
//! away: a Moon world came back at 1 g with every F5 number reset. Now the text is read the old way first (exactly
//! as before); only if that fails is it read **field by field**: every field that still reads is kept, every one
//! that doesn't keeps its default and is named in a warning.
//!
//! ```text
//!   text ──ron::from_str──► ok? done (today's path, exact)
//!        └─ fails: split into `name: value` entries ──► keep each entry if the text of the kept ones plus it
//!                  still reads; a nested struct (`sim: (…)`) that fails is tried one inner field at a time
//! ```
//!
//! WHY by text rather than through `ron::Value`: a `ron::Value` loses enum variant names, so choices (`mining_mode:
//! Block`) wouldn't survive the round trip. Splitting the text at its top-level commas keeps every entry exactly as
//! written.

use crate::tuning::Tuning;

/// Read `text` as a [`Tuning`]: (the tuning, the keys that couldn't be read, warnings). Empty text = the defaults.
pub(super) fn read(text: &str) -> (Tuning, Vec<String>, Vec<String>) {
    if text.trim().is_empty() {
        return (Tuning::default(), Vec::new(), Vec::new());
    }
    let first_error = match ron::from_str::<Tuning>(text) {
        Ok(t) => return (t, Vec::new(), Vec::new()),
        Err(e) => e.to_string(),
    };
    let Some(entries) = split_struct(text) else {
        let w =
            format!("the F5 numbers couldn't be read at all ({first_error}); using the defaults");
        return (Tuning::default(), vec!["*".into()], vec![w]);
    };
    let mut kept: Vec<String> = Vec::new();
    let mut dropped: Vec<String> = Vec::new();
    for (name, value) in entries {
        let entry = format!("{name}:{value}");
        if reads(&kept, &entry) {
            kept.push(entry);
        } else if let Some(inner) = split_struct(&value) {
            kept.push(nested(&kept, &name, inner, &mut dropped));
        } else {
            dropped.push(name);
        }
    }
    let t = ron::from_str::<Tuning>(&whole(&kept, None)).unwrap_or_default();
    let warnings = dropped
        .iter()
        .map(|k| format!("the F5 number '{k}' couldn't be read; it keeps its default"))
        .collect();
    (t, dropped, warnings)
}

/// A nested struct entry (`sim: (…)`) whose whole text didn't read: keep the inner fields that do, one at a time.
fn nested(
    kept: &[String],
    name: &str,
    inner: Vec<(String, String)>,
    dropped: &mut Vec<String>,
) -> String {
    let mut inner_kept: Vec<String> = Vec::new();
    for (n, v) in inner {
        let candidate = format!(
            "{name}:({})",
            [inner_kept.as_slice(), &[format!("{n}:{v}")]]
                .concat()
                .join(",")
        );
        if reads(kept, &candidate) {
            inner_kept.push(format!("{n}:{v}"));
        } else {
            dropped.push(format!("{name}.{n}"));
        }
    }
    format!("{name}:({})", inner_kept.join(","))
}

/// The tuning text made of the kept entries plus one more.
fn whole(kept: &[String], extra: Option<&str>) -> String {
    let mut all: Vec<&str> = kept.iter().map(String::as_str).collect();
    all.extend(extra);
    format!("({})", all.join(","))
}

/// Do the kept entries plus `entry` still read as a [`Tuning`]?
fn reads(kept: &[String], entry: &str) -> bool {
    ron::from_str::<Tuning>(&whole(kept, Some(entry))).is_ok()
}

/// Split RON struct text `(a: 1, b: (c: 2))` (optionally with a struct name before the bracket) into its top-level
/// `(name, value)` entries, exactly as written. None if it isn't a bracketed struct. Strings and comments are
/// skipped over, so a comma inside them doesn't split.
pub fn split_struct(text: &str) -> Option<Vec<(String, String)>> {
    let t = text.trim();
    let open = t.find('(')?;
    let head = &t[..open];
    if !head
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_' || c.is_whitespace())
        || !t.ends_with(')')
    {
        return None;
    }
    let inner = &t[open + 1..t.len() - 1];
    let mut out = Vec::new();
    for piece in top_level_pieces(inner)? {
        let piece = piece.trim();
        if piece.is_empty() {
            continue;
        }
        let colon = piece.find(':')?;
        let name = piece[..colon].trim();
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
            return None;
        }
        out.push((name.to_string(), piece[colon + 1..].trim().to_string()));
    }
    Some(out)
}

/// `inner` cut at its commas that are outside brackets, strings and comments (comments are dropped). None if the
/// brackets don't balance.
fn top_level_pieces(inner: &str) -> Option<Vec<String>> {
    let chars: Vec<char> = inner.chars().collect();
    let (mut pieces, mut cur, mut depth, mut i) = (Vec::new(), String::new(), 0i32, 0usize);
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '"' {
            i = copy_string(&chars, i, &mut cur);
            continue;
        }
        if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && next == Some('*') {
            i = (i + 2..chars.len().saturating_sub(1))
                .find(|&j| chars[j] == '*' && chars[j + 1] == '/')
                .map_or(chars.len(), |j| j + 2);
            continue;
        }
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                pieces.push(std::mem::take(&mut cur));
                i += 1;
                continue;
            }
            _ => {}
        }
        if depth < 0 {
            return None;
        }
        cur.push(c);
        i += 1;
    }
    pieces.push(cur);
    (depth == 0).then_some(pieces)
}

/// Copy the string literal starting at `chars[start]` (a `"`) into `out`, escapes included; returns the index after it.
fn copy_string(chars: &[char], start: usize, out: &mut String) -> usize {
    out.push('"');
    let mut i = start + 1;
    while i < chars.len() {
        out.push(chars[i]);
        if chars[i] == '\\' && i + 1 < chars.len() {
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        i += 1;
        if chars[i - 1] == '"' {
            break;
        }
    }
    i
}
