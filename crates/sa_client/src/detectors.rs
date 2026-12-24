//! # Detectors: the game noticing by itself that something looks wrong (report key, plan G-0026 step 3)
//!
//! **What it's for.** Hearty met physics bugs in real play (N-0031: on a boat afloat, getting off the seat or standing
//! on the deck can drop the player through the floor) and can't always press a key at the right moment. These
//! detectors watch the player every tick and name a **suspicious event** when one of five things happens:
//!
//! | # | Detector | Fires when | Setting |
//! |---|---|---|---|
//! | 1 | inside solid | the box overlaps solid world pixels for `suspicious_ticks` ticks in a row, on the planet | `dev.suspicious_ticks` (3) |
//! | 2 | inside a piece | the box overlaps a piece (or was pushed out of one by more than `push_out_px`, 2) for `suspicious_ticks` ticks in a row, or the server crushed the player; aboard a ship (fix run 3) only a piece more than `push_out_px` deep in the box counts, measured (fix run 18, E-0098) in the box turned with the deck, where the game has it | `dev.suspicious_ticks`, `dev.push_out_px`, `dev.aboard_box_turned` |
//! | 3 | fell through a deck | within `deck_memory_ticks` (60) of being aboard, riding or standing on ship N, the feet are `deck_sink_px` (2) deep inside N's hull (fix run 7: measured along the world's up for a player who isn't aboard), or cross below its keel while within its width (in N's own frame; fix run 19: along the world's down for a player who isn't aboard; fix run 22: only if they passed through real hull pixels on the way, not the empty corner of a tilted ship's picture) | `dev.deck_memory_ticks`, `dev.deck_sink_px` (fix run 3), `dev.keel_world_down` (fix run 19), `dev.keel_real_hull` (fix run 22) |
//! | 4 | position jump | the position moved more than `teleport_px` (12) further than either speed (before or after the tick) explains, on a tick with no seat boarding or exit, push-out, test-bench teleport or load (fix run 1: a walking-aboard handover IS checked) | `dev.teleport_px` (12) |
//! | 5 | handover jump or not a number | a walking-aboard handover moved the player's spot more than `handover_jump_px` (2; fix run 1: by more than 0.01 px, as boarding lifts up to exactly 2 px by design), or a position or speed isn't a number | `dev.handover_jump_px` (fix run 3) |
//! | 6 | too fast | not riding, and the player's speed is over `speed_limit_px_s` (5,000 px/s: five times the fastest fall) | `dev.speed_limit_px_s` |
//! | 7 | exit jump | getting out of a ship put the player more than `exit_jump_px` (64) further from the seat than the ship's own half-size | `dev.exit_jump_px` |
//! | 8 | lost aboard | aboard ship N, but the feet the server keeps in N's own frame are more than `aboard_lost_px` (64) outside N's picture | `dev.aboard_lost_px` (fix run 3) |
//! | 9 | uneven frames | the window's frame times spread past `dev.uneven_frames_ms` (8 ms) for `dev.uneven_frames_report_s` (10) seconds in a row (window only; `detectors/frames.rs`) | fix run 5 |
//! | 10 | water aboard | on a tick a ship holds room water, the water balance (world + particles + room water, less the tools' ledger) moves: water appeared or vanished aboard (exact: no threshold) | M3 run 4 |
//! | 11 | place tool switched | the place key's tool changed while it stayed held (E-0061: a quick right click reached the tick as "place the selected block"; `session/place_watch.rs`) | fix run 10b |
//! | 12 | water above the sea | water stands `water_tower_px` (24) or more above the sea round a floating body or the player (a pillar or a tower: `FloatingStats::water_above_sea_px`) for `water_tower_ticks` (30) ticks in a row (gravity S2: × 1/√g of the gravity at the player, so 75 on the Moon) | `dev.water_tower_px`, `dev.water_tower_ticks` (fix run 10a), `dev.detectors_follow_gravity` |
//! | 13 | floating piece spins | a floating piece has turned `float_spin_turns` (1) whole turns one way over the last 10 s or so (`FloatingStats::spin_turns`: a windmill; a rocking boat stays near 0) | `dev.float_spin_turns` (fix run 10a) |
//! | 14 | crumbs rumble with nobody mining | the server handed the crumbs rumble a mining point for a player who wasn't mining (`CrumbStats::rumble_strays` rose; exact, no threshold): left alone, crumbs would jiggle and chunks never sleep | I-0162 |
//! | 15 | floats at the wrong depth | a floating body still for `floating.depth_watch_still_s` (2 s), touched by nothing, has `float_depth_pts` (25) percentage points more or less of itself under water than its weight says (`FloatingStats::depth`; buoyancy reading a stale or Earth gravity, or something holding it down) | `dev.float_depth_pts` (gravity everywhere S1) |
//! | 16 | lifted aboard | aboard a ship, the player rose more than `aboard_lift_px` (8) px over ticks that each started with their box inside world crumbs or sand: the unstick climbing through crumbs inside the body (E-0084) | `dev.aboard_lift_px` (fix run 15) |
//! | 17 | crumbs rumble too far | a crumb the rumble moved was further from the mining point than `crumbs.rumble_radius_px` (`CrumbStats::rumble_far_px` rose past it; exact): crumbs shaken outside the mining area (E-0082) | fix run 15 |
//! | 18 | holding back water | `water_held_rows` (8) rows of the box have resting water against one side and open space (outside every floating body's bounds) against the other for 30 ticks: the body standing in for a wall (E-0090) | `dev.water_held_rows` (fix run 15) |
//! | 19 | crumbs stuck on a room's opening | with room cargo on, a loose grain has sat straight above a room's open opening, the pixel inside it free, for `cargo_stuck_s` (2 s) (`CargoStats::waiting_ticks`): E-0081's exact symptom, crumbs that should fall in | `dev.cargo_stuck_s` (plan G-0056) |
//! | 20 | a guest's cargo news broken | a guest's window ignored a room cargo or room map message because its runs didn't add up to the body's picture, or (fix run 21) it claimed a picture bigger than any body (exact: every one fires): it draws stale grains | room cargo slice 4 |
//! | 21 | stopped by grains | a body faster than the plough speed, with only loose grains in its path next tick (nothing firm), kept 10% or less of its speed over 3 ticks: grains acting as rock (`detectors/plough.rs`) | `dev.grains_stop_ticks`, `dev.grains_stop_keep_pct` (I-0161 run 2 S1) |
//! | 22 | pinned under grains | the ship you ride, its engine burning, has 16+ px of loose grains in the block row on its roof and moved under 1 px in 60 ticks (`detectors/plough.rs`) | `dev.pinned_ticks`, `dev.pinned_move_px`, `dev.pinned_grains_px` (I-0161 run 2 S1) |
//! | 33 | stopped by settled debris | a body faster than the knock speed kept 10% or less of its speed within 3 ticks with only small settled debris beside it, which should have been knocked loose (`detectors/knock.rs`) | `dev.settled_stop_keep_pct` (I-0161 run 2 S2) |
//! | 34 | bodies keep rattling | on 600 ticks in a row some two bodies met fast enough to bounce: something won't come to rest (`detectors/knock.rs`) | `dev.rattle_ticks` (I-0161 run 2 S2) |
//! | 23 | the wind jumped | the weather's own wind moved more in one tick than its easing can, or isn't a number (`detectors/wind.rs`) | Spike 1 M4 |
//! | 24 | cargo lost | a body settled into blocks or was dug away and some of its cargo found no free cell (`CargoStats::released_no_room` rose; exact): the ledger records it, so the material totals still add up | fix run 21 |
//! | 25 | room over-full | a room holds more water than fits beside the grains in it (`CargoStats::over_full_px` above 0; exact): water drawn nowhere | fix run 21 |
//! | 26 | grass that broke | a grass shoot's sums went wrong and it was stood up again (window only; `detectors/grass.rs`) | Spike 1 M4 slice 4 |
//! | 27 | the pull inside a ship swings | the pull a ship's water and sand feel swung back by 30° or more `room_swings` (10) times in 5 s (`RoomDownStats::swings`): their weight and the ship's movement driving each other (`detectors/room_swings.rs`) | `dev.room_swings` (ship tests S4) |
//! | 30 | bounced off water | a body faster than the meet speed, with only water near it (nothing solid, no other body), was going back the way it came at 30% or more of its speed 3 ticks later: water acting as a wall (`detectors/water_meet.rs`) | `dev.water_bounce_ticks`, `dev.water_bounce_pct` (I-0161 run 2 S3) |
//! | 31 | momentum lost | the momentum ledger was off by more than 0.001 kg·px/s in one tick: bodies paid more or less than the grains and water they hit got (exact; `detectors/water_meet.rs`) | I-0161 run 2 S3 |
//! | 35 | the weather swung | automatic weather is changing straight from calm to a heavy storm or back, which its rules rule out (`detectors/wind.rs`) | Spike 1 M4 slice 4b |
//! | 36 | blown past the wind | the wind still pushes a body on that already goes more than 20 px/s faster than the wind does: it would speed up for ever (`detectors/wind.rs`) | Spike 1 M4 slice 2 |
//! | 40 | a body forgot its author | a body that said which player made it, or who touched it last, no longer does (exact; `detectors/authors.rs`) | HS-0 |
//! | 41 | a player went quiet | another player shown here, of whom the server said nothing for 300 of its ticks and who never left (`detectors/player_quiet.rs`) | HS-0 |
//!
//! Each fires ONCE when its condition starts, and again only after it has cleared (a player stuck in rock for ten
//! seconds is one event, not 600). While riding, the box is out of the world (it sits in the seat), so only #5 looks.
//!
//! Fix run 1 (E-0004, plan G-0031): #6 and #7 are new, because the seat-exit fling (E-0001: 3,700 px at −13,907 px/s)
//! raised nothing (an exit is a handover, excused from #4, and the next ticks were aboard, excused too). And #2 now
//! counts a push out of a piece only if it moved the player more than `push_out_px` (2) beyond their speed: a tipping
//! shelf nudging a player 1 px three ticks running (`sky-try-it` tick 780) is the server doing its job, not a glitch.
//! #8 came with E-0002 (a deck player's ship-frame x wrapped by the planet's width, invisible in the world spot).
//!
//! ```text
//!  every tick: session ──► TickFacts (flight_log::facts) ──► Detectors::observe ──► Vec<Suspicion>
//!                                                                    │
//!                harness: log line + Suspicious / NeverInsideSolid checks · game (step 4): an auto-report
//! ```
//!
//! **Engine-free and session-free:** [`Detectors::observe`] reads only [`TickFacts`], so unit tests feed it made-up
//! states, and the harness and the game run exactly the same code.

use serde::Serialize;
use std::collections::BTreeMap;

mod frames; // fix run 5: detector #9, frames that stay uneven (fed by the window once a second)
mod grass; // Spike 1 M4 slice 4: detector #26, a grass shoot whose sums went wrong (fed by the window)
mod knock; // I-0161 run 2 S2: detectors #33 and #34, settled debris acting as rock and bodies that keep rattling
pub use knock::KnockFacts;
mod authors; // HS-0: detector #40, a body that forgot who made it
pub use authors::AuthorFact;
mod player_quiet; // HS-0: detector #41, another player of whom nothing comes any more
mod plough; // I-0161 run 2 S1: detectors #21 and #22, grains that act like rock
mod rain; // Spike 1 M4 slice 4c: detector #37, rain drawn inside a ship or a piece (fed by the window)
mod room_swings; // ship tests S4: detector #27, water and ship driving each other
mod water_meet; // I-0161 run 2 S3: detectors #30 and #31, water that acts like a wall, momentum that goes missing
mod wind; // Spike 1 M4: detectors #23, a wind that jumps, #35, auto weather that swings from end to end, #36, #38, #39
pub use wind::WindFacts;

/// How far (px) a handover jump may pass `handover_jump_px` and still be the limit itself (fix run 1, E-0005: float
/// noise on a designed 2 px boarding lift).
const HANDOVER_SLACK_PX: f64 = 0.01;

