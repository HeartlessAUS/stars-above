//! # Dumby's action menu: one line of text → one [`Command`] (strict)
//!
//! **What it's for.** Dumby (the sandboxed tester, `bench/dumby/`) sends the game window ONE line per action over
//! the localhost channel (`channel.rs`). This file turns a line into a [`Command`], or refuses it with a reason. It is
//! deliberately strict: anything that isn't exactly a menu line is an error, never a guess, because the lines may come
//! from a small local model. The Python driver checks the same grammar first (`bench/dumby/menu.py`), so a refused
//! line here means the two disagree, which a test should catch.
//!
//! ```text
//!  "dig_at 8 20"  ──► words ──► verb "dig_at" ──► numbers checked against their ranges ──► Command::DigAt { 8, 20, 30 }
//!  "fly to mars"  ──► unknown verb ──► Err("unknown action 'fly'")
//! ```
//!
//! Coordinates: `dx dy` are pixels from the player's middle, y pointing DOWN (the game's own way: `dig_at 0 20` digs
//! under your feet). `walk_to x` takes the x that the text view prints (pixels from the scenario's start, + = right).
//! Ticks: 60 = one second; every count is 1 to `max_ticks` (the `dev.dumby_max_action_ticks` setting).

/// The furthest (px) a `dx` or `dy` may point from the player. WHY a limit: the game's own reach is shorter, so a
/// bigger number is always a mistake, and refusing it teaches the model the menu.
pub const MAX_OFFSET_PX: i64 = 256;

/// The furthest (px) `walk_to` may aim from the scenario's start (the planet wraps; this just bounds silly numbers).
pub const MAX_WALK_TO_PX: i64 = 100_000;

/// The longest report sentence (characters).
pub const MAX_WORDS: usize = 200;

/// Default ticks for the actions whose count is optional.
pub const JUMP_TICKS: u32 = 20;
pub const DIG_TICKS: u32 = 30;
pub const PLACE_TICKS: u32 = 10;

/// Which way to walk or tilt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// One action from the menu (plus a few lines only the driver may send: `view`, `label`, `quit`).
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Walk until the player's middle is at this x (px from the scenario's start), or blocked, or out of time.
    WalkTo {
        x: i64,
    },
    /// Hold left or right for `ticks`.
    Walk {
        side: Side,
        ticks: u32,
    },
    /// Hold jump for `ticks` (longer = higher, up to the game's limit).
    Jump {
        ticks: u32,
    },
    /// Point at (dx, dy) from your middle and hold dig.
    DigAt {
        dx: i64,
        dy: i64,
        ticks: u32,
    },
    /// Point at (dx, dy) and hold place with this material (`None` = stone).
    PlaceAt {
        dx: i64,
        dy: i64,
        material: Option<String>,
    },
    /// Point at (dx, dy) and hold place with the "mine the back wall" tool.
    MineBackAt {
        dx: i64,
        dy: i64,
        ticks: u32,
    },
    /// In water: up = hold jump; down = let go and sink.
    Swim {
        up: bool,
        ticks: u32,
    },
    /// Press E next to a ship's seat (get in) / while riding (get out).
    Board,
    Leave,
    /// Riding: hold thrust (W) / tilt (A or D).
    Thrust {
        ticks: u32,
    },
    Tilt {
        side: Side,
        ticks: u32,
    },
    /// "Drop a crate": place a block 40 px above (dx from your middle), in open air, so it breaks off and falls.
    DropBlock {
        dx: i64,
        material: Option<String>,
    },
    /// Do nothing for `ticks`.
    Wait {
        ticks: u32,
    },
    /// Load the focus scenario again, fresh (the reset button).
    Reset,
    /// Press the report button with these words (the real F9 report: screenshot, inputs.rec, gameplay log).
    Report {
        words: String,
    },
    /// Driver only: send the text view now, no action.
    View,
    /// Driver only: who is driving (written into every report, e.g. "bot" or "model qwen3:8b").
    Label {
        text: String,
    },
    /// Driver only: close the window.
    Quit,
    /// Stage 1b: dig the nearest boat's hull BELOW the waterline (`hull.rs` finds the spot) and hold dig there for
    /// `ticks` (`None` = the `dev.dumby_dig_hull_ticks` setting, 70). Appended last so older lines keep their place.
    DigHull {
        ticks: Option<u32>,
    },
}

