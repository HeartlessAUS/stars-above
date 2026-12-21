//! # Report-made scripts stay private by themselves (fix run 5)
//!
//! **What it's for.** Hearty, 20 Dec: recordings of real play stay private ("logs do not need to be public").
//! `publish.json` (the project's list of what goes public) already leaves out `scripts/fixtures/**`, where
//! `--to-script` copies a report's recording, but the SCRIPT it writes (`scripts/<name>.ron`) was public until someone
//! remembered to add it by hand (twice in one evening). Now `--to-script` adds its own lines to `exclude`:
//!
//! ```text
//!  --to-script bow-climb ──► scripts/bow-climb.ron + scripts/fixtures/bow-climb/
//!                        ──► publish.json "exclude": [ ..., "scripts/bow-climb.ron" ]   (fixtures: already covered)
//! ```
//!
//! WHY a careful text edit and not read-JSON-write-JSON: the harness has no JSON library, and rewriting the whole
//! file would reorder and reformat what people wrote by hand. Only new lines are inserted, in the list's own
//! indentation; nothing else in the file changes.

use std::path::Path;

/// Add `patterns` to `publish.json`'s `exclude` list (those not already there). Returns the patterns added (empty:
/// nothing to do). No `publish.json` (the public copy of the project has none) is not an error: nothing is added.
pub fn exclude_in_file(publish_json: &Path, patterns: &[String]) -> Result<Vec<String>, String> {
    let Ok(text) = std::fs::read_to_string(publish_json) else {
        return Ok(Vec::new());
    };
    let (new_text, added) = add_excludes(&text, patterns)?;
    if !added.is_empty() {
        std::fs::write(publish_json, new_text)
            .map_err(|e| format!("can't update {}: {e}", publish_json.display()))?;
    }
    Ok(added)
}

/// `text` (a publish.json) with `patterns` added to its `exclude` list, and the patterns that were new. A pattern
/// already listed, or a fixture covered by `scripts/fixtures/**`, isn't added again. A file without an `exclude` list
/// gets one before its closing brace.
pub fn add_excludes(text: &str, patterns: &[String]) -> Result<(String, Vec<String>), String> {
    let list = find_exclude_list(text);
    let present = list.map_or(Vec::new(), |(open, close)| strings_in(&text[open..close]));
    let covered = |p: &String| {
        present.contains(p)
            || p.starts_with("scripts/fixtures/")
                && present.iter().any(|q| q == "scripts/fixtures/**")
    };
    let added: Vec<String> = patterns.iter().filter(|p| !covered(p)).cloned().collect();
    if added.is_empty() {
        return Ok((text.to_string(), added));
    }
    let new_text = match list {
        Some((open, close)) => insert_items(text, open, close, &added),
        None => add_list(text, &added)?,
    };
    Ok((new_text, added))
}

/// The byte positions of the `exclude` list's `[` and its matching `]`, if the file has one.
fn find_exclude_list(text: &str) -> Option<(usize, usize)> {
    let key = text.find("\"exclude\"")?;
    let open = key + text[key..].find('[')?;
    let close = matching_bracket(text, open)?;
    Some((open, close))
}

/// The `]` that closes the `[` at `open`, skipping anything inside strings (a pattern may hold `[` or `]`).
fn matching_bracket(text: &str, open: usize) -> Option<usize> {
    let (mut depth, mut in_string, mut escaped) = (0, false, false);
    for (i, c) in text[open..].char_indices() {
        match (in_string, escaped, c) {
            (true, true, _) => escaped = false,
            (true, false, '\\') => escaped = true,
            (true, false, '"') => in_string = false,
            (true, false, _) => {}
            (false, _, '"') => in_string = true,
            (false, _, '[') => depth += 1,
            (false, _, ']') => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + i);
                }
            }
            _ => {}
        }
    }
    None
}

