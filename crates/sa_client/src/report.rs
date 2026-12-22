//! # Bug reports: the folder a report is written into (report key, plan G-0026 step 4, "the issues contract")
//!
//! **What it's for.** When Hearty presses F9 and types a sentence, when a detector notices something suspicious, or
//! when the game crashes, everything an agent needs to see the moment again is written into ONE folder:
//!
//! ```text
//!  <project>/notes/issues/incoming/2026-12-20-184501-f9/      (or reports/ next to saves/; see report/policy.rs)
//!      report.md        what happened, where and when, the last 30 events, the files, how to replay it
//!      start.sav        the save the session began from  (or start.txt: the scenario and seed it began from)
//!      inputs.rec       the recording: every input since the load (recorder.rs), so it replays tick for tick
//!      flight-log.ron   the rolling gameplay log (flight_log.rs)
//!      end.sav          the world at the moment of the report (if dev.report_end_save)
//!      shot.png         the screen as it was (if dev.report_screenshot; written by the window)
//!      settings.ron     a copy of the window's settings · tuning.ron  the server's feel numbers
//! ```
//!
//! The game never invents an issue id: the workspace's `notes.py adopt-reports` (written by the main agent) turns the
//! folder into `notes/issues/E-0042-<slug>.md` plus `E-0042-files/`. So `report.md`'s frontmatter keys are a CONTRACT
//! (see [`frontmatter`]) and must not change without the adopter changing too. Replay finds its files by NAME inside
//! the folder, never by the folder's name, so a renamed folder replays the same.
//!
//! This file only knows about text and files (engine-free, tested in a temp folder). `report/gather.rs` fills a
//! report from a session; `report/policy.rs` decides where reports go and when an auto-report may be saved; the
//! window's `apps/mq_client/src/report.rs` adds the key, the text box and the screenshot.

use std::path::{Path, PathBuf};

pub mod check;
pub mod gather;
pub mod policy;
pub mod redact; // fix run 5: the join address and the home folder stay out of reports

/// The report's own text file inside the folder.
pub const REPORT_MD: &str = "report.md";
/// The other files a report can hold, in the order `report.md` lists them (the issues contract's names).
pub const REPORT_FILES: [&str; 8] = [
    "start.sav",
    "start.txt",
    "inputs.rec",
    "flight-log.ron",
    "end.sav",
    "shot.png",
    "settings.ron",
    "tuning.ron",
];
/// How many of the newest gameplay-log events `report.md` lists.
pub const EVENTS_LISTED: usize = 30;
/// A title is the sentence's first this-many characters, cut at a word.
pub const TITLE_CHARS: usize = 60;

/// What made the report: Hearty's key, a detector, or a crash. Written as `source:` and into the folder's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportSource {
    F9,
    Auto,
    Crash,
}

impl ReportSource {
    /// The contract's word: `f9`, `auto` or `crash`.
    pub fn as_str(self) -> &'static str {
        match self {
            ReportSource::F9 => "f9",
            ReportSource::Auto => "auto",
            ReportSource::Crash => "crash",
        }
    }
}

/// A calendar time (the PC's local time in the game; UTC where local time isn't known).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReportTime {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl ReportTime {
    /// `YYYY-MM-DD-HHMMSS`, the start of the folder's name.
    pub fn folder_stamp(&self) -> String {
        format!(
            "{}-{:02}{:02}{:02}",
            self.date(),
            self.hour,
            self.minute,
            self.second
        )
    }

    /// `YYYY-MM-DD` (the `created:` value).
    pub fn date(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// The UTC time `unix_s` seconds after 1970. The calendar maths is Howard Hinnant's public-domain
    /// `civil_from_days` (http://howardhinnant.github.io/date_algorithms.html), as in `sa_save`'s `utc_date`.
    pub fn from_unix_utc(unix_s: u64) -> ReportTime {
        let z = (unix_s / 86_400) as i64 + 719_468; // days since 0000-03-01
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let secs = unix_s % 86_400;
        ReportTime {
            year: (yoe + era * 400 + i64::from(month <= 2)) as i32,
            month: month as u8,
            day: day as u8,
            hour: (secs / 3600) as u8,
            minute: (secs / 60 % 60) as u8,
            second: (secs % 60) as u8,
        }
    }
}