/// The detectors' thresholds (the Developer settings, plan G-0026; ⚠ lower = more false alarms).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DetectorSettings {
    /// `dev.suspicious_ticks`: ticks in a row inside solid or inside a piece before it counts (default 3).
    pub suspicious_ticks: u32,
    /// `dev.teleport_px`: how far (px) a position may move beyond what its speed explains in one tick (default 12).
    pub teleport_px: f64,
    /// How long (ticks) after being on a ship a fall through its deck still counts (60 = one second).
    pub deck_memory_ticks: u64,
    /// How deep (px) the feet must be inside a hull to count as "through the deck" (a resting contact is 0–1 px).
    pub deck_sink_px: f64,
    /// The biggest walking-aboard handover jump (px) that's still fine (a transfer keeps the spot: tiny).
    pub handover_jump_px: f64,
    /// `dev.speed_limit_px_s`: the fastest (px/s) a player who isn't riding may move before it counts (default
    /// 5,000: the fastest fall is about 1,000 px/s, a ship's top speed 960).
    pub speed_limit_px_s: f64,
    /// `dev.exit_jump_px`: how much further (px) than the ship's own half-size a player may land from the seat
    /// when getting out (default 64: a spot beside a small ship is 20–50 px from its seat).
    pub exit_jump_px: f64,
    /// `dev.push_out_px`: a push out of a piece counts towards #2 only if it moved the player more than this (px)
    /// beyond their speed (default 2: a tipping piece nudging you 1 px is the server doing its job). Fix run 3
    /// (E-0010): aboard a ship, a piece counts as inside the box only if it reaches more than this deep into it.
    pub push_out_px: f64,
    /// #8 (fix run 1, E-0002): how far (px) outside its ship's picture a player who is "aboard" it may stand, in the
    /// ship's own frame, before it counts as lost (a player leaves a ship's outline by a few px before being handed
    /// back to the planet; E-0002 put one 8,000 px out).
    pub aboard_lost_px: f64,
    /// #12 (fix run 10a, E-0051/E-0065): how high (px) water must stand above the sea (`dev.water_tower_px`, 24, the
    /// same number as the flight log's tower event) for `water_tower_ticks` ticks in a row before it counts.
    pub water_tower_px: u64,
    /// #12: ticks in a row (`dev.water_tower_ticks`, 30 = half a second). WHY not at once: a splash or a pixel
    /// toppling off a wave can stand tall for a tick; a pillar stands for seconds.
    pub water_tower_ticks: u32,
    /// #13 (fix run 10a, E-0058): whole turns one way lately (`dev.float_spin_turns`, 1) a floating piece must make.
    pub float_spin_turns: f64,
    /// Gravity everywhere S2 (`dev.detectors_follow_gravity`, on): detector #12's time window × 1/√g of the gravity
    /// at the player (`sa_server` `gravity_here.rs` `WATER_TOWER`): splashed water falls back slower on a light
    /// planet, so a Moon splash standing tall for 30 ticks is no tower. Exactly 30 ticks at 1 g either way.
    pub follow_gravity: bool,
    /// #15 (gravity everywhere S1): how many percentage points (`dev.float_depth_pts`, 25) a still floating body may
    /// float off the depth its weight says.
    pub float_depth_pts: f64,
    /// #16 (fix run 15, E-0084): how far (px) a player aboard may be lifted out of the world's ground (crumbs, sand)
    /// in one go before it counts (`dev.aboard_lift_px`, 8; standing on a thin crumb layer lifts 1-2 px).
    pub aboard_lift_px: f64,
    /// #18 (fix run 15, E-0090): how many rows of water held back by the body count (`dev.water_held_rows`, 8).
    pub water_held_rows: u32,
    /// #2 (fix run 18, E-0098; `dev.aboard_box_turned`, on): aboard a ship, measure how deep a piece reaches into the
    /// player's box in the SHIP's frame, where the box really is (turned with the deck). Off: an upright box round the
    /// same middle, as before; on a deck tilted 14° its corners stick ~3 px out of the real box, so a loose block
    /// resting against you read 3 px deep (E-0098's auto-report).
    pub aboard_box_turned: bool,
    /// #19 (plan G-0056): how long (ticks) a loose grain may wait straight above a room's open opening before it
    /// counts (`dev.cargo_stuck_s` × 60; 2 s = 120).
    pub cargo_stuck_ticks: u32,
    /// #3 (fix run 19, E-0101/E-0102; `dev.keel_world_down`, on): for a player who isn't aboard, "below the keel" and
    /// "standing on it" are measured along the WORLD's down (the flight log's `ShipFacts::tilt`). Off: along the ship's
    /// own down, as before; on a ship lying on its side that is sideways in the world, so walking off its top edge
    /// read as falling out through its keel (E-0101), and on an upturned ship it is up, so standing on the keel read
    /// as being below it (E-0102).
    pub keel_world_down: bool,
    /// #3 (fix run 22; `dev.keel_real_hull`, on): "below the keel" counts only when the feet really passed
    /// through the hull's pixels on the way (`ShipFacts::through_hull`). Off: whenever the corner of the ship's picture
    /// was over them, as before; on a tilted ship that corner is empty air beside the hull, so jumping off and falling
    /// down past it read as falling through it.
    pub keel_real_hull: bool,
    /// #21 (I-0161 run 2 S1): the window (ticks) a fast body's speed is watched over (`dev.grains_stop_ticks`, 3).
    pub grains_stop_ticks: u32,
    /// #21: the share (%) of its speed a body must keep over that window (`dev.grains_stop_keep_pct`, 10: losing 90%
    /// or more to loose grains alone counts as being stopped by them).
    pub grains_stop_keep_pct: f64,
    /// #22 (I-0161 run 2 S1): ticks in a row the ship you ride, engine burning, must stay put (`dev.pinned_ticks`, 60).
    pub pinned_ticks: u32,
    /// #22: less movement than this (px) over those ticks counts as staying put (`dev.pinned_move_px`, 1).
    pub pinned_move_px: f64,
    /// #22: loose grains on the ship's roof that count (`dev.pinned_grains_px`, 16; fewer is dust).
    pub pinned_grains_px: u32,
    /// #33 (I-0161 run 2 S2): a body keeping this share (%) of its speed or less against small settled debris was
    /// stopped by it (`dev.settled_stop_keep_pct`, 10).
    pub settled_stop_keep_pct: f64,
    /// #34 (I-0161 run 2 S2): ticks in a row with bodies meeting fast (`dev.rattle_ticks`, 600).
    pub rattle_ticks: u32,
    /// #27 (ship tests S4): how many times in 5 s the pull inside a ship may swing to and fro (`dev.room_swings`, 10).
    pub room_swings: u32,
    /// #30 (I-0161 run 2 S3): the window (ticks) a body hitting water is watched over (`dev.water_bounce_ticks`, 3).
    pub water_bounce_ticks: u32,
    /// #30: going back at this share (%) of its speed or more counts as bouncing (`dev.water_bounce_pct`, 30).
    pub water_bounce_pct: f64,
}

impl Default for DetectorSettings {
    fn default() -> Self {
        DetectorSettings {
            suspicious_ticks: 3,
            teleport_px: 12.0,
            deck_memory_ticks: 60,
            deck_sink_px: 2.0,
            handover_jump_px: 2.0,
            speed_limit_px_s: 5000.0,
            exit_jump_px: 64.0,
            push_out_px: 2.0,
            aboard_lost_px: 64.0,
            water_tower_px: 24,
            water_tower_ticks: 30,
            float_spin_turns: 1.0,
            follow_gravity: true,    // gravity everywhere S2
            float_depth_pts: 25.0,   // gravity everywhere S1 (#15)
            aboard_lift_px: 8.0,     // fix run 15 (#16)
            water_held_rows: 8,      // fix run 15 (#18)
            aboard_box_turned: true, // fix run 18 (#2, E-0098)
            cargo_stuck_ticks: 120,  // plan G-0056 (#19)
            keel_world_down: true,   // fix run 19 (#3, E-0101/E-0102)
            keel_real_hull: true,    // fix run 22 (#3)
            // I-0161 run 2 S1 (#21, #22)
            grains_stop_ticks: 3,
            grains_stop_keep_pct: 10.0,
            pinned_ticks: 60,
            pinned_move_px: 1.0,
            pinned_grains_px: 16,
            // I-0161 run 2 S2 (#33, #34)
            settled_stop_keep_pct: 10.0,
            rattle_ticks: 600,
            room_swings: 10, // ship tests S4 (#27)
            // I-0161 run 2 S3 (#30)
            water_bounce_ticks: 3,
            water_bounce_pct: 30.0,
        }
    }
}

/// One ship near the player, as the deck detector sees it (all in the ship's own frame: px from the middle of its
/// picture, u right, v down).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct ShipFacts {
    pub id: u32,
    /// The player's feet (the middle of the box's bottom edge).
    pub feet: (f64, f64),
    /// Half the picture's width and height.
    pub half: (f64, f64),
    /// The hull pixel `deck_sink_px` above the feet is solid: the feet are inside the hull.
    pub feet_in_hull: bool,
    /// On the ground with a hull pixel right under the feet: standing on this ship.
    pub on_deck: bool,
    /// Fix run 19 (E-0101/E-0102): how far (radians) the player's own down is turned from the ship's down: 0 for a
    /// player aboard (they stand in its frame) and for everyone with `dev.keel_world_down` off; the ship's angle for a
    /// player on the planet, whose down is the world's. The keel test ([`keel_gap`]) looks along that down.
    pub tilt: f64,
    /// Fix run 22: on their way here from last tick's spot, in the ship's frame, the feet passed through hull
    /// pixels (`deck_sink_px` deep, as `feet_in_hull`). False when it wasn't looked at (no last tick).
    pub through_hull: bool,
}

/// Where a player aboard stands in their ship's own frame (fix run 1, detector #8).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct AboardAt {
    /// The feet (u, v), px from the middle of the ship's picture, as the server keeps them.
    pub feet: (f64, f64),
    /// Half the ship's picture's width and height.
    pub half: (f64, f64),
}

/// Everything the detectors look at for one tick (built from a session by `flight_log::facts`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TickFacts {
    /// The server tick, and the session's world generation (it changes when a world is loaded).
    pub tick: u64,
    pub generation: u32,
    /// The player's box (top-left) and speed, px and px/s.
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub on_ground: bool,
    /// The ship ridden (box out of the world) and the ship walked aboard (in its frame).
    pub riding: Option<u32>,
    pub aboard: Option<u32>,
    /// Fix run 1 (E-0002): the feet aboard, as the server keeps them (the ship's own frame, NOT worked out from the
    /// world spot), and half that ship's picture: a broken ship-frame number shows here even when the world spot
    /// still looks sane.
    pub aboard_at: Option<AboardAt>,
    /// The box overlaps solid world pixels / a piece's pixels.
    pub inside_solid: bool,
    pub inside_piece: bool,
    /// Fix run 3 (E-0010): how deep (px) a piece's pixels reach into the box (0 = none, 1 = the outer ring only; the
    /// ship you're aboard isn't counted). Aboard, a piece counts as "inside" only deeper than `dev.push_out_px`.
    pub piece_depth_px: u8,
    /// Running counters: players moved out of pieces, pixels of crushing, handovers (aboard + ship boarding and
    /// exits) and the biggest handover jump so far.
    pub players_moved: u64,
    pub crushed_px: u64,
    pub handovers: u64,
    /// Fix run 1 (E-0003): the walking-aboard handovers alone (on and off a deck: part of `handovers`). They keep
    /// the world spot, so #4 checks their ticks instead of excusing them.
    pub aboard_handovers: u64,
    pub handover_jump_max_px: f64,
    /// The planet's width (px), for positions across the wrap seam.
    pub width: f64,
    /// Ships near the player.
    pub ships: Vec<ShipFacts>,
    /// Run 4 (detector #10): the server's water balance (`Server::water_balance`: 0 = nothing made or lost; a guest
    /// 0), the water in every ship's rooms (px), and what flooding moved this tick (into rooms, out of rooms).
    pub water_balance: i64,
    pub room_water_px: u64,
    pub flood_px: (u32, u32),
    /// Fix run 10b (detector #11, E-0061): presses of the place key whose tool changed while held, so far.
    pub place_tool_switches: u64,
    /// Fix run 10a (detector #12): the tallest water standing above the sea round a floating body or a player now
    /// (px; `FloatingStats::water_above_sea_px`, the server's own number; 0 for a guest). Fix run 16 (E-0089): the
    /// standing read, `FloatingStats::water_standing_above_sea_px` (a drop falling beside a body doesn't count).
    pub water_above_sea_px: u64,
    /// Fix run 10a (detector #13): the most whole turns any floating piece has made one way lately
    /// (`FloatingStats::spin_turns`; 0 for a guest).
    pub float_spin_turns: f64,
    /// I-0162 (detector #14): mining points the crumbs rumble was handed for a player who wasn't mining, so far
    /// (`CrumbStats::rumble_strays`, the server's own count; always 0 unless the rumble is broken; 0 for a guest).
    pub rumble_strays: u64,
    /// Gravity everywhere S2: the gravity at the player, × Earth's (`gravity_here(x, y).g`; 1.0 = 1 g), for detector
    /// #12's gravity-scaled window. 0 (an older or hand-made state) is read as 1 g.
    pub gravity_g: f64,
    /// Gravity everywhere S1 (detector #15): the still floating body furthest from the depth its weight says
    /// (`FloatingStats::depth`; all 0 with none, and for a guest).
    pub float_depth: FloatDepth,
    /// Fix run 15 (detector #17, E-0082): the furthest (px) a crumb the rumble moved was from the mining point since
    /// the start (`CrumbStats::rumble_far_px`, the server's own number; 0 for a guest), and the rumble's radius now
    /// (`crumbs.rumble_radius_px`).
    pub rumble_far_px: u64,
    pub rumble_radius_px: f64,
    /// Fix run 15 (detector #18, E-0090): rows of the box with water against one side and open space against the
    /// other (`flight_log::water_held_rows`): water the body holds back like a wall. 0 while riding.
    pub water_held_rows: u32,
    /// Plan G-0056 (detector #19): the longest any loose grain has waited straight above a room's open opening, now
    /// (ticks; `CargoStats::waiting_ticks`, the server's own number; 0 with cargo off, and for a guest).
    pub cargo_waiting_ticks: u32,
    /// Room cargo slice 4 (detector #20): room cargo messages this guest's window ignored as broken since joining
    /// (0 on the host).
    pub guest_cargo_broken: u64,
    /// I-0161 run 2 S1 (detector #21): every body ploughing (or near the plough speed) now, its speed and what lies
    /// ahead (`flight_log::plough::plough_body_facts`). Empty with `bodies.grains: today`.
    pub plough_bodies: Vec<PloughBodyFact>,
    /// I-0161 run 2 S1 (detector #22): loose grains on the roof of the ship you ride while its engine burns (0
    /// otherwise; `flight_log::plough::pinned_grains_px`).
    pub pinned_grains_px: u32,
    /// I-0161 run 2 S3 (detector #30): every body, its velocity and whether it is faster than the meet speed with only
    /// water round it (`flight_log::water_meet::water_body_facts`). Empty with `floating.water_meet: today`.
    pub water_bodies: Vec<WaterBodyFact>,
    /// I-0161 run 2 S3 (detector #31): the momentum ledger's error this tick (kg·px/s; `sa_server::PloughLedger`).
    pub ledger_err: f64,
    /// Spike 1 M4 (detector #23): the weather's own wind, and the most it may move in a tick.
    pub wind: WindFacts,
    /// Fix run 21 (detector #24): grains of cargo lost so far because the body they lay in went and no free cell was
    /// left for them (`CargoStats::released_no_room`; 0 for a guest).
    pub cargo_lost: u64,
    /// Fix run 21 (detector #25): room water that doesn't fit beside the grains in its room now, px
    /// (`CargoStats::over_full_px`; 0 for a guest).
    pub room_over_full_px: u32,
    /// Ship tests S4 (detector #27): the most times the pull inside any ship swung to and fro in the last 5 s
    /// (`RoomDownStats::swings`; 0 for a guest).
    pub room_swings: u32,
    /// I-0161 run 2 S2 (detectors #33 and #34): a body stopped by settled debris, and fast meetings of bodies.
    pub knock: KnockFacts,
    /// HS-0 (detector #40): every body's maker and last touch, in id order (empty while no body has any).
    pub authors: Vec<AuthorFact>,
    /// HS-0 (detector #41): the other player nothing was heard of for the longest, and for how many server ticks.
    pub quiet_player: Option<(u32, u64)>,
}

