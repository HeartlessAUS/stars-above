//! # sa_sim: how loose material MOVES (and, from M4, when structures BREAK)
//!
//! Part of the engine-free core of Stars Above (see `docs/architecture.md`; the design is the M3 plan, G-0012).
//! The server owns a [`Sim`] and calls it every tick. What it does:
//! - **Falling sand and water** (motion.rs): powders (sand, gravel, crumbs) fall, else slide diagonally down,
//!   else rest; a heavier powder sinks through a lighter liquid by swapping places. Every rule for liquids (water)
//!   is in `motion/liquid.rs`: fall, slide, flow sideways (as fast as the planet's gravity allows) and level out.
//! - **Gravity** (M3b, G-0013): how far a drop falls per tick follows the planet's gravity. At 1 g it falls
//!   `fall_px` or one less (an average of `fall_px` − ½); other planets multiply that average by their g, and
//!   the leftover fraction is rolled at random each tick. Moon sand drifts down; heavy-planet sand slams. Below
//!   [`MIN_GRAVITY_G`] (0.05 g) counts as 0.05 g, so nothing waits for ever.
//! - **Only active chunks are simulated.** A chunk wakes when something in or right next to it changes, and goes
//!   back to sleep after a tick in which nothing moved in it. A still world costs (almost) nothing.
//! - **Players are obstacles for powder:** falling sand rests on your head instead of burying you (Q-0014 A1).
//!   For water too, while `water_displace` is on (water-lite, G-0014): the server pushes water out of the space a
//!   player moves into, so pools rise round you. What rests against a player is remembered per player and woken
//!   only round them when they move ([`Sim::player_moved`], review V-0007).
//! - **Crumbs** (crumbs.rs, idea I-0059): after mining, tiny islands of ≤ `crumb_max_px` solid pixels that touch
//!   nothing else are marked LOOSE, so they fall like sand. Every `crumb_check_ticks`, crumbs that have landed
//!   either **pack** into a solid block (≥ `pack_px` of 64 in one block cell) or **fade** away at random so they last
//!   `crumb_fade_s` on average.
//! - **Support** (support.rs, M4 slice 1, G-0015): which blocks something holds up (Hearty's rule B1: 32 of 64 pixels
//!   to hold, 2 pixels touching to pass support on). The server keeps a [`Support`] up to date every tick with a cheap
//!   search near each change that always gives exactly the full sweep's answer; the client runs the full sweep for
//!   the F6 support view. What it finds breaks off as pieces in the server (M4 slice 2).
//! - **Piece footprints** (mask.rs, M4 slice 2): the pixels falling pieces cover this tick, in a [`PixelMask`] the
//!   server hands over ([`Sim::set_pieces`]). Sand and water treat them as solid, always (unlike players' boxes, which
//!   only hold water back while push-water is on).
//! - **Saves** (snapshot.rs, M6): [`Sim::state`] / [`Sim::set_state`] hand over what the simulation remembers between
//!   ticks (awake chunks, crumbs, what rests against each player), so a loaded world carries on exactly.
//!
//! **Order matters:** chunks are done bottom row first, and inside a chunk the bottom pixel row first, so a falling
//! column moves together in one tick. Each pixel row alternates left-to-right and right-to-left (by tick), so piles
//! aren't lopsided. A pixel that already moved this tick is skipped (a small bitmap per chunk), so nothing moves
//! twice. Randomness (which way to slide, which crumb fades) comes from a hash of the tick and position, so a run
//! is exactly repeatable (the test harness depends on that).
//!
//! Rule for this crate: no game-engine code. Drawing, sound and input live in `apps/`.

mod crumbs;
mod mask;
mod motion;
mod rumble; // I-0162: crumbs shuffle sideways while someone mines near them
pub use rumble::{RumbleResult, RumbleRule};
// Spike 1 M2 (G-0023; outside review E-01): the generic "which cells are connected" engine. Water bodies use it now;
// M3's ship rooms will.
pub mod regions;
// Spike 1 bridge run 3 (L1, G-0025): sky chunks wake, step and sleep like planet chunks, at their row's gravity.
mod sky;
// Spike 1 M3 (D1): a ship's rooms, the region engine's second Rule, on the ship's own grid.
pub mod rooms;
mod snapshot;
pub mod support;
// Spike 1 M1 (outside review P-01): the zone reaches the whole column; its tests.
#[cfg(test)]
mod zone_tests;
// Spike 1 M2 (G-0023): bodies that level, and falling water that speeds up (behind the `water.model` switch).
pub mod water;
// Room cargo (plan G-0056, slice 1): loose grains carried inside a body's rooms, with the ground's sand rules.
pub mod cargo;
// Spike 1 M4 (slice 1): the wind and the weather, one formula everything asks. Nothing is pushed by it yet.
pub mod wind;