/// Everything `report.md` says (the files are listed from the folder itself).
#[derive(Clone, Debug, PartialEq)]
pub struct ReportText {
    pub source: ReportSource,
    /// Hearty's sentence (F9, verbatim, may be empty), the detector's message (auto) or the panic message (crash).
    pub words: String,
    /// The detector's name for an auto-report (`fell_through_deck`); empty otherwise.
    pub trigger: String,
    /// An agent's guess at the area from the detector (ships, water, sand, pieces, flight); empty for F9.
    pub area: String,
    /// The build: its commit, plus the program file's date (`7675bef (exe 2026-12-20 18:02)`).
    pub found_in: String,
    pub scenario: String,
    pub tick: u64,
    /// `YYYY-MM-DD`.
    pub created: String,
    /// "Where and when": one line each (scenario, seed, tick, the player's numbers, zoom, look…).
    pub where_lines: Vec<String>,
    /// The newest gameplay-log events, oldest first (`tick N: what`).
    pub events: Vec<String>,
    /// Every suspicious event this session (`tick N: what`).
    pub suspicions: Vec<String>,
    /// Anything else worth a section of its own (a crash's backtrace, "no recording: the recorder was off").
    pub notes: Vec<String>,
    /// Gravity everywhere (S0): the gravity at the player when the report was made, as [`sa_server::gravity_label`]
    /// prints it ("0.16 g (Moon)"); empty when unknown (crash reports). Goes into the summary line.
    pub gravity: String,
}

/// The report's title: the sentence's first ~60 characters cut at a word (F9), "Auto: <message>" or
/// "Crash: <message>" (cut the same way). An empty F9 sentence gives "F9 report (no words)".
pub fn title(source: ReportSource, words: &str) -> String {
    let words = one_line(words);
    match source {
        ReportSource::F9 if words.is_empty() => "F9 report (no words)".to_string(),
        ReportSource::F9 => cut_at_word(&words, TITLE_CHARS),
        ReportSource::Auto => format!("Auto: {}", cut_at_word(&words, TITLE_CHARS)),
        ReportSource::Crash => format!("Crash: {}", cut_at_word(&words, TITLE_CHARS)),
    }
}

/// `text` cut to at most `max` characters at the last space before the cut, with "…" when anything was cut. A single
/// word longer than `max` is cut mid-word (there's no space to cut at).
pub fn cut_at_word(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let head: String = text.chars().take(max).collect();
    let cut = head.rfind(' ').filter(|&i| i > 0).unwrap_or(head.len());
    format!("{}…", head[..cut].trim_end())
}

/// Newlines and tabs become spaces, and the ends are trimmed (titles and summaries are one line).
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `4812` → `4,812` (the summary's tick, easier to read).
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A YAML double-quoted string (backslashes and quotes escaped, one line).
pub fn yaml_quote(text: &str) -> String {
    let escaped = one_line(text).replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// The text inside a [`yaml_quote`]d string (undoes its escapes, one character at a time so `\\"` reads right).
pub fn yaml_unquote(quoted: &str) -> String {
    let inner = quoted.trim();
    let inner = inner.strip_prefix('"').unwrap_or(inner);
    let inner = inner.strip_suffix('"').unwrap_or(inner);
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.extend(chars.next()),
            _ => out.push(c),
        }
    }
    out
}

