//! How the game feels: every number here is a first guess, tuned by playing. Each one can be changed live from the
//! debug panel (F5) through a [`DebugCmd`] message, so the server stays the authority (as a multiplayer host will).
//!
//! Units: world pixels and seconds. A block is 8 px; the player is 10 px wide and 22 px tall (about 1.4 m).
//! The sand/water/crumb numbers live in [`SimTuning`] (crate `sa_sim`, where they're used), inside `sim` here; the
//! crumble (support) numbers likewise in [`SupportTuning`], inside `support` (M4, F5 "Crumble" tab); the network's
//! byte budget and joining in [`NetTuning`], inside `net` (M7, F5 "Network" tab from step C); settling, particles,
//! chips and splashes in [`ParticleTuning`], inside `particles` (M4 slices 3–4, F5 "Particles" tab); flying to space
//! (fading gravity, orbits, the edge of space, the lost-above line) in [`SpaceTuning`], inside `space` (Spike 1 M1,
//! F5 "Space" tab).

use crate::particle_tuning::ParticleTuning;
use crate::space::{PlanetShape, SpaceTuning};
use sa_net::{
    ChunkEncoding, DebugCmd, FarChunks, GuestSpawn, JoinMode, MiningMode, MiningOrder,
    PlaceIntoLiquid,
};
use sa_sim::{SimTuning, SupportTuning};

/// The largest support search budget the F5 slider (and a script's `Debug(SupportBudget(n))`) can set: more than the
/// Spike 0 planet's 262,144 blocks, so "never sweep" is possible for testing.
pub const SUPPORT_BUDGET_MAX: u32 = 300_000;

/// The planet gravity range (in g) the F5 panel allows, and that scenarios are held to when they load: 0.05 g (a
/// small asteroid) to 5 g. WHY a floor above 0: at 0 g sand and water would never fall or level, so the simulation
/// would never go back to sleep (review V-0007, finding 6). The floor is the simulation's own
/// ([`sa_sim::MIN_GRAVITY_G`]), so the two can't drift apart.
pub const PLANET_G_MIN: f64 = sa_sim::MIN_GRAVITY_G;
pub const PLANET_G_MAX: f64 = 5.0;

/// The longest push reach (`displace_lift_px`) allowed: where the F5 slider stops.
pub const DISPLACE_LIFT_MAX_PX: i64 = 256;
/// The F5 byte budget's range per guest, KB/s (G-0017 Settings).
pub const NET_BUDGET_MIN_KB: i64 = 10;
pub const NET_BUDGET_MAX_KB: i64 = 1000;