pub use mask::PixelMask;
pub use sky::{SkySimState, sky_row_middle_y};
pub use snapshot::SimState;
pub use support::BAND_HEADROOM_ROWS; // fix run 10c (E-0062): the sky band's default headroom
pub use support::{Kind as SupportKind, Support, SupportStats, SupportTuning};
pub use water::WaterRules;

use sa_world::{CHUNK_PX, World, WorldSize, is_loose};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The lowest gravity (in g) the simulation works with: anything lower (even 0) is treated as this. WHY: at 0 g a
/// drop would never fall and water would never flow sideways, yet both keep their chunk awake while they wait, so
/// the simulation would never sleep (review V-0007, finding 6). 0.05 g is also where the F5 gravity slider stops.
pub const MIN_GRAVITY_G: f64 = 0.05;

/// The sand, water and crumb numbers. The server keeps these in its tuning (so the F5 panel can change them live).
/// Saved with the world (M6) as text, so `#[serde(default)]`: a save from before a field existed gets its default.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SimTuning {
    /// How many pixels a powder or liquid can fall in one tick at 1 g (4 at 60 ticks/s = 240 px/s). Each drop
    /// falls this or one less at random, so the average is `fall_px` − ½; `gravity_g` scales that average.
    pub fall_px: i64,
    /// The planet's gravity in g (1.0 = Earth). Not its own F5 control: the server copies the planet's gravity
    /// (F5 "gravity") in here every tick, so sand and the player always feel the same gravity. Anything below
    /// [`MIN_GRAVITY_G`] counts as that.
    pub gravity_g: f64,
    /// How far (pixels) water can flow sideways in one tick. Bigger = spreads and levels out faster.
    pub water_spread: i64,
    /// How far (pixels) a water pixel on the surface looks along the row for a lower spot to flow to. Bigger =
    /// flatter pools (it only matters while water is moving; still water costs nothing).
    pub water_search_px: i64,
    /// Water-lite (G-0014): players block water, and the server pushes out water a player walks into, so the pool
    /// rises round them. Off = the M3 behaviour: water flows through players.
    pub water_displace: bool,
    /// Water-lite (G-0014): how far water flows sideways per step, and how often the surface levels, scale with
    /// the planet's gravity (slow, floaty water on the Moon). Off = the same speed on every planet. At 1 g it makes
    /// no difference.
    pub water_follows_gravity: bool,
    /// Crumbs on/off: when off, stray pixels left by mining stay floating (the M2 behaviour).
    pub crumbs: bool,
    /// Islands of at most this many solid pixels, touching nothing else after mining, become crumbs (default 4).
    pub crumb_max_px: usize,
    /// Off (default): pixels only hold each other up through their sides (4 neighbours). On: touching corners
    /// (diagonals) also holds, so fewer crumbs fall.
    pub crumb_diagonal_holds: bool,
    /// How often (ticks) landed crumbs are checked for packing and fading (30 = twice a second).
    pub crumb_check_ticks: u64,
    /// A block cell holding at least this many landed crumbs (of 64) of the same material packs into a solid block.
    pub pack_px: usize,
    /// Off (default; Hearty, Q-0019): packing firms the landed crumbs where they lie (they stop being loose) and
    /// adds nothing. On: the old M3 rule, the cell's air and water become the material too: ⚠ that MAKES pixels (a
    /// solid block out of 48 crumbs; stone +5 on seed 1 in the review V-0010, M1).
    pub pack_fills_cell: bool,
    /// How long (seconds) landed crumbs last on average before fading. 0 = never fade (⚠ the world slowly fills
    /// with dust).
    pub crumb_fade_s: f64,
    /// On (default; M4 slice 3, G-0015): only crumbs that MINING cut loose ([`Sim::loosen_strays`]) can fade. Rubble
    /// from a settling piece, debris that landed as particles, crumbs a piece crushed and poured crumbs never fade:
    /// they only pack. WHY: those pixels came out of the world's own rock, and "nothing made or lost" must hold for
    /// them (Spike 0). Off: the M3 rule, any landed crumb of a fading material may fade (⚠ rubble can vanish).
    pub only_mining_crumbs_fade: bool,
    /// Fix run 15 (E-0090; `motion/liquid.rs` `past_player`): water that a player's box stops (with `water_displace`
    /// on, the box is solid to water) may flow THROUGH the box to the free space just past it on the same row, when
    /// it would flow there anyway (a drop beyond, or water pressing from above). On (default): a player never holds
    /// back water like a wall. Off: before fix run 15, water stood against a player's side, up to their head.
    pub water_past_players: bool,
    /// Fix run 15 (E-0087, E-0091; `motion.rs` `water_aside`): a grain falling from the air into water pushes the
    /// water pixel aside (beside it, or diagonally below) instead of swapping it up on top of itself. On (default):
    /// water no longer rides up a gravel or crumb pile poured into it. Off: before fix run 15 (a plain swap).
    pub powder_moves_water_aside: bool,
}

