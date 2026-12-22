//! # `--gravity <g>`: start a window at a gravity, and keep it there (gravity everywhere S3, plan G-0049)
//!
//! **What it's for.** Dumby (the sandboxed tester, `bench/dumby/`) plays a focus scenario for an hour and presses
//! reset now and then. A reset loads the scenario again, and a scenario brings its own gravity (`gravity:` in its
//! file, 1 g if it has none), so a "Moon night" would quietly turn back into Earth at the first reset. With
//! `--gravity 0.16` on the command line the window sets the planet's gravity to 0.16 g **every time a world starts**
//! (the first load, a reset, an F1 scenario, a loaded save), exactly as if you had pressed F5 → Movement → Moon.
//!
//! ```text
//!   stars-above-mq --agent --dumby 7810 --scenario harbour --gravity 0.16
//!        │
//!        └─► each frame, before the tick: a new world? (session generation changed)
//!                 └─► yes ──► DebugCmd::Gravity(0.16) ──► the server (the same message as the F5 Moon button)
//! ```
//!
//! WHY a message and not a change to the scenario: the server stays the authority (as for every F5 change), the
//! gameplay log writes its "gravity changed: 1 g (Earth) → 0.16 g (Moon)" line, and an F9 report's recording holds the
//! change, so a report from a Moon night replays on the Moon.
//!
//! Without the flag nothing here does anything (Hearty's normal window, every harness script). A guest window never
//! sends it (the host decides the world's gravity). The value is held to the server's own limits (0.05 to 5 g), so a
//! typo can't make a world with no gravity; a value that isn't a number stops the window with the reason (a Dumby
//! night at the wrong gravity would waste the night).

use sa_client::session::{Role, Session};
use sa_net::DebugCmd;
use std::cell::Cell;

thread_local! {
    /// The world (session generation) the gravity was last sent for. WHY a thread-local and not a `Game` field: the
    /// same reason as Dumby's state (`dumby.rs`): other work edits `main.rs` at the same time, so the hook stays one
    /// line.
    static SENT_FOR: Cell<Option<u32>> = const { Cell::new(None) };
}

/// Once per frame, before the tick (and right after a Dumby reset): if the window was started with `--gravity <g>`
/// and this is a new world, set the planet's gravity to `g`.
pub fn frame(session: &mut Session) {
    let Some(g) = from_args() else {
        return;
    };
    if session.role() == Role::Guest || SENT_FOR.get() == Some(session.generation) {
        return;
    }
    SENT_FOR.set(Some(session.generation));
    session.debug(DebugCmd::Gravity(g));
}

/// The `--gravity <g>` (or `--gravity=<g>`) on this window's command line, held to the server's limits; None
/// without it. A value that isn't a number stops the window with the reason.
pub fn from_args() -> Option<f64> {
    let args: Vec<String> = std::env::args().collect();
    match parse(&args) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    }
}

/// The gravity `args` asks for (see [`from_args`]); an error message if the value is missing or not a number.
pub fn parse(args: &[String]) -> Result<Option<f64>, String> {
    let text = args.iter().enumerate().find_map(|(i, a)| {
        if a == "--gravity" {
            Some(args.get(i + 1).cloned().unwrap_or_default())
        } else {
            a.strip_prefix("--gravity=").map(str::to_string)
        }
    });
    let Some(text) = text else {
        return Ok(None);
    };
    let g: f64 = (text.trim().parse().ok())
        .filter(|g: &f64| g.is_finite())
        .ok_or_else(|| format!("--gravity needs a number of g, e.g. 0.16 (got '{text}')"))?;
    Ok(Some(
        g.clamp(sa_server::PLANET_G_MIN, sa_server::PLANET_G_MAX),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn no_flag_means_no_gravity_change() {
        assert_eq!(
            parse(&args(&["game", "--agent", "--dumby", "7810"])),
            Ok(None)
        );
    }

    #[test]
    fn both_spellings_are_read() {
        assert_eq!(parse(&args(&["game", "--gravity", "0.16"])), Ok(Some(0.16)));
        assert_eq!(parse(&args(&["game", "--gravity=2.5"])), Ok(Some(2.5)));
    }

    /// The server's own limits: never 0 g (nothing would ever fall) and never above 5 g.
    #[test]
    fn the_value_is_held_to_the_servers_limits() {
        assert_eq!(
            parse(&args(&["game", "--gravity", "0"])),
            Ok(Some(sa_server::PLANET_G_MIN))
        );
        assert_eq!(parse(&args(&["game", "--gravity", "40"])), Ok(Some(5.0)));
    }

    #[test]
    fn a_missing_or_wrong_value_says_why() {
        assert!(parse(&args(&["game", "--gravity"])).is_err());
        assert!(parse(&args(&["game", "--gravity", "moon"])).is_err());
        assert!(parse(&args(&["game", "--gravity", "NaN"])).is_err());
    }
}
