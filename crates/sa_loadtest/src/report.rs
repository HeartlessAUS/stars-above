//! # The report: tables on screen, and the same tables as Markdown and JSON
//!
//! A run makes [`Table`]s. Each finished one is printed at once and both files are written again, so a run that is
//! stopped half-way leaves everything it had finished. Every report starts with the facts a number needs beside it:
//! which build, which processor, how much memory, and what else was running.

use crate::pc;
use std::io;
use std::path::{Path, PathBuf};

/// One cell of a table.
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Text(String),
    /// A number and how many decimals to show (JSON gets it the same way).
    Number(f64, usize),
}

/// A text cell.
pub fn text(t: impl Into<String>) -> Cell {
    Cell::Text(t.into())
}

/// A number cell with `decimals` decimals.
pub fn num(n: f64, decimals: usize) -> Cell {
    Cell::Number(n, decimals)
}

/// A whole number cell.
pub fn count(n: usize) -> Cell {
    Cell::Number(n as f64, 0)
}

/// A percentage of the PC that other programs used, or "?".
pub fn others(b: Option<pc::Busy>) -> Cell {
    b.map_or(text("?"), |b| num(b.others_pct, 0))
}

impl Cell {
    fn shown(&self) -> String {
        match self {
            Cell::Text(t) => t.clone(),
            Cell::Number(n, decimals) => format!("{n:.decimals$}"),
        }
    }

    fn json(&self) -> String {
        match self {
            Cell::Text(t) => json_text(t),
            Cell::Number(n, _) if !n.is_finite() => "null".into(), // JSON has no "not a number"
            Cell::Number(..) => self.shown(),
        }
    }
}

/// One table: a title, what it means, and its rows.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub title: String,
    pub about: String,
    pub columns: Vec<&'static str>,
    pub rows: Vec<Vec<Cell>>,
    /// False: only in the files (long lists).
    pub on_screen: bool,
}