/// The `summary:` line's text: "F9 report from float-boat at tick 4,812, gravity 0.16 g (Moon): <words>" (or
/// "Auto-report…", "Crash report…"). Gravity everywhere (S0): the gravity part only when it's known, so the agent
/// reading a report from its phone knows at once which gravity it was.
pub fn summary(t: &ReportText) -> String {
    let what = match t.source {
        ReportSource::F9 => "F9 report",
        ReportSource::Auto => "Auto-report",
        ReportSource::Crash => "Crash report",
    };
    let words = if t.words.trim().is_empty() {
        "(no words)".to_string()
    } else {
        one_line(&t.words)
    };
    let gravity = match t.gravity.is_empty() {
        true => String::new(),
        false => format!(", gravity {}", t.gravity),
    };
    format!(
        "{what} from {} at tick {}{gravity}: {words}",
        t.scenario,
        thousands(t.tick)
    )
}

/// The frontmatter: EXACTLY the issues contract's keys, in its order (the adopter reads them).
pub fn frontmatter(t: &ReportText) -> String {
    let plain = |s: &str| {
        let safe =
            !s.is_empty() && (s.chars()).all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if safe { s.to_string() } else { yaml_quote(s) }
    };
    [
        "---".to_string(),
        "type: issue".to_string(),
        format!("title: {}", yaml_quote(&title(t.source, &t.words))),
        "status: new".to_string(),
        format!("summary: {}", yaml_quote(&summary(t))),
        "project: stars-above".to_string(),
        format!("source: {}", t.source.as_str()),
        format!("trigger: {}", yaml_quote(&t.trigger)),
        "severity: unsorted".to_string(),
        format!("area: {}", yaml_quote(&t.area)),
        format!("found_in: {}", yaml_quote(&t.found_in)),
        format!("scenario: {}", plain(&t.scenario)),
        format!("tick: {}", t.tick),
        format!("created: {}", t.created),
        "---".to_string(),
    ]
    .join("\n")
}

/// A new, empty report folder `<base>/<YYYY-MM-DD-HHMMSS>-<source>/` (with `-2`, `-3`… only if that name is taken:
/// two reports in one second). Creates `base` too. Fix run 5: only "that name is taken" tries the next name; any
/// other failure (no permission, a full disk, `base` is a file) returns at once with the system's own reason, instead
/// of trying 99 names and blaming the names.
pub fn new_folder(base: &Path, time: &ReportTime, source: ReportSource) -> Result<PathBuf, String> {
    std::fs::create_dir_all(base)
        .map_err(|e| format!("can't make the report folder {}: {e}", base.display()))?;
    let name = format!("{}-{}", time.folder_stamp(), source.as_str());
    for n in 1..100 {
        let dir = match n {
            1 => base.join(&name),
            _ => base.join(format!("{name}-{n}")),
        };
        // create_dir (not _all) fails if it exists, so two writers can't share a folder.
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("can't make {}: {e}", dir.display())),
        }
    }
    Err(format!(
        "no free report folder name for {name} in {}",
        base.display()
    ))
}

/// Delete a report folder that failed half-way (fix run 5), so no folder without `report.md` is left for the
/// adopter to trip over. WHY one entry at a time and not a whole-tree delete: a report folder is flat, and deleting
/// only the files (and EMPTY folders) directly inside a folder we made ourselves can never reach anything else. If
/// the folder still isn't empty (something we couldn't delete), it stays and the error says so.
pub fn discard_folder(folder: &Path) -> Result<(), String> {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let _ = match path.is_dir() {
            true => std::fs::remove_dir(&path), // only succeeds when empty
            false => std::fs::remove_file(&path),
        };
    }
    std::fs::remove_dir(folder)
        .map_err(|e| format!("couldn't remove the half-written {}: {e}", folder.display()))
}

/// Write attachments into the folder (names from [`REPORT_FILES`]).
pub fn write_files(folder: &Path, files: &[(String, Vec<u8>)]) -> Result<(), String> {
    for (name, bytes) in files {
        std::fs::write(folder.join(name), bytes).map_err(|e| format!("can't write {name}: {e}"))?;
    }
    Ok(())
}

