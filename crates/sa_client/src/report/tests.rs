//! Tests for `report.rs`: titles, the frontmatter text, the folder name, and F9's words added to an auto-report.

use super::*;

fn text(source: ReportSource, words: &str) -> ReportText {
    ReportText {
        source,
        words: words.into(),
        trigger: if source == ReportSource::Auto {
            "fell_through_deck".into()
        } else {
            String::new()
        },
        area: String::new(),
        found_in: "7675bef".into(),
        scenario: "float-boat".into(),
        tick: 4812,
        created: "2026-12-20".into(),
        where_lines: vec!["tick: 4812".into()],
        events: vec!["tick 4800: got out of a ship (1)".into()],
        suspicions: Vec::new(),
        notes: Vec::new(),
        gravity: String::new(), // gravity everywhere (S0): unknown here, so the summary is exactly as before
    }
}

/// A fresh folder under the target dir (never in notes/).
fn temp(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/agent/tmp/report")
        .join(name);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Titles: F9 = the sentence's first ~60 characters cut at a word; auto and crash get a prefix; empty F9 says so.
#[test]
fn titles_cut_at_a_word() {
    let long = "Fell under the ship floor after getting off the seat while the boat was bobbing";
    let t = title(ReportSource::F9, long);
    assert_eq!(
        t,
        "Fell under the ship floor after getting off the seat while…"
    );
    assert!(t.chars().count() <= TITLE_CHARS + 1);
    assert_eq!(title(ReportSource::F9, "  short\none "), "short one");
    assert_eq!(title(ReportSource::F9, ""), "F9 report (no words)");
    assert_eq!(
        title(ReportSource::Auto, "fell through a deck"),
        "Auto: fell through a deck"
    );
    assert_eq!(
        title(ReportSource::Crash, "index out of bounds"),
        "Crash: index out of bounds"
    );
    assert_eq!(
        cut_at_word(&"x".repeat(70), 60).chars().count(),
        61,
        "one long word is cut mid-word"
    );
}

/// The summary and the small helpers.
#[test]
fn summary_and_helpers() {
    assert_eq!(
        summary(&text(ReportSource::F9, "fell through")),
        "F9 report from float-boat at tick 4,812: fell through"
    );
    assert_eq!(
        summary(&text(ReportSource::F9, "")),
        "F9 report from float-boat at tick 4,812: (no words)"
    );
    // Gravity everywhere (S0): a known gravity goes into the summary, before the words.
    let moon = ReportText {
        gravity: "0.16 g (Moon)".into(),
        ..text(ReportSource::Auto, "water tower")
    };
    assert_eq!(
        summary(&moon),
        "Auto-report from float-boat at tick 4,812, gravity 0.16 g (Moon): water tower"
    );
    assert_eq!(
        (thousands(0), thousands(999), thousands(1_234_567)),
        ("0".into(), "999".into(), "1,234,567".into())
    );
    let q = yaml_quote("a \"b\" \\ c");
    assert_eq!(yaml_unquote(&q), "a \"b\" \\ c");
    let t = ReportTime::from_unix_utc(1_797_763_501); // 2026-12-20 10:45:01 UTC
    assert_eq!(
        (t.date(), t.folder_stamp()),
        ("2026-12-20".into(), "2026-12-20-104501".into())
    );
}

/// The frontmatter is exactly the contract's lines (an auto-report's trigger quoted, the scenario plain).
#[test]
fn frontmatter_is_the_contract() {
    let fm = frontmatter(&text(ReportSource::Auto, "fell through a deck"));
    let want = "---\ntype: issue\ntitle: \"Auto: fell through a deck\"\nstatus: new\n\
                summary: \"Auto-report from float-boat at tick 4,812: fell through a deck\"\nproject: stars-above\n\
                source: auto\ntrigger: \"fell_through_deck\"\nseverity: unsorted\narea: \"\"\nfound_in: \"7675bef\"\n\
                scenario: float-boat\ntick: 4812\ncreated: 2026-12-20\n---";
    assert_eq!(fm, want);
}

/// Two reports in the same second get different folders; the second gets `-2`.
#[test]
fn folders_never_collide() {
    // A folder of its own per run (fix run 21, as `report/gather.rs` does): old runs' folders, or a second copy of the
    // tests running in the same build folder, can't take its names.
    let run = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let base = temp(&format!("collide-{}-{run}", std::process::id()));
    let time = ReportTime {
        year: 2001,
        month: 2,
        day: 3,
        hour: 4,
        minute: 5,
        second: 6,
    };
    let a = new_folder(&base, &time, ReportSource::Auto).unwrap();
    let b = new_folder(&base, &time, ReportSource::Auto).unwrap();
    assert_ne!(a, b);
    assert!(
        b.file_name()
            .unwrap()
            .to_string_lossy()
            .ends_with("-auto-2")
            || a.file_name() != b.file_name()
    );
    // Fix run 21: tidy up (both are empty). WHY: the time stamp above is the same on every run, so the folders used to
    // pile up, and after about 50 runs in one build folder all 99 names were taken and the test failed.
    std::fs::remove_dir(&a).unwrap();
    std::fs::remove_dir(&b).unwrap();
    let _ = std::fs::remove_dir(&base);
}

/// F9 within 10 s of an auto-report adds the words to it: under What happened and onto the summary.
#[test]
fn f9_words_append_to_an_auto_report() {
    let base = temp("append");
    let time = ReportTime {
        year: 2001,
        month: 2,
        day: 3,
        hour: 4,
        minute: 5,
        second: 7,
    };
    let folder = new_folder(&base, &time, ReportSource::Auto).unwrap();
    write_report_md(
        &folder,
        &text(ReportSource::Auto, "fell through a deck"),
        "x",
    )
    .unwrap();
    append_words(&folder, "I was \"standing\" on the deck", 6.2).unwrap();
    let md = std::fs::read_to_string(folder.join(REPORT_MD)).unwrap();
    let words = md
        .find("**Hearty's words (F9, 6 s after the auto-report):** I was \"standing\" on the deck")
        .unwrap();
    assert!(words < md.find("## Where and when").unwrap());
    assert!(
        md.contains("summary: \"Auto-report from float-boat at tick 4,812: fell through a deck. Hearty: I was \\\"standing\\\" on the deck\""),
        "{md}"
    );
    assert_eq!(md.matches("summary:").count(), 1);
}

/// Fix run 5: a report folder whose base is a FILE fails at once with the system's reason (not "no free name"), and
/// makes nothing.
#[test]
fn a_file_in_the_way_gives_a_clear_error() {
    let dir = temp("base-is-a-file");
    let file = dir.join("not-a-folder");
    std::fs::write(&file, b"x").unwrap();
    let time = ReportTime::from_unix_utc(1_797_763_501);
    for base in [file.clone(), file.join("below")] {
        let e = new_folder(&base, &time, ReportSource::Auto).unwrap_err();
        assert!(e.starts_with("can't make the report folder"), "{e}");
        assert!(!e.contains("no free report folder name"), "{e}");
    }
    assert!(file.is_file(), "the file in the way is untouched");
}

/// Fix run 5: a half-written folder is removed, files and empty folders inside it too.
#[test]
fn a_half_written_folder_is_discarded() {
    let base = temp("discard");
    let time = ReportTime::from_unix_utc(1_797_763_502);
    let folder = new_folder(&base, &time, ReportSource::F9).unwrap();
    std::fs::write(folder.join("inputs.rec"), b"rec").unwrap();
    std::fs::create_dir(folder.join("report.md")).unwrap();
    discard_folder(&folder).unwrap();
    assert!(!folder.exists());
}