impl Command {
    /// The verb as written in the menu (for the gameplay log and the replies).
    pub fn verb(&self) -> &'static str {
        match self {
            Command::WalkTo { .. } => "walk_to",
            Command::Walk { .. } => "walk",
            Command::Jump { .. } => "jump",
            Command::DigAt { .. } => "dig_at",
            Command::PlaceAt { .. } => "place_at",
            Command::MineBackAt { .. } => "mine_back_at",
            Command::Swim { .. } => "swim",
            Command::Board => "board",
            Command::Leave => "leave",
            Command::Thrust { .. } => "thrust",
            Command::Tilt { .. } => "tilt",
            Command::DropBlock { .. } => "drop_block",
            Command::Wait { .. } => "wait",
            Command::Reset => "reset",
            Command::Report { .. } => "report",
            Command::View => "view",
            Command::Label { .. } => "label",
            Command::Quit => "quit",
            Command::DigHull { .. } => "dig_hull",
        }
    }
}

/// Read one line. `max_ticks` = `dev.dumby_max_action_ticks`. Every mistake is an `Err` with a short reason the
/// driver shows the model ("dig_at needs 2 or 3 numbers").
pub fn parse(line: &str, max_ticks: u32) -> Result<Command, String> {
    let line = line.trim();
    if line.is_empty() {
        return Err("empty line".into());
    }
    if line.chars().any(|c| c.is_control()) {
        return Err("control characters aren't allowed".into());
    }
    let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
    // Words that take free text keep the rest of the line as it is.
    match verb {
        "report" => return report_words(rest).map(|words| Command::Report { words }),
        "label" => return label_text(rest).map(|text| Command::Label { text }),
        _ => {}
    }
    let args: Vec<&str> = rest.split_whitespace().collect();
    let t = |s: &str| ticks(s, max_ticks);
    match (verb, args.as_slice()) {
        ("walk_to", [x]) => Ok(Command::WalkTo {
            x: number(x, MAX_WALK_TO_PX)?,
        }),
        ("walk", [side, n]) => Ok(Command::Walk {
            side: side_word(side)?,
            ticks: t(n)?,
        }),
        ("jump", []) => Ok(Command::Jump { ticks: JUMP_TICKS }),
        ("jump", [n]) => Ok(Command::Jump { ticks: t(n)? }),
        ("dig_at", [dx, dy]) | ("dig_at", [dx, dy, _]) => Ok(Command::DigAt {
            dx: offset(dx)?,
            dy: offset(dy)?,
            ticks: args.get(2).map_or(Ok(DIG_TICKS), |n| t(n))?,
        }),
        ("place_at", [dx, dy]) | ("place_at", [dx, dy, _]) => Ok(Command::PlaceAt {
            dx: offset(dx)?,
            dy: offset(dy)?,
            material: args.get(2).map(|m| material(m)).transpose()?,
        }),
        ("mine_back_at", [dx, dy]) | ("mine_back_at", [dx, dy, _]) => Ok(Command::MineBackAt {
            dx: offset(dx)?,
            dy: offset(dy)?,
            ticks: args.get(2).map_or(Ok(DIG_TICKS), |n| t(n))?,
        }),
        ("swim", [way, n]) => Ok(Command::Swim {
            up: match *way {
                "up" => true,
                "down" => false,
                _ => return Err(format!("swim goes 'up' or 'down', not '{way}'")),
            },
            ticks: t(n)?,
        }),
        ("board", []) => Ok(Command::Board),
        ("leave", []) => Ok(Command::Leave),
        ("thrust", [n]) => Ok(Command::Thrust { ticks: t(n)? }),
        ("tilt", [side, n]) => Ok(Command::Tilt {
            side: side_word(side)?,
            ticks: t(n)?,
        }),
        ("drop_block", [dx]) | ("drop_block", [dx, _]) => Ok(Command::DropBlock {
            dx: offset(dx)?,
            material: args.get(1).map(|m| material(m)).transpose()?,
        }),
        ("wait", [n]) => Ok(Command::Wait { ticks: t(n)? }),
        ("reset", []) => Ok(Command::Reset),
        ("view", []) => Ok(Command::View),
        ("quit", []) => Ok(Command::Quit),
        ("dig_hull", []) => Ok(Command::DigHull { ticks: None }),
        ("dig_hull", [n]) => Ok(Command::DigHull { ticks: Some(t(n)?) }),
        (v, _) if KNOWN.contains(&v) => Err(format!("{v}: wrong numbers or words ({})", usage(v))),
        (v, _) => Err(format!("unknown action '{v}'")),
    }
}

/// Every verb, for the "wrong arguments" message.
const KNOWN: [&str; 19] = [
    "walk_to",
    "walk",
    "jump",
    "dig_at",
    "place_at",
    "mine_back_at",
    "swim",
    "board",
    "leave",
    "thrust",
    "tilt",
    "drop_block",
    "wait",
    "reset",
    "report",
    "view",
    "label",
    "quit",
    "dig_hull",
];