/// Write `report.md` (call it LAST: its Files section lists what's in the folder). `shown_path` is how the Replay
/// section names the folder (relative to the project folder when it's inside it).
pub fn write_report_md(folder: &Path, t: &ReportText, shown_path: &str) -> Result<PathBuf, String> {
    let path = folder.join(REPORT_MD);
    let text = format!("{}\n{}", frontmatter(t), body(t, folder, shown_path));
    std::fs::write(&path, text).map_err(|e| format!("can't write {REPORT_MD}: {e}"))?;
    Ok(path)
}

/// The Markdown after the frontmatter (the contract's sections, in order).
fn body(t: &ReportText, folder: &Path, shown_path: &str) -> String {
    let list = |lines: &[String], none: &str| match lines.is_empty() {
        true => format!("{none}\n"),
        false => lines.iter().map(|l| format!("- {l}\n")).collect(),
    };
    let what = match (t.source, t.words.trim().is_empty()) {
        (ReportSource::F9, true) => "(F9 with an empty sentence)".to_string(),
        _ => t.words.trim().to_string(),
    };
    let mut out = format!("# {}\n\n", title(t.source, &t.words));
    out += &format!("## What happened\n{what}\n\n");
    out += &format!("## Where and when\n{}\n", list(&t.where_lines, "(unknown)"));
    out += &format!(
        "## Last {EVENTS_LISTED} events\n{}\n",
        list(&t.events, "(none logged)")
    );
    out += &format!(
        "## Detector events this session\n{}\n",
        list(&t.suspicions, "none")
    );
    out += &format!("## Files\n{}\n", list(&file_lines(folder), "(none)"));
    for note in &t.notes {
        out += &format!("{note}\n\n");
    }
    out += &format!(
        "## Replay\n`cargo run -p sa_harness -- --replay \"{shown_path}\"`  ·  agent window: \
         `cargo run --profile play --target-dir target/agent -p mq_client -- --agent --replay \"{shown_path}\"`  \
         (after adoption, use the `E-xxxx-files` folder instead; replay finds the files by name)\n"
    );
    out
}

/// One line per file in the folder, contract files first in their order, then anything else: a relative link and
/// the size.
fn file_lines(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n != REPORT_MD)
        .collect();
    let rank = |n: &str| REPORT_FILES.iter().position(|f| *f == n).unwrap_or(99);
    names.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a.cmp(b)));
    names
        .iter()
        .map(|n| {
            let size = std::fs::metadata(folder.join(n)).map_or(0, |m| m.len());
            format!("[{n}]({n}) ({} bytes)", thousands(size))
        })
        .collect()
}

/// F9 within 10 s of an auto-report: add Hearty's sentence to THAT report instead of making a new one. The words go
/// at the end of "What happened" (marked as Hearty's) and onto the end of the summary.
pub fn append_words(folder: &Path, words: &str, seconds_after: f64) -> Result<(), String> {
    let path = folder.join(REPORT_MD);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("can't read report.md: {e}"))?;
    let words = one_line(words);
    let added = format!(
        "\n**Hearty's words (F9, {seconds_after:.0} s after the auto-report):** {}\n",
        if words.is_empty() { "(empty)" } else { &words }
    );
    let at = text
        .find("\n## Where and when")
        .ok_or("report.md has no Where and when section")?;
    let mut out = format!("{}{added}{}", &text[..at], &text[at..]);
    let summary_line = out
        .lines()
        .find(|l| l.starts_with("summary: "))
        .map(str::to_string);
    if let Some(line) = summary_line {
        let inner = yaml_unquote(&line["summary: ".len()..]);
        let new = format!(
            "summary: {}",
            yaml_quote(&format!("{inner}. Hearty: {words}"))
        );
        out = out.replacen(&line, &new, 1);
    }
    std::fs::write(&path, out).map_err(|e| format!("can't write report.md: {e}"))
}

#[cfg(test)]
mod tests;
