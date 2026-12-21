//! # The flight log: a rolling record of what the player was doing (report key, plan G-0026 step 3)
//!
//! **What it's for.** Hearty asked for reports agents can dig into deeply: "location, what the player is doing,
//! velocity, other things" (I-0052). The recorder (`recorder.rs`) can play a session again; this log says, in plain
//! numbers, what happened in it, so an agent can read the moment around a bug without replaying anything. It keeps:
//!
//! | Ring | How often | Holds (per entry) | Length |
//! |---|---|---|---|
//! | ticks | every tick | position, speed, on the ground, facing, riding, aboard (ship, u, v), outside push, wet rows, swimming, the pixel under the feet, inside solid / inside a piece (fix run 3: and how deep the piece reaches) | `dev.flight_log_seconds` (60 s) |
//! | world | 10× a second | pieces within 256 px (at most 16, nearest first: id, pose, speed, spin, asleep, kind), the flown ship's submerged %, flying particles, awake chunks | the same seconds |
//! | events | when they happen | get in / out of a ship (and, fix run 1, where getting out put you: aboard at (u, v) or on the planet), exits refused, walking-aboard handovers and their jump, crates put back, players pushed out of pieces, crushing, pieces broken off / settled / lost, chips and splashes, landings (with the speed), into / out of water, a new world, slow ticks, every suspicious event | `dev.flight_log_events` (2,000) |
//!
//! Events are found by watching the server's own running counters (`ShipStats`, `AboardStats`, `CrumbleStats`), so
//! they cost nothing to detect. [`facts`] also builds the detectors' view of the tick (`detectors.rs`), so the log and
//! the detectors read the same numbers. Written as RON (`flight.log.ron`), readable by people and agents.
//!
//! Not in run 1: F5 changes, presets, materials reloads, saves and loads as log events. Run 2 adds them: the session
//! notes them (`session/log_notes.rs`) and whoever keeps the log takes them each tick (the game's `report.rs`, the
//! harness). Still missing: the water-pushed count, and whether a piece is frozen.

use crate::detectors::{AboardAt, ShipFacts, TickFacts};
use crate::session::Session;
use sa_server::{PLAYER_H, PLAYER_W, to_local};
use sa_world::shortest_dx;
use serde::Serialize;
use std::collections::VecDeque;

/// How far (px) from the player a piece is logged, and how many at most.
const NEAR_PX: f64 = 256.0;
const NEAR_MAX: usize = 16;
/// The world ring is written every this many ticks (10× a second).
const WORLD_EVERY: u64 = 6;
/// A tick slower than this (µs) is logged as an event (one 60 Hz frame).
const SLOW_TICK_US: u64 = 16_667;
/// Fix run 5: how deep the report's one-row-a-line layout stays 'pretty' (1 = the log's three lists, 2 = each row of
/// them; everything inside a row goes on that row's line).
const ROW_DEPTH: usize = 2;

/// How long the log is (the Developer settings, plan G-0026).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlightLogSettings {
    /// `dev.flight_log_seconds`: how many seconds of per-tick history it keeps (default 60).
    pub seconds: u32,
    /// `dev.flight_log_events`: how many events it keeps, oldest dropped first (default 2,000).
    pub events: usize,
}

impl Default for FlightLogSettings {
    fn default() -> Self {
        FlightLogSettings {
            seconds: 60,
            events: 2000,
        }
    }
}

/// One tick of the player (see the file header).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TickRow {
    pub tick: u64,
    /// Fix run 1: which world this row is from (the session's generation; it goes up at every load). The ring keeps
    /// rows from before a load (a scenario picked in the F1 menu starts again at tick 0), so without it E-0005's log
    /// had two rows for each of ticks 0–362, one from `visual-bench` and one from `float-boat`.
    pub generation: u32,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub on_ground: bool,
    pub facing: i8,
    pub riding: Option<u32>,
    pub aboard: Option<(u32, f32, f32)>,
    pub extra_accel: (f64, f64),
    pub wet_rows: u8,
    pub swimming: bool,
    /// The cell byte right under the middle of the feet (material and flags, `sa_world`: loose = falling crumbs).
    pub under_feet: u8,
    pub inside_solid: bool,
    pub inside_piece: bool,
    /// Fix run 3 (E-0010): how deep (px) a piece reaches into the box (`detectors::TickFacts::piece_depth_px`): 1 is
    /// resting contact, more is a piece really inside.
    pub piece_depth_px: u8,
    /// Fix run 2 (E-0007): falling water touching the box: rows beside it with falling water (left and right) plus
    /// columns with drops falling onto the head (0 = none). It carries the player down (`water.fall_push`).
    pub falling_water: u8,
    /// Fix run 2 (I-0135): water pixels the body pushed aside or splashed out this tick.
    pub water_pushed: u16,
    /// Fix run 3 (E-0013): how heavy (kg) the player is on the deck of the ship they stand on (0 = not standing
    /// aboard). In space it is `floating.aboard.player_weight_space` of their weight: what can still turn the ship.
    pub weight_on_ship_kg: f32,
    /// Run 4 (D4): water flooding moved this tick over every ship: into rooms from the world, out of rooms into the
    /// world, and between rooms (pixels; all 0 on a guest's window), and the water balance (`water_balance`: 0 =
    /// nothing made or lost).
    pub flood_px: (u32, u32, u32),
    pub water_balance: i64,
}