/// Detector #30's view of one body (I-0161 run 2 S3): its piece id, velocity (px/s, y DOWN), whether it is faster than
/// the meet speed, and (looked at for a fast one only) whether nothing but water is near it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct WaterBodyFact {
    pub id: u32,
    pub v: (f64, f64),
    pub fast: bool,
    pub only_water_ahead: bool,
}

/// Detector #21's view of one fast body (I-0161 run 2 S1): its piece id, speed (px/s), whether it is faster than the
/// plough speed, and whether the strip it reaches next tick holds loose grains and nothing firm.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct PloughBodyFact {
    pub id: u32,
    pub speed: f64,
    pub fast: bool,
    pub only_soft_ahead: bool,
}

/// Detector #15's view of one floating body (gravity everywhere S1; the server's `DepthOff`, copied so this file
/// stays session-free): its piece id (0 = none), its share under water now and the share its weight says, percent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct FloatDepth {
    pub id: u32,
    pub under_pct: f64,
    pub expected_pct: f64,
}

impl FloatDepth {
    /// How many percentage points it floats off where its weight says (0 with no body).
    pub fn off_pts(&self) -> f64 {
        if self.id == 0 {
            0.0
        } else {
            (self.under_pct - self.expected_pct).abs()
        }
    }
}

/// Which detector fired.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum SuspicionKind {
    InsideSolid,
    InsidePiece,
    Crushed,
    FellThroughDeck {
        ship: u32,
    },
    PositionJump {
        px: f64,
    },
    HandoverJump {
        px: f64,
    },
    NotANumber,
    /// #6 (fix run 1): faster than `speed_limit_px_s` while not riding.
    TooFast {
        px_s: f64,
    },
    /// #7 (fix run 1): getting out of ship `ship` landed `px` from the seat.
    ExitJump {
        ship: u32,
        px: f64,
    },
    /// #8 (fix run 1): "aboard" ship `ship` but `px` outside its picture, in its own frame.
    LostAboard {
        ship: u32,
        px: f64,
    },
    /// #9 (fix run 5): the window's frame times spread `spread_ms` (this second) after `seconds` uneven seconds in a
    /// row.
    UnevenFrames {
        spread_ms: f64,
        seconds: u32,
    },
    /// #10 (run 4): water appeared (+) or vanished (−) on a tick a ship held room water: room water + world water
    /// didn't add up (`px` pixels this tick).
    WaterAboard {
        px: i64,
    },
    /// Dumby (bench/dumby; appended): the tester's player stayed within `px` of one place for `seconds`. Fed only by
    /// a window started with `--dumby` (`apps/mq_client/src/dumby/stuck.rs`), never by the harness.
    DumbyStuck {
        seconds: u32,
        px: f64,
    },
    /// #11 (fix run 10b, E-0061): the place key's tool changed while it was held (a quick right click reached the
    /// tick as "place the selected block").
    PlaceToolSwitched,
    /// #12 (fix run 10a, E-0051/E-0065): water stood `px` px above the sea (a pillar or a tower) for
    /// `water_tower_ticks` ticks in a row.
    WaterAboveSea {
        px: u64,
    },
    /// #13 (fix run 10a, E-0058): a floating piece turned `turns` whole turns one way lately (a windmill).
    FloatSpin {
        turns: f64,
    },
    /// #14 (I-0162): the crumbs rumble was handed `spots` mining points for players who weren't mining (left alone
    /// would mean crumbs jiggling with nobody mining, and chunks that never sleep).
    RumbleStray {
        spots: u64,
    },
    /// #15 (gravity everywhere S1): floating body `id`, still, has `under_pct` of itself under water where its weight
    /// says `expected_pct`.
    FloatDepth {
        id: u32,
        under_pct: f64,
        expected_pct: f64,
    },
    /// #16 (fix run 15, E-0084): aboard ship `ship`, the player was lifted `px` px up out of the world's ground (crumbs
    /// or sand inside their body) in one go: the unstick climbing through crumbs a bobbing ship carried them into.
    LiftedAboard {
        ship: u32,
        px: f64,
    },
    /// #17 (fix run 15, E-0082): the crumbs rumble moved a crumb `px` px from the mining point, past its radius
    /// `radius_px`: shaking crumbs outside the mining area.
    RumbleFar {
        px: u64,
        radius_px: f64,
    },
    /// #18 (fix run 15, E-0090): the player's body held back `rows` rows of water like a wall for
    /// [`WATER_HELD_TICKS`] ticks (water against one side, open space against the other).
    WaterHeld {
        rows: u32,
    },
    /// #19 (plan G-0056, E-0081): a loose grain waited `ticks` ticks straight above a room's open opening with the
    /// pixel inside free: crumbs that should have fallen into the room.
    CargoWaiting {
        ticks: u32,
    },
    /// #20 (room cargo slice 4): a guest's window had to ignore `broken` room cargo messages so far (their runs didn't
    /// add up to the body's picture): it draws stale grains until the next message about that body.
    GuestCargoBroken {
        broken: u64,
    },
    /// #21 (I-0161 run 2 S1): body `body`, ploughing at `from` px/s with only loose grains ahead, slowed to `to` px/s
    /// within 3 ticks: grains acting as rock (`detectors/plough.rs`).
    StoppedByGrains {
        body: u32,
        from: f64,
        to: f64,
    },
    /// #22 (I-0161 run 2 S1): the ship being ridden, engine burning, didn't move for 60 ticks with `px` loose grains on
    /// its roof: pinned under them (`detectors/plough.rs`).
    PinnedUnderGrains {
        px: u32,
    },
    /// #33 (I-0161 run 2 S2): body `body` hit small settled debris at `from` px/s and slowed to `to` px/s instead of
    /// knocking it loose (`detectors/knock.rs`).
    StoppedByDebris {
        body: u32,
        from: f64,
        to: f64,
    },
    /// #34 (I-0161 run 2 S2): bodies met fast enough to bounce on `ticks` ticks in a row (`detectors/knock.rs`).
    BodiesRattle {
        ticks: u32,
    },
    /// #23 (Spike 1 M4): the weather's own wind went from `from` to `to` px/s in one tick.
    WindJump {
        from: f64,
        to: f64,
    },
    /// #24 (fix run 21): a body went (settled into blocks, dug away) and `grains` of its cargo found no free cell and were
    /// taken out of the world. The ledger says so, so the totals still add up: only this sees it.
    CargoLost {
        grains: u64,
    },
    /// #25 (fix run 21): a room holds `px` more water than fits beside the grains in it: water drawn nowhere.
    RoomOverFull {
        px: u32,
    },
    /// #26 (Spike 1 M4 slice 4): this window has had to stand `resets` broken grass shoots up again.
    GrassBroke {
        resets: u64,
    },
    /// #27 (ship tests S4): the pull inside a ship swung to and fro `swings` times in 5 s.
    RoomSwings {
        swings: u32,
    },
    /// #30 (I-0161 run 2 S3): body `body` hit water at `from` px/s and was going back at `back` px/s 3 ticks later, with
    /// nothing but water near it (`detectors/water_meet.rs`).
    BouncedOffWater {
        body: u32,
        from: f64,
        back: f64,
    },
    /// #31 (I-0161 run 2 S3): the momentum ledger was off by `err` kg·px/s in one tick (`detectors/water_meet.rs`).
    MomentumLost {
        err: f64,
    },
    /// #35 (Spike 1 M4 slice 4b): automatic weather going straight from calm to a heavy storm, or back.
    WeatherSwing {
        from: &'static str,
        to: &'static str,
    },
    /// #36 (Spike 1 M4 slice 2): the wind still pushed body `body` on though it already went `speed` px/s along a wind
    /// of `wind` (`detectors/wind.rs`).
    BlownPast {
        body: u32,
        speed: f64,
        wind: f64,
    },
    /// #37 (Spike 1 M4 slice 4c): this window has drawn `drops` raindrops in or under a body (`detectors/rain.rs`).
    RainInside {
        drops: u64,
    },
    /// #38 (Spike 1 M4 slice 2b): the wind slides player `player`, who stands still on the ground, at `speed` px/s
    /// (`detectors/wind.rs`).
    WindSlide {
        player: u32,
        speed: f64,
    },
    /// #39 (Spike 1 M4 slice 2b): body `body` turned into blocks though it has a closed room (`detectors/wind.rs`).
    RaftSettled {
        body: u32,
    },
    /// #40 (HS-0): body `body` no longer says who made it, or who touched it last (`detectors/authors.rs`).
    AuthorLost {
        body: u32,
    },
    /// #41 (HS-0): nothing was heard of player `player` for 5 s, and they never left (`detectors/player_quiet.rs`).
    PlayerQuiet {
        player: u32,
    },
}

/// #18 (fix run 15): how long (ticks, half a second) water must stand against the body before it counts. WHY: water
/// pouring past a player, or a wave, touches one side for a few ticks; held-back water stays.
pub const WATER_HELD_TICKS: u32 = 30;

/// One suspicious event: when, which detector, and a sentence for people.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Suspicion {
    pub tick: u64,
    pub kind: SuspicionKind,
    pub text: String,
}

/// The detectors' memory between ticks.
#[derive(Clone, Debug, Default)]
pub struct Detectors {
    pub settings: DetectorSettings,
    /// The tick before (None at the start and after a load).
    last: Option<TickFacts>,
    /// Ticks in a row inside solid / inside a piece.
    solid_run: u32,
    piece_run: u32,
    /// The last tick the player was on each ship (aboard, riding or standing on it), and the ships whose deck event
    /// has fired (it fires again only after the player is on that ship again).
    on_ship: BTreeMap<u32, u64>,
    /// Fix run 22: the last tick the feet passed through each ship's hull since the player last stood on it or
    /// sat in it: what "below its keel" needs.
    through_hull: BTreeMap<u32, u64>,
    deck_fired: BTreeMap<u32, bool>,
    nan_fired: bool,
    /// #6 has fired and the speed hasn't come back under the limit yet.
    fast_fired: bool,
    /// #8 has fired and the player hasn't been back inside their ship's picture (or off it) since.
    lost_fired: bool,
    /// #9 (fix run 5): uneven seconds in a row (the window's frame times; never fed by the harness).
    frames: frames::FrameSpread,
    /// #12 (fix run 10a): ticks in a row with water standing `water_tower_px` above the sea, and whether it has
    /// fired since it last came down.
    tower_run: u32,
    tower_fired: bool,
    /// #13 (fix run 10a): fired since the last time no floating piece was spinning.
    spin_fired: bool,
    /// #15 (gravity everywhere S1): fired since the last time every still floating body was back near its depth.
    depth_fired: bool,
    /// #16 (fix run 15): px lifted out of the ground aboard in the current run of ticks that started inside it, and
    /// whether it has fired for this run.
    lift_run_px: f64,
    lift_fired: bool,
    /// #18 (fix run 15): ticks in a row the body has held back water, and whether it has fired for this run.
    held_run: u32,
    held_fired: bool,
    /// #19 (plan G-0056): fired since the last time no grain was waiting at an opening.
    cargo_fired: bool,
    /// #21 and #22 (I-0161 run 2 S1): grains that act like rock (`detectors/plough.rs`).
    plough: plough::PloughWatch,
    /// #26 (Spike 1 M4 slice 4): fired already (once a window is enough).
    grass_fired: bool,
    /// #37 (Spike 1 M4 slice 4c): the same for rain inside a body.
    rain_fired: bool,
    /// #33 and #34 (I-0161 run 2 S2): `detectors/knock.rs`.
    knock: knock::KnockWatch,
    /// #27 (ship tests S4): fired since the pull inside every ship last went quiet.
    swings_fired: bool,
    /// #30 and #31 (I-0161 run 2 S3): water that acts like a wall, momentum that goes missing.
    water_meet: water_meet::WaterMeetWatch,
    /// Every event so far.
    pub events: Vec<Suspicion>,
}