impl Default for SimTuning {
    fn default() -> Self {
        SimTuning {
            fall_px: 4,
            gravity_g: 1.0,
            water_spread: 8,
            water_search_px: 128,
            water_displace: true,
            water_follows_gravity: true,
            crumbs: true,
            crumb_max_px: 4,
            crumb_diagonal_holds: false,
            crumb_check_ticks: 30,
            pack_px: 48,
            pack_fills_cell: false,
            crumb_fade_s: 60.0,
            only_mining_crumbs_fade: true,
            water_past_players: true,       // fix run 15 (E-0090)
            powder_moves_water_aside: true, // fix run 15 (E-0087, E-0091)
        }
    }
}

/// A player's box (top-left and size, world pixels). Falling powder treats it as solid; so does water while
/// `water_displace` is on (otherwise water flows through it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Obstacle {
    /// Whose box this is (the player's id). The simulation remembers what rests against each player separately,
    /// so one player moving doesn't wake the water every other player is standing in (V-0007, finding 4).
    pub id: u32,
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

impl Obstacle {
    /// Is pixel (x, y) inside the box? `width` is the world's width (x wraps round the strip).
    pub fn contains(&self, x: i64, y: i64, width: i64) -> bool {
        // Rows first (run 5b): two compares rule out most pixels before the wrapping division (the slow part).
        y >= self.y && y < self.y + self.h && (x - self.x).rem_euclid(width) < self.w
    }

    /// Does the box overlap the rectangle x0..x1, y0..y1 (ends excluded)?
    pub fn overlaps(&self, x0: i64, y0: i64, x1: i64, y1: i64, width: i64) -> bool {
        // Rows first (run 5b): the simulation asks this for nearly every water pixel, and most are on other rows,
        // so the two wrapping divisions below are skipped for them. Same answer either way.
        if !(y0 < self.y + self.h && y1 > self.y) {
            return false;
        }
        // Where the box starts, measured from the rectangle's left edge (wrapping), and the other way round.
        let box_from_rect = (self.x - x0).rem_euclid(width);
        let rect_from_box = (x0 - self.x).rem_euclid(width);
        box_from_rect < x1 - x0 || rect_from_box < self.w
    }
}

/// Did a box moving from `was` to `now` leave any empty air behind (a pixel of the old box, outside the new one,
/// that's air)? Only then can anything flow or fall into the space it left.
fn left_air_behind(world: &World, was: Obstacle, now: Obstacle) -> bool {
    let width = world.size().width_px();
    (was.y..was.y + was.h).any(|y| {
        (was.x..was.x + was.w).any(|x| !now.contains(x, y, width) && world.get_cell(x, y) == 0)
    })
}

/// What the simulation did in its last step (shown in the F3 overlay and in harness reports).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SimStats {
    /// Chunks simulated in the last step (near and far).
    pub active_chunks: usize,
    /// Of those, chunks outside every player's zone (Spike 1 M0, D2): they only step on the zone's due ticks.
    pub far_chunks: usize,
    /// Awake chunks outside every zone that waited this step (not due): they stay awake for their turn.
    pub waiting_chunks: usize,
    /// Pixels that moved in the last step.
    pub moved_px: usize,
    /// How long the last step took (microseconds).
    pub step_us: u64,
    /// Chunks holding crumbs (checked every `crumb_check_ticks`).
    pub crumb_chunks: usize,
    /// Spike 1 M3 run 5b: rows of still water skipped whole in the last step (`motion/still_rows.rs`). Exactly
    /// repeatable; says how much of the step the shortcut saved.
    pub still_rows: usize,
    /// Fix run 15 (E-0087, E-0091): water pixels a grain falling into water pushed aside in the last step
    /// (`sim.powder_moves_water_aside`), instead of lifting them on top of itself.
    pub water_aside: usize,
}