/// Run 4 (D4): one room of a ship near the player, 10× a second: its water and size (px), what came in and went out
/// on that tick (px, the world and other rooms), its openings (pixels beside the outside, a doorway or another room)
/// and whether one leads outside.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RoomRow {
    pub ship: u32,
    pub room: u16,
    pub water: u32,
    pub size: u32,
    pub in_px: u32,
    pub out_px: u32,
    pub openings: u32,
    pub breached: bool,
}

/// One piece near the player.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PieceRow {
    pub id: u32,
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    pub vx: f64,
    pub vy: f64,
    pub spin: f64,
    pub asleep: bool,
    /// "ship", "crate", "loose" (a scenario's floating piece) or "debris".
    pub kind: &'static str,
}

/// The world round the player, 10× a second.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WorldRow {
    pub tick: u64,
    pub pieces: Vec<PieceRow>,
    /// The flown ship's share under water (percent), if it touches water.
    pub flown_submerged_pct: Option<f64>,
    pub flying_particles: usize,
    pub awake_chunks: usize,
    /// Run 4 (D4): every room of the ships among `pieces` (empty when none has rooms).
    pub rooms: Vec<RoomRow>,
}

/// Something that happened, in a sentence.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LogEvent {
    pub tick: u64,
    pub what: String,
}

/// The server's running counters, last tick (events are their changes).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Counters {
    generation: u32,
    on_ground: bool,
    vy: f64,
    swimming: bool,
    ship: [u64; 4],
    aboard: [u64; 3],
    handover_jump: f64,
    crumble: [u64; 7],
    /// Fix run 2 (E-0007): falling water is touching the player (it carries them down).
    under_falling: bool,
}

/// The rolling gameplay log (see the file header).
#[derive(Clone, Debug, Default)]
pub struct FlightLog {
    pub settings: FlightLogSettings,
    ticks: VecDeque<TickRow>,
    world: VecDeque<WorldRow>,
    events: VecDeque<LogEvent>,
    last: Option<Counters>,
    /// Run 4 (D4): each ship room's openings and breach last tick, (ship, room) → (openings, breached), so a hole
    /// appearing (or mending) is an event.
    openings: std::collections::BTreeMap<(u32, u16), (u32, bool)>,
}

/// What [`FlightLog::to_ron`] writes.
#[derive(Serialize)]
struct Written<'a> {
    ticks: &'a VecDeque<TickRow>,
    world: &'a VecDeque<WorldRow>,
    events: &'a VecDeque<LogEvent>,
}

impl FlightLog {
    /// An empty log of this length.
    pub fn new(settings: FlightLogSettings) -> FlightLog {
        FlightLog {
            settings,
            ..Default::default()
        }
    }

    /// Log the tick that just ran. `facts` is this tick's [`facts`]; `tick_us` how long it took, if measured.
    pub fn observe(&mut self, s: &Session, facts: &TickFacts, tick_us: Option<u64>) {
        let row = tick_row(s, facts);
        let now = counters(s, &row);
        self.counter_events(facts.tick, &now);
        // Fix run 1 (E-0001): where a player who got out of a ship landed, so a report shows a bad exit at once.
        if self.last.is_some_and(|was| now.ship[1] > was.ship[1]) {
            let place = match row.aboard {
                Some((id, u, v)) => {
                    format!("aboard ship {id} at (u {u:.1}, v {v:.1}) in its frame")
                }
                None => format!("on the planet at ({:.1}, {:.1})", row.x, row.y),
            };
            self.note(facts.tick, format!("got out: now {place}"));
        }
        if let Some(us) = tick_us.filter(|&us| us > SLOW_TICK_US) {
            self.note(
                facts.tick,
                format!("slow tick: {:.1} ms", us as f64 / 1000.0),
            );
        }
        self.last = Some(now);
        self.room_events(s, facts.tick);
        let keep = (self.settings.seconds as usize * 60).max(1);
        push_capped(&mut self.ticks, row, keep);
        if facts.tick.is_multiple_of(WORLD_EVERY) {
            push_capped(
                &mut self.world,
                world_row(s, facts),
                keep / WORLD_EVERY as usize + 1,
            );
        }
    }