impl Detectors {
    /// Fresh detectors with these thresholds.
    pub fn new(settings: DetectorSettings) -> Detectors {
        Detectors {
            settings,
            ..Default::default()
        }
    }

    /// Look at one tick. Returns the events that fired on it (also kept in [`Detectors::events`]).
    pub fn observe(&mut self, f: &TickFacts) -> Vec<Suspicion> {
        if self
            .last
            .as_ref()
            .is_some_and(|l| l.generation != f.generation)
        {
            self.forget(); // a new world: nothing before it counts
        }
        let mut out = Vec::new();
        self.not_a_number(f, &mut out);
        self.handover_jump(f, &mut out);
        self.water_aboard(f, &mut out); // run 4 (#10): looks whether riding or not
        self.place_tool_switched(f, &mut out); // fix run 10b (#11)
        self.water_above_sea(f, &mut out); // fix run 10a (#12): the world round the player, riding or not
        self.float_spin(f, &mut out); // fix run 10a (#13): any floating piece
        self.rumble_stray(f, &mut out); // I-0162 (#14): the crumbs rumble with nobody mining
        self.rumble_far(f, &mut out); // fix run 15 (#17): the crumbs rumble reaching past its radius
        self.water_held(f, &mut out); // fix run 15 (#18): water held back by the body (0 rows while riding)
        self.cargo_waiting(f, &mut out); // plan G-0056 (#19): grains stuck on a room's opening, riding or not
        self.guest_cargo_broken(f, &mut out); // room cargo slice 4 (#20): a guest's cargo news that didn't add up
        self.plough.observe(f, &self.settings, &mut out); // I-0161 run 2 S1 (#21, #22): grains acting as rock
        self.knock.observe(f, &self.settings, &mut out); // I-0161 run 2 S2 (#33, #34)
        self.cargo_lost(f, &mut out); // fix run 21 (#24): grains taken out of the world as their body went
        self.room_over_full(f, &mut out); // fix run 21 (#25): more room water than fits beside the grains
        self.water_meet.observe(f, &self.settings, &mut out); // I-0161 run 2 S3 (#30, #31)
        self.float_depth(f, &mut out); // gravity everywhere S1 (#15): any still floating body
        self.wind_jump(f, &mut out); // Spike 1 M4 (#23): the weather, riding or not
        self.weather_swing(f, &mut out); // Spike 1 M4 slice 4b (#35): the same
        self.blown_past(f, &mut out); // Spike 1 M4 slice 2 (#36): any body the wind pushes
        self.slid_or_settled(f, &mut out); // Spike 1 M4 slice 2b (#38, #39): any player, any raft
        self.room_swinging(f, &mut out); // ship tests S4 (#27): the pull inside ships, riding or not
        self.author_lost(f, &mut out); // HS-0 (#40): any body
        self.player_quiet(f, &mut out); // HS-0 (#41): the other players
        if f.riding.is_none() {
            self.inside(f, &mut out);
            self.decks(f, &mut out);
            self.position_jump(f, &mut out);
            self.too_fast(f, &mut out);
            self.exit_jump(f, &mut out);
            self.lost_aboard(f, &mut out);
            self.lifted_aboard(f, &mut out); // fix run 15 (#16)
        } else {
            (self.solid_run, self.piece_run) = (0, 0);
            self.fast_fired = false;
            (self.lift_run_px, self.lift_fired) = (0.0, false);
        }
        for s in &f.ships {
            if f.aboard == Some(s.id) || f.riding == Some(s.id) || s.on_deck {
                self.on_ship.insert(s.id, f.tick);
                self.deck_fired.insert(s.id, false);
            }
            if f.riding == Some(s.id) || s.on_deck {
                self.through_hull.remove(&s.id); // standing or seated: whatever they came through, they're on it now
            }
        }
        self.last = Some(f.clone());
        self.events.extend(out.iter().cloned());
        out
    }

    /// Last tick's facts, for [`crate::flight_log::facts_after`].
    pub fn last(&self) -> Option<&TickFacts> {
        self.last.as_ref()
    }

    /// Forget the history (a new world was loaded); events so far are kept.
    pub fn forget(&mut self) {
        self.last = None;
        (self.solid_run, self.piece_run) = (0, 0);
        self.on_ship.clear();
        self.through_hull.clear();
        self.deck_fired.clear();
        self.fast_fired = false;
        self.lost_fired = false;
        (self.tower_run, self.tower_fired) = (0, false);
        self.spin_fired = false;
        self.depth_fired = false;
        (self.lift_run_px, self.lift_fired) = (0.0, false);
        (self.held_run, self.held_fired) = (0, false);
        self.cargo_fired = false;
        self.plough.forget(); // I-0161 run 2 S1 (#21, #22)
        self.knock.forget(); // I-0161 run 2 S2 (#33, #34)
        self.water_meet.forget(); // I-0161 run 2 S3 (#30, #31)
    }

    /// #16 (fix run 15, E-0084): aboard a ship, the player rose more than `aboard_lift_px` (8) px in a run of ticks
    /// that each STARTED with their box inside the world's ground (crumbs, sand: `inside_solid` on the tick before).
    /// That rise is the controller's unstick lifting them out (3 px a tick aboard), so a big one means they climbed
    /// through crumbs inside their body: the 22 px lift onto the crumbs that rested on their head (E-0084). Standing
    /// on a thin crumb layer lifts 1-2 px. Fires once per run; a tick that starts free ends the run.
    fn lifted_aboard(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let Some(l) = &self.last else {
            return;
        };
        let same_ship = f.aboard.is_some() && f.aboard == l.aboard;
        if !same_ship || !l.inside_solid {
            (self.lift_run_px, self.lift_fired) = (0.0, false);
            return;
        }
        self.lift_run_px += (l.y - f.y).max(0.0); // y down: a rise is a smaller y
        let line = self.settings.aboard_lift_px.max(1.0);
        if self.lift_run_px > line && !self.lift_fired {
            self.lift_fired = true;
            let (ship, px) = (f.aboard.unwrap_or(0), self.lift_run_px);
            let text = format!(
                "lifted {px:.1} px up out of crumbs or sand aboard ship {ship} (they were inside your body, not under your feet)"
            );
            out.push(event(f, SuspicionKind::LiftedAboard { ship, px }, text));
        }
    }

    /// #15 (gravity everywhere S1, plan G-0049): a still floating body has `float_depth_pts` (25) percentage points
    /// more or less of itself under water than its weight says (`TickFacts::float_depth`): buoyancy read a stale or
    /// Earth gravity, or something is holding it down or up. Fires once, and again only after a still body has been
    /// seen back within half that (WHY not on "no still body": a body that starts bobbing reads as none, and the
    /// warning would come back every time it settled again).
    fn float_depth(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let line = self.settings.float_depth_pts.max(1.0);
        let d = f.float_depth;
        let off = d.off_pts();
        if d.id != 0 && off < line / 2.0 {
            self.depth_fired = false;
        } else if off >= line && !self.depth_fired {
            self.depth_fired = true;
            let text = format!(
                "a floating body rests at the wrong depth: piece {} is {:.1}% under water, its weight says {:.1}% ({off:.1} points off)",
                d.id, d.under_pct, d.expected_pct
            );
            let kind = SuspicionKind::FloatDepth {
                id: d.id,
                under_pct: d.under_pct,
                expected_pct: d.expected_pct,
            };
            out.push(event(f, kind, text));
        }
    }

    /// #13 (fix run 10a, E-0058): a floating piece has turned `float_spin_turns` whole turns one way lately
    /// (`TickFacts::float_spin_turns`): a body spinning like a windmill. Fires once, and again only after every
    /// floating piece has slowed to under half that.
    fn float_spin(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let line = self.settings.float_spin_turns.max(0.1);
        if f.float_spin_turns < line / 2.0 {
            self.spin_fired = false;
        } else if f.float_spin_turns >= line && !self.spin_fired {
            self.spin_fired = true;
            let turns = f.float_spin_turns;
            let text =
                format!("a floating piece keeps turning: {turns:.1} whole turns one way lately");
            out.push(event(f, SuspicionKind::FloatSpin { turns }, text));
        }
    }

    /// #12 (fix run 10a, E-0051/E-0065): water has stood `water_tower_px` or more above the sea round a floating body
    /// or a player (`TickFacts::water_above_sea_px`) for `water_tower_ticks` ticks in a row: a pillar or a tower that
    /// real water would have spread out. Fires once, and again only after the water has come back down.
    fn water_above_sea(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let s = &self.settings;
        if f.water_above_sea_px < s.water_tower_px.max(1) {
            (self.tower_run, self.tower_fired) = (0, false);
            return;
        }
        self.tower_run = self.tower_run.saturating_add(1);
        let window = tower_window_ticks(s, f.gravity_g); // gravity everywhere S2: × 1/√g
        if self.tower_run >= window && !self.tower_fired {
            self.tower_fired = true;
            let px = f.water_above_sea_px;
            // Gravity everywhere S2: say when the window isn't the set one, so a report shows why it took longer.
            let why = if window != s.water_tower_ticks.max(1) {
                format!(" (window {window} ticks at {:.2} g)", f.gravity_g)
            } else {
                String::new()
            };
            let text = format!(
                "water standing {px} px above the sea (a pillar or a tower) for {} ticks{why}",
                self.tower_run
            );
            out.push(event(f, SuspicionKind::WaterAboveSea { px }, text));
        }
    }

    /// #10 (run 4, flooding): the water balance moved on a tick when a ship held room water (this tick or the one
    /// before): water appeared or vanished aboard. WHY only then: this detector is for room water and flooding, which
    /// move pixels between a ship and the world every tick; the harness's `WaterTotal` covers the rest. It fires on
    /// every tick the balance moves (each is a separate loss), never while it holds still.
    fn water_aboard(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let Some(l) = &self.last else {
            return;
        };
        let px = f.water_balance - l.water_balance;
        if px == 0 || (f.room_water_px == 0 && l.room_water_px == 0) {
            return;
        }
        let (into, from) = f.flood_px;
        let text = format!(
            "water {} aboard: {px:+} px this tick (room water now {} px; flooding moved {into} in, {from} out)",
            if px > 0 { "appeared" } else { "vanished" },
            f.room_water_px
        );
        out.push(event(f, SuspicionKind::WaterAboard { px }, text));
    }

    /// #14 (I-0162): the server's count of mining points handed to the crumbs rumble for players who weren't mining
    /// went up. Fires on every tick it rises (each is a bug: the server drops those points, but something kept a
    /// mining point after mining stopped, which would keep crumbs jiggling and chunks awake).
    fn rumble_stray(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let before = self
            .last
            .as_ref()
            .map_or(f.rumble_strays, |l| l.rumble_strays);
        if f.rumble_strays > before {
            let spots = f.rumble_strays - before;
            let text = format!(
                "the crumbs rumble was asked to shake round {spots} mining point(s) of players who weren't mining"
            );
            out.push(event(f, SuspicionKind::RumbleStray { spots }, text));
        }
    }

    /// #17 (fix run 15, E-0082): the furthest a crumb the rumble moved was from the mining point rose past the
    /// rumble's radius (rounded up). Exact, no threshold: the rumble only looks within its radius, so anything further
    /// means crumbs are being shaken outside the mining area (a wrong mining point, or moves chaining outwards).
    fn rumble_far(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let before = self
            .last
            .as_ref()
            .map_or(f.rumble_far_px, |l| l.rumble_far_px);
        let line = f.rumble_radius_px.max(0.0).ceil() as u64;
        if f.rumble_far_px > before && f.rumble_far_px > line {
            let (px, radius_px) = (f.rumble_far_px, f.rumble_radius_px);
            let text = format!(
                "the crumbs rumble moved a crumb {px} px from the mining point, past its {radius_px:.0} px radius"
            );
            out.push(event(f, SuspicionKind::RumbleFar { px, radius_px }, text));
        }
    }

    /// #18 (fix run 15, E-0090): `water_held_rows` (8) or more rows of water held back by the body (water against one
    /// side, open space against the other) for [`WATER_HELD_TICKS`] (30) ticks in a row. Fires once per run.
    fn water_held(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let line = self.settings.water_held_rows.max(1);
        if f.water_held_rows < line {
            (self.held_run, self.held_fired) = (0, false);
            return;
        }
        self.held_run += 1;
        if self.held_run >= WATER_HELD_TICKS && !self.held_fired {
            self.held_fired = true;
            let rows = f.water_held_rows;
            let text = format!(
                "your body held back {rows} rows of water like a wall (water on one side, open space on the other)"
            );
            out.push(event(f, SuspicionKind::WaterHeld { rows }, text));
        }
    }

