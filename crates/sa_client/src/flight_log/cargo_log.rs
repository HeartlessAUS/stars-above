//! # Flight log: room cargo (plan G-0056 "sand and crumbs inside ships", slice 1)
//!
//! **What it's for.** Bug reporting is a living feature (Hearty, N-0036): when crumbs don't fall into a cabin (issue
//! E-0081) or a room's sand behaves oddly, a report should say when grains got in, how many, and whether any ever lay
//! where they shouldn't. This file turns the server's room cargo numbers (`sa_server::CargoStats`) into flight-log
//! events, comparing this tick's numbers with last tick's:
//!
//! ```text
//!   entered / dug_in / filled went up, then stopped 0.5 s ──► "grains fell into rooms: 64 (dug in 0, by tool 0);
//!                                                               cargo now 64 px in 1 body"
//!   any grid awake, once a second                          ──► "cargo: 64 px in 1 body, 1 awake, 12 moved"
//!   left_with_body went up                                 ──► "a body went with 50 cargo grains (counted as exported)"
//!   misplaced above 0                                      ──► "cargo misplaced: 3 grains off room pixels" (never!)
//!   slice 4, a guest: cargo news arriving, once a second   ──► "cargo as told: 120 px in 1 body (host tick 4400)"
//!   slice 4, a guest: a message that didn't add up         ──► "cargo news ignored: … (1 since joining)" (never!)
//!   fix run 21: released / released_no_room went up        ──► "cargo released: … 500 grains into the world (3
//!                                                               swapped with water), 0 lost" (lost: detector #24)
//!   fix run 21: room water stops fitting its room          ──► "room water over-full: …" (detector #25)
//! ```

use super::FlightLog;
use crate::session::Session;
use sa_server::CargoStats;

/// Ticks with no new grain before a burst of grains falling in is written as one event (half a second).
const QUIET_TICKS: u64 = 30;

/// What the log remembers about room cargo between ticks: the numbers last tick, the "in" count when the current
/// burst began (None: nothing falling in), the tick the last grain got in, and whether "misplaced" was already said.
#[derive(Clone, Debug, Default)]
pub(super) struct CargoWatch {
    last: CargoStats,
    began: Option<u64>,
    last_in: u64,
    misplaced_said: bool,
    /// Slice 4 (a guest): cargo messages applied and ignored as broken, as last logged.
    guest_news: u64,
    guest_broken: u64,
}

/// Grains that got into rooms by any way since the start: through openings, dug inside, put in by the tool.
fn grains_in(st: &CargoStats) -> u64 {
    st.entered + st.dug_in + st.filled + st.pushed_in
}

impl FlightLog {
    /// Plan G-0056: room cargo's events for this tick (see the file header).
    pub(super) fn cargo_events(&mut self, s: &Session, tick: u64) {
        let now = s.cargo_stats();
        let was = std::mem::replace(&mut self.cargo.last, now);
        if grains_in(&now) < grains_in(&was) {
            self.cargo.began = None; // a world was loaded: the server's counts started again
        }
        if grains_in(&now) > grains_in(&was) {
            self.cargo.last_in = tick;
            self.cargo.began.get_or_insert(grains_in(&was));
        } else if let Some(from) = self.cargo.began
            && tick > self.cargo.last_in + QUIET_TICKS
        {
            self.cargo.began = None;
            let what = format!(
                "grains fell into rooms: {} (dug in {}, by tool {}, pushed in from a player's body {} since the \
                 start); cargo now {} px in {} bod{}",
                grains_in(&now).saturating_sub(from),
                now.dug_in,
                now.filled,
                now.pushed_in,
                now.total_px,
                now.bodies,
                if now.bodies == 1 { "y" } else { "ies" }
            );
            self.note(tick, what);
        }
        if now.left_with_body > was.left_with_body {
            let n = now.left_with_body - was.left_with_body;
            self.note(
                tick,
                format!("a body went with {n} cargo grains (counted as exported)"),
            );
        }
        self.cargo_release_events(&was, &now, tick); // fix run 21
        if now.awake > 0 && tick.is_multiple_of(60) {
            let what = format!(
                "cargo: {} px in {} bodies, {} awake, {} moved this tick, {} µs",
                now.total_px, now.bodies, now.awake, now.moved_tick, now.us
            );
            self.note(tick, what);
        }
        if now.misplaced > 0 && !self.cargo.misplaced_said {
            self.cargo.misplaced_said = true;
            let what = format!(
                "cargo misplaced: {} grains off room pixels (should never happen)",
                now.misplaced
            );
            self.note(tick, what);
        } else if now.misplaced == 0 {
            self.cargo.misplaced_said = false;
        }
        self.guest_cargo_events(s, tick); // slice 4: what a guest's window was told
    }

    /// Fix run 21: a body that went put its cargo into the world (how many grains, how many swapped with world water, how
    /// many were lost), and room water that stopped (or started again) fitting in its room. `was`/`now`: the server's
    /// numbers last tick and this one.
    fn cargo_release_events(&mut self, was: &CargoStats, now: &CargoStats, tick: u64) {
        let rose = |a: u64, b: u64| b.saturating_sub(a);
        let (put, lost) = (
            rose(was.released, now.released),
            rose(was.released_no_room, now.released_no_room),
        );
        if put + lost > 0 {
            let what = format!(
                "cargo released: a body or a room went, {put} grains into the world ({} swapped with water), {lost} lost",
                rose(was.released_into_water, now.released_into_water)
            );
            self.note(tick, what);
        }
        let over = |s: &CargoStats| s.over_full_px + s.over_full_body_px;
        if over(was) == 0 && over(now) > 0 {
            let what = format!(
                "room water over-full: {} px don't fit beside the grains (should never happen), {} px don't fit beside a \
                 loose body in the room (kept until it moves out)",
                now.over_full_px, now.over_full_body_px
            );
            self.note(tick, what);
        } else if over(was) > 0 && over(now) == 0 {
            self.note(tick, "room water fits its rooms again".to_string());
        }
    }

    /// Room cargo slice 4 (a guest's window): once a second while cargo news is arriving, what it now knows ("cargo
    /// as told: 120 px in 1 body (host tick 4400), 3 messages this second"), and at once when a message had to be
    /// ignored because its runs didn't add up (should never happen: the guest would draw stale grains until the
    /// next message).
    fn guest_cargo_events(&mut self, s: &Session, tick: u64) {
        let Some((px, bodies, host_tick, news, broken)) = s.guest_cargo_seen() else {
            return;
        };
        if broken > self.cargo.guest_broken {
            let what = format!(
                "cargo news ignored: a body's cargo or room map message didn't add up to its picture, or claimed one \
                 bigger than any body ({broken} since joining)"
            );
            self.note(tick, what);
        }
        self.cargo.guest_broken = broken;
        if tick.is_multiple_of(60) && news > self.cargo.guest_news {
            let n = news - self.cargo.guest_news;
            let what = format!(
                "cargo as told: {px} px in {bodies} bodies (host tick {host_tick}), {n} messages this second"
            );
            self.note(tick, what);
            self.cargo.guest_news = news;
        }
    }
}