/// The feel numbers: movement, mining, sand, water, crumbs and crumble (support). Saved with the world (M6) as RON
/// text, so `#[serde(default)]`: a save from before a field existed loads with that field's default, and a field
/// that has since been removed is ignored.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Tuning {
    /// Top running speed (px/s). 100 px/s ≈ 12 blocks per second.
    pub run_speed: f64,
    /// How fast you reach top speed on the ground / slow down when you let go (px/s²).
    pub ground_accel: f64,
    pub ground_decel: f64,
    /// The same in the air (lower = less air control).
    pub air_accel: f64,
    pub air_decel: f64,
    /// Downward pull at **1 g** (px/s²): what "Earth gravity" feels like in this game. Platformers use more than
    /// real-world gravity at their scale (real Earth here would be 157 px/s² and feel floaty, like a slow-motion
    /// moon jump), so "1 g" is tuned for feel. Each planet multiplies it by its own gravity (`planet_g`).
    pub gravity: f64,
    /// This planet's gravity in g (1.0 = Earth). Lower = floatier, higher jumps; higher = heavy, short hops. Set by
    /// the scenario; the debug panel (F5) can change it live.
    pub planet_g: f64,
    /// Fastest you can fall (px/s).
    pub max_fall: f64,
    /// Upward speed when a jump starts (px/s). With the gravity above this rises ~28 px (3.5 blocks).
    pub jump_speed: f64,
    /// Letting go of jump early caps the upward speed at this (px/s): short taps = short hops.
    pub jump_cut_speed: f64,
    /// Grace time after walking off a ledge in which a jump still works (s).
    pub coyote_time: f64,
    /// A jump pressed this long before landing still happens on landing (s).
    pub jump_buffer: f64,
    /// Bumps up to this many pixels are walked over without jumping (chipped terrain is bumpy). A full block is 8,
    /// so blocks still need a jump. Hearty: 5 for now, tune later.
    pub step_up_px: i64,
    /// How digging works: block by block (taking time) or the original instant round bite.
    pub mining_mode: MiningMode,
    /// Block mining: which pixels go first.
    pub mining_order: MiningOrder,
    /// Block mining: pixels removed per second while holding dig (a block is 64 px; 80 ≈ 0.8 s per block). Each
    /// material multiplies this by its own `mining_speed` (data/materials.ron): stone is slower, sand faster.
    pub mining_speed: f64,
    /// Block mining: how close (px) to a block's edge the cursor must be for the neighbour to be mined too; near a
    /// corner that makes 4 blocks. 0 = always one block, 4 = always four (a block is 8 px).
    pub mining_edge_px: f64,
    /// Block mining with several blocks targeted: true = the speed is shared between them (same pixels per second
    /// as one block); false = every block is mined at full speed (4 blocks = 4× faster; strong).
    pub mining_split_speed: bool,
    /// Block mining: how far outside the block (px) the random "noise" chips can land.
    pub mining_fringe_px: i64,
    /// Block mining: chance, for each pixel mined, of also chipping one random pixel just outside the block (0.08 ≈ 5 per block).
    pub mining_fringe_chance: f64,

    // ---- Sand, water and crumbs (M3 plan, G-0012) ----
    /// The falling sand, water and crumb numbers (fall speed, water spread, crumb size/packing/fading).
    pub sim: SimTuning,
    /// The sand and water simulation is paused (F5 "step" runs one tick at a time).
    pub sim_paused: bool,
    /// Simulation steps per server tick: 0 = frozen, 1 = normal, up to 4 = fast-forward.
    pub sim_speed: u32,
    /// Swimming (Q-0014 B1): more than half your box in water slows you down and holding jump swims up. Off =
    /// water does nothing to you.
    pub swimming: bool,
    /// In water, your run speed, gravity and top falling speed are multiplied by this (0.5 = half).
    pub water_drag: f64,
    /// In water, holding jump swims up at this speed (px/s).
    pub swim_speed: f64,
    /// Leaving the water (Hearty's play-test of water-lite, X-0017): the tick your feet leave the water while you
    /// swim up with jump held, your upward speed is SET to this × `jump_speed`, so every exit reaches the same height
    /// whatever your depth or speed. 1 = a normal jump's height (enough to climb out onto a pool edge); 0 = no
    /// boost, you just bob out. Range 0–2. Only with `dunk_to_rearm` on.
    pub water_exit_jump: f64,
    /// On (default): after an exit jump, the next one only works once you've been fully under water again (the
    /// dunk) or stood on dry ground; until then holding jump at the surface treads water (head out, no hop), so you
    /// can't spam jump at the surface. Off: the old swimming (holding jump at the surface bobs you up and down, and
    /// how high you get depends on where you crossed the half-way line). For comparing.
    pub dunk_to_rearm: bool,
    /// Water-lite (G-0014): how far (px) a water pixel your body pushes aside may go to find room: up to the surface,
    /// down into the space you just left, or sideways. Water with nowhere that close stays where it is. At most
    /// [`DISPLACE_LIFT_MAX_PX`]. (The on/off switch, `water_displace`, is in `sim`, because the simulation needs it
    /// too.)
    pub displace_lift_px: i64,
    /// Q-0014 A: off (default, A1) = sand never traps you: your feet push sand aside, deep sand stops you moving
    /// sideways but you can always struggle up out of it (M3b). On (A2) = sand acts like rock to your body: no
    /// pushing, sinking or struggling; you dig yourself out.
    pub sand_buries_player: bool,
    /// Q-0014 C: on (default, C1) = placed sand and gravel fall like loose sand. Off = placed powder stays put.
    pub placed_sand_falls: bool,
    /// Hearty, Q-0019 (I-0067 option 2): on (default) = the planet's own sand is generated HELD, like rock, until a
    /// change happens within `disturb_px` of it (a dig, place, pour or vacuum, a piece breaking off or pushing).
    /// Off = today's behaviour: switching it off lets every held pixel go at once (caves' sand ceilings fall).
    /// Switching it back on only affects the next new world (sand already let go stays loose).
    pub held_sand: bool,
    /// How close (px, in any direction, diagonals included) a change must come to held sand to let it go. 8 = one
    /// block. 0 to 64. ⚠ Big = digging near a sand pocket brings much more of it down at once.
    pub disturb_px: i64,
    /// Off (default): sand that falls doesn't let more held sand go, so digging into a cave's sand ceiling drops only
    /// the sand near the dig and the cave keeps the rest. ⚠ On: every pixel that moves counts as a change, so one dig
    /// can bring down a whole sand pocket, pixel by pixel (the old cave sandfalls).
    pub held_spreads: bool,

    // ---- The player in sand (M3b plan, G-0013). "Depth" = rows of loose powder (sand, gravel, crumbs) pressing on
    //      the side of your box you move towards, counted from your feet up. ----
    /// Sand up to this deep (px) is pushed aside by your feet at full speed. Between this and `sand_wall_px` you
    /// slow down the deeper it is.
    pub sand_feet_px: i64,
    /// Sand this deep (px) or deeper against your side stops you moving sideways. (Up always works.)
    pub sand_wall_px: i64,
    /// How deep (px) your feet sink into sand you stand or walk on, at 1 g. Multiplied by the planet's gravity:
    /// 3 px on Earth, about 8 on a 2.5 g world, none on the Moon. 0 = feet don't sink.
    pub feet_sink_px: i64,
    /// How fast your feet sink (px/s at 1 g; times the planet's gravity).
    pub sink_speed: f64,
    /// How much of a jump's speed sand takes away (0 = none, 1 = all), scaled by how deep the sand round you is: the
    /// full amount at `sand_wall_px`. Standing in your own footprint costs a little.
    pub sand_jump_loss: f64,
    /// Struggling up (buried, holding jump): the most pixels one burst lifts you (each burst is 1 to this, at
    /// random).
    pub struggle_burst_px: i64,
    /// Struggling up: the average pause between bursts (s), shallow and at 1 g. Times the planet's gravity, and
    /// longer the deeper you are (`struggle_depth_px`). Each pause is random, from half to one and a half times this.
    pub struggle_gap_s: f64,
    /// Struggling up: each this many pixels of sand round you (above your head plus the deeper side) adds one more
    /// `struggle_gap_s` to the pause: deeper is slower.
    pub struggle_depth_px: f64,
    /// Landing on sand: you sink this many extra pixels when you land at 300 px/s on a 1 g planet (a jump lands at
    /// about 225). More from higher falls and on heavier planets; never deeper than `sand_wall_px` − 1.
    pub landing_cushion_px: f64,

    // ---- Test bench tools (M3b plan section 4; each player picks Block/Pour and Dig/Vacuum in F5 "Tools") ----
    /// Pour: pixels appear at random spots within this radius (px) of the cursor.
    pub pour_radius_px: f64,
    /// Pour: pixels per second while "place" is held.
    pub pour_rate: f64,
    /// Vacuum: sucks up sand, gravel, water and crumbs within this radius (px) of the cursor, nearest first.
    pub vacuum_radius_px: f64,
    /// Vacuum: pixels per second while "dig" is held.
    pub vacuum_rate: f64,

    // ---- Crumble: what holds blocks up (M4 plan, G-0015; slice 1 finds them, nothing falls yet) ----
    /// Support tracking: on/off, B1's two numbers (`hold_px` 32, `touch_px` 2), whether sand holds up what rests on
    /// it (A-0015), the F6 view's yellow line and the search budget. See `sa_sim::support`.
    pub support: SupportTuning,
    // ---- Crumble slice 2: pieces break off and fall (G-0015, `crumble.rs`) ----
    /// On (default): islands nothing holds up break off and fall as pieces. Off: the slice 1 world (found, red in F6,
    /// but nothing falls). Pieces already falling carry on.
    pub break_off: bool,
    /// Ticks a strong block must stay unsupported before it breaks off (6 = 0.1 s), so sand shuffling under a slab
    /// for a tick can't drop it. 0 to 60.
    pub grace_ticks: u32,
    /// Most pieces at once. ⚠ Low = unsupported blocks wait in place (shown red) until a piece is gone.
    pub max_pieces: u32,
    /// How close (px) a piece or player may come to the physics seam (Rapier's world doesn't wrap) before the seam
    /// window moves the seam into empty ground. 64 = one chunk.
    pub seam_margin_px: i64,
    /// On (default): blocks the world was LOADED with unsupported (in caves; 121 on seed 1) break off in the first
    /// ticks. Off: they wait until something changes next to them. WHY a switch: those first collapses start sandfalls
    /// in caves that run for ~25 s, which made every test script's "everything settled" check fail; scripts start
    /// with it off. Only the first look counts, so changing it later does nothing.
    pub break_off_at_load: bool,
    /// The most physics substeps one tick may be split into while pieces fall fast (review V-0010, M6): each fast
    /// piece moves at most half the thinnest piece's thickness per substep, so it can't pass through another. 1 =
    /// never split (the old way: at 5 g stacked pieces swapped places). More = safe at higher speeds, but each
    /// substep costs a whole physics step. 1 to 16.
    pub piece_substeps: u32,
    /// Pushing aside (review V-0010, M3): sand, water and crumbs a piece covers that can't be pushed out within 64 px
    /// go to the nearest free spots found by one search through water, sand and air; it looks at most this many
    /// cells a tick. ⚠ Low = what it can't place stays hidden inside the piece (nothing is lost). 0 to 1,000,000.
    pub push_search_cells: u32,
    // ---- Network (M7, G-0017): the byte budget and joining ----
    /// How much each guest is sent, and how it joins. See [`NetTuning`].
    pub net: NetTuning,
    // ---- M4 slices 3–4: settling, pixel particles, chips, splashes (G-0015; F5 Particles tab) ----
    /// Every number of the F5 Particles tab (see `particle_tuning.rs`). A save from before slices 3–4 has no
    /// `particles`, so it loads with these defaults (the `#[serde(default)]` above).
    pub particles: ParticleTuning,
    // ---- M5: ships (G-0019; F5 Ship tab) ----
    /// Every number of the F5 Ship tab: thrust, tilt, spin damping, mouse aim, board reach, crate collision, network
    /// weight (see `ship/tuning.rs`). A save from before M5 loads with the defaults.
    pub ship: crate::ship::ShipTuning,
    // ---- Spike 1 M0 "Groundwork" (G-0020) ----
    /// What placing a block into water does: push the water aside (default) or refuse. Neither deletes water
    /// (`editing.place_into_liquid`; before M0 the block overwrote it).
    pub place_into_liquid: PlaceIntoLiquid,
    /// The simulation zone (I-0075): how far round each player the world is simulated every tick, and how often the
    /// rest is. See [`ZoneTuning`].
    pub zone: ZoneTuning,
    // ---- Spike 1 M2 (G-0023; F5 Water tab, settings water.*) ----
    /// Every water switch and number (`water_tuning.rs`). A save from before M2 loads with the defaults (Spike 1).
    pub water: crate::WaterTuning,
    // ---- Spike 1 M1 "Up and away" (G-0022; F5 Space tab) ----
    /// Every number of the F5 Space tab: where gravity fades, orbit maths, the edge of space, air and heat (slice
    /// C), thrust in space, the lost-above line (see `space/tuning.rs`). A save from before M1 loads with the
    /// defaults.
    pub space: SpaceTuning,
    /// The planet's shape (average ground, ring radius), from the world's size. NOT saved or sent (`serde(skip)`):
    /// the server sets it for every new or loaded world and a guest after decoding this struct
    /// ([`Tuning::set_planet`]). WHY here: so [`Tuning::gravity_px_at`] stays a function of the height alone.
    #[serde(skip)]
    pub planet: PlanetShape,
}