/// How a verb is written (shown when its arguments are wrong).
fn usage(verb: &str) -> &'static str {
    match verb {
        "walk_to" => "walk_to <x>",
        "walk" => "walk left|right <ticks>",
        "jump" => "jump [ticks]",
        "dig_at" => "dig_at <dx> <dy> [ticks]",
        "place_at" => "place_at <dx> <dy> [material]",
        "mine_back_at" => "mine_back_at <dx> <dy> [ticks]",
        "swim" => "swim up|down <ticks>",
        "thrust" => "thrust <ticks>",
        "tilt" => "tilt left|right <ticks>",
        "drop_block" => "drop_block <dx> [material]",
        "wait" => "wait <ticks>",
        "dig_hull" => "dig_hull [ticks]",
        _ => "no arguments",
    }
}

/// A whole number within ±`limit`.
fn number(word: &str, limit: i64) -> Result<i64, String> {
    let n: i64 = word
        .parse()
        .map_err(|_| format!("'{word}' isn't a whole number"))?;
    if n.abs() > limit {
        return Err(format!("{n} is out of range (±{limit})"));
    }
    Ok(n)
}

/// A dx or dy: within ±[`MAX_OFFSET_PX`].
fn offset(word: &str) -> Result<i64, String> {
    number(word, MAX_OFFSET_PX)
}

/// A tick count: 1 to `max`.
fn ticks(word: &str, max: u32) -> Result<u32, String> {
    let n: i64 = word
        .parse()
        .map_err(|_| format!("'{word}' isn't a whole number of ticks"))?;
    if n < 1 || n > max as i64 {
        return Err(format!("{n} ticks is out of range (1 to {max})"));
    }
    Ok(n as u32)
}

/// `left` or `right`.
fn side_word(word: &str) -> Result<Side, String> {
    match word {
        "left" => Ok(Side::Left),
        "right" => Ok(Side::Right),
        _ => Err(format!("'{word}' isn't left or right")),
    }
}

/// A placeable material's name (the game's own list: dirt, stone, sand, gravel, water).
fn material(word: &str) -> Result<String, String> {
    let ok = sa_server::PLACEABLE.iter().any(|m| m.name() == word);
    if ok {
        Ok(word.to_string())
    } else {
        let names: Vec<&str> = sa_server::PLACEABLE.iter().map(|m| m.name()).collect();
        Err(format!("'{word}' isn't one of {}", names.join(", ")))
    }
}

/// The report's sentence: quotes around it are optional and dropped; printable, at most [`MAX_WORDS`] characters.
/// An empty sentence is fine (as with F9: "an empty sentence is fine").
fn report_words(rest: &str) -> Result<String, String> {
    let words = rest.trim().trim_matches('"').trim();
    if words.chars().count() > MAX_WORDS {
        return Err(format!(
            "report words are too long (at most {MAX_WORDS} characters)"
        ));
    }
    Ok(words.to_string())
}

