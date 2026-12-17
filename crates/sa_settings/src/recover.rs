//! # Reading a settings file one line at a time when it's damaged (outside review SV-06)
//!
//! **Why.** `settings.ron` is meant to be hand-edited. Read in one go, one typo (a missing quote) made the whole file
//! unreadable: every setting went back to its default, and the next save (pressing F3 is enough) wrote that over the
//! player's file. Now, if the whole file won't read, each line is read on its own, so one bad line costs one setting,
//! and the caller keeps a copy of the original before rewriting it (`Settings::save`).
//!
//! ```text
//!   whole file reads?  yes ──► every entry
//!                      no  ──► each line on its own ──► good lines kept, each bad one a warning naming it
//!                              (a line holding several entries is split at its commas and tried piece by piece)
//! ```
//!
//! Reads nothing from disk; `lib.rs` hands it the text.

use crate::Value;
use std::collections::BTreeMap;

/// What reading a settings text gave: the entries that could be read (in file order when read line by line),
/// a warning for each part that couldn't, and whether anything couldn't (then the original must be backed up
/// before the file is rewritten).
pub(crate) struct ReadText {
    pub entries: Vec<(String, Value)>,
    pub warnings: Vec<String>,
    pub damaged: bool,
}

/// Read `text` (comment lines already removed) as a map of settings: whole if it can be, else line by line.
pub(crate) fn read_entries(text: &str) -> ReadText {
    match ron::from_str::<BTreeMap<String, Value>>(text) {
        Ok(map) => ReadText {
            entries: map.into_iter().collect(),
            warnings: Vec::new(),
            damaged: false,
        },
        Err(_) => read_line_by_line(text),
    }
}

/// The damaged-file path: every line on its own (see the file header).
fn read_line_by_line(text: &str) -> ReadText {
    let mut read = ReadText {
        entries: Vec::new(),
        warnings: Vec::new(),
        damaged: true,
    };
    for line in text.lines() {
        // The map's own braces may share a line with entries (`{ "a": Int(1) }`): only the entries matter here.
        let line = line
            .trim()
            .trim_start_matches('{')
            .trim_end_matches('}')
            .trim();
        if line.is_empty() {
            continue;
        }
        if let Some(found) = parse_piece(line) {
            read.entries.extend(found);
            continue;
        }
        for piece in split_top_level(line) {
            match parse_piece(piece) {
                Some(found) => read.entries.extend(found),
                None => read.warnings.push(format!(
                    "couldn't read this part of the settings file, so that setting keeps its default: {piece}"
                )),
            }
        }
    }
    read
}

/// One or more `"key": Value` entries (a trailing comma is fine), or None if they don't read.
fn parse_piece(piece: &str) -> Option<Vec<(String, Value)>> {
    let piece = piece.trim().trim_end_matches(',');
    ron::from_str::<BTreeMap<String, Value>>(&format!("{{{piece}}}"))
        .ok()
        .map(|m| m.into_iter().collect())
}

/// Split `line` at the commas that aren't inside a string or brackets (so `Choice("a,b")` stays whole). An unclosed
/// string runs to the end of the line, so a missing quote costs only the rest of that line.
fn split_top_level(line: &str) -> Vec<&str> {
    let (mut pieces, mut start, mut depth) = (Vec::new(), 0, 0i32);
    let (mut in_string, mut escaped) = (false, false);
    for (i, c) in line.char_indices() {
        match (in_string, c) {
            (true, '\\') if !escaped => {
                escaped = true;
                continue;
            }
            (true, '"') if !escaped => in_string = false,
            (false, '"') => in_string = true,
            (false, '(' | '[' | '{') => depth += 1,
            (false, ')' | ']' | '}') => depth -= 1,
            (false, ',') if depth <= 0 => {
                pieces.push(&line[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        escaped = false;
    }
    pieces.push(&line[start..]);
    pieces
        .into_iter()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect()
}

/// A short code for a text (FNV-1a, 32 bits shown as 8 hex digits): the same damaged file always gets the same
/// backup name, so saving twice never makes two copies.
pub(crate) fn text_code(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in text.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{:08x}", h as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commas_inside_strings_and_brackets_dont_split() {
        assert_eq!(
            split_top_level(r#""a": Choice("x,y"), "b": Int(1),"#),
            [r#""a": Choice("x,y")"#, r#""b": Int(1)"#]
        );
        assert_eq!(
            split_top_level(r#""a: Int(1), "b": Int(2)"#).len(),
            1,
            "an unclosed string runs to the end"
        );
    }

    #[test]
    fn a_clean_text_is_not_damaged_and_a_bad_line_costs_only_itself() {
        let clean = read_entries(r#"{ "a.b": Int(1) }"#);
        assert!(!clean.damaged && clean.warnings.is_empty() && clean.entries.len() == 1);
        let text = "{\n \"a.b\": Int(1),\n \"c.d: Int(2),\n \"e.f\": Bool(true),\n}";
        let read = read_entries(text);
        assert!(read.damaged);
        let keys: Vec<&str> = read.entries.iter().map(|e| e.0.as_str()).collect();
        assert_eq!(keys, ["a.b", "e.f"]);
        assert_eq!(read.warnings.len(), 1);
        assert_eq!(text_code("x"), text_code("x"));
    }
}