/// The simulation zone (Spike 1 M0, I-0075; settings `performance.zone_radius` and `performance.far_chunks`). Chunks
/// within `radius_tiles` render tiles (512 px = 8 chunks each) of ANY player across (wrapped x), at any height (the
/// whole column: Spike 1 M1, outside review P-01, `sa_sim::Zone::near`), step every tick; the rest step as `far`
/// says. A player in orbit counts at their position. Saved with the world, so `#[serde(default)]`: an older save
/// loads with these defaults.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ZoneTuning {
    /// The zone's radius in render tiles of 512 px (default 4 = 2,048 px, more than half a screen at the closest zoom
    /// the game starts in; 1 to 16).
    pub radius_tiles: u32,
    /// How often chunks outside every zone step (default every 4th tick).
    pub far: FarChunks,
}

impl Default for ZoneTuning {
    fn default() -> Self {
        ZoneTuning {
            radius_tiles: 4,
            far: FarChunks::Every4th,
        }
    }
}

impl ZoneTuning {
    /// The zone's radius in chunks (a render tile is 8 chunks).
    pub fn radius_chunks(&self) -> i64 {
        self.radius_tiles as i64 * 8
    }
}

/// The network's settings (M7, G-0017 "Settings"; F5 "Network" tab in step C). The local player (the one on the
/// server's own PC) has no budget unless `budget_own_view` is on; every guest gets these. Saved with the world as
/// part of [`Tuning`] (M6), so `#[serde(default)]` like it: a save from before M7 loads with these defaults.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct NetTuning {
    /// Bytes per second each guest may be sent (default 90,000; 10,000 to 1,000,000). ⚠ Above 100,000 misses the
    /// Spike 0 target (100 KB/s, less about 5% for packet headers); below ~40,000 far changes arrive seconds late.
    pub budget_bytes_per_s: u32,
    /// A chunk goes to a guest at most every this many ticks (default 3 = 20 times a second; 1 to 30). A chunk that
    /// changes 10 times while it waits is sent once, with its newest pixels. ⚠ 1 = the smoothest sand for guests,
    /// about 3× the bytes.
    pub chunk_gap: u32,
    /// Chunks (and pieces) this many chunks from a player count as near (default 12; 2 to 64): their priority grows
    /// faster, so they go first. Priority gain = kind weight ÷ (1 + distance ÷ near radius).
    pub near_radius: u32,
    /// A piece's pose goes to a guest at most every this many ticks (default 1; 1 to 10). ⚠ Higher = jerkier pieces.
    pub pose_gap: u32,
    /// The share of the budget particle frames may use (default 0.1; 0 to 0.5). ⚠ More = splashes crowd out world
    /// changes. Spike 0 sends a guest the whole `ParticleFrame` (every flying pixel) inside this share; the plan's
    /// smaller `Burst` events (G-0017) would replace it.
    pub burst_share: f64,
    /// Whole chunks only, or the smaller of whole and XOR delta (default).
    pub chunk_encoding: ChunkEncoding,
    /// Debug: the host's own view gets the guests' budget and gaps too, to feel what a guest sees (default off).
    pub budget_own_view: bool,
    /// Guests may change the game with F5 (default off). ⚠ On = a guest changes the host's game.
    pub guests_can_debug: bool,
    /// Rebuild the planet from the scenario and send only what changed (default), or send every chunk (~4 s longer).
    pub join_mode: JoinMode,
    /// Where a guest appears: next to the host (default) or at the scenario's start.
    pub guest_spawn: GuestSpawn,
    /// Most players at once, the host included (default 4; 1 to 8). ⚠ Above 2 is untested (D-0008: "may lag or
    /// desync").
    pub max_players: u32,
    /// How often each guest is sent the host's numbers (`ServerMsg::Stats`, for its F3), in ticks (default 60 =
    /// once a second; 10 to 600). ⚠ Low = more bytes for numbers nobody reads that fast. (M7 step C.)
    pub stats_every: u32,
}