/// The simulation zone for the next step (Spike 1 M0, D2; idea I-0075): chunks near ANY player step every tick;
/// the rest ("far") step only when the server says they're due. WHY: sand nobody is watching doesn't need full
/// speed, and on a big planet most awake chunks are far from everyone. A far chunk that isn't due stays AWAKE, so it
/// carries on later and never freezes half-way. Set by the server each tick ([`Sim::set_zone`]); None = no zone,
/// every awake chunk steps (Spike 0, and a server with no players).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Zone {
    /// The chunk (cx, cy) each player is in (a player in the sky or in orbit counts where they are: cy < 0).
    pub centres: Vec<(i64, i64)>,
    /// A chunk is near if, for some centre, its wrapped x distance is at most this (chunks), at ANY height.
    pub radius: i64,
    /// Do far chunks step this tick? (The server's choice: every tick, every 2nd, every 4th, or never.)
    pub far_due: bool,
}

impl Zone {
    /// Is chunk (cx, cy) near some player? `chunks_x` = the world's width in chunks (x wraps round).
    ///
    /// WHY the whole column, not a square (Spike 1 M1; outside review P-01): the sim steps the bottom row first so
    /// what is below moves out of the way before what is above falls. If a square zone's bottom edge cut a falling
    /// column, the far chunk under it would skip a tick while the near one above saw "solid below" and slid its sand
    /// sideways in mid-air (333 of 1,280 px in the reviewer's probe, `zone_tests.rs`). A player in orbit 2,000 px up
    /// put that edge just under the surface. Columns are what sand falls along, so near = within the radius across,
    /// any height. (`cy` is kept so the zone can grow a vertical reach later without changing callers.)
    pub fn near(&self, cx: i64, _cy: i64, chunks_x: i64) -> bool {
        self.centres.iter().any(|&(px, _)| {
            let dx = (cx - px).rem_euclid(chunks_x);
            dx.min(chunks_x - dx) <= self.radius
        })
    }
}

/// The simulation's memory between ticks: which chunks are awake, which hold crumbs.
pub struct Sim {
    chunks_x: i64,
    chunks_y: i64,
    /// Chunks to simulate in the next step (index = cy * chunks_x + cx).
    awake: Vec<bool>,
    /// Per chunk, one bit per pixel: "already moved this step" (64 rows of 64 bits). Cleared after each step.
    moved: Vec<[u64; 64]>,
    /// Chunks whose `moved` bits need clearing.
    touched: Vec<usize>,
    /// Chunks that hold (or recently held) crumbs.
    crumb_chunks: BTreeSet<usize>,
    /// Per player (by id): chunks where that player's box held powder up or held water back. Woken when THAT player
    /// moves ([`Sim::player_moved`]), so sand falls and water flows in once you step away.
    held_by_player: BTreeMap<u32, BTreeSet<usize>>,
    /// The pixels falling pieces cover this tick (M4 slice 2): solid for sand and water. Shared with the server
    /// (which also uses it for players), hence the `Arc`.
    pieces: Arc<PixelMask>,
    /// The crumbs MINING cut loose (M4 slice 3): with `only_mining_crumbs_fade` on, only these can fade. The bit
    /// travels with its pixel when the simulation moves it (`motion.rs`, `swap`) and is dropped when the crumb packs
    /// or fades. WHY a set of the crumbs that MAY fade, not of the ones that mustn't: rubble can never lose its pixels
    /// by mistake. Rule (outside review WS-03): a mark sits only on a loose pixel. A write from outside the simulation
    /// drops the mark there ([`Sim::pixel_written`]), and every crumb pass drops marks on pixels that aren't loose
    /// (any writer that forgot, or a save made before the fix). WHY both: a mark left on an emptied pixel was
    /// inherited by the next crumb written there, and rubble faded.
    fades: PixelMask,
    /// Pixels the crumb pass made (+, only with `pack_fills_cell` on) or faded away (−) since the server last asked,
    /// per material id (Spike 1 M0: the server's "nothing made or lost" ledger, [`Sim::take_ledger`]).
    ledger: [i64; 64],
    /// The simulation zone for the next step (Spike 1 M0, D2); None = every awake chunk steps.
    zone: Option<Zone>,
    /// This tick's water rules (Spike 1 M2; the default is Spike 0's water exactly). Set by the server each tick.
    water: water::WaterRules,
    /// Falling water and how long each drop has fallen (Spike 1 M2, C1; empty unless falling speeds up).
    falling: water::Falling,
    /// The current map (Spike 1 M2, slice E; empty unless the map runs). Water writes and reads it in the pixel
    /// step; the server writes swimmers' wakes and steps it once a tick ([`Sim::currents_mut`]).
    currents: water::Currents,
    /// The sky's chunks (Spike 1 bridge L1, `sky.rs`): which are awake, their "moved" bits while they step, and each
    /// sky row's gravity. Planet chunks keep the lists above; every list here is empty while the sky is untouched.
    sky: sky::SkyPart,
    /// Numbers from the last step.
    pub stats: SimStats,
    /// Spike 1 M3 run 5b: the pixel step's shortcuts (skipping rows of still water, `motion/still_rows.rs`; the
    /// cached gap look, `motion/gap_cache.rs`). Always on in the game; they change no pixel, only the time. Tests
    /// switch them off to prove that.
    pub shortcuts: bool,
    /// Mining crumbs (G-0039 part B): block cells (top-left pixel) ready to pack that hold mining crumbs, and the
    /// tick each became ready. They pack once `pack_after_ticks` have passed (`crumbs.rs`). Saved by the server.
    pack_waits: BTreeMap<(i64, i64), u64>,
    /// Mining crumbs' rules, set by the server every tick from its `crumbs.*` settings ([`Sim::set_mining_crumb_rules`]):
    /// ticks a cell of landed mining crumbs stays ready before it packs (0 = at once, the old rule), and whether
    /// mining crumbs are kept from fading (A-bg2: while collection is on).
    pack_after_ticks: u64,
    keep_mining_crumbs: bool,
    /// E-0099: far chunks whose water body was due to level on the tick they stepped but couldn't, because its numbers
    /// were stale (a chunk of it still waited for a rescan: on a far tick the whole sea moves at once, more chunks
    /// than `water.rescans_per_tick`). The body levels on the first later tick its numbers are fresh. WHY: the old
    /// rule ("level only when an end steps NOW") met the waiting rule on exactly the same ticks, so a moving sea far
    /// from every player never levelled at all. Each entry is dropped when its chunk steps again (decided afresh then),
    /// so it lives at most until the next far tick; with no zone (or near players) the set stays empty. Not saved: a
    /// save made in between only loses that one late level.
    level_owed: BTreeSet<usize>,
}