    /// #19 (plan G-0056, E-0081): a loose grain has waited `cargo_stuck_ticks` (120) or more straight above a room's
    /// open opening (the server counts the ticks itself). Fires once, and again only after no grain waits.
    fn cargo_waiting(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        if f.cargo_waiting_ticks < self.settings.cargo_stuck_ticks.max(1) {
            if f.cargo_waiting_ticks == 0 {
                self.cargo_fired = false;
            }
            return;
        }
        if !self.cargo_fired {
            self.cargo_fired = true;
            let ticks = f.cargo_waiting_ticks;
            let text = format!(
                "crumbs or sand sat on a room's open opening for {ticks} ticks without falling in (room cargo)"
            );
            out.push(event(f, SuspicionKind::CargoWaiting { ticks }, text));
        }
    }

    /// #20 (room cargo slice 4): the guest's count of ignored cargo messages rose since the last tick (exact, no
    /// threshold: every broken message is one event). WHY: a guest whose runs don't add up draws stale grains, and
    /// the water laid round them goes wrong with them; that should never happen, so each one is worth a report.
    fn guest_cargo_broken(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let before = self.last.as_ref().map_or(0, |l| l.guest_cargo_broken);
        if f.guest_cargo_broken > before {
            let broken = f.guest_cargo_broken;
            let text = format!(
                "a room cargo or room map message from the host was broken (its runs didn't add up to the body's \
                 picture, or it claimed a picture bigger than any body) and was ignored ({broken} since joining): \
                 what's drawn in that body's rooms here is stale"
            );
            out.push(event(f, SuspicionKind::GuestCargoBroken { broken }, text));
        }
    }

    /// #24 (fix run 21): the server's count of cargo grains with nowhere to go rose (exact, no threshold).
    fn cargo_lost(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let before = self.last.as_ref().map_or(f.cargo_lost, |l| l.cargo_lost);
        if f.cargo_lost > before {
            let grains = f.cargo_lost - before;
            let text = format!(
                "{grains} grains of cargo were lost: the body they lay in went and no free cell was left for them"
            );
            out.push(event(f, SuspicionKind::CargoLost { grains }, text));
        }
    }

    /// #25 (fix run 21): a room holds more water than fits beside its grains (exact, no threshold). Fires on the first
    /// such tick, and again only after every room's water fitted. WHY not for a crate or another body squeezing a full
    /// room: that water is kept on purpose until the body moves out (the flight log notes it).
    fn room_over_full(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let before = self.last.as_ref().map_or(0, |l| l.room_over_full_px);
        if f.room_over_full_px > 0 && before == 0 {
            let px = f.room_over_full_px;
            let text = format!(
                "a room holds {px} px more water than fits beside the sand and crumbs in it (that water is drawn nowhere)"
            );
            out.push(event(f, SuspicionKind::RoomOverFull { px }, text));
        }
    }

    /// #11 (fix run 10b, E-0061): the place key's tool changed while it was held (the session's count went up). Fires
    /// on every such press: each one placed or built something the player didn't ask for.
    fn place_tool_switched(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let before = self
            .last
            .as_ref()
            .map_or(f.place_tool_switches, |l| l.place_tool_switches);
        if f.place_tool_switches > before {
            let text = "the place key's tool changed while it was held (a quick right click placed the selected block?)";
            out.push(event(f, SuspicionKind::PlaceToolSwitched, text.to_string()));
        }
    }

    /// #5b: a position or speed that isn't a number (once).
    fn not_a_number(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let bad = ![f.x, f.y, f.vx, f.vy].iter().all(|v| v.is_finite());
        if bad && !self.nan_fired {
            out.push(event(
                f,
                SuspicionKind::NotANumber,
                format!(
                    "the player's position or speed isn't a number: ({}, {}) moving ({}, {})",
                    f.x, f.y, f.vx, f.vy
                ),
            ));
        }
        self.nan_fired |= bad;
    }

    /// #5a: the biggest handover jump went up past the limit. Fix run 1 (E-0005, Hearty's first real auto-report):
    /// boarding lifts the box out of a deck by at most 2 px on purpose (`BOARD_LIFT_PX` in `sa_server`'s
    /// `floating/aboard_tick.rs`), so a jump of exactly the limit plus float noise (2.000000001 px, climbing out of the
    /// water onto the boat's bow) fired "2.0 px (more than 2 px)". A jump now has to pass the limit by
    /// [`HANDOVER_SLACK_PX`] (a hundredth of a pixel, what the log's two decimals can show) to count.
    fn handover_jump(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let before = self.last.as_ref().map_or(0.0, |l| l.handover_jump_max_px);
        let px = f.handover_jump_max_px;
        if px > before && px > self.settings.handover_jump_px + HANDOVER_SLACK_PX {
            let text = format!(
                "a walking-aboard handover moved the player {px:.1} px (more than {} px)",
                self.settings.handover_jump_px
            );
            out.push(event(f, SuspicionKind::HandoverJump { px }, text));
        }
    }

    /// #1 and #2: inside solid world pixels (on the planet) or inside a piece for `suspicious_ticks` in a row, or
    /// crushed.
    fn inside(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let need = self.settings.suspicious_ticks.max(1);
        let on_planet = f.aboard.is_none();
        self.solid_run = if f.inside_solid && on_planet {
            self.solid_run + 1
        } else {
            0
        };
        if self.solid_run == need {
            let text = format!(
                "the player's box has been inside solid ground for {need} ticks at ({:.1}, {:.1})",
                f.x, f.y
            );
            out.push(event(f, SuspicionKind::InsideSolid, text));
        }
        let moved_out = self.last.as_ref().is_some_and(|l| {
            f.players_moved > l.players_moved && unexplained_px(l, f) > self.settings.push_out_px
        });
        self.piece_run = if self.in_a_piece(f) || moved_out {
            self.piece_run + 1
        } else {
            0
        };
        if self.piece_run == need {
            let place = match (f.aboard, f.on_ground) {
                (Some(id), _) => format!("aboard ship {id}"),
                (None, true) => "on the ground".to_string(),
                (None, false) => "in the air".to_string(),
            };
            let text = format!(
                "the player's box has been inside a piece for {need} ticks at ({:.1}, {:.1}), {place}",
                f.x, f.y
            );
            out.push(event(f, SuspicionKind::InsidePiece, text));
        }
        let crushed_before = self.last.as_ref().map_or(f.crushed_px, |l| l.crushed_px);
        if f.crushed_px > crushed_before {
            let text = format!(
                "a piece crushed the player ({} px)",
                f.crushed_px - crushed_before
            );
            out.push(event(f, SuspicionKind::Crushed, text));
        }
    }

    /// #2's "inside a piece" for one tick. On the planet: any overlap (the server moves a planet player out of a piece
    /// every tick, so an overlap left over is real). Fix run 3 (E-0010): aboard a ship, only a piece reaching more
    /// than `push_out_px` into the box. WHY: aboard, nothing moves the player out of a piece; the box Rapier sees turns
    /// with the deck and a loose stone rests against it, so its rounded world pixels overlap the upright box by 1 px
    /// (measured in Hearty's float-boat report: depth 1 on every flagged tick). A real sink goes deeper. Fix run 18
    /// (E-0098): the depth is now measured in the turned box itself (`flight_log::facts_for`,
    /// `dev.aboard_box_turned`), so a tilted deck's corners no longer add up to 3 px.
    fn in_a_piece(&self, f: &TickFacts) -> bool {
        match f.aboard {
            Some(_) => f64::from(f.piece_depth_px) > self.settings.push_out_px,
            None => f.inside_piece,
        }
    }

    /// #3: fell through the deck of a ship the player was on within the last `deck_memory_ticks`.
    fn decks(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        for s in &f.ships {
            if s.through_hull {
                self.through_hull.insert(s.id, f.tick);
            }
            let since = |ticks: &BTreeMap<u32, u64>| {
                (ticks.get(&s.id))
                    .is_some_and(|&t| f.tick.saturating_sub(t) <= self.settings.deck_memory_ticks)
            };
            let recent = since(&self.on_ship);
            // Fix run 22: the picture's corners aren't hull; only a way through real pixels is a fall through it.
            let through = !self.settings.keel_real_hull || since(&self.through_hull);
            if !recent
                || self.deck_fired.get(&s.id) == Some(&true)
                || f.aboard == Some(s.id) && !s.feet_in_hull
            {
                continue;
            }
            let (within, gap) = keel_gap(s.feet, s.half, s.tilt);
            let was_above = (self.last.as_ref())
                .and_then(|l| l.ships.iter().find(|o| o.id == s.id))
                .is_some_and(|o| keel_gap(o.feet, o.half, o.tilt).1 <= 0.0);
            let below_keel = within && was_above && gap > 0.0 && through;
            if s.feet_in_hull || below_keel {
                let how = if s.feet_in_hull {
                    "inside its hull"
                } else {
                    "below its keel"
                };
                let text = format!(
                    "fell through a deck: the feet are {how} (ship {}, at u {:.1}, v {:.1} in its frame) within {} ticks of being on it",
                    s.id, s.feet.0, s.feet.1, self.settings.deck_memory_ticks
                );
                out.push(event(
                    f,
                    SuspicionKind::FellThroughDeck { ship: s.id },
                    text,
                ));
                self.deck_fired.insert(s.id, true);
            }
        }
    }

    /// #4: moved further than the speed explains, on a tick with nothing that moves a player by itself. Fix run 1
    /// (E-0003): a walking-aboard handover (on or off a deck) is checked too, not excused: it keeps the world spot, so
    /// a jump on that tick is a bug (stepping off the boat's roof threw the player 56 px up, and nothing fired).
    fn position_jump(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let Some(l) = self.last.as_ref() else {
            return;
        };
        let walked = f.aboard_handovers != l.aboard_handovers;
        let others = |t: &TickFacts| t.handovers - t.aboard_handovers.min(t.handovers);
        let excused = l.riding.is_some()
            || (!walked && (l.aboard.is_some() || f.aboard.is_some()))
            || others(f) != others(l)
            || f.players_moved != l.players_moved;
        if excused {
            return;
        }
        let px = unexplained_px(l, f);
        if px > self.settings.teleport_px {
            let what = if walked {
                "walking on or off a ship moved the player"
            } else {
                "the player jumped"
            };
            let text = format!(
                "{what} {px:.1} px more than their speed explains (from ({:.1}, {:.1}) to ({:.1}, {:.1}))",
                l.x, l.y, f.x, f.y
            );
            out.push(event(f, SuspicionKind::PositionJump { px }, text));
        }
    }

    /// #6 (fix run 1, E-0004): faster than `speed_limit_px_s` while not riding (once, until it slows down again).
    fn too_fast(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let speed = f.vx.hypot(f.vy);
        let fast = speed > self.settings.speed_limit_px_s; // a NaN speed is never "fast": #5b names it
        if fast && !self.fast_fired {
            let text = format!(
                "the player moves at {speed:.0} px/s (more than {:.0}) without riding a ship, at ({:.1}, {:.1})",
                self.settings.speed_limit_px_s, f.x, f.y
            );
            out.push(event(f, SuspicionKind::TooFast { px_s: speed }, text));
        }
        self.fast_fired = fast;
    }

    /// #7 (fix run 1, E-0004): the tick a player gets out of a ship, how far they landed from the seat (where their
    /// box was last tick) beyond the ship's half-size. WHY the half-size: the spot beside a ship is about that far
    /// from its seat, so a bigger ship's ordinary exit isn't a false alarm; the fling of E-0001 was 3,700 px.
    fn exit_jump(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let Some(l) = self.last.as_ref() else {
            return;
        };
        let Some(ship) = l.riding else {
            return; // not getting out this tick
        };
        let half = (l.ships.iter())
            .find(|s| s.id == ship)
            .map_or(0.0, |s| s.half.0.max(s.half.1));
        let dx = sa_world::shortest_dx(l.x, f.x, f.width.max(1.0));
        let px = dx.hypot(f.y - l.y);
        let allowed = half + self.settings.exit_jump_px;
        if px > allowed {
            let text = format!(
                "getting out of ship {ship} put the player {px:.1} px from the seat (more than {allowed:.0}): from ({:.1}, {:.1}) to ({:.1}, {:.1})",
                l.x, l.y, f.x, f.y
            );
            out.push(event(f, SuspicionKind::ExitJump { ship, px }, text));
        }
    }

    /// #8 (fix run 1, E-0002 / E-0003): aboard a ship, but the feet the server keeps in its frame are more than
    /// `aboard_lost_px` outside its picture. In E-0002 a water current wrapped a deck player's ship-frame x by the
    /// planet's width (u −40 → 8,152): the world spot still looked right, but the player was off every deck cell and
    /// sank through the plank. Once, until they're back inside (or off the ship).
    fn lost_aboard(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let (Some(ship), Some(at)) = (f.aboard, f.aboard_at) else {
            self.lost_fired = false;
            return;
        };
        let ((u, v), half) = (at.feet, at.half);
        let px = (u.abs() - half.0).max(v.abs() - half.1).max(0.0);
        let lost = px > self.settings.aboard_lost_px;
        if lost && !self.lost_fired {
            let text = format!(
                "lost aboard: the player is aboard ship {ship} but at (u {u:.1}, v {v:.1}) in its frame, {px:.0} px outside its picture"
            );
            out.push(event(f, SuspicionKind::LostAboard { ship, px }, text));
        }
        self.lost_fired = lost;
    }
}