impl Default for NetTuning {
    fn default() -> Self {
        NetTuning {
            budget_bytes_per_s: 90_000,
            chunk_gap: 3,
            near_radius: 12,
            pose_gap: 1,
            burst_share: 0.1,
            chunk_encoding: ChunkEncoding::SmallerOf,
            budget_own_view: false,
            guests_can_debug: false,
            join_mode: JoinMode::Rebuild,
            guest_spawn: GuestSpawn::NextToHost,
            max_players: 4,
            stats_every: 60,
        }
    }
}

impl NetTuning {
    /// Apply a network debug command, clamped to the ranges above. Other commands are ignored.
    pub fn apply(&mut self, cmd: DebugCmd) {
        match cmd {
            DebugCmd::NetBudget(kb) => {
                self.budget_bytes_per_s =
                    (kb.clamp(NET_BUDGET_MIN_KB, NET_BUDGET_MAX_KB) * 1000) as u32
            }
            DebugCmd::ChunkGap(n) => self.chunk_gap = n.clamp(1, 30) as u32,
            DebugCmd::NearRadius(n) => self.near_radius = n.clamp(2, 64) as u32,
            DebugCmd::PoseGap(n) => self.pose_gap = n.clamp(1, 10) as u32,
            DebugCmd::BurstShare(s) => self.burst_share = s.clamp(0.0, 0.5),
            DebugCmd::ChunkEncoding(e) => self.chunk_encoding = e,
            DebugCmd::BudgetOwnView(on) => self.budget_own_view = on,
            DebugCmd::GuestsCanDebug(on) => self.guests_can_debug = on,
            DebugCmd::JoinMode(m) => self.join_mode = m,
            DebugCmd::GuestSpawn(s) => self.guest_spawn = s,
            DebugCmd::MaxPlayers(n) => self.max_players = n.clamp(1, 8) as u32,
            DebugCmd::StatsEvery(n) => self.stats_every = n.clamp(10, 600) as u32,
            _ => {}
        }
    }
}