impl Sim {
    /// A simulation for a world this size, with every chunk asleep.
    pub fn new(size: WorldSize) -> Sim {
        let n = (size.chunks_x * size.chunks_y) as usize;
        Sim {
            chunks_x: size.chunks_x as i64,
            chunks_y: size.chunks_y as i64,
            awake: vec![false; n],
            moved: vec![[0; 64]; n],
            touched: Vec::new(),
            crumb_chunks: BTreeSet::new(),
            held_by_player: BTreeMap::new(),
            pieces: Arc::new(PixelMask::new(size)),
            fades: PixelMask::new(size),
            ledger: [0; 64],
            zone: None,
            water: water::WaterRules::default(),
            falling: water::Falling::new(size),
            currents: water::Currents::new(size),
            sky: sky::SkyPart::default(),
            stats: SimStats::default(),
            shortcuts: true,
            pack_waits: BTreeMap::new(),
            pack_after_ticks: 0,
            keep_mining_crumbs: false,
            level_owed: BTreeSet::new(),
        }
    }

    /// Set the water rules for the coming steps (Spike 1 M2). Switching falling speed-up off (or to Spike 0's water)
    /// forgets every fall counter; switching the current map off forgets every current. The pixels stay where they
    /// are (F1: nothing is lost by switching).
    pub fn set_water(&mut self, rules: water::WaterRules) {
        if !rules.speeds_up() && !self.falling.is_empty() {
            self.falling.clear();
        }
        if !rules.currents_on() && !self.currents.is_empty() {
            self.currents.clear();
        }
        self.water = rules;
    }

    /// The current map (Spike 1 M2, slice E): to read (the server's push on swimmers, the F5 counts, saves).
    pub fn currents(&self) -> &water::Currents {
        &self.currents
    }

    /// The current map, to write (swimmers' wakes, a loaded save) and step once a tick (the server).
    pub fn currents_mut(&mut self) -> &mut water::Currents {
        &mut self.currents
    }

    /// The falling side table (Spike 1 M2, C1): saves and the F1 switch test read it.
    pub fn falling(&self) -> &water::Falling {
        &self.falling
    }

    /// The falling side table, to put back from a save.
    pub fn falling_mut(&mut self) -> &mut water::Falling {
        &mut self.falling
    }

    /// The fastest any drop fell in one step since the last call, px (for the harness's `FallSpeedPeak`); starts
    /// again from 0.
    pub fn take_fall_peak_px(&mut self) -> i64 {
        std::mem::take(&mut self.falling.peak_px)
    }

    /// Falling drops that landed since the last call: (x, y, px it could fall that step). Run 2: the server kicks
    /// waves where they hit water (`sa_server` `water_waves.rs`).
    pub fn take_landings(&mut self) -> Vec<(i64, i64, i64)> {
        std::mem::take(&mut self.falling.landings)
    }