impl Table {
    /// An empty table.
    pub fn new(
        title: impl Into<String>,
        about: impl Into<String>,
        columns: &[&'static str],
    ) -> Table {
        Table {
            title: title.into(),
            about: about.into(),
            columns: columns.to_vec(),
            rows: Vec::new(),
            on_screen: true,
        }
    }

    /// Add a row (one cell for each column).
    pub fn row(&mut self, cells: Vec<Cell>) {
        debug_assert_eq!(cells.len(), self.columns.len(), "{}", self.title);
        self.rows.push(cells);
    }

    /// The table for a screen: columns lined up, numbers to the right.
    fn screen(&self) -> String {
        let shown: Vec<Vec<String>> = (self.rows.iter())
            .map(|r| r.iter().map(Cell::shown).collect())
            .collect();
        let widths: Vec<usize> = (0..self.columns.len())
            .map(|c| {
                (shown.iter().map(|r| r[c].chars().count()))
                    .chain([self.columns[c].chars().count()])
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        let is_number = |c: usize| self.rows.iter().any(|r| matches!(r[c], Cell::Number(..)));
        let line = |cells: Vec<&str>| {
            let padded: Vec<String> = (cells.iter().enumerate())
                .map(|(c, t)| {
                    let w = widths[c];
                    if is_number(c) {
                        format!("{t:>w$}")
                    } else {
                        format!("{t:<w$}")
                    }
                })
                .collect();
            format!("  {}\n", padded.join("  ").trim_end())
        };
        let mut out = format!("\n{}\n", self.title);
        out.push_str(&line(self.columns.clone()));
        for r in &shown {
            out.push_str(&line(r.iter().map(String::as_str).collect()));
        }
        out
    }

    fn markdown(&self) -> String {
        let safe = |t: String| t.replace('|', "/").replace('\n', " ");
        let line = |cells: Vec<String>| format!("| {} |\n", cells.join(" | "));
        let mut out = format!("\n## {}\n\n{}\n\n", self.title, self.about);
        out.push_str(&line(self.columns.iter().map(|c| c.to_string()).collect()));
        out.push_str(&line(vec!["---".into(); self.columns.len()]));
        for r in &self.rows {
            out.push_str(&line(r.iter().map(|c| safe(c.shown())).collect()));
        }
        out
    }

    fn json(&self) -> String {
        let rows: Vec<String> = (self.rows.iter())
            .map(|r| {
                let cells: Vec<String> = (self.columns.iter().zip(r))
                    .map(|(c, cell)| format!("{}: {}", json_text(c), cell.json()))
                    .collect();
                format!("      {{{}}}", cells.join(", "))
            })
            .collect();
        format!(
            "    {{\"title\": {}, \"about\": {}, \"rows\": [\n{}\n    ]}}",
            json_text(&self.title),
            json_text(&self.about),
            rows.join(",\n")
        )
    }
}

/// A text as JSON writes it.
fn json_text(t: &str) -> String {
    let mut out = String::from("\"");
    for c in t.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A whole report: the facts, the tables so far, and remarks.
pub struct Report {
    name: &'static str,
    folder: PathBuf,
    facts: Vec<(&'static str, String)>,
    tables: Vec<Table>,
    remarks: Vec<String>,
}

impl Report {
    /// A new report called `name` in `folder`, with the facts about this PC and this build. Prints them.
    pub fn new(name: &'static str, folder: &Path, command: &str) -> Report {
        let memory = pc::memory_total().map_or("unknown".into(), |b| {
            format!("{:.0} GB", b as f64 / (1u64 << 30) as f64)
        });
        let facts = vec![
            ("command", command.to_string()),
            ("build", build_name()),
            ("processor", pc::cpu_name()),
            ("processor threads", pc::threads().to_string()),
            ("memory", memory),
            ("priority", pc::priority().to_string()),
            (
                "builds and games running at the start",
                pc::known_programs(),
            ),
        ];
        for (what, value) in &facts {
            println!("{what}: {value}");
        }
        Report {
            name,
            folder: folder.to_path_buf(),
            facts,
            tables: Vec::new(),
            remarks: Vec::new(),
        }
    }

    /// A finished table: print it and save everything so far.
    pub fn table(&mut self, t: Table) {
        if t.on_screen {
            print!("{}", t.screen());
        }
        self.tables.push(t);
        self.save_or_say();
    }

    /// Something the reader must know (a planet crashed, players hardly moved, a run was cut short).
    pub fn remark(&mut self, r: impl Into<String>) {
        let r = r.into();
        println!("  NOTE: {r}");
        self.remarks.push(r);
        self.save_or_say();
    }

    fn save_or_say(&self) {
        if let Err(e) = self.save() {
            eprintln!("the report couldn't be saved: {e}");
        }
    }

    fn save(&self) -> io::Result<()> {
        std::fs::create_dir_all(&self.folder)?;
        self.write("md", &self.markdown())?;
        self.write("json", &self.json())
    }

    /// Write beside the old file, then swap, so a stop in the middle never leaves half a report.
    fn write(&self, ending: &str, text: &str) -> io::Result<()> {
        let file = self.folder.join(format!("{}.{ending}", self.name));
        let new = self.folder.join(format!("{}.{ending}.new", self.name));
        std::fs::write(&new, text)?;
        std::fs::rename(&new, &file)
    }

    /// Where the reports are, for the closing line.
    pub fn files(&self) -> String {
        let file = self.folder.join(self.name);
        format!("{}.md and .json", file.display())
    }

    fn markdown(&self) -> String {
        let mut out = format!("# Server load bench: {}\n\n", self.name);
        for (what, value) in &self.facts {
            out.push_str(&format!("- **{what}:** {value}\n"));
        }
        out.push_str(
            "\nMeasured on this PC, with whatever else it was doing (\"other programs %\" beside each row: their share \
             of all processor threads). Anything about a rented server is an estimate and says so.\n",
        );
        for t in &self.tables {
            out.push_str(&t.markdown());
        }
        if !self.remarks.is_empty() {
            out.push_str("\n## Notes\n\n");
            for r in &self.remarks {
                out.push_str(&format!("- {}\n", r.replace('\n', " ")));
            }
        }
        out
    }

    fn json(&self) -> String {
        let facts: Vec<String> = (self.facts.iter())
            .map(|(what, value)| format!("    {}: {}", json_text(what), json_text(value)))
            .collect();
        let tables: Vec<String> = self.tables.iter().map(Table::json).collect();
        let remarks: Vec<String> = (self.remarks.iter())
            .map(|r| format!("    {}", json_text(r)))
            .collect();
        format!(
            "{{\n  \"run\": {},\n  \"facts\": {{\n{}\n  }},\n  \"tables\": [\n{}\n  ],\n  \"notes\": [\n{}\n  ]\n}}\n",
            json_text(self.name),
            facts.join(",\n"),
            tables.join(",\n"),
            remarks.join(",\n")
        )
    }
}

/// Which build this is: the name of the folder the program lies in ("play", "release", "debug").
fn build_name() -> String {
    let folder = (std::env::current_exe().ok())
        .and_then(|p| Some(p.parent()?.file_name()?.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "unknown".into());
    if cfg!(debug_assertions) {
        format!("{folder} (NOT optimised: don't quote these numbers, build with --profile play)")
    } else {
        folder
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Table {
        let mut t = Table::new("Costs", "What it costs.", &["what", "ms"]);
        t.row(vec![text("walk | \"dig\""), num(1.234, 2)]);
        t.row(vec![text("sea"), num(f64::NAN, 1)]);
        t
    }

    #[test]
    fn the_screen_lines_numbers_up_on_the_right() {
        let shown = sample().screen();
        assert!(shown.contains("  what            ms\n"), "{shown}");
        assert!(shown.contains("  walk | \"dig\"  1.23\n"), "{shown}");
    }

    #[test]
    fn markdown_keeps_its_columns() {
        assert!(sample().markdown().contains("| walk / \"dig\" | 1.23 |\n"));
    }

    #[test]
    fn json_is_escaped_and_has_no_nan() {
        let j = sample().json();
        assert!(
            j.contains(r#"{"what": "walk | \"dig\"", "ms": 1.23}"#),
            "{j}"
        );
        assert!(j.contains(r#""ms": null"#), "{j}");
        assert_eq!(json_text("a\\b\n\u{1}"), r#""a\\b\n\u0001""#);
    }
}