impl Tuning {
    /// Apply a debug-panel change. Every number is clamped to a sensible range. (`SimStep` is handled by the
    /// server itself: it's an action, not a setting.)
    pub fn apply(&mut self, cmd: DebugCmd) {
        match cmd {
            DebugCmd::Gravity(g) => self.planet_g = g.clamp(PLANET_G_MIN, PLANET_G_MAX),
            DebugCmd::StepUp(px) => self.step_up_px = px.clamp(0, 16),
            DebugCmd::RunSpeed(v) => self.run_speed = v.clamp(10.0, 600.0),
            DebugCmd::JumpSpeed(v) => self.jump_speed = v.clamp(10.0, 800.0),
            DebugCmd::MiningMode(m) => self.mining_mode = m,
            DebugCmd::MiningOrder(o) => self.mining_order = o,
            DebugCmd::MiningSpeed(v) => self.mining_speed = v.clamp(1.0, 2000.0),
            DebugCmd::MiningEdge(px) => self.mining_edge_px = px.clamp(0.0, 4.0),
            DebugCmd::MiningSplitSpeed(on) => self.mining_split_speed = on,
            DebugCmd::SimPause(on) => self.sim_paused = on,
            DebugCmd::SimStep => {}
            DebugCmd::SimSpeed(n) => self.sim_speed = n.min(4),
            DebugCmd::FallPx(px) => self.sim.fall_px = px.clamp(1, 16),
            DebugCmd::WaterSpread(px) => self.sim.water_spread = px.clamp(0, 32),
            DebugCmd::WaterSearch(px) => self.sim.water_search_px = px.clamp(0, 512),
            DebugCmd::Crumbs(on) => self.sim.crumbs = on,
            DebugCmd::CrumbMaxPx(px) => self.sim.crumb_max_px = px.clamp(0, 32) as usize,
            DebugCmd::CrumbDiagonalHolds(on) => self.sim.crumb_diagonal_holds = on,
            DebugCmd::PackPx(px) => self.sim.pack_px = px.clamp(1, 64) as usize,
            DebugCmd::CrumbFadeS(s) => self.sim.crumb_fade_s = s.clamp(0.0, 3600.0),
            DebugCmd::CrumbCheckTicks(n) => self.sim.crumb_check_ticks = n.clamp(1, 600) as u64,
            DebugCmd::WaterDrag(v) => self.water_drag = v.clamp(0.05, 1.0),
            DebugCmd::SwimSpeed(v) => self.swim_speed = v.clamp(0.0, 600.0),
            DebugCmd::WaterExitJump(v) => self.water_exit_jump = v.clamp(0.0, 2.0),
            DebugCmd::DunkToRearm(on) => self.dunk_to_rearm = on,
            DebugCmd::Swimming(on) => self.swimming = on,
            DebugCmd::WaterDisplace(on) => self.sim.water_displace = on,
            // At most 256, where the F5 slider stops. WHY a limit at all: water with nowhere to go (a sealed tank,
            // deep water) is looked for along each line round the box up to this far, every tick (V-0007, finding 7).
            DebugCmd::DisplaceLiftPx(px) => {
                self.displace_lift_px = px.clamp(1, DISPLACE_LIFT_MAX_PX)
            }
            DebugCmd::WaterFollowsGravity(on) => self.sim.water_follows_gravity = on,
            DebugCmd::SandBuriesPlayer(on) => self.sand_buries_player = on,
            DebugCmd::PlacedSandFalls(on) => self.placed_sand_falls = on,
            DebugCmd::HeldSand(on) => self.held_sand = on,
            DebugCmd::DisturbPx(px) => self.disturb_px = px.clamp(0, 64),
            DebugCmd::HeldSpreads(on) => self.held_spreads = on,
            DebugCmd::SandFeetPx(px) => self.sand_feet_px = px.clamp(0, 21),
            DebugCmd::SandWallPx(px) => self.sand_wall_px = px.clamp(1, 23),
            DebugCmd::FeetSinkPx(px) => self.feet_sink_px = px.clamp(0, 21),
            DebugCmd::SinkSpeed(v) => self.sink_speed = v.clamp(0.0, 600.0),
            DebugCmd::SandJumpLoss(v) => self.sand_jump_loss = v.clamp(0.0, 1.0),
            DebugCmd::StruggleBurstPx(px) => self.struggle_burst_px = px.clamp(1, 22),
            DebugCmd::StruggleGapS(s) => self.struggle_gap_s = s.clamp(0.0, 5.0),
            DebugCmd::StruggleDepthPx(px) => self.struggle_depth_px = px.clamp(1.0, 512.0),
            DebugCmd::LandingCushionPx(px) => self.landing_cushion_px = px.clamp(0.0, 22.0),
            DebugCmd::PourRadius(r) => self.pour_radius_px = r.clamp(0.0, 24.0),
            DebugCmd::PourRate(v) => self.pour_rate = v.clamp(1.0, 5000.0),
            DebugCmd::VacuumRadius(r) => self.vacuum_radius_px = r.clamp(0.0, 32.0),
            DebugCmd::VacuumRate(v) => self.vacuum_rate = v.clamp(1.0, 10000.0),
            DebugCmd::Crumble(on) => self.support.on = on,
            DebugCmd::SupportHoldPx(px) => self.support.hold_px = px.clamp(1, 64) as u32,
            DebugCmd::SupportTouchPx(px) => self.support.touch_px = px.clamp(1, 8) as u32,
            DebugCmd::HeapHolds(on) => self.support.heap_holds = on,
            DebugCmd::SupportWarnPx(px) => self.support.warn_px = px.clamp(1, 64) as u32,
            DebugCmd::SupportBudget(n) => {
                self.support.search_budget = n.clamp(0, SUPPORT_BUDGET_MAX as i64) as u32
            }
            DebugCmd::SupportFullSweep => {} // an action: the server runs it
            DebugCmd::BreakOff(on) => self.break_off = on,
            DebugCmd::GraceTicks(n) => self.grace_ticks = n.clamp(0, 60) as u32,
            DebugCmd::MaxPieces(n) => self.max_pieces = n.clamp(0, 2000) as u32,
            // Spike 1 M1 (B4): at least 32 px = 2 × a piece's top speed per tick (16 px), so a piece can't cross the
            // whole margin in one tick and reach the seam before the window moves (it was 16).
            DebugCmd::SeamMargin(px) => self.seam_margin_px = px.clamp(32, 1024),
            DebugCmd::BreakOffAtLoad(on) => self.break_off_at_load = on,
            DebugCmd::PieceSubsteps(n) => self.piece_substeps = n.clamp(1, 16) as u32,
            DebugCmd::PushSearchCells(n) => self.push_search_cells = n.clamp(0, 1_000_000) as u32,
            DebugCmd::PackFillsCell(on) => self.sim.pack_fills_cell = on,
            cmd @ (DebugCmd::NetBudget(_)
            | DebugCmd::ChunkGap(_)
            | DebugCmd::NearRadius(_)
            | DebugCmd::PoseGap(_)
            | DebugCmd::BurstShare(_)
            | DebugCmd::ChunkEncoding(_)
            | DebugCmd::BudgetOwnView(_)
            | DebugCmd::GuestsCanDebug(_)
            | DebugCmd::JoinMode(_)
            | DebugCmd::GuestSpawn(_)
            | DebugCmd::MaxPlayers(_)
            | DebugCmd::StatsEvery(_)) => self.net.apply(cmd),
            DebugCmd::Particles(c) => self.apply_particles(c),
            DebugCmd::Ship(c) => self.apply_ship(c),
            DebugCmd::PlaceIntoLiquid(p) => self.place_into_liquid = p,
            DebugCmd::ZoneRadius(n) => self.zone.radius_tiles = n.clamp(1, 16) as u32,
            DebugCmd::FarChunks(f) => self.zone.far = f,
            DebugCmd::Water(c) => self.water.apply(c), // Spike 1 M2 (`water_tuning.rs`)
            DebugCmd::Space(c) => self.apply_space(c), // Spike 1 M1: `space/tuning.rs`
        }
    }