    /// How many water pixels are falling with a counter right now (F5 Water tab).
    pub fn falling_count(&self) -> usize {
        self.falling.len()
    }

    /// Set the simulation zone for the coming steps ([`Zone`]; None = no zone, every awake chunk steps).
    pub fn set_zone(&mut self, zone: Option<Zone>) {
        self.zone = zone;
    }

    /// Does awake chunk `i` step this time? Near chunks always; far ones only when the zone says they're due.
    fn steps_now(&self, i: usize) -> bool {
        self.zone.as_ref().is_none_or(|z| {
            let (cx, cy) = self.coords(i);
            z.far_due || z.near(cx, cy, self.chunks_x)
        })
    }

    /// Is chunk `i` outside every player's zone? (False with no zone.)
    fn is_far(&self, i: usize) -> bool {
        self.zone.as_ref().is_some_and(|z| {
            let (cx, cy) = self.coords(i);
            !z.near(cx, cy, self.chunks_x)
        })
    }

    /// What the crumb pass made (+) and faded away (−) since the last call, per material id; the count starts again
    /// from zero. Everything else the simulation does only moves pixels.
    pub fn take_ledger(&mut self) -> [i64; 64] {
        std::mem::replace(&mut self.ledger, [0; 64])
    }

    /// A loose crumb now sits at (x, y) that nothing in the simulation put there (settle rubble, a landed particle;
    /// M4 slices 3–4): remember its chunk, so the crumb check looks at it (packing), and wake the simulation round it.
    /// It is NOT a mining crumb, so it never fades.
    pub fn add_crumb(&mut self, x: i64, y: i64) {
        if let Some(i) = self.index_of_pixel(x, y) {
            self.crumb_chunks.insert(i);
        }
        self.fades.remove(x, y);
        self.wake_around(x, y);
    }

    /// How many mining crumbs could fade right now (tests and the F5 Crumbs tab).
    pub fn fading_crumbs(&self) -> usize {
        self.fades.len()
    }

    /// Something outside the simulation wrote `cell` at (x, y) (the vacuum, pouring, digging, building, rubble from a
    /// crushed piece). Drops the pixel's "may fade" mark: whatever is there now wasn't made by mining (outside review
    /// WS-03: rubble or a poured crumb written onto a vacuumed mining crumb's spot inherited its mark and faded). If
    /// the new byte is a crumb, the crumb pass is told about its chunk, so it packs even if it never moves. Rule: any
    /// write to the world that isn't the simulation's own move must call this (or `add_crumb`).
    pub fn pixel_written(&mut self, x: i64, y: i64, cell: u8) {
        self.fades.remove(x, y);
        if is_loose(cell)
            && let Some(i) = self.index_of_pixel(x, y)
        {
            self.crumb_chunks.insert(i);
        }
    }

    /// Mark (or unmark) the crumb at (x, y) as one mining made, which may fade. The server uses it when a mining
    /// crumb leaves the grid as a flying particle (unmark) and lands again (mark), F5 "crumbs fly as particles".
    pub fn set_may_fade(&mut self, x: i64, y: i64, on: bool) {
        if on {
            self.fades.insert(x, y);
        } else {
            self.fades.remove(x, y);
        }
    }

    /// Is the crumb at (x, y) one that mining made (G-0039 part B: every mined pixel drops one)? The same mark as
    /// "may fade" ([`Sim::set_may_fade`]): it travels with the crumb as it falls and goes when it packs.
    pub fn is_mining_crumb(&self, x: i64, y: i64) -> bool {
        self.fades.contains(x, y)
    }

    /// Could pixels x0..x1 × y0..y1 hold a crumb? True if any chunk they touch is on the crumb pass's list. WHY:
    /// collecting crumbs round a player (`sa_server` `collect.rs`) skips its pixel search when nothing is near.
    pub fn crumbs_near(&self, x0: i64, y0: i64, x1: i64, y1: i64) -> bool {
        let c = sa_world::CHUNK_PX;
        (y0.div_euclid(c)..=(y1 - 1).div_euclid(c)).any(|cy| {
            (x0.div_euclid(c)..=(x1 - 1).div_euclid(c)).any(|cx| {
                self.index_of_pixel(cx * c, cy * c)
                    .is_some_and(|i| self.crumb_chunks.contains(&i))
            })
        })
    }

    /// Mining crumbs' pack waits (G-0039 part B): (cell top-left x, y, the tick it became ready), for a save.
    pub fn pack_waits(&self) -> Vec<(i64, i64, u64)> {
        (self.pack_waits.iter())
            .map(|(&(x, y), &t)| (x, y, t))
            .collect()
    }

