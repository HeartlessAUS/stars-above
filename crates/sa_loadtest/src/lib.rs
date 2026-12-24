//! # sa_loadtest: how many planets can one hosted server keep at 60 ticks a second?
//!
//! The aim for this game is a hosted server with 20 players on 20 separate planets, later 50. This crate is the bench
//! that says how far off that is: it builds real planets (one [`sa_server::Server`] each) with scripted players who
//! really walk, dig, sail and fly, and ticks them on a fixed set of worker threads, with no window and no network.
//!
//! **It only measures.** It changes no rule of the game, and nothing in the game depends on it.
//!
//! ```text
//!   flags.rs ─► runs/*.rs ─► planet.rs (builds planets; activity.rs: what their players do)
//!                  │     ─► keeper.rs (which planet ticks next, on which thread; three ways of keeping time)
//!                  │         └─ fair.rs (the third way's rule: planets in trouble can't take every worker)
//!                  │     ─► measure.rs (averages, worst ticks, how many were late), pc.rs (how busy the PC was)
//!                  └────► report.rs (a table on screen; Markdown and JSON in the --out folder)
//! ```
//!
//! How to run it: `README.md` beside this crate's `Cargo.toml`, or `sa_loadtest help`.

pub mod activity;
pub mod counting;
pub mod fair;
pub mod flags;
pub mod keeper;
pub mod measure;
pub mod pc;
pub mod planet;
pub mod report;
pub mod runs;

/// Compiles only if a `T` may move from one thread to another.
const fn may_move_between_threads<T: Send>() {}

// The ground everything here stands on, checked when this crate is built, not when it runs: a planet's server may be
// ticked by one worker now and another one next time. If a change to the server ever breaks this, the build stops
// here. (Whether the RESULT stays the same on any number of threads is checked by `tests/same_on_any_threads.rs`.)
const _: () = may_move_between_threads::<sa_server::Server>();