/// The driver's label: short, printable, not empty.
fn label_text(rest: &str) -> Result<String, String> {
    let text = rest.trim();
    if text.is_empty() || text.chars().count() > 80 {
        return Err("label needs 1 to 80 characters".into());
    }
    Ok(text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAX: u32 = 600;

    fn ok(line: &str) -> Command {
        parse(line, MAX).unwrap_or_else(|e| panic!("{line:?} refused: {e}"))
    }

    fn refused(line: &str) -> String {
        match parse(line, MAX) {
            Ok(c) => panic!("{line:?} was accepted as {c:?}"),
            Err(e) => e,
        }
    }

    #[test]
    fn every_menu_line_parses() {
        assert_eq!(ok("walk_to -340"), Command::WalkTo { x: -340 });
        assert_eq!(
            ok("walk left 60"),
            Command::Walk {
                side: Side::Left,
                ticks: 60
            }
        );
        assert_eq!(ok("jump"), Command::Jump { ticks: JUMP_TICKS });
        assert_eq!(ok("jump 5"), Command::Jump { ticks: 5 });
        assert_eq!(
            ok("dig_at 0 20"),
            Command::DigAt {
                dx: 0,
                dy: 20,
                ticks: DIG_TICKS
            }
        );
        assert_eq!(
            ok("dig_at -8 20 90"),
            Command::DigAt {
                dx: -8,
                dy: 20,
                ticks: 90
            }
        );
        assert_eq!(
            ok("place_at 16 0 sand"),
            Command::PlaceAt {
                dx: 16,
                dy: 0,
                material: Some("sand".into())
            }
        );
        assert_eq!(
            ok("place_at 16 0"),
            Command::PlaceAt {
                dx: 16,
                dy: 0,
                material: None
            }
        );
        assert_eq!(
            ok("mine_back_at 0 -10"),
            Command::MineBackAt {
                dx: 0,
                dy: -10,
                ticks: DIG_TICKS
            }
        );
        assert_eq!(
            ok("swim up 30"),
            Command::Swim {
                up: true,
                ticks: 30
            }
        );
        assert_eq!(
            ok("swim down 30"),
            Command::Swim {
                up: false,
                ticks: 30
            }
        );
        assert_eq!(ok("board"), Command::Board);
        assert_eq!(ok("leave"), Command::Leave);
        assert_eq!(ok("thrust 40"), Command::Thrust { ticks: 40 });
        assert_eq!(
            ok("tilt right 10"),
            Command::Tilt {
                side: Side::Right,
                ticks: 10
            }
        );
        assert_eq!(
            ok("drop_block 12 gravel"),
            Command::DropBlock {
                dx: 12,
                material: Some("gravel".into())
            }
        );
        assert_eq!(ok("wait 30"), Command::Wait { ticks: 30 });
        assert_eq!(ok("reset"), Command::Reset);
        assert_eq!(ok("view"), Command::View);
        assert_eq!(ok("quit"), Command::Quit);
        assert_eq!(ok("dig_hull"), Command::DigHull { ticks: None });
        assert_eq!(ok("dig_hull 90"), Command::DigHull { ticks: Some(90) });
        assert!(refused("dig_hull 0").contains("out of range"));
        assert!(refused("dig_hull 1 2").contains("wrong numbers"));
    }

    #[test]
    fn report_keeps_its_words_and_drops_quotes() {
        assert_eq!(
            ok("report \"that water went flying\""),
            Command::Report {
                words: "that water went flying".into()
            }
        );
        assert_eq!(
            ok("report the boat: 40° tilt, (odd)"),
            Command::Report {
                words: "the boat: 40° tilt, (odd)".into()
            }
        );
        // As with F9, an empty sentence is fine.
        assert_eq!(ok("report"), Command::Report { words: "".into() });
        assert!(refused(&format!("report {}", "x".repeat(MAX_WORDS + 1))).contains("too long"));
    }

    #[test]
    fn spaces_around_the_line_are_fine_but_nothing_else_is_guessed() {
        assert_eq!(ok("  wait 30  "), Command::Wait { ticks: 30 });
        assert!(refused("Wait 30").contains("unknown action"));
        assert!(refused("wait 30 please").contains("wrong numbers"));
        assert!(refused("wait thirty").contains("isn't a whole number"));
        assert!(refused("dig_at 1.5 2").contains("isn't a whole number"));
        assert!(refused("fly to mars").contains("unknown action 'fly'"));
        assert!(refused("").contains("empty"));
        assert!(refused("wait 30\nreset").contains("control"));
        assert!(refused("I will now walk left").contains("unknown action"));
    }

    #[test]
    fn numbers_out_of_range_are_refused() {
        assert!(refused("wait 0").contains("out of range"));
        assert!(refused("wait 601").contains("out of range"));
        assert!(refused("walk right -5").contains("out of range"));
        assert!(refused("dig_at 300 0").contains("out of range"));
        assert!(refused("walk_to 100001").contains("out of range"));
        // The setting decides the longest action.
        assert!(parse("wait 1000", 1200).is_ok());
    }

    #[test]
    fn words_that_must_be_from_a_list() {
        assert!(refused("walk up 10").contains("left or right"));
        assert!(refused("swim sideways 10").contains("'up' or 'down'"));
        assert!(refused("place_at 0 0 gold").contains("isn't one of"));
        assert!(refused("board now").contains("wrong numbers"));
        assert!(refused("label").contains("1 to 80"));
        assert_eq!(
            ok("label model qwen3:8b"),
            Command::Label {
                text: "model qwen3:8b".into()
            }
        );
    }

    #[test]
    fn every_known_verb_has_a_usage_line() {
        for v in KNOWN {
            assert!(!usage(v).is_empty(), "{v}");
        }
    }

    /// The driver checks lines with its own copy of this grammar (`bench/dumby/menu.py`); both read the same list of
    /// cases, so the two can't drift apart unnoticed.
    #[test]
    fn the_shared_cases_match_the_python_menu() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../bench/dumby/menu_cases.txt");
        let text = std::fs::read_to_string(&path).expect("bench/dumby/menu_cases.txt");
        let mut seen = 0;
        for case in text
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        {
            let (want, line) = case.split_once(' ').expect("'ok <line>' or 'err <line>'");
            let got = parse(line, MAX);
            assert_eq!(got.is_ok(), want == "ok", "{line:?}: {got:?}");
            seen += 1;
        }
        assert!(seen >= 40, "only {seen} cases");
    }
}