    /// Put a save's pack waits back.
    pub fn set_pack_waits(&mut self, waits: &[(i64, i64, u64)]) {
        self.pack_waits = waits.iter().map(|&(x, y, t)| ((x, y), t)).collect();
    }

    /// Mining crumbs' rules (G-0039 part B; the server sets them every tick from its `crumbs.*` settings): a cell of
    /// landed mining crumbs packs only after `pack_after_ticks` (Hearty: "they settle after a while"; 0 = at once),
    /// and with `keep` mining crumbs never fade (A-bg2: they wait to be packed or collected). WHY not in
    /// [`SimTuning`]: that is saved and sent byte for byte; these are the server's `crumbs.*` settings, copied.
    pub fn set_mining_crumb_rules(&mut self, pack_after_ticks: u64, keep: bool) {
        self.pack_after_ticks = pack_after_ticks;
        self.keep_mining_crumbs = keep;
    }

    /// Use these piece footprints from now on (the server sets them every tick after the physics step).
    pub fn set_pieces(&mut self, pieces: Arc<PixelMask>) {
        self.pieces = pieces;
    }

    /// Is pixel (x, y) covered by a falling piece this tick?
    pub fn piece_at(&self, x: i64, y: i64) -> bool {
        self.pieces.contains(x, y)
    }

    /// The key of the chunk holding pixel (x, y) (see `sky.rs`: a planet chunk's list index, or a sky chunk's key), or
    /// None below the world or above the sky's ceiling.
    fn index_of_pixel(&self, x: i64, y: i64) -> Option<usize> {
        let (cx, cy) = (x.div_euclid(CHUNK_PX), y.div_euclid(CHUNK_PX));
        if (0..self.chunks_y).contains(&cy) {
            // The planet, exactly as before the sky (the hot path: every moved pixel asks).
            return Some((cy * self.chunks_x + cx.rem_euclid(self.chunks_x)) as usize);
        }
        self.chunk_key(cx, cy)
    }

    /// (cx, cy) of a chunk key (planet or sky).
    fn coords(&self, i: usize) -> (i64, i64) {
        self.key_coords(i)
    }