    /// Run 4 (D4): an event when a ship room's openings change (a hole cut, a doorway) — with its water then.
    fn room_events(&mut self, s: &Session, tick: u64) {
        let ids: Vec<u32> = s.server_ships().iter().map(|sh| sh.id).collect();
        for id in ids {
            for r in s.room_flows(id) {
                let now = (r.openings, r.breached);
                let was = self.openings.insert((id, r.room), now);
                if was.is_some_and(|w| w != now) {
                    let open = if r.breached {
                        "open to the outside"
                    } else {
                        "sealed from the outside"
                    };
                    let what = format!(
                        "ship {id} room {}: {} opening px, {open} (water {} of {} px)",
                        r.room, r.openings, r.count, r.size
                    );
                    self.note(tick, what);
                }
            }
        }
    }

    /// Add an event (the detectors' suspicious events, and anything the caller knows about).
    pub fn note(&mut self, tick: u64, what: String) {
        push_capped(
            &mut self.events,
            LogEvent { tick, what },
            self.settings.events.max(1),
        );
    }

    /// The per-tick rows kept, oldest first.
    pub fn ticks(&self) -> &VecDeque<TickRow> {
        &self.ticks
    }

    /// The events kept, oldest first.
    pub fn events(&self) -> &VecDeque<LogEvent> {
        &self.events
    }

    /// The whole log as RON text (`flight.log.ron`), every field on its own line (the old, long layout).
    pub fn to_ron(&self) -> String {
        self.to_ron_layout(true)
    }

    /// The whole log as RON text. `pretty` = every field on its own line (as before fix run 5); otherwise one row a
    /// line (fix run 5's default for reports: about half the size, and still one tick a line to read or grep).
    /// WHY a depth limit: RON writes everything deeper than it on one line, and depth 2 is 'a row of a list'.
    pub fn to_ron_layout(&self, pretty: bool) -> String {
        let w = Written {
            ticks: &self.ticks,
            world: &self.world,
            events: &self.events,
        };
        let config = match pretty {
            true => ron::ser::PrettyConfig::default(),
            false => ron::ser::PrettyConfig::default().depth_limit(ROW_DEPTH),
        };
        ron::ser::to_string_pretty(&w, config).unwrap_or_default()
    }

    /// Events from the counters' changes since the tick before.
    fn counter_events(&mut self, tick: u64, now: &Counters) {
        let Some(was) = self.last else {
            return;
        };
        for text in counter_changes(&was, now) {
            self.note(tick, text);
        }
    }
}

/// Push onto a ring, dropping the oldest past `keep`.
fn push_capped<T>(ring: &mut VecDeque<T>, item: T, keep: usize) {
    if ring.len() >= keep {
        ring.pop_front();
    }
    ring.push_back(item);
}

/// The sentences for what changed between two ticks' counters.
fn counter_changes(was: &Counters, now: &Counters) -> Vec<String> {
    const SHIP: [&str; 4] = [
        "got into a ship",
        "got out of a ship",
        "E refused: no room beside the ship",
        "a crate was put back in its hold",
    ];
    const ABOARD: [&str; 3] = [
        "walked aboard a ship",
        "walked off a ship",
        "had to stay aboard (no free spot)",
    ];
    const CRUMBLE: [&str; 7] = [
        "pushed out of a piece",
        "crushed (px)",
        "pieces lost",
        "pieces broke off",
        "pieces settled",
        "px chipped off",
        "px splashed",
    ];
    let mut out = Vec::new();
    if now.generation != was.generation {
        out.push("a new world was loaded".to_string());
    }
    let counted = |names: &[&str], a: &[u64], b: &[u64], out: &mut Vec<String>| {
        for ((name, &x), &y) in names.iter().zip(a).zip(b) {
            if y > x {
                out.push(format!("{name} ({})", y - x));
            }
        }
    };
    counted(&SHIP, &was.ship, &now.ship, &mut out);
    counted(&ABOARD, &was.aboard, &now.aboard, &mut out);
    counted(&CRUMBLE, &was.crumble, &now.crumble, &mut out);
    if now.handover_jump > was.handover_jump {
        out.push(format!(
            "the biggest handover jump is now {:.2} px",
            now.handover_jump
        ));
    }
    if now.on_ground && !was.on_ground {
        out.push(format!("landed at {:.0} px/s", was.vy));
    }
    if now.swimming != was.swimming {
        out.push(
            if now.swimming {
                "into the water (swimming)"
            } else {
                "out of the water"
            }
            .to_string(),
        );
    }
    if now.under_falling != was.under_falling {
        out.push(
            if now.under_falling {
                "under falling water (it carries you down)"
            } else {
                "out from under falling water"
            }
            .to_string(),
        );
    }
    out
}