/// The strings listed between the brackets (`"a", "b"` gives a, b; our patterns hold no escapes).
fn strings_in(list: &str) -> Vec<String> {
    list.split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

/// Insert `items` at the end of the list `[open..=close]`, one a line, indented like the list's items.
fn insert_items(text: &str, open: usize, close: usize, items: &[String]) -> String {
    let inside = &text[open + 1..close];
    let key_indent = line_indent(text, open);
    let item_indent = inside
        .lines()
        .find(|l| l.trim_start().starts_with('"'))
        .map_or(format!("{key_indent}  "), |l| {
            l[..l.len() - l.trim_start().len()].to_string()
        });
    let lines: Vec<String> = items
        .iter()
        .map(|p| format!("{item_indent}\"{p}\""))
        .collect();
    match inside.trim().is_empty() {
        true => format!(
            "{}[\n{}\n{key_indent}]{}",
            &text[..open],
            lines.join(",\n"),
            &text[close + 1..]
        ),
        false => {
            let last = open + 1 + inside.trim_end().len();
            format!("{},\n{}{}", &text[..last], lines.join(",\n"), &text[last..])
        }
    }
}

/// The spaces at the start of the line holding byte `at`.
fn line_indent(text: &str, at: usize) -> String {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let line = &text[start..at];
    line[..line.len() - line.trim_start().len()].to_string()
}

/// A file with no `exclude` list: add one just before the last closing brace.
fn add_list(text: &str, items: &[String]) -> Result<String, String> {
    let end = text.rfind('}').ok_or("publish.json has no closing brace")?;
    let before = text[..end].trim_end();
    let comma = if before.ends_with('{') { "" } else { "," };
    let lines: Vec<String> = items.iter().map(|p| format!("    \"{p}\"")).collect();
    Ok(format!(
        "{before}{comma}\n  \"exclude\": [\n{}\n  ]\n{}",
        lines.join(",\n"),
        &text[end..]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pats(p: &[&str]) -> Vec<String> {
        p.iter().map(|s| s.to_string()).collect()
    }

    /// A new script is added at the end of the list in its indentation; the fixtures are already covered.
    #[test]
    fn a_new_script_joins_the_list() {
        let text = "{\n  \"include\": [\"scripts/**\"],\n  \"exclude\": [\n    \"scripts/fixtures/**\",\n    \"scripts/old.ron\"\n  ]\n}\n";
        let (out, added) = add_excludes(
            text,
            &pats(&[
                "scripts/new.ron",
                "scripts/fixtures/new/**",
                "scripts/old.ron",
            ]),
        )
        .unwrap();
        assert_eq!(added, pats(&["scripts/new.ron"]));
        assert_eq!(
            out,
            "{\n  \"include\": [\"scripts/**\"],\n  \"exclude\": [\n    \"scripts/fixtures/**\",\n    \"scripts/old.ron\",\n    \"scripts/new.ron\"\n  ]\n}\n"
        );
        let (again, none) = add_excludes(&out, &pats(&["scripts/new.ron"])).unwrap();
        assert!(none.is_empty() && again == out, "already there: unchanged");
    }

    /// An empty list and a missing list both end up with the patterns.
    #[test]
    fn empty_and_missing_lists() {
        let (out, _) =
            add_excludes("{\n  \"exclude\": []\n}\n", &pats(&["scripts/a.ron"])).unwrap();
        assert_eq!(out, "{\n  \"exclude\": [\n    \"scripts/a.ron\"\n  ]\n}\n");
        let (out, _) =
            add_excludes("{\n  \"repo\": \"x\"\n}\n", &pats(&["scripts/a.ron"])).unwrap();
        assert_eq!(
            out,
            "{\n  \"repo\": \"x\",\n  \"exclude\": [\n    \"scripts/a.ron\"\n  ]\n}\n"
        );
    }

    /// Brackets inside a pattern don't end the list early.
    #[test]
    fn brackets_inside_strings() {
        let text = "{ \"exclude\": [\"a[1].ron\"] }";
        let (out, _) = add_excludes(text, &pats(&["b.ron"])).unwrap();
        assert!(
            out.contains("\"a[1].ron\",\n") && out.contains("\"b.ron\""),
            "{out}"
        );
    }

    /// The project's real publish.json reads, and the scripts it leaves out are seen as listed.
    #[test]
    fn the_real_publish_json_reads() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../publish.json");
        let Ok(text) = std::fs::read_to_string(path) else {
            return; // the public copy of the project has no publish.json
        };
        let (_, added) = add_excludes(&text, &pats(&["scripts/fixtures/x/**"])).unwrap();
        assert!(
            added.is_empty(),
            "scripts/fixtures/** covers every fixture folder"
        );
    }
}