    /// Wake the chunks around pixel (x, y): its own chunk and any neighbour within 1 px (something there may now
    /// be able to move).
    pub fn wake_around(&mut self, x: i64, y: i64) {
        for (dx, dy) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
            if let Some(i) = self.index_of_pixel(x + dx, y + dy) {
                self.set_awake(i, true);
            }
        }
    }

    /// Wake every chunk touching the rectangle x0..x1, y0..y1 (ends excluded), plus 1 px around it. Sky chunks too
    /// (Spike 1 bridge L1).
    pub fn wake_rect(&mut self, x0: i64, y0: i64, x1: i64, y1: i64) {
        let (cx0, cx1) = ((x0 - 1).div_euclid(CHUNK_PX), x1.div_euclid(CHUNK_PX));
        let (cy0, cy1) = ((y0 - 1).div_euclid(CHUNK_PX), y1.div_euclid(CHUNK_PX));
        for cy in cy0.max(-sa_world::SKY_ROWS)..=cy1.min(self.chunks_y - 1) {
            for cx in cx0..=cx1 {
                if let Some(i) = self.chunk_key(cx, cy) {
                    self.set_awake(i, true);
                }
            }
        }
    }

    /// Player `was.id` moved its box from `was` to `now`. If that player's box was holding anything up or back
    /// (sand on its head, water beside it) and it left some empty space behind, wake those chunks and the chunks
    /// round the box's old and new spots, grown by `grow` px, so the sand can fall and the water can flow into the
    /// space the box left.
    ///
    /// WHY only this player's chunks, and only round the box: this used to wake one shared list for everyone, filled
    /// by water up to 128 px away, so any player moving kept 7 to 36 chunks of a big pool awake every tick (review
    /// V-0007, findings 1 and 4). A player moving through dry air wakes nothing at all.
    /// WHY "left empty space behind": deep in a pool, beyond the push reach, the box stays full of water, so moving
    /// leaves water behind and nothing new can flow anywhere. Then the chunks stay asleep (and stay remembered).
    pub fn player_moved(&mut self, world: &World, was: Obstacle, now: Obstacle, grow: i64) {
        if !self.held_by_player.contains_key(&was.id) || !left_air_behind(world, was, now) {
            return;
        }
        for i in self.held_by_player.remove(&was.id).unwrap_or_default() {
            self.set_awake(i, true);
        }
        for b in [was, now] {
            self.wake_rect(b.x - grow, b.y - grow, b.x + b.w + grow, b.y + b.h + grow);
        }
    }

    /// Wake the chunks round every player's box (grown by `grow` px), whatever they were holding. Used when a switch
    /// changes what a box means to the simulation, e.g. turning "push water" off: then water may flow into the boxes.
    pub fn wake_round(&mut self, boxes: &[Obstacle], grow: i64) {
        for b in boxes {
            self.wake_rect(b.x - grow, b.y - grow, b.x + b.w + grow, b.y + b.h + grow);
        }
    }

    /// Player `id` has left the world (a guest leaving, or a player put somewhere else without walking there), last
    /// seen with box `last_box` (None if they had none, e.g. riding a ship). Forget what their box was holding, and
    /// wake those chunks and the chunks round the box, grown by `grow` px, so sand on their head falls and water
    /// flows into where they stood. WHY: only `player_moved` ever woke them before, so sand hovered for good where a
    /// guest's head had been (outside review WS-04).
    pub fn player_gone(&mut self, id: u32, last_box: Option<Obstacle>, grow: i64) {
        for i in self.held_by_player.remove(&id).unwrap_or_default() {
            self.set_awake(i, true);
        }
        if let Some(b) = last_box {
            self.wake_round(&[b], grow);
        }
    }

    /// The chunks that will be simulated in the next step, as (cx, cy) (for the F3 overlay): the planet's, then the
    /// sky's (Spike 1 bridge L1). A sky chunk the world hasn't stored may be listed: the next step drops it unstepped
    /// (the server's `active_chunks` leaves those out).
    pub fn active_chunks(&self) -> Vec<(i64, i64)> {
        (0..self.awake.len())
            .filter(|&i| self.awake[i])
            .chain(self.sky.awake.iter().copied())
            .map(|i| self.coords(i))
            .collect()
    }

    /// How many chunks will be simulated in the next step (see [`Sim::active_chunks`]).
    pub fn active_count(&self) -> usize {
        self.awake.iter().filter(|a| **a).count() + self.sky.awake.len()
    }

    /// How many chunks hold crumbs.
    pub fn crumb_chunk_count(&self) -> usize {
        self.crumb_chunks.len()
    }

    /// One step of falling sand and water over the awake chunks. `obstacles` are the players' boxes. Returns the
    /// chunks that changed (to send to clients).
    pub fn step(
        &mut self,
        world: &mut World,
        table: &sa_world::MaterialTable,
        t: &SimTuning,
        obstacles: &[Obstacle],
        tick: u64,
    ) -> BTreeSet<(i64, i64)> {
        motion::step(self, world, table, t, obstacles, tick)
    }

    /// After mining removed the pixels in `removed`: turn tiny islands of solid pixels next to them into crumbs.
    /// Returns the chunks that changed.
    pub fn loosen_strays(
        &mut self,
        world: &mut World,
        table: &sa_world::MaterialTable,
        t: &SimTuning,
        removed: &[(i64, i64)],
    ) -> BTreeSet<(i64, i64)> {
        crumbs::loosen_strays(self, world, table, t, removed)
    }

    /// Check the chunks holding crumbs: landed crumbs pack into blocks or fade. Call every `crumb_check_ticks`.
    /// Returns the chunks that changed.
    pub fn crumb_pass(
        &mut self,
        world: &mut World,
        table: &sa_world::MaterialTable,
        t: &SimTuning,
        obstacles: &[Obstacle],
        tick: u64,
    ) -> BTreeSet<(i64, i64)> {
        crumbs::crumb_pass(self, world, table, t, obstacles, tick)
    }
}

#[cfg(test)]
pub(crate) mod test_world {
    //! Small worlds for the tests in this crate.
    use sa_world::{Material, World, WorldSize};

    /// 4 × 4 chunks (256 × 256 px): air, with a stone floor from row 240 down.
    pub fn floor_world() -> World {
        let size = WorldSize {
            chunks_x: 4,
            chunks_y: 4,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for y in 240..256 {
            for x in 0..size.width_px() {
                w.set(x, y, Material::Stone);
            }
        }
        w
    }

    /// Fill a rectangle (ends excluded) with a pixel byte.
    pub fn fill(w: &mut World, x0: i64, y0: i64, x1: i64, y1: i64, cell: u8) {
        for y in y0..y1 {
            for x in x0..x1 {
                w.set_cell(x, y, cell);
            }
        }
    }

    /// Count pixels whose byte matches `f`, in a rectangle.
    pub fn count(w: &World, x0: i64, y0: i64, x1: i64, y1: i64, f: impl Fn(u8) -> bool) -> usize {
        (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .filter(|&(x, y)| f(w.get_cell(x, y)))
            .count()
    }
}
