//! The F5 **Network** tab's settings: the byte budget and joining (M7, G-0017; `NetTuning`). Ranges = the old clamps
//! exactly. (The tab itself is drawn in `net_window.rs`.)

use super::{TuningRow, choice_row};
use crate::tuning::{NET_BUDGET_MAX_KB, NET_BUDGET_MIN_KB};
use sa_net::{ChunkEncoding, GuestSpawn, JoinMode};

/// The rows, in the tab's order.
pub(super) fn rows() -> Vec<TuningRow> {
    let mut rows = budget();
    rows.extend(joining());
    rows.extend(players());
    rows
}

/// HS-0: how often a guest hears where the others are (`clients/player_news.rs`).
fn players() -> Vec<TuningRow> {
    vec![
        TuningRow::switch("net.all_players_every_tick", |t| &mut t.net.all_players_every_tick)
            .label("everyone every tick (!) = bytes")
            .help("Send each guest every player's position every tick, however far away (the old way).")
            .risk("on = with 20 players on one planet, over 45 KB/s to each guest for positions alone"),
        TuningRow::uint("net.players_near_most", 0, 100, |t| &mut t.net.players_near_most)
            .label("nearest players, every tick")
            .help("Of the players inside the near radius, this many of the nearest are sent to a guest every tick.")
            .risk("low = people beside you move with a small delay"),
        TuningRow::uint("net.players_crowd_every", 1, 60, |t| &mut t.net.players_crowd_every)
            .label("rest of a crowd: tick gap")
            .help("The rest of the players inside the near radius are sent every this many ticks (3 = 20 times a second).")
            .risk("high = in a crowd, some people move with a delay"),
        TuningRow::uint("net.players_far_every", 1, 60, |t| &mut t.net.players_far_every)
            .label("far players: tick gap")
            .help("Players outside the near radius are sent every this many ticks (15 = 4 times a second), drawn gliding.")
            .risk("high = far people trail behind where they really are when you zoom out"),
    ]
}

/// The byte budget and how often things are sent.
fn budget() -> Vec<TuningRow> {
    let (lo, hi) = (NET_BUDGET_MIN_KB * 1000, NET_BUDGET_MAX_KB * 1000);
    vec![
        TuningRow::uint("net.budget_bytes_per_s", lo, hi, |t| &mut t.net.budget_bytes_per_s)
            .label("guest KB/s (!) >100 misses target")
            .help("Bytes per second each guest may be sent (the F5 slider shows KB/s; the old command took KB).")
            .risk("above 100,000 misses the Spike 0 target; below ~40,000 far changes arrive seconds late")
            .legacy("NetBudget"),
        TuningRow::uint("net.chunk_gap", 1, 30, |t| &mut t.net.chunk_gap)
            .label("chunk resend gap (!) 1 = 3x bytes")
            .help("A chunk goes to a guest at most every this many ticks; one that changes while it waits is sent once.")
            .risk("1 = the smoothest sand for guests, about 3 times the bytes")
            .legacy("ChunkGap"),
        TuningRow::uint("net.near_radius", 2, 64, |t| &mut t.net.near_radius)
            .label("near radius (chunks)")
            .help("Chunks, pieces and players this many chunks from a player count as near: they are sent first, or more often.")
            .legacy("NearRadius"),
        TuningRow::uint("net.pose_gap", 1, 10, |t| &mut t.net.pose_gap)
            .label("piece pose gap (!) high = jerky")
            .help("A piece's pose goes to a guest at most every this many ticks.")
            .risk("higher = jerkier pieces")
            .legacy("PoseGap"),
        TuningRow::float("net.burst_share", 0.0, 0.5, |t| &mut t.net.burst_share)
            .label("burst share (!) more = crowding")
            .help("The share of the budget particle frames may use.")
            .risk("more = splashes crowd out world changes")
            .legacy("BurstShare"),
        TuningRow::uint("net.max_players", 1, 8, |t| &mut t.net.max_players)
            .label("most players (!) above 2 untested")
            .help("Most players at once, the host included.")
            .risk("above 2 is untested (D-0008: may lag or desync)")
            .legacy("MaxPlayers"),
        TuningRow::uint("net.stats_every", 10, 600, |t| &mut t.net.stats_every)
            .label("host numbers gap (!) low = bytes")
            .help("How often each guest is sent the host's numbers for its F3, in ticks (60 = once a second).")
            .risk("low = more bytes for numbers nobody reads that fast")
            .legacy("StatsEvery"),
    ]
}

/// The either/or network settings and the two debug switches.
fn joining() -> Vec<TuningRow> {
    vec![
        choice_row!("net.chunk_encoding", ChunkEncoding, net.chunk_encoding)
            .label("chunks sent as")
            .help("Whole chunks only, or the smaller of the whole chunk and an XOR change from the guest's copy (default).")
            .legacy("ChunkEncoding"),
        choice_row!("net.join_mode", JoinMode, net.join_mode)
            .label("joining")
            .help("Rebuild the planet from the scenario and send only what changed (default), or send every chunk.")
            .legacy("JoinMode"),
        choice_row!("net.guest_spawn", GuestSpawn, net.guest_spawn)
            .label("guests appear")
            .help("Where a guest's player appears: next to the host (default) or at the scenario's start.")
            .legacy("GuestSpawn"),
        TuningRow::switch("net.budget_own_view", |t| &mut t.net.budget_own_view)
            .label("budget my own view too (debug)")
            .help("Debug: the host's own view gets the guests' budget and gaps too, to feel what a guest sees.")
            .legacy("BudgetOwnView"),
        TuningRow::switch("net.guests_can_debug", |t| &mut t.net.guests_can_debug)
            .label("guests can use F5 (!)")
            .help("Guests may change the game with F5 (default off).")
            .risk("on = a guest changes the host's game")
            .legacy("GuestsCanDebug"),
    ]
}