/// The counters a tick's events come from.
fn counters(s: &Session, row: &TickRow) -> Counters {
    let (sh, ab, cr) = (s.ship_stats(), s.aboard_stats(), s.crumble_stats());
    Counters {
        generation: s.generation,
        on_ground: row.on_ground,
        vy: row.vy,
        swimming: row.swimming,
        ship: [sh.boarded, sh.left, sh.exits_refused, sh.crates_put_back],
        aboard: [ab.boarded, ab.left, ab.refused],
        handover_jump: ab.handover_jump_max_px,
        crumble: [
            cr.players_moved,
            cr.crushed_px,
            cr.lost_pieces,
            cr.broken_off,
            cr.settled,
            cr.chipped_px,
            cr.splashed_px,
        ],
        under_falling: row.falling_water > 0,
    }
}

/// This tick's player row.
fn tick_row(s: &Session, f: &TickFacts) -> TickRow {
    let me = s.me();
    let view = s.player_view().unwrap_or_default();
    let feet = (
        (me.x + PLAYER_W as f64 / 2.0).floor() as i64,
        (me.y + PLAYER_H as f64).floor() as i64,
    );
    TickRow {
        tick: f.tick,
        generation: f.generation,
        x: me.x,
        y: me.y,
        vx: me.vx,
        vy: me.vy,
        on_ground: me.on_ground,
        facing: me.facing,
        riding: me.riding,
        aboard: me.aboard,
        extra_accel: view.extra_accel,
        wet_rows: view.wet_rows,
        swimming: view.swimming,
        under_feet: s.world.get_cell(feet.0, feet.1),
        inside_solid: f.inside_solid,
        inside_piece: f.inside_piece,
        piece_depth_px: f.piece_depth_px,
        falling_water: view.falling_water,
        water_pushed: view.water_pushed,
        weight_on_ship_kg: view.weight_on_ship_kg,
        flood_px: {
            let st = s.flood_stats();
            (st.in_px, st.out_px, st.between_px)
        },
        water_balance: f.water_balance,
    }
}

/// The world row: the pieces nearest the player, the flown ship's float, particles and awake chunks.
fn world_row(s: &Session, f: &TickFacts) -> WorldRow {
    let centre = (f.x + PLAYER_W as f64 / 2.0, f.y + PLAYER_H as f64 / 2.0);
    let ships: Vec<u32> = s.server_ships().iter().map(|sh| sh.id).collect();
    let (crates, loose) = (s.server_crates(), s.loose_pieces());
    let mut near: Vec<(f64, PieceRow)> = (s.server_pieces().values())
        .filter_map(|p| {
            let d = shortest_dx(centre.0, p.pose.x, f.width).hypot(p.pose.y - centre.1);
            (d <= NEAR_PX).then(|| {
                let (vx, vy, spin) = p.velocity();
                let kind = if ships.contains(&p.id) {
                    "ship"
                } else if crates.contains(&p.id) {
                    "crate"
                } else if loose.contains(&p.id) {
                    "loose"
                } else {
                    "debris"
                };
                let row = PieceRow {
                    id: p.id,
                    x: p.pose.x,
                    y: p.pose.y,
                    angle: p.pose.angle,
                    vx,
                    vy,
                    spin,
                    asleep: p.asleep,
                    kind,
                };
                (d, row)
            })
        })
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let pieces: Vec<PieceRow> = near.into_iter().take(NEAR_MAX).map(|(_, r)| r).collect();
    let rooms = (pieces.iter())
        .filter(|p| p.kind == "ship")
        .flat_map(|p| room_rows(s, p.id))
        .collect();
    WorldRow {
        tick: f.tick,
        pieces,
        flown_submerged_pct: s
            .flown_ship()
            .and_then(|id| s.float_info(id))
            .map(|i| i.submerged_pct()),
        flying_particles: s.server_particles(),
        awake_chunks: s.sim_stats().active_chunks,
        rooms,
    }
}