/// How far (px) the player's position moved beyond what either speed (last tick's or this tick's) explains, the short
/// way round the planet. Shared by #2's push-outs and #4.
fn unexplained_px(l: &TickFacts, f: &TickFacts) -> f64 {
    let dt = sa_server::TICK_DT;
    let dx = sa_world::shortest_dx(l.x, f.x, f.width.max(1.0));
    let dy = f.y - l.y;
    let off = |vx: f64, vy: f64| (dx - vx * dt).hypot(dy - vy * dt);
    off(l.vx, l.vy).min(off(f.vx, f.vy))
}

/// A suspicion at this tick.
fn event(f: &TickFacts, kind: SuspicionKind, text: String) -> Suspicion {
    Suspicion {
        tick: f.tick,
        kind,
        text,
    }
}

/// Gravity everywhere S2: detector #12's window in ticks at gravity `g` (× Earth's): `water_tower_ticks` × 1/√g
/// while `follow_gravity` is on (the law table's `WATER_TOWER` row), else the setting as it is. Exactly
/// `water_tower_ticks` at 1 g, and for a `g` of 0 (a state with no gravity filled in). Moon: 30 → 75 ticks.
pub fn tower_window_ticks(s: &DetectorSettings, g: f64) -> u32 {
    let base = s.water_tower_ticks.max(1);
    if !s.follow_gravity || g <= 0.0 {
        return base;
    }
    let row = sa_server::gravity_here::WATER_TOWER;
    let k = sa_server::gravity_here::factor_at_g(row.law, g);
    ((base as f64 * k).round() as u32).max(1)
}

/// #3's keel test (fix run 19, E-0101/E-0102). Start at the feet (`feet`, in the ship's frame; `half` = half its
/// picture's size) and look along the player's own down, `tilt` radians turned from the ship's down ([`ShipFacts::tilt`]).
/// Returns `(within, gap)`: `within` = that line crosses the picture at all; `gap` = how far (px) the feet are below
/// the point where the line leaves the picture at the bottom (negative = above it). When the line misses the picture,
/// `gap` is measured from the picture's lowest corner instead (how far below the whole ship the feet are).
///
/// With `tilt` 0 this is exactly the test before fix run 19: within = |u| < half width, gap = v − half height.
///
/// WHY a line and not the ship's v: the keel is "below" only along the down the player falls in. A player on the planet
/// falls along the WORLD's down. On a ship lying on its side (E-0101, turned −90°) the ship's keel line is a vertical
/// line in the world, so walking right off its top edge read as dropping out through its keel; on a ship lying upside
/// down (E-0102, −153°) the keel is on top, so stepping onto it read as being below it.
pub fn keel_gap(feet: (f64, f64), half: (f64, f64), tilt: f64) -> (bool, f64) {
    let (s, c) = tilt.sin_cos(); // the player's down in the ship's frame: (0, 1) when upright
    let across = inside_steps(feet.0, half.0, s);
    let along = inside_steps(feet.1, half.1, c);
    let (enter, leave) = (across.0.max(along.0), across.1.min(along.1));
    // S1 finish (`crate-no-water-tower`): below the ship only if the line left it through an edge that faces down more
    // than sideways. WHY: beside a boat leaning 2°, feet 0.2 px outside its side, the line runs back up into that
    // side 5 px higher: standing on the quay and stepping aboard read as dropping out through the keel.
    let faces_down = if across.1 < along.1 { s } else { c };
    if enter < leave && (leave >= 0.0 || faces_down.abs() >= std::f64::consts::FRAC_1_SQRT_2 - 1e-9)
    {
        (true, -leave)
    } else {
        let lowest = half.0 * s.abs() + half.1 * c.abs();
        (false, feet.0 * s + feet.1 * c - lowest)
    }
}

