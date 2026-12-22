//! # Detectors: the game noticing by itself that something looks wrong (report key, plan G-0026 step 3)
//!
//! **What it's for.** Hearty met physics bugs in real play (N-0031: on a boat afloat, getting off the seat or standing
//! on the deck can drop the player through the floor) and can't always press a key at the right moment. These
//! detectors watch the player every tick and name a **suspicious event** when one of five things happens:
//!
//! | # | Detector | Fires when | Setting |
//! |---|---|---|---|
//! | 1 | inside solid | the box overlaps solid world pixels for `suspicious_ticks` ticks in a row, on the planet | `dev.suspicious_ticks` (3) |
//! | 2 | inside a piece | the box overlaps a piece (or was pushed out of one by more than `push_out_px`, 2) for `suspicious_ticks` ticks in a row, or the server crushed the player; aboard a ship (fix run 3) only a piece more than `push_out_px` deep in the box counts | `dev.suspicious_ticks`, `dev.push_out_px` |
//! | 3 | fell through a deck | within `deck_memory_ticks` (60) of being aboard, riding or standing on ship N, the feet are `deck_sink_px` (2) deep inside N's hull (fix run 7: measured along the world's up for a player who isn't aboard), or cross below its keel while within its width (in N's own frame) | `dev.deck_memory_ticks`, `dev.deck_sink_px` (fix run 3) |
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
            follow_gravity: true,  // gravity everywhere S2
            float_depth_pts: 25.0, // gravity everywhere S1 (#15)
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
    /// (px; `FloatingStats::water_above_sea_px`, the server's own number; 0 for a guest).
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
}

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
        self.float_depth(f, &mut out); // gravity everywhere S1 (#15): any still floating body
        if f.riding.is_none() {
            self.inside(f, &mut out);
            self.decks(f, &mut out);
            self.position_jump(f, &mut out);
            self.too_fast(f, &mut out);
            self.exit_jump(f, &mut out);
            self.lost_aboard(f, &mut out);
        } else {
            (self.solid_run, self.piece_run) = (0, 0);
            self.fast_fired = false;
        }
        for s in &f.ships {
            if f.aboard == Some(s.id) || f.riding == Some(s.id) || s.on_deck {
                self.on_ship.insert(s.id, f.tick);
                self.deck_fired.insert(s.id, false);
            }
        }
        self.last = Some(f.clone());
        self.events.extend(out.iter().cloned());
        out
    }

    /// Forget the history (a new world was loaded); events so far are kept.
    pub fn forget(&mut self) {
        self.last = None;
        (self.solid_run, self.piece_run) = (0, 0);
        self.on_ship.clear();
        self.deck_fired.clear();
        self.fast_fired = false;
        self.lost_fired = false;
        (self.tower_run, self.tower_fired) = (0, false);
        self.spin_fired = false;
        self.depth_fired = false;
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
    /// (measured in Hearty's float-boat report: depth 1 on every flagged tick). A real sink goes deeper.
    fn in_a_piece(&self, f: &TickFacts) -> bool {
        match f.aboard {
            Some(_) => f64::from(f.piece_depth_px) > self.settings.push_out_px,
            None => f.inside_piece,
        }
    }

    /// #3: fell through the deck of a ship the player was on within the last `deck_memory_ticks`.
    fn decks(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        for s in &f.ships {
            let recent = self
                .on_ship
                .get(&s.id)
                .is_some_and(|&t| f.tick.saturating_sub(t) <= self.settings.deck_memory_ticks);
            if !recent
                || self.deck_fired.get(&s.id) == Some(&true)
                || f.aboard == Some(s.id) && !s.feet_in_hull
            {
                continue;
            }
            let within = s.feet.0.abs() < s.half.0;
            let was_above = (self.last.as_ref())
                .and_then(|l| l.ships.iter().find(|o| o.id == s.id))
                .is_some_and(|o| o.feet.1 <= o.half.1);
            let below_keel = within && was_above && s.feet.1 > s.half.1;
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