/// Run 4 (D4): ship `id`'s rooms this tick, as the flight log keeps them ([`RoomRow`]).
fn room_rows(s: &Session, id: u32) -> Vec<RoomRow> {
    (s.room_flows(id).into_iter())
        .map(|r| RoomRow {
            ship: id,
            room: r.room,
            water: r.count,
            size: r.size,
            in_px: r.in_px,
            out_px: r.out_px,
            openings: r.openings,
            breached: r.breached,
        })
        .collect()
}

/// The detectors' view of the tick that just ran (`detectors.rs`): our player, what their box overlaps, the
/// running counters, and every ship within reach in its own frame. With the default `dev.deck_sink_px`.
pub fn facts(s: &Session) -> TickFacts {
    facts_with(
        s,
        crate::detectors::DetectorSettings::default().deck_sink_px,
    )
}

/// [`facts`] with the feet counting as inside a hull `sink_px` deep (fix run 3, I-0144: `dev.deck_sink_px`).
pub fn facts_with(s: &Session, sink_px: f64) -> TickFacts {
    let me = s.me();
    let width = s.world.size().width_px() as f64;
    let (x0, y0) = (me.x.floor() as i64, me.y.floor() as i64);
    let walking = me.riding.is_none();
    let (cr, sh, ab) = (s.crumble_stats(), s.ship_stats(), s.aboard_stats());
    let depth = if walking {
        piece_depth(s, (x0, y0), me.aboard.map(|a| a.0))
    } else {
        0
    };
    TickFacts {
        tick: s.tick_count(),
        generation: s.generation,
        x: me.x,
        y: me.y,
        vx: me.vx,
        vy: me.vy,
        on_ground: me.on_ground,
        riding: me.riding,
        aboard: me.aboard.map(|a| a.0),
        aboard_at: me.aboard.and_then(|(id, u, v)| {
            let p = s.server_pieces().get(&id)?;
            Some(AboardAt {
                feet: (u as f64, v as f64),
                half: (p.bitmap.w as f64 / 2.0, p.bitmap.h as f64 / 2.0),
            })
        }),
        inside_solid: walking && s.world.any_solid(x0, y0, x0 + PLAYER_W, y0 + PLAYER_H),
        // WHY not the ship you walk aboard: aboard, the box lives in the ship's own frame and its world spot is only a
        // projection, which overlaps the hull's rounded world pixels by a pixel as the ship turns (measured in
        // `walk-on-moving-ship`: 7–10 false alarms). The deck detector checks that ship in its own frame instead.
        inside_piece: depth > 0,
        piece_depth_px: depth,
        players_moved: cr.players_moved,
        crushed_px: cr.crushed_px,
        // Fix run 1: the test bench's `PutOnDeck` is a teleport on purpose, excused like a handover.
        handovers: ab.boarded + ab.left + sh.boarded + sh.left + ab.put_on_deck,
        aboard_handovers: ab.boarded + ab.left,
        handover_jump_max_px: ab.handover_jump_max_px,
        width,
        ships: ship_facts(s, (me.x, me.y), me.on_ground, width, sink_px),
        // Run 4 (detector #10): water aboard.
        water_balance: s.water_balance(),
        room_water_px: s.room_water_total(),
        flood_px: {
            let st = s.flood_stats();
            (st.in_px, st.out_px)
        },
    }
}