/// One axis of [`keel_gap`]: the steps `t` along the line `p + t·d` that stay strictly between −`h` and `h` (an
/// empty range, start ≥ end, when none do). WHY the 1e-9: a turn of exactly −90° leaves cos ≈ 6e-17, not 0, and the
/// line must then count as running straight along the edge, as it does at 0°.
fn inside_steps(p: f64, h: f64, d: f64) -> (f64, f64) {
    if d.abs() < 1e-9 {
        return if p.abs() < h {
            (f64::NEG_INFINITY, f64::INFINITY)
        } else {
            (f64::INFINITY, f64::NEG_INFINITY)
        };
    }
    let (a, b) = ((-h - p) / d, (h - p) / d);
    (a.min(b), a.max(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A player standing still on the planet at tick `t`.
    fn still(t: u64) -> TickFacts {
        TickFacts {
            tick: t,
            x: 100.0,
            y: 50.0,
            on_ground: true,
            width: 65536.0,
            ..Default::default()
        }
    }

    /// Feed ticks; return every event's kind.
    fn run(d: &mut Detectors, ticks: impl IntoIterator<Item = TickFacts>) -> Vec<SuspicionKind> {
        ticks
            .into_iter()
            .flat_map(|f| d.observe(&f))
            .map(|s| s.kind)
            .collect()
    }

    #[test]
    fn standing_still_is_never_suspicious() {
        let mut d = Detectors::default();
        assert!(run(&mut d, (0..600).map(still)).is_empty());
    }

    /// #17 (fix run 15, E-0082): the rumble's furthest crumb rising past its radius fires (each time it rises); up to
    /// the radius (rounded up) never does, and a radius made smaller in F5 doesn't fire on the old, bigger number.
    #[test]
    fn the_rumble_reaching_past_its_radius_fires() {
        let tick = |t, far, radius| TickFacts {
            rumble_far_px: far,
            rumble_radius_px: radius,
            ..still(t)
        };
        let mut d = Detectors::default();
        let inside = [tick(0, 0, 16.0), tick(1, 12, 16.0), tick(2, 16, 16.0)];
        assert!(run(&mut d, inside).is_empty(), "within the radius");
        assert!(
            run(&mut d, [tick(3, 16, 8.0)]).is_empty(),
            "made smaller: no rise"
        );
        let far = run(&mut d, [tick(4, 33, 16.0)]);
        assert_eq!(
            far,
            vec![SuspicionKind::RumbleFar {
                px: 33,
                radius_px: 16.0
            }]
        );
    }

    /// #20 (room cargo slice 4): every rise of the guest's ignored-message count is one event; 0 never fires.
    #[test]
    fn a_guests_broken_cargo_news_fires_once_each() {
        let tick = |t, broken| TickFacts {
            guest_cargo_broken: broken,
            ..still(t)
        };
        let mut d = Detectors::default();
        assert!(run(&mut d, (0..60).map(|t| tick(t, 0))).is_empty());
        let fired = run(
            &mut d,
            (60..120).map(|t| tick(t, if t < 90 { 1 } else { 3 })),
        );
        let want = [1, 3].map(|broken| SuspicionKind::GuestCargoBroken { broken });
        assert_eq!(fired, want.to_vec());
    }

    /// Fix run 21: #24 fires on every rise of the lost-grain count (with how many), #25 once each time some room's water
    /// stops fitting; a world whose count was above 0 when first seen says nothing.
    #[test]
    fn lost_cargo_and_over_full_rooms_fire() {
        let tick = |t, lost, over| TickFacts {
            cargo_lost: lost,
            room_over_full_px: over,
            ..still(t)
        };
        let mut d = Detectors::default();
        assert!(run(&mut d, (0..60).map(|t| tick(t, 7, 0))).is_empty());
        let fired = run(&mut d, [tick(60, 28, 0), tick(61, 28, 0), tick(62, 29, 0)]);
        let lost = |grains| SuspicionKind::CargoLost { grains };
        assert_eq!(fired, vec![lost(21), lost(1)]);
        let over = [5, 9, 0, 0, 3].iter().zip(63..);
        let fired = run(&mut d, over.map(|(&px, t)| tick(t, 29, px)));
        let full = |px| SuspicionKind::RoomOverFull { px };
        assert_eq!(fired, vec![full(5), full(3)]);
    }

    /// #19 (plan G-0056, E-0081): a grain waiting 120 ticks on an open opening fires once (not every tick it keeps
    /// waiting); 119 never does; once no grain waits it may fire again.
    #[test]
    fn grains_waiting_on_an_opening_for_two_seconds_fire_once() {
        let tick = |t, wait| TickFacts {
            cargo_waiting_ticks: wait,
            ..still(t)
        };
        let mut d = Detectors::default();
        assert!(
            run(&mut d, (0..119).map(|t| tick(t, t as u32 + 1))).is_empty(),
            "119 ticks"
        );
        let stuck = run(&mut d, (119..300).map(|t| tick(t, t as u32 + 1)));
        assert_eq!(stuck, vec![SuspicionKind::CargoWaiting { ticks: 120 }]);
        let again = run(&mut d, [tick(300, 0), tick(301, 120)]);
        assert_eq!(again, vec![SuspicionKind::CargoWaiting { ticks: 120 }]);
    }

    /// #18 (fix run 15, E-0090): 8 or more rows of water held back for 30 ticks in a row fires once; 29 ticks, or
    /// 7 rows, never do; once the water has gone it may fire again.
    #[test]
    fn water_held_back_for_half_a_second_fires_once() {
        let tick = |t, rows| TickFacts {
            water_held_rows: rows,
            ..still(t)
        };
        let mut d = Detectors::default();
        let short = (0..29).map(|t| tick(t, 15)).chain([tick(29, 0)]);
        assert!(run(&mut d, short).is_empty(), "29 ticks: water passing");
        assert!(
            run(&mut d, (30..100).map(|t| tick(t, 7))).is_empty(),
            "7 rows"
        );
        let held = run(&mut d, (100..200).map(|t| tick(t, 15)));
        assert_eq!(held, vec![SuspicionKind::WaterHeld { rows: 15 }]);
        let again = run(
            &mut d,
            [tick(200, 0)]
                .into_iter()
                .chain((201..240).map(|t| tick(t, 9))),
        );
        assert_eq!(again, vec![SuspicionKind::WaterHeld { rows: 9 }]);
    }

    /// #16 (fix run 15, E-0084): aboard, starting each tick inside crumbs and rising 3 px a tick (the unstick) fires
    /// once past 8 px, as in Hearty's report (22 px in 7 ticks); a 1-2 px lift onto a crumb layer, a rise that
    /// didn't start inside the ground (a jump) and the same lift on the planet (detector #1's business) don't.
    #[test]
    fn a_lift_through_crumbs_aboard_fires_once() {
        let lift = |t: u64, y: f64, inside: bool| TickFacts {
            y,
            aboard: Some(2),
            inside_solid: inside,
            ..still(t)
        };
        let report: Vec<TickFacts> = (0..8)
            .map(|i| lift(i, 50.0 - 3.0 * i as f64, i < 7))
            .collect();
        let mut d = Detectors::default();
        let got = run(&mut d, report);
        assert!(
            matches!(got[..], [SuspicionKind::LiftedAboard { ship: 2, px }] if px > 8.0 && px < 10.0),
            "{got:?}"
        );
        let mut d = Detectors::default();
        let layer = [
            lift(1, 50.0, true),
            lift(2, 48.0, false),
            lift(3, 48.0, false),
        ];
        assert!(run(&mut d, layer).is_empty(), "a crumb layer underfoot");
        let mut d = Detectors::default();
        let jump = (0..10).map(|i| lift(i, 50.0 - 5.0 * i as f64, false));
        assert!(
            run(&mut d, jump).is_empty(),
            "a jump starts outside the ground"
        );
        let mut d = Detectors::default();
        let planet = (0..8).map(|i| TickFacts {
            aboard: None,
            ..lift(i, 50.0 - 3.0 * i as f64, false)
        });
        assert!(run(&mut d, planet).is_empty(), "on the planet: #1's");
    }

    /// #12 (fix run 10a, E-0051/E-0065): water standing 24 px or more above the sea fires after 30 ticks in a row,
    /// once; a splash of 29 ticks never does; once the water has come down it can fire again.
    #[test]
    fn water_standing_above_the_sea_for_half_a_second() {
        let mut d = Detectors::default();
        let tick = |t, px| TickFacts {
            water_above_sea_px: px,
            ..still(t)
        };
        let splash = (0..29).map(|t| tick(t, 60)).chain([tick(29, 0)]);
        assert!(run(&mut d, splash).is_empty(), "a moment's splash");
        let low = (30..200).map(|t| tick(t, 23));
        assert!(run(&mut d, low).is_empty(), "under the 24 px line");
        let pillar = (200..400).map(|t| tick(t, 64));
        assert_eq!(
            run(&mut d, pillar),
            vec![SuspicionKind::WaterAboveSea { px: 64 }],
            "a pillar: once, at its 30th tick"
        );
        let again = [tick(400, 0)]
            .into_iter()
            .chain((401..431).map(|t| tick(t, 30)));
        assert_eq!(run(&mut d, again).len(), 1, "down, then up again");
    }

    /// Gravity everywhere S2: on the Moon (0.16 g) #12 waits 75 ticks (30 × 1/√0.16 = 30 × 2.5): a splash standing
    /// 25 px tall for 60 ticks (slow Moon water) is no tower, a pillar still fires once at its 75th tick. At 1 g and
    /// with the setting off the window is exactly 30; a state with no gravity filled in (0) reads as 1 g.
    #[test]
    fn the_water_tower_window_follows_gravity() {
        let s = DetectorSettings::default();
        let off = DetectorSettings {
            follow_gravity: false,
            ..s
        };
        assert_eq!(tower_window_ticks(&s, 1.0), 30);
        assert_eq!(tower_window_ticks(&s, 0.0), 30);
        assert_eq!(tower_window_ticks(&s, 0.16), 75);
        assert_eq!(tower_window_ticks(&s, 4.0), 15);
        assert_eq!(tower_window_ticks(&off, 0.16), 30);
        let mut d = Detectors::default();
        let moon = |t, px| TickFacts {
            water_above_sea_px: px,
            gravity_g: 0.16,
            ..still(t)
        };
        let splash = (0..60).map(|t| moon(t, 25)).chain([moon(60, 0)]);
        assert!(run(&mut d, splash).is_empty(), "a slow Moon splash");
        let pillar: Vec<_> = (100..300).map(|t| moon(t, 64)).collect();
        let fired: Vec<u64> = pillar
            .iter()
            .flat_map(|f| d.observe(f))
            .map(|e| e.tick)
            .collect();
        assert_eq!(fired, vec![174], "once, at its 75th tick");
        let text = &d.events.last().expect("the pillar's event").text;
        assert!(text.contains("window 75 ticks at 0.16 g"), "{text}");
        let mut earth = Detectors::new(off);
        let splash = (0..60).map(|t| moon(t, 25));
        assert_eq!(
            run(&mut earth, splash).len(),
            1,
            "off: the old 30-tick window fires"
        );
    }

    /// #15 (gravity everywhere S1): a still boat 62% under where its weight says 62% never fires, nor 20 points off
    /// (a tilted block that fell asleep early: 15-18.5 measured in old scripts); 30 points off (its push read a stale
    /// gravity) fires once, and again only after it was back within 12.5 points. No body (id 0) never fires.
    #[test]
    fn a_floating_body_at_the_wrong_depth() {
        let mut d = Detectors::default();
        let tick = |t, under_pct| TickFacts {
            float_depth: FloatDepth {
                id: 3,
                under_pct,
                expected_pct: 62.0,
            },
            ..still(t)
        };
        assert!(
            run(&mut d, (0..100).map(|t| tick(t, 62.1))).is_empty(),
            "where it should be"
        );
        assert!(
            run(&mut d, (100..200).map(|t| tick(t, 82.0))).is_empty(),
            "20 points: asleep early"
        );
        let held = (200..300).map(|t| tick(t, 92.0));
        assert_eq!(
            run(&mut d, held),
            vec![SuspicionKind::FloatDepth {
                id: 3,
                under_pct: 92.0,
                expected_pct: 62.0
            }],
            "30 points off: once"
        );
        let again = [tick(300, 63.0)]
            .into_iter()
            .chain((301..310).map(|t| tick(t, 30.0)));
        assert_eq!(run(&mut d, again).len(), 1, "back, then too high");
        let none = (310..400).map(|t| TickFacts {
            float_depth: FloatDepth {
                id: 0,
                under_pct: 0.0,
                expected_pct: 99.0,
            },
            ..still(t)
        });
        assert!(run(&mut d, none).is_empty(), "no body");
        let settles_again = (400..450).map(|t| tick(t, 30.0));
        assert!(
            run(&mut d, settles_again).is_empty(),
            "bobbing (no still body) and still again, as far off: not a new warning"
        );
    }

    /// #13 (fix run 10a, E-0058): a floating piece past 1 whole turn one way lately fires once; a rocking boat's
    /// 0.3 never does; it fires again only after the spin has dropped under half a turn.
    #[test]
    fn a_floating_piece_spinning_round() {
        let mut d = Detectors::default();
        let tick = |t, turns| TickFacts {
            float_spin_turns: turns,
            ..still(t)
        };
        assert!(
            run(&mut d, (0..300).map(|t| tick(t, 0.3))).is_empty(),
            "rocking"
        );
        let spin = (300..400).map(|t| tick(t, 0.9 + (t - 300) as f64 * 0.01));
        assert_eq!(run(&mut d, spin).len(), 1, "a windmill: once");
        let slowing = (400..450).map(|t| tick(t, 0.8));
        assert!(
            run(&mut d, slowing).is_empty(),
            "still over half a turn: no second event"
        );
        let again = [tick(450, 0.2), tick(451, 1.5)];
        assert_eq!(run(&mut d, again).len(), 1, "stopped, then spinning again");
    }

    /// #14 (I-0162): the rumble's stray count rising fires (with how many); a steady count never does, nor does a
    /// non-zero count already there at the start (a report made later in a session).
    #[test]
    fn the_crumbs_rumble_with_nobody_mining() {
        let mut d = Detectors::default();
        let tick = |t, strays| TickFacts {
            rumble_strays: strays,
            ..still(t)
        };
        assert!(
            run(&mut d, (0..100).map(|t| tick(t, 3))).is_empty(),
            "steady"
        );
        assert_eq!(
            run(&mut d, [tick(100, 5), tick(101, 5)]),
            vec![SuspicionKind::RumbleStray { spots: 2 }]
        );
    }

    /// #10 (run 4): water vanishing on a tick a ship holds room water fires (with the pixels lost); a steady balance
    /// while flooding moves water never does; a balance moving with no room water anywhere is left to `WaterTotal`.
    #[test]
    fn water_appearing_or_vanishing_aboard() {
        let mut d = Detectors::default();
        let tick = |t, balance, room| TickFacts {
            water_balance: balance,
            room_water_px: room,
            flood_px: (3, 0),
            ..still(t)
        };
        let flooding = (0..60).map(|t| tick(t, 0, t * 3));
        assert!(run(&mut d, flooding).is_empty(), "flooding that adds up");
        let lost = run(&mut d, [tick(60, -2, 180), tick(61, -2, 183)]);
        assert_eq!(lost, vec![SuspicionKind::WaterAboard { px: -2 }]);
        assert!(d.events.last().unwrap().text.contains("vanished"));
        let mut dry = Detectors::default();
        assert!(run(&mut dry, [tick(0, 0, 0), tick(1, 5, 0)]).is_empty());
    }

    /// #1: inside solid for 3 ticks fires once; 2 ticks don't; it fires again only after clearing.
    #[test]
    fn inside_solid_fires_once_after_its_ticks() {
        let mut d = Detectors::default();
        let solid = |t, on| TickFacts {
            inside_solid: on,
            ..still(t)
        };
        let two = [solid(1, true), solid(2, true), solid(3, false)];
        assert!(run(&mut d, two).is_empty(), "2 ticks are allowed");
        let long = (4..20).map(|t| solid(t, true));
        assert_eq!(run(&mut d, long), vec![SuspicionKind::InsideSolid]);
        let again = [
            solid(20, false),
            solid(21, true),
            solid(22, true),
            solid(23, true),
        ];
        assert_eq!(run(&mut d, again), vec![SuspicionKind::InsideSolid]);
        let riding = (30..40).map(|t| TickFacts {
            riding: Some(7),
            ..solid(t, true)
        });
        assert!(
            run(&mut d, riding).is_empty(),
            "a rider's box is out of the world"
        );
    }

    /// #2: inside a piece (or pushed out of one by more than 2 px) 3 ticks running, and any crushing. Fix run 1
    /// (E-0004): three 1 px push-outs in a row (a tipping shelf nudging you, `sky-try-it` tick 780) don't count.
    #[test]
    fn inside_a_piece_and_crushing() {
        let mut d = Detectors::default();
        // Pushed out by 3 px each tick (x moves with no speed to explain it).
        let moved = |t, n: u64| TickFacts {
            players_moved: n,
            x: 100.0 + 3.0 * n as f64,
            ..still(t)
        };
        assert_eq!(
            run(&mut d, [moved(1, 0), moved(2, 1), moved(3, 2), moved(4, 3)]),
            vec![SuspicionKind::InsidePiece]
        );
        let crush = TickFacts {
            crushed_px: 40,
            players_moved: 3,
            x: 109.0,
            ..still(5)
        };
        assert_eq!(run(&mut d, [crush]), vec![SuspicionKind::Crushed]);
        let mut d = Detectors::default();
        let nudged = |t, n: u64| TickFacts {
            players_moved: n,
            x: 100.0 + n as f64,
            ..still(t)
        };
        let nudges = [nudged(1, 0), nudged(2, 1), nudged(3, 2), nudged(4, 3)];
        assert!(run(&mut d, nudges).is_empty(), "1 px push-outs are fine");
    }

    /// #2 aboard (fix run 3, E-0010): a loose stone resting against the box on a rocking deck (1 px deep, ticks on
    /// end) is contact, not inside; a piece 3 px deep for 3 ticks (a real sink) still fires, and on the planet any
    /// overlap still counts.
    #[test]
    fn aboard_only_a_piece_deeper_than_the_push_out_counts() {
        let aboard = |t, depth: u8| TickFacts {
            aboard: Some(1),
            inside_piece: depth > 0,
            piece_depth_px: depth,
            ..still(t)
        };
        let mut d = Detectors::default();
        assert!(
            run(&mut d, (1..30).map(|t| aboard(t, 1))).is_empty(),
            "resting contact"
        );
        assert!(
            run(&mut d, (30..40).map(|t| aboard(t, 2))).is_empty(),
            "exactly the limit"
        );
        assert_eq!(
            run(&mut d, (40..43).map(|t| aboard(t, 3))),
            vec![SuspicionKind::InsidePiece],
            "a real sink"
        );
        let planet = |t| TickFacts {
            inside_piece: true,
            piece_depth_px: 1,
            ..still(t)
        };
        let mut d = Detectors::default();
        assert_eq!(
            run(&mut d, (1..4).map(planet)),
            vec![SuspicionKind::InsidePiece]
        );
    }

    /// #6 (fix run 1, E-0004): over 5,000 px/s while walking fires once, again only after slowing down; riding a
    /// fast ship never does.
    #[test]
    fn too_fast() {
        // Only #6 matters here (these made-up speeds don't add up to positions, so #4 fires too).
        let fast = |kinds: Vec<SuspicionKind>| {
            (kinds.iter())
                .filter(|k| matches!(k, SuspicionKind::TooFast { .. }))
                .count()
        };
        let at = |t, vy: f64| TickFacts { vy, ..still(t) };
        let mut d = Detectors::default();
        assert_eq!(fast(run(&mut d, [at(1, 1000.0), at(2, 4900.0)])), 0);
        let fling = [at(3, -7455.0), at(4, -13907.0), at(5, 100.0), at(6, 6000.0)];
        assert_eq!(fast(run(&mut d, fling)), 2, "the fling, then again");
        let riding = (10..20).map(|t| TickFacts {
            riding: Some(3),
            ..at(t, 9000.0)
        });
        let mut d = Detectors::default();
        assert!(run(&mut d, riding).is_empty(), "flying fast is fine");
    }

    /// #7 (fix run 1, E-0004): getting out beside a ship is fine; the E-0001 fling (thousands of px) isn't.
    #[test]
    fn exit_jumps() {
        let ship = ShipFacts {
            id: 3,
            half: (68.0, 36.0),
            ..Default::default()
        };
        let seat = TickFacts {
            riding: Some(3),
            ships: vec![ship],
            ..still(1)
        };
        let out_at = |x: f64, y: f64| TickFacts { x, y, ..still(2) };
        let mut d = Detectors::default();
        assert!(
            run(&mut d, [seat.clone(), out_at(30.0, 50.0)]).is_empty(),
            "70 px beside"
        );
        let mut d = Detectors::default();
        assert!(matches!(
            run(&mut d, [seat, out_at(4000.0, 400.0)])[..],
            [SuspicionKind::ExitJump { ship: 3, .. }]
        ));
    }

    /// #8 (fix run 1, E-0002): aboard with the feet at u 8,152 in a 136 px boat's frame (a planet-wrapped x) fires
    /// once; a few px past the side (about to be handed back to the planet) doesn't.
    #[test]
    fn lost_aboard() {
        let at = |t, u: f64| TickFacts {
            aboard: Some(1),
            aboard_at: Some(AboardAt {
                feet: (u, -4.0),
                half: (68.0, 36.0),
            }),
            ..still(t)
        };
        let mut d = Detectors::default();
        assert!(run(&mut d, [at(1, -40.0), at(2, -75.0)]).is_empty());
        assert!(matches!(
            run(&mut d, [at(3, 8151.8), at(4, 8151.8)])[..],
            [SuspicionKind::LostAboard { ship: 1, .. }]
        ));
    }

    /// #3 (N-0031): standing on a boat's deck, then the feet sink into the hull: fires once; standing on it again
    /// re-arms it. Below the keel only counts when crossing it within the width.
    #[test]
    fn falling_through_a_deck() {
        let mut d = Detectors::default();
        let ship = |t, v: f64, on_deck, in_hull| TickFacts {
            ships: vec![ShipFacts {
                id: 9,
                feet: (0.0, v),
                half: (20.0, 10.0),
                feet_in_hull: in_hull,
                on_deck,
                tilt: 0.0,               // upright: the test as before fix run 19
                through_hull: v > -10.0, // everything below its deck is past the deck's pixels
            }],
            ..still(t)
        };
        let fall = [
            ship(1, -10.0, true, false),
            ship(2, -6.0, false, true),
            ship(3, -2.0, false, true),
        ];
        assert_eq!(
            run(&mut d, fall),
            vec![SuspicionKind::FellThroughDeck { ship: 9 }]
        );
        let keel = [
            ship(4, -10.0, true, false),
            ship(5, 9.0, false, false),
            ship(6, 12.0, false, false),
        ];
        assert_eq!(
            run(&mut d, keel),
            vec![SuspicionKind::FellThroughDeck { ship: 9 }],
            "crossed the keel line"
        );
        let mut d = Detectors::default();
        let late = [ship(1, -10.0, true, false), ship(100, -2.0, false, true)];
        assert!(run(&mut d, late).is_empty(), "too long after being on it");
        let mut d = Detectors::default();
        let never = [ship(1, 30.0, false, false), ship(2, 32.0, false, true)];
        assert!(run(&mut d, never).is_empty(), "never on it");
    }

    /// The tiny ship (56 × 40 px picture) at `tilt` radians, the feet at (u, v) in its frame, standing on it or not.
    fn tiny_ship(t: u64, (u, v): (f64, f64), on_deck: bool, tilt: f64) -> TickFacts {
        TickFacts {
            ships: vec![ShipFacts {
                id: 1,
                feet: (u, v),
                half: (28.0, 20.0),
                on_deck,
                tilt,
                ..Default::default()
            }],
            ..still(t)
        }
    }

    /// Detectors with fix run 22's rule off (`dev.keel_real_hull`): any corner of a ship's picture counts as its hull.
    /// The tests of fix run 19's rule use it, so each rule is proved by itself.
    fn any_corner() -> Detectors {
        let mut d = Detectors::default();
        d.settings.keel_real_hull = false;
        d
    }

    /// The same ship on a tick the feet came through its hull (`ShipFacts::through_hull`, fix run 22).
    fn came_through(mut f: TickFacts) -> TickFacts {
        f.ships[0].through_hull = true;
        f
    }

    /// #3 (fix run 22): float-boat's boat lies turned −146°, nearly upside down. The player walked off its side,
    /// jumped and fell past it: the feet's (u, v), probed on the report's own build at ticks 2,300 to 2,313, cross the
    /// corner of its picture, which is empty air there. No hull pixel was ever in the way: quiet. With
    /// `dev.keel_real_hull` off it fires at (48.3, −39.9), exactly the report.
    #[test]
    fn falling_past_the_empty_corner_of_a_tipped_boat_is_not_falling_through_it() {
        let feet = [
            (71.4, -4.0), // still on it
            (73.5, -7.8),
            (68.4, -9.5),
            (65.6, -13.9),
            (60.2, -22.2),
            (53.5, -32.2),
            (51.0, -36.0),
            (48.3, -39.9),
            (45.5, -44.1),
        ];
        let jump = || {
            (feet.into_iter().enumerate()).map(|(i, uv)| {
                let mut f = tiny_ship(2300 + i as u64, uv, i == 0, -2.5535);
                f.ships[0].half = (68.0, 36.0);
                f
            })
        };
        assert!(run(&mut Detectors::default(), jump()).is_empty());
        let fell = vec![SuspicionKind::FellThroughDeck { ship: 1 }];
        assert_eq!(run(&mut any_corner(), jump()), fell, "the old measure");
        // The same way down with hull in it is a real fall, though the feet are out of the hull again at the keel.
        let real = jump().map(|f| if f.tick == 2304 { came_through(f) } else { f });
        assert_eq!(run(&mut Detectors::default(), real), fell);
    }

    /// #3 (fix run 19, E-0101): ship-drops' tiny ship lies on its side (turned −90°) and the player walks right along
    /// its top (u ≈ 27.9 in its frame), then off its edge: v grows 15.7 → 17.4 → 19.0 → 20.7 (the numbers probed on the
    /// report's own build). That crosses the ship's keel line (v = 20), which on a ship lying on its side is a vertical
    /// line in the world: no fall. With the player's down measured in the world (tilt = the ship's angle) it stays
    /// quiet; measured in the ship's frame (tilt 0, `dev.keel_world_down` off) it fires, exactly Hearty's report.
    #[test]
    fn walking_off_a_ship_lying_on_its_side_is_not_falling_through_its_keel() {
        let walk = |tilt: f64| {
            [15.7, 17.4, 19.0, 20.7, 22.4]
                .into_iter()
                .enumerate()
                .map(move |(i, v)| tiny_ship(1820 + i as u64, (27.9, v), v < 20.0, tilt))
        };
        let side = -std::f64::consts::FRAC_PI_2;
        assert!(run(&mut any_corner(), walk(side)).is_empty());
        assert_eq!(
            run(&mut any_corner(), walk(0.0)),
            vec![SuspicionKind::FellThroughDeck { ship: 1 }],
            "the old measure (the ship's own down) is Hearty's false report"
        );
    }

    /// #3 (fix run 19, E-0102): ship-flood-fly's tiny ship lies nearly upside down (turned −153.4°) and the player walks
    /// right up onto its keel, which is on top in the world (the feet's (u, v) probed on the report's own build, the
    /// world height staying 443 px). Measured along the world's down the feet are ON the keel, the ship below them:
    /// quiet. Measured along the ship's down (tilt 0) they cross v = 20 and it fires, as in the report.
    #[test]
    fn standing_on_an_upturned_ships_keel_is_not_falling_through_it() {
        let feet = [
            (31.3, 17.3),
            (29.8, 18.0),
            (28.3, 18.8),
            (26.8, 19.5),
            (25.3, 20.3),
        ];
        let walk = |tilt: f64| {
            (feet.into_iter().enumerate())
                .map(move |(i, uv)| tiny_ship(1307 + i as u64, uv, true, tilt))
        };
        let upturned = (-153.4f64).to_radians();
        assert!(run(&mut any_corner(), walk(upturned)).is_empty());
        assert_eq!(
            run(&mut any_corner(), walk(0.0)),
            vec![SuspicionKind::FellThroughDeck { ship: 1 }],
            "the old measure (the ship's own down) is Hearty's false report"
        );
    }

    /// #3 (fix run 19): the real fall stays caught on a ship that isn't upright. Standing on top of the tiny ship
    /// lying on its side (u 27.9 is its top in the world), then the feet drop straight through it in one tick to 2 px
    /// under its bottom (u −30, the world's down being −u in its frame): fires. Upright (tilt 0) the old test is
    /// unchanged: a fall from the deck to below the keel fires.
    #[test]
    fn a_real_fall_through_a_tipped_ship_still_fires() {
        let side = -std::f64::consts::FRAC_PI_2;
        let fall = [
            tiny_ship(1, (27.9, 0.0), true, side),
            came_through(tiny_ship(2, (-30.0, 0.0), false, side)),
        ];
        assert_eq!(
            run(&mut Detectors::default(), fall),
            vec![SuspicionKind::FellThroughDeck { ship: 1 }]
        );
        let upright = [
            tiny_ship(1, (0.0, -20.0), true, 0.0),
            came_through(tiny_ship(2, (0.0, 22.0), false, 0.0)),
        ];
        assert_eq!(
            run(&mut Detectors::default(), upright),
            vec![SuspicionKind::FellThroughDeck { ship: 1 }]
        );
    }

    /// S1 finish (`crate-no-water-tower`, tick 2,522): a player on the quay walks onto a boat leaning 2.2° (0.0385
    /// rad). At 68.2 px from its middle they are 0.2 px outside its right side (half width 68), with the boat's deck
    /// 29 px above their feet's height in its frame: beside it, not below it, so nothing fires. Dropping out through
    /// the bottom of the same leaning boat still does.
    #[test]
    fn stepping_onto_a_leaning_boat_from_a_quay_is_not_falling_through_it() {
        let boat = |t: u64, feet: (f64, f64), on: bool| TickFacts {
            ships: vec![ShipFacts {
                half: (68.0, 36.0),
                ..tiny_ship(t, feet, on, 0.0385).ships[0]
            }],
            ..tiny_ship(t, feet, on, 0.0385)
        };
        let quay = [
            boat(1, (60.0, -36.5), true),
            boat(2, (69.9, -6.7), false),
            boat(3, (68.2, -6.6), false),
        ];
        assert!(run(&mut Detectors::default(), quay).is_empty(), "beside it");
        let fall = [
            boat(1, (60.0, -36.5), true),
            came_through(boat(2, (60.0, 30.0), false)),
            boat(3, (60.0, 38.0), false),
        ];
        assert_eq!(
            run(&mut Detectors::default(), fall),
            vec![SuspicionKind::FellThroughDeck { ship: 1 }]
        );
    }

    /// [`keel_gap`] with `tilt` 0 is the test before fix run 19 (within = |u| < half width, gap = v − half height), for
    /// feet inside, beside, above and below the picture; on a turned ship it looks along the turned down.
    #[test]
    fn keel_gap_upright_is_the_old_test_and_turns_with_the_tilt() {
        let half = (28.0, 20.0);
        for u in [-40.0, -28.0, -27.9, 0.0, 12.5, 27.9, 28.0, 40.0] {
            for v in [-30.0, -20.0, 0.0, 19.9, 20.0, 20.1, 35.0] {
                let (within, gap) = keel_gap((u, v), half, 0.0);
                assert_eq!(within, f64::abs(u) < half.0, "within at ({u}, {v})");
                assert!(
                    (gap - (v - half.1)).abs() < 1e-12,
                    "gap at ({u}, {v}): {gap}"
                );
            }
        }
        let side = -std::f64::consts::FRAC_PI_2; // the world's down is −u in the ship's frame
        assert!(!keel_gap((27.9, 20.7), half, side).0, "beside it");
        let (within, gap) = keel_gap((27.9, 0.0), half, side);
        assert!(within && (gap + 55.9).abs() < 1e-9, "on top: {gap}");
        let (within, gap) = keel_gap((-30.0, 0.0), half, side);
        assert!(within && (gap - 2.0).abs() < 1e-9, "2 px under it: {gap}");
    }

    /// #4: a jump beyond the speed fires; moving at the speed, a handover, a push-out or a load doesn't.
    #[test]
    fn position_jumps() {
        let dt = sa_server::TICK_DT;
        let mut d = Detectors::default();
        let at = |t, x: f64, vx: f64| TickFacts { x, vx, ..still(t) };
        let run_right = (0..60).map(|t| at(t, 100.0 + t as f64 * 600.0 * dt, 600.0));
        assert!(run(&mut d, run_right).is_empty(), "running at 600 px/s");
        let landing = [
            TickFacts {
                vy: 900.0,
                ..still(100)
            },
            TickFacts {
                y: 57.0,
                ..still(101)
            },
        ];
        assert!(
            run(&mut Detectors::default(), landing).is_empty(),
            "a landing stops part-way through a tick"
        );
        let mut d = Detectors::default();
        assert!(matches!(
            run(&mut d, [at(1, 100.0, 0.0), at(2, 130.0, 0.0)])[..],
            [SuspicionKind::PositionJump { .. }]
        ));
        let mut d = Detectors::default();
        let handover = [
            at(1, 100.0, 0.0),
            TickFacts {
                handovers: 1,
                ..at(2, 130.0, 0.0)
            },
        ];
        assert!(run(&mut d, handover).is_empty());
        // Fix run 1 (E-0003): walking off a deck keeps the spot, so a 56 px jump on that tick fires.
        let mut d = Detectors::default();
        let walked_off = [
            TickFacts {
                aboard: Some(1),
                ..at(1, 100.0, 0.0)
            },
            TickFacts {
                handovers: 1,
                aboard_handovers: 1,
                y: -6.0,
                ..at(2, 100.0, 0.0)
            },
        ];
        assert!(matches!(
            run(&mut d, walked_off)[..],
            [SuspicionKind::PositionJump { .. }]
        ));
        let mut d = Detectors::default();
        let load = [
            at(1, 100.0, 0.0),
            TickFacts {
                generation: 1,
                ..at(2, 900.0, 0.0)
            },
        ];
        assert!(run(&mut d, load).is_empty(), "a load starts afresh");
        let mut d = Detectors::default();
        let seam = [at(1, 65535.0, 0.0), at(2, 0.5, 60.0)];
        assert!(run(&mut d, seam).is_empty(), "across the wrap seam");
    }

    /// #5: a handover jump over 2 px, and a position that isn't a number (once).
    #[test]
    fn handover_jumps_and_not_a_number() {
        let mut d = Detectors::default();
        let h = |t, px| TickFacts {
            handover_jump_max_px: px,
            ..still(t)
        };
        assert!(run(&mut d, [h(1, 0.5), h(2, 1.9)]).is_empty());
        // Fix run 1 (E-0005): exactly the designed 2 px boarding lift, plus float noise, isn't a jump.
        assert!(run(&mut d, [h(3, 2.000_000_001)]).is_empty());
        assert!(matches!(
            run(&mut d, [h(3, 3.5), h(4, 3.5)])[..],
            [SuspicionKind::HandoverJump { .. }]
        ));
        let nan = |t| TickFacts {
            x: f64::NAN,
            ..still(t)
        };
        assert_eq!(
            run(&mut d, [nan(5), nan(6)]),
            vec![SuspicionKind::NotANumber]
        );
    }
}