    /// The downward pull (px/s², y down) at height `y_px` (world pixels; negative = above the world's top edge). The
    /// ONE place gravity is worked out (Spike 1 M0, V-0012 #1): players, sand particles, falling pieces and the
    /// settle/chip checks all ask here. Spike 1 M1 (A3): the planet's full pull (1 g × `planet_g`, exactly as before)
    /// up to the hold height, then fading as `space.gravity_fade` says (`space/ring.rs`). Nothing in Spike 0 flies
    /// 1,000 px above the average ground, so every Spike 0 result is unchanged.
    pub fn gravity_px_at(&self, y_px: f64) -> f64 {
        self.ring().gravity_at_y(y_px)
    }
}

impl Default for Tuning {
    fn default() -> Self {
        Tuning {
            run_speed: 100.0,
            ground_accel: 1400.0,
            ground_decel: 1800.0,
            air_accel: 900.0,
            air_decel: 400.0,
            gravity: 900.0,
            planet_g: 1.0,
            max_fall: 500.0,
            jump_speed: 225.0,
            jump_cut_speed: 90.0,
            coyote_time: 0.08,
            jump_buffer: 0.10,
            step_up_px: 5,
            mining_mode: MiningMode::Block,
            mining_order: MiningOrder::FromAir,
            mining_speed: 80.0,
            mining_edge_px: 2.0,
            mining_split_speed: true,
            mining_fringe_px: 2,
            mining_fringe_chance: 0.08,
            sim: SimTuning::default(),
            sim_paused: false,
            sim_speed: 1,
            swimming: true,
            water_drag: 0.5,
            swim_speed: 120.0,
            water_exit_jump: 1.0,
            dunk_to_rearm: true,
            displace_lift_px: 64,
            sand_buries_player: false,
            placed_sand_falls: true,
            held_sand: true,
            disturb_px: 8,
            held_spreads: false,
            sand_feet_px: 3,
            sand_wall_px: 12,
            feet_sink_px: 3,
            sink_speed: 40.0,
            sand_jump_loss: 0.5,
            struggle_burst_px: 3,
            struggle_gap_s: 0.1,
            struggle_depth_px: 48.0,
            landing_cushion_px: 6.0,
            pour_radius_px: 4.0,
            pour_rate: 240.0,
            vacuum_radius_px: 6.0,
            vacuum_rate: 600.0,
            support: SupportTuning::default(),
            break_off: true,
            grace_ticks: 6,
            max_pieces: 200,
            seam_margin_px: 128,
            break_off_at_load: true,
            piece_substeps: 4,
            push_search_cells: 65_536,
            net: NetTuning::default(),
            particles: ParticleTuning::default(),
            ship: crate::ship::ShipTuning::default(),
            place_into_liquid: PlaceIntoLiquid::PushAside,
            zone: ZoneTuning::default(),
            water: crate::WaterTuning::default(),
            space: SpaceTuning::default(),
            planet: PlanetShape::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spike 1 M1 (A3): gravity is the planet's full pull at and below the hold height (1,000 px above the average
    /// ground), bit for bit as before; continuous at the hold height; a quarter where R + h doubles; and the same
    /// everywhere with "never fades". (Failed on M0's constant gravity: the quarter was the full pull.)
    #[test]
    fn gravity_holds_then_fades_above_the_hold_height() {
        use sa_net::{GravityFade, SpaceCmd};
        let mut t = Tuning::default();
        t.apply(DebugCmd::Gravity(0.38));
        let g0 = t.gravity * t.planet_g;
        let ring = t.ring();
        let y_hold = ring.y_at(1000.0);
        for y in [2000.0, 614.4, 0.0, -385.0, y_hold] {
            assert_eq!(t.gravity_px_at(y).to_bits(), g0.to_bits(), "y {y}");
        }
        let just_above = t.gravity_px_at(y_hold - 1e-6);
        assert!((just_above - g0).abs() < 1e-6, "continuous: {just_above}");
        let twice = ring.y_at(2.0 * (ring.r + 1000.0) - ring.r);
        let quarter = t.gravity_px_at(twice);
        assert!(
            (quarter - g0 / 4.0).abs() < 1e-9,
            "a quarter: {quarter} vs {g0}"
        );
        t.apply(DebugCmd::Space(SpaceCmd::GravityFade(
            GravityFade::NeverFades,
        )));
        assert_eq!(t.gravity_px_at(twice), g0);
        t.apply(DebugCmd::Space(SpaceCmd::GravityFade(
            GravityFade::StraightLine,
        )));
        assert_eq!(t.gravity_px_at(ring.y_at(7000.0)), 0.0, "0 at hold + 6,000");
    }
    #[test]
    fn debug_commands_change_the_sand_and_water_numbers_within_limits() {
        let mut t = Tuning::default();
        t.apply(DebugCmd::FallPx(100));
        assert_eq!(t.sim.fall_px, 16, "clamped");
        t.apply(DebugCmd::CrumbFadeS(2.5));
        t.apply(DebugCmd::PackPx(40));
        t.apply(DebugCmd::SimSpeed(9));
        t.apply(DebugCmd::Swimming(false));
        t.apply(DebugCmd::PlacedSandFalls(false));
        assert!(
            !t.sim.pack_fills_cell,
            "Q-0019: packing firms crumbs, fills nothing"
        );
        t.apply(DebugCmd::PackFillsCell(true));
        assert!(t.sim.pack_fills_cell);
        assert_eq!(
            (t.sim.crumb_fade_s, t.sim.pack_px, t.sim_speed),
            (2.5, 40, 4)
        );
        assert!(!t.swimming && !t.placed_sand_falls);
        // Q-0019: generated sand held until a change within one block; falling sand doesn't spread it.
        assert!(t.held_sand && !t.held_spreads && t.disturb_px == 8);
        t.apply(DebugCmd::DisturbPx(500));
        t.apply(DebugCmd::HeldSand(false));
        t.apply(DebugCmd::HeldSpreads(true));
        assert!(!t.held_sand && t.held_spreads && t.disturb_px == 64);
    }

    #[test]
    fn debug_commands_change_the_water_lite_switches_within_limits() {
        let mut t = Tuning::default();
        assert!(
            t.sim.water_displace && t.sim.water_follows_gravity,
            "both on by default"
        );
        t.apply(DebugCmd::WaterDisplace(false));
        t.apply(DebugCmd::WaterFollowsGravity(false));
        t.apply(DebugCmd::DisplaceLiftPx(9999));
        assert!(!t.sim.water_displace && !t.sim.water_follows_gravity);
        assert_eq!(
            t.displace_lift_px, 256,
            "clamped to where the F5 slider stops"
        );
        t.apply(DebugCmd::Gravity(0.0));
        assert_eq!(t.planet_g, PLANET_G_MIN, "never 0 g");
        assert!(
            t.dunk_to_rearm && t.water_exit_jump == 1.0,
            "X-0017 defaults"
        );
        t.apply(DebugCmd::WaterExitJump(9.0));
        t.apply(DebugCmd::DunkToRearm(false));
        assert_eq!(t.water_exit_jump, 2.0, "clamped");
        assert!(!t.dunk_to_rearm);
    }

    #[test]
    fn debug_commands_change_the_sand_feel_and_tool_numbers_within_limits() {
        let mut t = Tuning::default();
        t.apply(DebugCmd::SandWallPx(99));
        t.apply(DebugCmd::SandFeetPx(5));
        t.apply(DebugCmd::SandJumpLoss(3.0));
        t.apply(DebugCmd::LandingCushionPx(2.0));
        t.apply(DebugCmd::PourRate(-5.0));
        t.apply(DebugCmd::VacuumRadius(10.0));
        assert_eq!(
            (t.sand_wall_px, t.sand_feet_px),
            (23, 5),
            "clamped to the box height"
        );
        assert_eq!(t.sand_jump_loss, 1.0);
        assert_eq!(t.landing_cushion_px, 2.0);
        assert_eq!((t.pour_rate, t.vacuum_radius_px), (1.0, 10.0));
    }

    #[test]
    fn debug_commands_change_the_crumble_numbers_within_limits() {
        let mut t = Tuning::default();
        assert_eq!(
            (t.support.on, t.support.hold_px, t.support.touch_px),
            (true, 32, 2),
            "B1 by default"
        );
        assert!(t.support.heap_holds, "A-0015: sand holds what rests on it");
        t.apply(DebugCmd::SupportHoldPx(99));
        t.apply(DebugCmd::SupportTouchPx(0));
        t.apply(DebugCmd::SupportWarnPx(40));
        t.apply(DebugCmd::SupportBudget(-5));
        t.apply(DebugCmd::HeapHolds(false));
        t.apply(DebugCmd::Crumble(false));
        assert_eq!(
            (t.support.hold_px, t.support.touch_px, t.support.warn_px),
            (64, 1, 40),
            "clamped"
        );
        assert_eq!(t.support.search_budget, 0);
        assert!(!t.support.heap_holds && !t.support.on);
        t.apply(DebugCmd::SupportBudget(i64::MAX));
        assert_eq!(t.support.search_budget, SUPPORT_BUDGET_MAX);
        assert_eq!(t.piece_substeps, 4, "V-0010 M6 default");
        t.apply(DebugCmd::PieceSubsteps(0));
        assert_eq!(t.piece_substeps, 1, "clamped: 1 = never split");
    }

    #[test]
    fn debug_commands_change_the_network_numbers_within_limits() {
        let mut t = Tuning::default();
        assert_eq!(
            (t.net.budget_bytes_per_s, t.net.chunk_gap, t.net.near_radius),
            (90_000, 3, 12),
            "the plan's defaults (G-0017)"
        );
        t.apply(DebugCmd::NetBudget(5000));
        t.apply(DebugCmd::ChunkGap(0));
        t.apply(DebugCmd::NearRadius(99));
        t.apply(DebugCmd::PoseGap(4));
        t.apply(DebugCmd::BurstShare(0.9));
        t.apply(DebugCmd::MaxPlayers(0));
        t.apply(DebugCmd::GuestsCanDebug(true));
        assert_eq!(t.net.budget_bytes_per_s, 1_000_000, "clamped to 1,000 KB/s");
        assert_eq!(
            (t.net.chunk_gap, t.net.near_radius, t.net.pose_gap),
            (1, 64, 4)
        );
        assert_eq!((t.net.burst_share, t.net.max_players), (0.5, 1));
        assert!(t.net.guests_can_debug);
        assert_eq!(t.net.stats_every, 60, "once a second");
        t.apply(DebugCmd::StatsEvery(1));
        assert_eq!(t.net.stats_every, 10, "clamped");
    }
}