/// How deep (px) any piece's pixels, other than piece `skip`'s, reach into the box with its top-left at (x0, y0):
/// 0 = they don't touch it, 1 = only its outer ring of pixels, 2 = two pixels in, and so on (capped at 255). (A quick
/// test on each piece's bounds first, so many far pieces cost little.)
///
/// Fix run 3 (E-0010): WHY a depth and not just yes or no. A piece resting against an aboard player's box (a loose
/// stone sliding about on a rocking deck) overlaps it by a pixel: the box Rapier sees turns with the ship while this
/// box is upright, and the piece's world pixels are rounded. That is ordinary contact, not being inside; the detector
/// compares this depth with `dev.push_out_px` aboard (`detectors.rs`).
fn piece_depth(s: &Session, (x0, y0): (i64, i64), skip: Option<u32>) -> u8 {
    let width = s.world.size().width_px();
    let mut deepest = 0i64;
    for p in s.server_pieces().values().filter(|p| Some(p.id) != skip) {
        let (bx0, by0, bx1, by1) = p.bounds();
        let near_x = (x0 - bx0).rem_euclid(width) < bx1 - bx0 + PLAYER_W
            || (bx0 - x0).rem_euclid(width) < PLAYER_W;
        if !near_x || by1 <= y0 || by0 >= y0 + PLAYER_H {
            continue;
        }
        for &(x, y) in &p.footprint {
            let dx = (x - x0).rem_euclid(width);
            let dy = y - y0;
            if dx < PLAYER_W && (0..PLAYER_H).contains(&dy) {
                deepest = deepest.max(depth_in_box(dx, dy));
            }
        }
    }
    deepest.min(255) as u8
}

/// How many pixels in from the box's nearest edge the box pixel (dx, dy) is: 1 on the outer ring.
fn depth_in_box(dx: i64, dy: i64) -> i64 {
    1 + dx.min(PLAYER_W - 1 - dx).min(dy).min(PLAYER_H - 1 - dy)
}

/// Every ship within [`NEAR_PX`] of the player, with the player's feet in its own frame (see [`ShipFacts`]).
fn ship_facts(
    s: &Session,
    (x, y): (f64, f64),
    on_ground: bool,
    width: f64,
    sink: f64,
) -> Vec<ShipFacts> {
    let feet = (x + PLAYER_W as f64 / 2.0, y + PLAYER_H as f64);
    let pieces = s.server_pieces();
    (s.server_ships().iter())
        .filter_map(|sh| {
            let p = pieces.get(&sh.id)?;
            let pose = sa_server::PieceAt {
                x: p.pose.x,
                y: p.pose.y,
                angle: p.pose.angle,
            };
            let (u, v) = to_local(pose, feet, width);
            let half = (p.bitmap.w as f64 / 2.0, p.bitmap.h as f64 / 2.0);
            if u.hypot(v) > NEAR_PX + half.0.max(half.1) {
                return None;
            }
            let solid = |u: f64, v: f64| {
                let (cx, cy) = ((u + half.0).floor() as i64, (v + half.1).floor() as i64);
                (0..p.bitmap.w).contains(&cx)
                    && (0..p.bitmap.h).contains(&cy)
                    && p.bitmap.cells[(cy * p.bitmap.w + cx) as usize] != 0
            };
            Some(ShipFacts {
                id: sh.id,
                feet: (u, v),
                half,
                feet_in_hull: solid(u, v - sink),
                on_deck: on_ground && solid(u, v + 0.5),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sa_net::{DebugCmd, PlayerInput};
    use std::path::PathBuf;

    /// Walk to the ship pad's ship, get in, thrust: the log keeps only its seconds, names the boarding and the
    /// landing as events, sees the ship and its crate nearby, and the detectors see the ship in its own frame.
    #[test]
    fn the_log_follows_a_flight_and_keeps_its_length() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let (mut s, _) = Session::start(dir, "ship-pad");
        s.debug(DebugCmd::BreakOffAtLoad(false));
        let mut log = FlightLog::new(FlightLogSettings {
            seconds: 2,
            events: 50,
        });
        let mut saw_ship_near = false;
        for t in 0..400u64 {
            let input = PlayerInput {
                move_x: (30..90).contains(&t) as i8,
                interact: t == 92,
                thrust: (100..160).contains(&t),
                ..Default::default()
            };
            s.step(input);
            let f = facts(&s);
            saw_ship_near |= f.ships.iter().any(|sh| sh.half.0 > 0.0);
            log.observe(&s, &f, None);
        }
        assert_eq!(log.ticks().len(), 120, "2 seconds of ticks");
        let events: Vec<&str> = log.events().iter().map(|e| e.what.as_str()).collect();
        assert!(
            events.iter().any(|e| e.starts_with("got into a ship")),
            "{events:?}"
        );
        assert!(
            events.iter().any(|e| e.starts_with("landed at")),
            "{events:?}"
        );
        assert!(saw_ship_near);
        let text = log.to_ron();
        assert!(
            text.contains("kind: \"ship\"") && text.contains("kind: \"crate\""),
            "pieces near: {}",
            &text[..200.min(text.len())]
        );
    }
}
