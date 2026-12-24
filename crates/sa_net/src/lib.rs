//! # sa_net: the MESSAGES between the game (server) and whoever shows it (client)
//!
//! Single-player is multiplayer with one player: even alone, the front end never changes the world directly. It
//! sends [`ClientMsg`]s (what the player is pressing and pointing at) and receives [`ServerMsg`]s (which chunks
//! changed, where everyone is). So a second player over the network (M7) only swaps the link: [`LocalLink`]
//! (in-process queues) for renet (crate `sa_link`), carrying the same messages.
//!
//! Files (M7, G-0017):
//! - this file: the messages themselves, and the settings types the debug panel sends.
//! - `codec.rs`: messages as bytes (postcard) and their exact size.
//! - `rle.rs`: run-length packing for chunk and piece pixels, and XOR deltas.
//! - `budget.rs`: the byte meter, the token bucket and the priority accumulator the outbox uses.
//! - `link.rs`: the in-process [`LocalLink`] and the two lanes ([`Channel`]) messages travel in.
//! - `particles.rs` (M4 slices 3–4): the F5 Particles tab's command and the flying-pixel dots of a `ParticleFrame`.
//! - `space.rs` (Spike 1 M1): the F5 Space tab's command (orbits, fading gravity, the lost-above line).
//!
//! **Adding messages:** new variants go at the END of an enum and old ones are never renamed or reordered, because
//! postcard writes a variant as its position (a build mismatch is caught by `Hello`, but parallel branches merge
//! more easily this way too). Spike 1 bridge (E1): `tests/enum_order.rs` checks this against the committed
//! `tests/enum_order.txt` and names any variant that moved; a new variant needs one appended line there.
//! `#[serde(default)]` on a message field does NOT let an older message shape be read: postcard isn't
//! self-describing, so only RON text (saves, presets, scripts) benefits (outside review NT-13).
//!
//! Units: world pixels, y down (as in `sa_world`).

pub mod budget;
pub mod codec;
pub mod link;
pub mod rle;

pub use link::{Channel, LocalLink, channel_of, client_channel_of};
mod room; // HS-0: the room left on a player's link, as two numbers
pub use room::Room;

use serde::{Deserialize, Serialize};

/// Goes up whenever a message changes shape. `Hello` carries it; a guest with a different number is refused.
/// 2: M4 slices 3–4 added `DebugCmd::Particles` and `ServerMsg::ParticleFrame` (on one branch), and M7 step C added
/// `DebugCmd::StatsEvery`, `ClientMsg::Inputs`, `ServerMsg::Tuning`/`Materials`/`Stats` (on another, also as 2).
/// 3: both merged (the particle variants first, then M7 step C's), so neither branch's 2 can talk to this build.
/// 4: `ParticleCmd::SettlePxPerTick` (the settle budget, after the merge).
/// 5: M5 (ships, built on its own branch as 3) merged: `PlayerInput`'s ship fields, `PlayerState`'s riding fields,
/// `DebugCmd::Ship` (appended after `StatsEvery`), `Tuning.ship`, and `ServerMsg::Seats` (a guest's empty seats).
/// WHY a new number rather than M5's 3: postcard reads fields and variants by position, so a build from either
/// branch would misread this one.
/// 6: Spike 1 M0 (G-0020): `DebugCmd::PlaceIntoLiquid` / `ZoneRadius` / `FarChunks` (appended) and the matching new
/// `Tuning` fields (`place_into_liquid`, `zone`), which change the `ServerMsg::Tuning` bytes.
/// 7: Spike 1 M2 (G-0023): `DebugCmd::Water` (appended; its commands are in `water.rs`) and the new `Tuning.water`
/// field, which changes the `ServerMsg::Tuning` bytes. M2's run 2 stayed on 7 (the branch hadn't merged yet):
/// `ServerMsg::Waves` and the new `WaterCmd` variants are all appended.
/// 8: Spike 1 M1 (G-0022, built on branch `s1-m1` beside M2, merged after it): `DebugCmd::Space` (appended after
/// M2's `Water`), `Tuning.space`, and the planet shape (`Tuning.planet`, never sent: each end sets it from its world).
/// 9: Spike 1 M1 run 2: `ServerMsg::ShipHeat` and `ClientMsg::SetTuning` (both appended), and the new `SpaceCmd`
/// settings (`LostToSpace`, `SubstepsFrom`) and `Tuning.space` fields, which change the `ServerMsg::Tuning` bytes.
/// 10: Spike 1 M3 (G-0024, branch `s1-m3`) slice A: `DebugCmd::Floating` (appended after M1's `Space`; its commands
/// are in `floating.rs`) and the new `Tuning.floating` field, which changes the `ServerMsg::Tuning` bytes.
/// 11: Spike 1 bridge run 1 (G-0025 T2): `DebugCmd::Set { key, value }` (appended after M3's `Floating`; its value
/// type is in `tune.rs`), the one command every world setting goes through from now on.
/// 12: Spike 1 M3 slice B (G-0024 B3–B4): `PlayerState.aboard` (appended: the ship a player stands aboard and their
/// feet in its frame) and the walking-aboard settings in `Tuning.floating.aboard` (the `ServerMsg::Tuning` bytes).
/// 13: Spike 1 bridge run 3 (G-0025 L5): the new `Tuning.sky` field (`sky.blocks_hold`, `sky.sand_gravity`; their
/// choice types are in `sky.rs`), which changes the `ServerMsg::Tuning` bytes (2 bytes longer).
/// 14: Spike 1 M3 run 3 (G-0024 slices C–D): the floating settings (`DensityModel` and the buoyancy and room water
/// numbers in `Tuning.floating`, the `ServerMsg::Tuning` bytes) and `FloatingCmd::Tip` / `FillRoom` (appended).
/// 15: flight track run 1 (G-0027, branch `s1-flight`): the flight model and landing helper settings appended to
/// `Tuning.space` (`space.flight_model`, `space.landing_assist…`; `FlightModel` in `space.rs`), which change the
/// `ServerMsg::Tuning` bytes.
/// 16: Spike 1 M3 run 4 (G-0024 D4–D6): `ServerMsg::ShipRooms` and `ServerMsg::RoomWater` (appended; room water on
/// every window), `FloatingCmd::OpenHole` (appended), and the flooding and aboard-water settings in
/// `Tuning.floating` (the `ServerMsg::Tuning` bytes). From 16 on, `codec.rs`'s `the_wire_matches_its_protocol_version`
/// fails when a message's bytes change without this number moving.
/// 18: Spike 1 M3 run 5b (track 5b; 17 is track 5a's): `Tuning.max_permanent_pieces` appended (the piece budget for
/// floating and orbiting pieces, wrap-up finding 3), which changes the `ServerMsg::Tuning` bytes. No message changed
/// shape (the wire hash below is the same number as 16's).
/// 19: background walls (G-0039): `ServerMsg::ChunkBack` and `ServerMsg::ShipBack` (appended: a chunk's back wall,
/// a ship's mined back wall), `PlaceTool::MineBack` / `PlaceBack` (appended: right click mines or builds the back wall;
/// `PlayerInput`'s bytes are unchanged, so recordings still read), and `Tuning.background` (appended), which changes
/// the `ServerMsg::Tuning` bytes.
/// 20: background walls part B, mining crumbs (G-0039): `ServerMsg::Collected` (appended: a guest's own collected
/// tally) and `Tuning.mining` / `Tuning.crumbs` / `floating.back_hole_rate` (appended), which change the
/// `ServerMsg::Tuning` bytes.
/// 21: fix runs 10a and 10c (22 Dec): `water.push_max_rise_px`, `floating.slope_buoyancy_px`,
/// `floating.wall_less_rooms_go` (10a) and `sky.band_headroom_rows` (10c) appended to `Tuning`, which change the
/// `ServerMsg::Tuning` bytes. No message changed shape (the wire hash is the same number as 20's). 10a merged without
/// moving this number; 21 covers both.
/// 22: gravity everywhere S2 (G-0049): `ServerMsg::Waves` carries `g` (appended: the gravity its springs stepped at,
/// 2 bytes), and `water.waves_follow_gravity` / `water.splashes_follow_gravity` appended to `Tuning.water` (the
/// `ServerMsg::Tuning` bytes). Gravity S1 (built beside it) must take 23 if it merges second.
/// 23: crumbs rumble (I-0162): `crumbs.rumble`, `rumble_px`, `rumble_radius_px`, `rumble_every_ticks` appended to
/// `Tuning.crumbs`, which changes the `ServerMsg::Tuning` bytes. No message changed shape (the wire hash is 22's).
/// 24: plan G-0045 slice 1 (one kind of body): `Tuning.bodies` appended, which changes the `ServerMsg::Tuning`
/// bytes. No message changed shape (the wire hash is 23's).
/// 25: gravity everywhere S1 (G-0049, merged after S2, the rumble and bodies slice 1): `floating.gravity_model`
/// (`FloatGravityModel`), `floating.drag_follows_gravity`, `floating.slosh_follows_gravity` and
/// `floating.depth_watch_still_s` appended to `Tuning.floating`, which change the `ServerMsg::Tuning` bytes. No message
/// changed shape (the wire hash is 22's).
/// 26: plan G-0045 slice 3 (walk aboard any big body): `bodies.aboard_max_tilt_deg` appended to `Tuning.bodies`, which
/// changes the `ServerMsg::Tuning` bytes. No message changed shape (the wire hash is 22's).
/// 27: plan G-0045 slice 4 (dig any body): `bodies.dig_crumbs` appended to `Tuning.bodies`, which changes the
/// `ServerMsg::Tuning` bytes. No message changed shape (the wire hash is 22's).
/// 28: fix run 16 (E-0088): `floating.powder_ground_px` appended to `Tuning.floating`, which changes the
/// `ServerMsg::Tuning` bytes. No message changed shape (the wire hash is 22's). The save is unaffected by this number.
/// 29: fix run 15 (E-0084, E-0090, E-0087/E-0091), built beside fix run 17: five `floating.aboard` rows,
/// `sim.water_past_players` and `sim.powder_moves_water_aside` appended, which changes the `ServerMsg::Tuning` bytes.
/// No message changed shape (the wire hash was 22's).
/// 30: fix run 17 (G-0057): six fields appended to `Tuning.floating` (`pour_rate` … `falling_water_lifts`), and
/// `RoomWaterNews` gained `covered` (the room pixels loose bodies cover, so a guest fills the host's free pixels).
/// (29 is fix run 15's, built beside it.)
/// 31: fix run 15 merged after fix run 17: both sets of `Tuning` rows together (29's and 30's), so a 29 or a 30 build
/// can't read this one's `Tuning`. The message shapes are 30's (the wire hash is 30's).
/// 34: fix run 18 (E-0100): `zone.flooding_near_ticks` appended to `Tuning.zone`, which changes the `ServerMsg::Tuning`
/// bytes. No message changed shape (the wire hash is 31's). (32 and 33 are room cargo slice 1's and I-0161 run 2 S1's,
/// built beside it: whoever merges later takes main's next number.)
/// 35: room cargo slice 1 (plan G-0056; built as 32, merged after fix run 18): `Tuning.cargo` appended (six `cargo.*`
/// rows), which changes the `ServerMsg::Tuning` bytes, and `FloatingCmd::FillCargo` appended (a client message). No
/// server message changed shape (the wire hash is 34's).
/// 37: room cargo slices 2 and 3 (plan G-0056; 36 is I-0161 run 2 S1's, built beside it: whoever merges later takes
/// main's next number): `cargo.weight`, `cargo.stand`, `cargo.collect` and `cargo.pours_out` appended to
/// `Tuning.cargo`, which changes the `ServerMsg::Tuning` bytes. No message changed shape (the wire hash is 35's).
/// 39: room cargo slice 4 (plan G-0056; 38 was I-0161 run 2 S1's while it was built beside it, and never reached
/// main): `ServerMsg::RoomCargo` appended (the grains in a body's rooms, for guests' windows).
/// 41: Spike 1 M4 slice 1 (wind and weather; 40 was I-0161 run 2 S1's while it was built beside it, and never reached
/// main): `Tuning.wind` and `Tuning.weather` appended, which changes the `ServerMsg::Tuning` bytes, and
/// `DebugCmd::Wind` appended (a client message). No server message changed shape (the wire hash is 39's).
/// 42: I-0161 run 2 slice S1 (plan G-0058, grains give way; built as 33, 36, 38 and 40): twelve `bodies.*` rows appended
/// to `Tuning.bodies` (`grains` … `fast_step_apart`), `floating.aboard.lift_headroom` and
/// `particles.heavy_sink_in_water`, which change the `ServerMsg::Tuning` bytes. No message changed shape (the wire hash
/// is 39's).
/// 45: I-0161 run 2 slice S2 (plan G-0058, knock it loose; 43 is S4's and 44 S3's, built beside it): seven `bodies.*`
/// rows appended to `Tuning.bodies` (`knock_loose` … `bounce_speed`), which change the `ServerMsg::Tuning` bytes. No
/// message changed shape (the wire hash is 39's).
/// 46: ship tests S4 (built as 43): `floating.room_water_feels_thrust`, `floating.room_water_feel_min_g` and
/// `floating.spill_covered` appended to `Tuning.floating`, which changes the `ServerMsg::Tuning` bytes, and
/// `SpaceCmd::ShipAccel` appended (a client message). No server message changed shape.
/// 47: I-0161 run 2 slice S3 (plan G-0058, water by the mass met; built as 44):
/// `floating.water_meet`, `floating.meet_speed`, `particles.splash_way` and `particles.spray_air_drag` appended, which
/// change the `ServerMsg::Tuning` bytes. No message changed shape (the wire hash is 39's).
/// 48: Spike 1 M4 slice 4b (drizzle and heavy storms): thirteen `weather.*` rows and three fields of the last change of
/// weather appended, a storm's defaults changed (160 px/s, gusts 0.4), and a picked weather has a short wire form
/// (`sa_server` `wind/on_the_wire.rs`), which change the `ServerMsg::Tuning` bytes. No message changed shape (the wire
/// hash is 39's).
/// 49: Spike 1 M4 slice 2 (the wind pushes): eight fields appended to `Tuning.wind` (`pushes` … `particles`), which
/// change the `ServerMsg::Tuning` bytes and the defaults an untouched wind stands for. No message changed shape.
/// 50: Spike 1 M4 slice 4c: `skipped_at` appended to the last change of weather, which changes the `ServerMsg::Tuning`
/// bytes once a weather was picked, and `WindCmd::SkipChange` appended (a client message). No server message changed
/// shape.
/// 51: Spike 1 M4 slice 2b (wind on foot, a raft stays a raft): four fields appended to `Tuning.wind` (`player_from` …
/// `walk_with`) and `rooms_stay_body` to `Tuning.bodies`, which change the `ServerMsg::Tuning` bytes and the defaults an
/// untouched wind stands for. No message changed shape.
/// 52: server groundwork HS-0: `ClientMsg::Hello` gained `person` (row 3), `ServerMsg::PlayerLeft` gained `tick` and
/// `Tuning.net` its positions-by-interest rows (row 6). Both messages changed shape.
pub const PROTOCOL_VERSION: u32 = 52;

// HS-0: one person, one player number, for as long as the world exists.
mod people;
pub use people::{People, PersonKey};

mod particles;
pub use particles::{ParticleCmd, ParticleDot, SplashAmount};

// Spike 1 M0: placing into water, and the simulation zone.
mod groundwork;
pub use groundwork::{FarChunks, PlaceIntoLiquid};

// Spike 1 M2 (G-0023): the water settings (model, levelling, falling; run 2: waves, currents) and wave kicks.
mod water;
pub use water::{
    CurrentPush, LevellingSpeed, WAVE_G_ONE, WaterCmd, WaterModel, WaveKick, WavesPreset,
    wave_g_q16, wave_g_to_wire,
};

// M5 (G-0019): ships' input and F5 Ship tab messages.
mod ship;
pub use ship::{ShipCmd, ShipControls};

// Spike 1 M1 (G-0022): the F5 Space tab's settings and actions (orbits, fading gravity, the lost-above line).
mod space;
pub use space::FlightModel;
pub use space::{
    DragOn, ExitRule, GravityFade, LostToSpace, ReentryHeat, SidewaysPush, SpaceCmd, SubstepsFrom,
    ThrustReference,
}; // flight track (G-0027 A): how a ship flies above the edge of space

// Spike 1 M3 (G-0024): floating, flooding and walking aboard; slice A: the test bench (a scripted ship path).
mod floating;
pub use floating::{
    AboardFrame, DensityModel, FloatingCmd, FloatingModel, JumpOff, RoomWaterNews, SeatExit,
    TestPath,
};
// Gravity everywhere S1 (G-0049): how floating feels gravity (`floating.gravity_model`).
pub use floating::FloatGravityModel;
// Room cargo (plan G-0056): the grain `FloatingCmd::FillCargo` puts in.
pub use floating::CargoGrain;
// Room cargo slice 4 (plan G-0056): the grains in a body's rooms as a guest is told them (`ServerMsg::RoomCargo`).
mod cargo_news;
pub use cargo_news::{MAX_PICTURE_PX, RoomCargoNews, cargo_from_runs, cargo_runs, picture_px};

// Spike 1 bridge (G-0025 T1–T2): one setting's value for `DebugCmd::Set`, and the choice lists the settings table and
// the F5 panel share.
mod tune;
pub use tune::{Choices, TuneValue};

// Spike 1 bridge run 3 (G-0025 L5): the sky's two world settings' choices (`Tuning.sky`).
mod sky;
pub use sky::{SkyBlocksHold, SkySandGravity};

// Background walls part B (G-0039 step 11): a player's collected crumbs (`ServerMsg::Collected`).
mod crumbs;
pub use crumbs::{Tally, TallyRow};

// Spike 1 M4: local wind sources (`DebugCmd::Wind`).
mod wind;
pub use wind::WindCmd;

/// Which player. 0 is the local (or host) player.
pub type PlayerId = u32;

/// What a player is doing this tick. Sent every tick, so a lost message only loses one tick (matters in M7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerInput {
    /// −1 = left, 0 = none, +1 = right.
    pub move_x: i8,
    /// Jump held (holding longer jumps higher, up to a limit).
    pub jump: bool,
    /// Where the mouse points, in world pixels (x may be outside the strip; the server wraps it).
    pub aim_x: f64,
    pub aim_y: f64,
    /// Dig held: chips pixels at the aim point (within reach).
    pub dig: bool,
    /// Place held: puts the selected block in the grid cell at the aim point.
    pub place: bool,
    /// Which material to place (its byte; see `sa_world::Material`).
    pub place_material: u8,
    /// What "place" does: put a whole block (default) or pour a stream of pixels (M3b test bench).
    pub place_tool: PlaceTool,
    /// What "dig" does: mine (default) or vacuum up loose sand, gravel, water and crumbs (M3b test bench).
    pub remove_tool: RemoveTool,
    // ---- M5: ships (G-0019). Appended. `#[serde(default)]` only helps RON readers (text): on the wire postcard
    //      refuses an older message shape (it isn't self-describing; NT-13), and `Hello` keeps builds apart. ----
    /// Interact pressed (E): get into a ship whose seat is within reach, or out of the one you're riding. The server
    /// acts on the press, not on holding it.
    #[serde(default)]
    pub interact: bool,
    /// Riding: the thrust key (W) is held.
    #[serde(default)]
    pub thrust: bool,
    /// Riding with key controls: −1 = tilt left (A), 0 = none, +1 = tilt right (D).
    #[serde(default)]
    pub tilt: i8,
    /// How this player steers a ship: keys (default) or facing the mouse (setting `ships.controls`).
    #[serde(default)]
    pub ship_controls: ShipControls,
}

impl PlayerInput {
    /// Background walls (G-0039): is the place key held with the mine-the-back-wall tool?
    pub fn mine_back(&self) -> bool {
        self.place && self.place_tool == PlaceTool::MineBack
    }

    /// Background walls (G-0039): is the place key held with the build-a-back-wall tool?
    pub fn place_back(&self) -> bool {
        self.place && self.place_tool == PlaceTool::PlaceBack
    }
}

/// What the "place" button does (F5 "Tools" tab). Each player picks their own; the server enforces it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaceTool {
    /// Fill the 8×8 block cell under the cursor (the normal way of building).
    #[default]
    Block,
    /// Stream the selected material from the cursor while held: pixels appear at random spots within the pour
    /// radius and fall (sand, gravel and water fall as they are; dirt and stone fall as loose crumbs).
    Pour,
    /// Background walls (G-0039; appended): mine the back wall at the cursor while held, pixel by pixel, only where
    /// the pixel in front is empty (right click's default job, setting `edit.right_click`). WHY a place tool and not
    /// a new `PlayerInput` field: the input's bytes stay as they were, so recorded inputs (replay fixtures) still read.
    MineBack,
    /// Background walls (G-0039; appended): build a back wall of the selected block in the cell at the cursor, marked
    /// BUILT (it holds up the block in front). Setting `edit.right_click` = place_background.
    PlaceBack,
}

/// What the "dig" button does (F5 "Tools" tab). Each player picks their own; the server enforces it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RemoveTool {
    /// Mine whatever is under the cursor (the normal way of digging).
    #[default]
    Dig,
    /// Suck up only things that flow (sand, gravel, water) and loose crumbs, in a radius round the cursor. Never
    /// rock, dirt or bedrock, so it can't wreck a test bench.
    Vacuum,
}

/// How digging works (an experiment Hearty asked for, 2026-12-10). Switchable live from the debug panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MiningMode {
    /// Mine the **block cell** under the cursor, a few pixels per tick (it takes time), plus random chips just
    /// outside it for texture.
    #[default]
    Block,
    /// The original: an instant round bite at the exact cursor point.
    Circle,
}

/// In block mining, which pixels of the cell go first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MiningOrder {
    /// Pixels nearest open air first: the block erodes from its exposed side inward.
    #[default]
    FromAir,
    /// From the middle of the block outward.
    FromCentre,
    /// From the cursor point outward.
    FromCursor,
}

/// How a changed chunk is sent (M7, F5 Network tab).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChunkEncoding {
    /// Always the whole chunk, run-length packed (`ChunkRle`).
    WholeOnly,
    /// The smaller of the whole chunk and an XOR delta against the copy that client already has (`ChunkDelta`).
    #[default]
    SmallerOf,
}

/// How a guest gets the world when it joins (M7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum JoinMode {
    /// Build the planet from the scenario the host sends, then receive only the chunks that changed since the start.
    #[default]
    Rebuild,
    /// Build it from the scenario too, but receive every chunk anyway (simpler; about 4 s longer at 90 KB/s).
    StreamAll,
}

/// Where a guest's player appears (M7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuestSpawn {
    /// 3 blocks to the right of the host's player, moved up out of anything solid.
    #[default]
    NextToHost,
    /// Where the scenario starts.
    ScenarioStart,
}

/// Developer commands from the debug panel (F5). Change how the game feels while playing. In multiplayer only
/// the host will be allowed to send these. Not `Copy` since the bridge (G-0025): `Set` carries a key as text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum DebugCmd {
    /// This planet's gravity, in g (1.0 = Earth).
    Gravity(f64),
    /// Largest bump (pixels) walked over without jumping.
    StepUp(i64),
    RunSpeed(f64),
    JumpSpeed(f64),
    MiningMode(MiningMode),
    MiningOrder(MiningOrder),
    /// Block mining speed, pixels per second (a block is 64 pixels).
    MiningSpeed(f64),
    /// How close (px) to a block's edge the cursor must be to mine the neighbour too (up to 4 blocks).
    MiningEdge(f64),
    /// Share the mining speed between targeted blocks (true) or mine each at full speed (false).
    MiningSplitSpeed(bool),
    // ---- Sand, water and crumbs (M3) ----
    /// Pause the sand and water simulation (true) or let it run (false).
    SimPause(bool),
    /// While paused: run the simulation for exactly one tick.
    SimStep,
    /// Simulation steps per server tick: 0 (frozen) to 4 (fast-forward). 1 = normal.
    SimSpeed(u32),
    /// Pixels sand and water can fall per tick.
    FallPx(i64),
    /// Pixels water can flow sideways per tick.
    WaterSpread(i64),
    /// Pixels a water surface looks sideways for a lower spot.
    WaterSearch(i64),
    /// Crumbs on (stray pixels left by mining fall) or off.
    Crumbs(bool),
    /// Largest island (pixels) that becomes crumbs.
    CrumbMaxPx(i64),
    /// Corner (diagonal) contact also holds pixels up.
    CrumbDiagonalHolds(bool),
    /// Landed crumbs (of 64) in one block cell needed to pack into a block.
    PackPx(i64),
    /// Average seconds a landed crumb lasts before fading (0 = never).
    CrumbFadeS(f64),
    /// Ticks between crumb checks (packing and fading).
    CrumbCheckTicks(i64),
    /// In water: speeds and gravity multiplied by this (0.5 = half).
    WaterDrag(f64),
    /// In water, holding jump swims up at this speed (px/s).
    SwimSpeed(f64),
    /// Leaving the water: the exit jump's height, × a normal jump (0–2; 1 = a normal jump). X-0017.
    WaterExitJump(f64),
    /// On (default): after an exit jump you must dunk (go fully under) before the next; meanwhile holding jump at the
    /// surface treads water. Off: the old surface bobbing, for comparing. X-0017.
    DunkToRearm(bool),
    /// Swimming on (water slows you, hold jump to swim up) or off (water does nothing to you).
    Swimming(bool),
    // ---- Water-lite (G-0014) ----
    /// On (default): players block water and push it aside, so pools rise round them. Off: water flows through you.
    WaterDisplace(bool),
    /// How far (px) a pushed-aside water pixel may go to find room (up, down or sideways).
    DisplaceLiftPx(i64),
    /// On (default): water's sideways flow and levelling follow the planet's gravity. Off: same speed everywhere.
    WaterFollowsGravity(bool),
    /// On: sand acts like rock to your body (no pushing, sinking or struggling); dig yourself out (Q-0014 A2). Off
    /// (default): sand never traps you.
    SandBuriesPlayer(bool),
    /// On (default): placed sand and gravel fall (Q-0014 C1). Off: placed powder stays put.
    PlacedSandFalls(bool),
    /// On (default; Q-0019): the planet's own sand holds until a change comes within `DisturbPx`. Off: let all of it
    /// go now (today's behaviour).
    HeldSand(bool),
    /// How close (px) a change must come to held generated sand to let it go (0 to 64; 8 = one block).
    DisturbPx(i64),
    /// On: sand that falls lets more held sand go (⚠ whole sand pockets come down). Off (default): it doesn't.
    HeldSpreads(bool),
    // ---- The player in sand (M3b, G-0013) ----
    /// Sand up to this many px deep against your side is pushed aside by your feet at full speed.
    SandFeetPx(i64),
    /// Sand this many px deep (or more) against your side stops you moving sideways.
    SandWallPx(i64),
    /// How deep (px, at 1 g) your feet sink into sand you stand on.
    FeetSinkPx(i64),
    /// How fast (px/s, at 1 g) your feet sink.
    SinkSpeed(f64),
    /// How much of a jump's speed sand takes away when you're in it up to the wall depth (0 = none, 1 = all).
    SandJumpLoss(f64),
    /// Most pixels one struggle burst lifts you, buried in sand.
    StruggleBurstPx(i64),
    /// Average pause between struggle bursts (s, at 1 g, shallow).
    StruggleGapS(f64),
    /// Each this many px of sand round you doubles the pause between bursts.
    StruggleDepthPx(f64),
    /// Extra px you sink when landing on sand at 300 px/s at 1 g (more from higher falls and heavier planets).
    LandingCushionPx(f64),
    // ---- Test bench tools (M3b) ----
    /// Pour tool: radius (px) round the cursor where pixels appear.
    PourRadius(f64),
    /// Pour tool: pixels per second.
    PourRate(f64),
    /// Vacuum tool: radius (px) round the cursor.
    VacuumRadius(f64),
    /// Vacuum tool: pixels per second.
    VacuumRate(f64),
    // ---- Crumble: what holds blocks up (M4, G-0015) ----
    /// Support tracking on (default) or off (the M3 world: nothing is checked at all).
    Crumble(bool),
    /// Rock pixels (of 64) a block needs to hold anything up (B1: 32).
    SupportHoldPx(i64),
    /// Pixels that must face each other across a shared edge to pass support that way (B1: 2).
    SupportTouchPx(i64),
    /// Sand and gravel hold up what rests on them, from below only (A-0015). Off: things on sand fall.
    HeapHolds(bool),
    /// The F6 view's yellow line: blocks held up only through blocks with fewer rock pixels than this show yellow.
    SupportWarnPx(i64),
    /// Most blocks the support search may look at in one tick before it runs a full sweep instead.
    SupportBudget(i64),
    /// Run a full support sweep now (an action, like `SimStep`).
    SupportFullSweep,
    // ---- Crumble slice 2: pieces break off and fall (G-0015) ----
    /// On (default): unsupported islands break off and fall as pieces. Off: the slice 1 world (only found, red in F6).
    BreakOff(bool),
    /// Ticks a block must stay unsupported before it breaks off (0–60; 6 = 0.1 s), so sand shuffling under a slab
    /// can't drop it.
    GraceTicks(i64),
    /// Most pieces at once (⚠ low = unsupported blocks wait in place, red).
    MaxPieces(i64),
    /// How close (px) a piece or player may come to the physics seam before the seam window moves it.
    SeamMargin(i64),
    /// On (default): strong blocks the world was loaded with unsupported (121 on seed 1, in caves) break off in the
    /// first ticks. Off: they wait until something changes next to them. Only matters before the first tick; test
    /// scripts start with it off (their own structures and the start area stay still), the game with it on.
    BreakOffAtLoad(bool),
    // ---- M4 scale review fixes (V-0010) ----
    /// Most physics substeps a tick for fast pieces (1–16; 1 = never split, pieces can pass through each other at
    /// high gravity).
    PieceSubsteps(i64),
    /// Most cells the far push-aside search looks at a tick (⚠ low = sand and water can hide inside a big piece).
    PushSearchCells(i64),
    /// Crumb packing fills the cell's air and water with the material (the M3 rule; ⚠ makes pixels). Off (default):
    /// packing only firms the crumbs where they lie.
    PackFillsCell(bool),
    // ---- Network: the byte budget and joining (M7, G-0017; F5 "Network" tab in step C) ----
    // (Merge note: the M4-fix variants above and M7's below were added on parallel branches; Hello's build check
    // refuses mixed builds, so their order on the wire only has to be the same within one build.)
    /// Bytes per second each guest may be sent, in KB (10–1,000; default 90). ⚠ Above 100 misses the Spike 0
    /// target; below ~40 far changes arrive seconds late.
    NetBudget(i64),
    /// The most often one chunk is sent to a guest, in ticks (1–30; default 3 = 20 times a second). ⚠ 1 = the
    /// smoothest sand for guests, about 3× the bytes.
    ChunkGap(i64),
    /// Chunks this close to a player (in chunks, 2–64; default 12) count as near: they go first.
    NearRadius(i64),
    /// A piece's pose goes to a guest at most every this many ticks (1–10; default 1). ⚠ Higher = jerkier pieces.
    PoseGap(i64),
    /// The share of the budget particle frames may use (0–0.5; default 0.1). ⚠ More = splashes crowd out world
    /// changes.
    BurstShare(f64),
    /// How changed chunks are sent: the whole chunk only, or the smaller of whole and XOR delta (default).
    ChunkEncoding(ChunkEncoding),
    /// Debug: apply the guest's budget to the host's own view too, to feel what a guest sees. Default off.
    BudgetOwnView(bool),
    /// Guests may change the game with F5 (default off). ⚠ On = a guest changes the host's game.
    GuestsCanDebug(bool),
    /// How a guest gets the world when it joins (default: rebuild from the scenario, then only what changed).
    JoinMode(JoinMode),
    /// Where a guest appears (default: next to the host).
    GuestSpawn(GuestSpawn),
    /// Most players at once, the host included (1–8; default 4). ⚠ Above 2 is untested (D-0008: may lag or desync).
    MaxPlayers(i64),
    // ---- M4 slices 3 and 4: settling, pixel particles, splashes (G-0015; the F5 Particles tab) ----
    // (Merge note: added on a branch parallel to M7's variants above; appended after them so M7's numbers don't move.)
    /// One of the F5 Particles tab's settings (see [`ParticleCmd`]), e.g. `Debug(Particles(Settle(false)))`.
    Particles(ParticleCmd),
    // ---- M7 step C ----
    // (Merge note: M7 step C was built beside slices 3–4 and also appended here; it goes after `Particles`, which
    // main already had, so main's numbers don't move. PROTOCOL_VERSION 3 marks the combined shape.)
    /// How often each guest is sent the host's numbers for its F3 and F5 (`ServerMsg::Stats`), in ticks (10–600;
    /// default 60 = once a second). ⚠ Low = more bytes for numbers nobody reads that fast.
    StatsEvery(i64),
    // ---- M5: ships (G-0019; the F5 Ship tab) ----
    // (Merge note: M5 was built beside M7 steps C–D and appended `Ship` right after `Particles`; it goes after
    // `StatsEvery`, which main already had, so main's numbers don't move. Scripts name variants, so only the wire
    // order changes; PROTOCOL_VERSION 5 marks it.)
    /// One of the F5 Ship tab's settings (see [`ShipCmd`]), e.g. `Debug(Ship(Thrust(1.5)))`.
    Ship(ShipCmd),
    // ---- Spike 1 M0 "Groundwork" (G-0020; appended, so every number above stays put) ----
    /// What placing a block into water does (`editing.place_into_liquid`), e.g. `Debug(PlaceIntoLiquid(Refused))`.
    PlaceIntoLiquid(PlaceIntoLiquid),
    /// The simulation zone's radius in render tiles of 512 px (`performance.zone_radius`, 1–16; default 4).
    ZoneRadius(i64),
    /// How often chunks outside every player's zone are simulated (`performance.far_chunks`), e.g.
    /// `Debug(FarChunks(FullSpeed))`.
    FarChunks(FarChunks),
    // ---- Spike 1 M2 "water that levels and waves" (G-0023; appended, so every number above stays put) ----
    /// One of the F5 Water tab's settings (see [`WaterCmd`]), e.g. `Debug(Water(Model(Spike0)))`.
    Water(WaterCmd),
    // ---- Spike 1 M1 "Up and away" (G-0022; appended AFTER M2's `Water`, so main's and M2's numbers don't move) ----
    /// One of the F5 Space tab's settings or actions (see [`SpaceCmd`]), e.g. `Debug(Space(HoldHeight(1000.0)))` or
    /// `Debug(Space(SetOrbit(2000.0, 3756.0)))`.
    Space(SpaceCmd),
    // ---- Spike 1 M3 "floating, flooding, walking aboard" (G-0024; appended AFTER M1's `Space`, so every number
    //      above stays put) ----
    /// One of M3's floating commands (see [`FloatingCmd`]): the test bench's actions now, e.g.
    /// `Debug(Floating(PutOnDeck(ship: 0, u: 0.0)))`, and the floating settings until the settings table takes them.
    Floating(FloatingCmd),
    // ---- Spike 1 bridge run 1 (G-0025 T2; appended AFTER M3's `Floating`, so every number above stays put) ----
    /// Set any world setting by its key, its path in the tuning's RON: e.g.
    /// `Debug(Set(key: "space.air_drag", value: Float(2.0)))`. The server clamps it to the settings table's range
    /// (`sa_server` `tuning_table.rs`); an unknown key or a value of the wrong kind is refused with the reason. Every
    /// variant above that sets one number is the same thing under an older name (scripts keep using them).
    Set {
        key: String,
        value: TuneValue,
    },
    // ---- Spike 1 M4 "wind and weather" (appended AFTER the bridge's `Set`, so every number above stays put) ----
    /// Local winds (see [`WindCmd`]): `Debug(Wind(AddSource(…)))`, `Debug(Wind(ClearSources))`.
    Wind(WindCmd),
}

/// Client → server. New variants go at the end (see the file header).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ClientMsg {
    /// This tick's input. Over the network the host overwrites the player id with the connection's own, so a guest
    /// can only ever move its own player.
    Input(PlayerId, PlayerInput),
    /// A debug-panel change (host only, unless F5 "guests can use F5" is on).
    Debug(DebugCmd),
    // ---- M7 ----
    /// The first message a guest sends: which build it is. A different build or protocol is refused with `Bye`.
    /// `person` (HS-0) = the key that gets this person their own player number back (`people.rs`; 0 = none).
    Hello {
        build: String,
        protocol: u32,
        person: PersonKey,
    },
    /// The guest's rebuilt planet didn't match the host's start fingerprint: send every chunk instead.
    ResyncAll,
    /// The guest is leaving.
    Bye,
    // ---- M7 step C ----
    /// A guest's input for its tick `tick` (the LAST of `inputs`) and the ticks before it, oldest first (setting
    /// `net.inputs_per_message`, default 3). WHY several: input goes on the unreliable lane, so a lost packet
    /// would lose a click that lasted one tick; the next message carries it again. The host applies only the ticks
    /// it hasn't seen (`sa_link`'s `inputs.rs`), so nothing is pressed twice.
    Inputs { tick: u64, inputs: Vec<PlayerInput> },
    /// Spike 1 M1 run 2 (C9, presets): use these feel numbers (postcard bytes of the server's `Tuning`, as in
    /// `ServerMsg::Tuning`) from now on: the F5 "Load preset" button and a scenario's `preset`. Like `Debug`: from a
    /// guest only when the host lets guests change F5 (`net.guests_can_debug`).
    SetTuning { data: Vec<u8> },
}

/// One player's state, as the server sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerState {
    pub id: PlayerId,
    /// Top-left corner of the player's box, world pixels (x wrapped into the strip).
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub on_ground: bool,
    /// +1 facing right, −1 left.
    pub facing: i8,
    // ---- M5: ships (G-0019). Appended. `#[serde(default)]` matters only for RON; on the wire an older shape is
    //      refused (postcard; NT-13), and `Hello` refuses other builds anyway. ----
    /// The ship this player is riding (its piece id), or None while walking. A rider's box is out of the world: `x`,
    /// `y` are where the seat is (so cameras follow the ship), and clients draw the rider in the seat.
    #[serde(default)]
    pub riding: Option<u32>,
    /// While riding with the thruster firing: where the thruster is, in the ship's own frame (px from the centre of
    /// its picture, y down), so clients draw the flame there. Cosmetic: the flame is never a particle.
    #[serde(default)]
    pub flame: Option<(f32, f32)>,
    /// Walking: a ship whose seat is within reach (its piece id), so E gets you in. Clients show a hint, and use it to
    /// tell "E: get in" from "E: next block" when both are on E.
    #[serde(default)]
    pub can_board: Option<u32>,
    // ---- Spike 1 M3 slice B (G-0024 B4): walking aboard. Appended. ----
    /// Walking aboard a ship (simulated in its own frame): the ship's piece id and the feet (the middle of the box's
    /// bottom edge) in the ship's own frame, px from the middle of its picture (u right, v down). Clients draw the
    /// player at THEIR OWN smoothed pose of that ship, so a player never jitters against a deck on another screen.
    /// `x`, `y` still hold the projected world spot (cameras, anything older). None on the planet or riding.
    #[serde(default)]
    pub aboard: Option<(u32, f32, f32)>,
}

/// Server → client. New variants go at the end (see the file header).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ServerMsg {
    /// A chunk changed: here are all its 4,096 bytes. **No longer sent** (M7 sends [`ServerMsg::ChunkRle`] or
    /// [`ServerMsg::ChunkDelta`]); kept so the message numbers don't move.
    Chunk { cx: i64, cy: i64, cells: Vec<u8> },
    /// Players' states after a tick, and the tick number. The host's own window gets everyone; a guest gets itself and
    /// whoever is due (HS-0: near players every tick, far ones less often).
    Players {
        tick: u64,
        players: Vec<PlayerState>,
    },
    /// A piece broke off (M4 slice 2): its pixels (`w` × `h` bytes, row by row, 0 = empty), the world pixel its
    /// top-left came from (so it keeps its look), and where it is now. Sent once; then only its pose moves. In
    /// memory `cells` are plain bytes; on the wire they're run-length packed (M7, V-0010 M5).
    PieceAdded {
        id: u32,
        w: i64,
        h: i64,
        #[serde(with = "codec::rle_bytes")]
        cells: Vec<u8>,
        origin: (i64, i64),
        pose: PiecePose,
    },
    /// Where the pieces that moved this tick are now.
    PiecePoses { tick: u64, poses: Vec<PiecePose> },
    /// A piece is gone (slice 3 turns resting pieces back into pixels; they arrive as ordinary chunk changes).
    PieceRemoved { id: u32 },
    // ---- M7 (G-0017) ----
    /// A whole chunk, run-length packed (`rle::encode` of its 4,096 bytes): the first time a chunk goes to a client,
    /// or when that's smaller than a delta.
    ChunkRle {
        cx: i64,
        cy: i64,
        #[serde(with = "codec::bytes")]
        data: Vec<u8>,
    },
    /// A chunk as a change from the copy this client already has (`rle::encode_xor`): XOR it onto that copy.
    ChunkDelta {
        cx: i64,
        cy: i64,
        #[serde(with = "codec::bytes")]
        data: Vec<u8>,
    },
    /// You've joined: who you are and how to build the world (boxed: it's big, and every other message is small).
    Welcome(Box<Welcome>),
    /// Another player joined.
    PlayerJoined { id: PlayerId },
    /// A player left, after tick `tick` (HS-0). Only this says so: a player missing from [`ServerMsg::Players`] is just
    /// not due. WHY the tick: positions travel on the other lane, so an older one can arrive after this (it is
    /// ignored), and this can arrive after the player has come back (then it is).
    PlayerLeft { id: PlayerId, tick: u64 },
    /// The host is closing the connection, and why ("a different build", "the host has left").
    Bye(String),
    // ---- M4 slices 3–4 (G-0015) ----
    // (Merge note: added on a branch parallel to M7's variants above; appended after them so M7's numbers don't move.)
    /// Every flying pixel particle after this tick (M4 slices 3–4): sent each tick while there are any, and once more
    /// (empty) when the last one has landed. Landed particles arrive as ordinary chunk changes. It goes through each
    /// player's outbox on the fast channel: the local player gets every one; a guest gets them inside
    /// `burst_share` of its byte budget, and one older than 6 ticks is dropped (purely cosmetic: the real result
    /// arrives as chunk changes). TODO(G-0017): replace with `Burst` events (area, spread, seed, count) that clients
    /// animate themselves.
    ParticleFrame { tick: u64, dots: Vec<ParticleDot> },
    // ---- M7 step C ----
    // (Merge note: built beside slices 3–4 and appended after `ParticleFrame`, which main already had.)
    /// The host's feel numbers (`sa_server::Tuning`, everything F5 changes) as postcard bytes: on joining and after
    /// every F5 change, so a guest's F5 shows the host's numbers (read-only). WHY bytes, not the type: `sa_server`
    /// depends on this crate, so this crate can't name it; both ends are the same build (`Hello` checks).
    Tuning {
        #[serde(with = "codec::bytes")]
        data: Vec<u8>,
    },
    /// The host's materials table as text (RON, as in data/materials.ron), after the host reloaded it.
    Materials(String),
    /// The host's numbers for a guest's F3 line (F5 "stats every", default once a second).
    Stats(HostStats),
    // ---- M5 + M7 merge ----
    /// Every ship's seat (M5): (the ship's piece id, the seat's middle in the ship's own frame: px from the centre of
    /// its picture, y down), so a guest draws an empty seat too (the host's window reads its server's ships). Sent
    /// when a guest joins and whenever the list changes (a ship made or gone: a scenario, a loaded save). World lane:
    /// it rarely changes and must not be lost.
    Seats(Vec<(u32, f32, f32)>),
    // ---- Spike 1 M2 run 2 (G-0023 D3) ----
    /// This tick's wave kicks (`water::WaveKick`): every window runs the same surface springs from them (whole
    /// numbers, so every copy matches) and draws the waves itself; nothing in the world depends on them. Sent only
    /// on ticks with kicks, on the fast lane like particle frames: a guest gets them inside `burst_share`, and one
    /// older than 6 ticks is dropped (waves are looks).
    /// Gravity everywhere S2 (PROTOCOL_VERSION 22): `g` is the gravity this tick's springs stepped at, in 1/2,048 g
    /// (`water::wave_g_to_wire`; 2,048 = 1 g, also whenever `water.waves_follow_gravity` is off). Every window steps
    /// at the message's g, never at its own copy of the tuning, so a guest that hears of an F5 gravity change a tick
    /// late still steps the same springs as the server (2 bytes a message).
    Waves {
        tick: u64,
        kicks: Vec<WaveKick>,
        g: u16,
    },
    // ---- Spike 1 M1 run 2 (G-0022 C5) ----
    /// Ships whose re-entry heat changed: (the ship's piece id, heat 0–255 = cold–as hot as it gets). Sent at most
    /// every 6 ticks for the ships whose heat moved by 1/255 or more, and every hot ship to a guest that has just
    /// joined. A guest draws the glow and the gauge from it (the host's window reads its server). World lane.
    ShipHeat(Vec<(u32, u8)>),
    // ---- Spike 1 M3 run 4 (G-0024 D6) ----
    /// A ship's rooms (its holds and cabin, `sa_sim::rooms`), so a guest can draw the water in them: the ship's piece
    /// id, its picture's size, and the room map (one room id per pixel, row by row, 0 = in no room) as runs of
    /// (id, how many) (`sa_sim::rooms::map_runs`: a few hundred bytes). Sent when a ship is made, when its hull is cut
    /// (a hole joins a room), and to a guest that has just joined. World lane: rarely sent, must not be lost.
    ShipRooms {
        ship: u32,
        w: u16,
        h: u16,
        runs: Vec<(u16, u32)>,
    },
    /// Ships whose room water changed (counts, or the lagged "down" it lies along): at most every 4 ticks a ship, and
    /// every ship with water to a guest that has just joined. World lane: room water is matter, not a look.
    RoomWater {
        tick: u64,
        ships: Vec<floating::RoomWaterNews>,
    },
    // ---- Background walls (G-0039) ----
    /// A chunk's back wall changed (mined, built) or differs from the one a guest rebuilt from the scenario: all its
    /// 4,096 background bytes, run-length packed (`rle::encode`). Sent with the chunk's ordinary news, only for chunks
    /// whose back wall was ever written (the natural back wall every window works out from the seed itself).
    ChunkBack {
        cx: i64,
        cy: i64,
        #[serde(with = "codec::bytes")]
        data: Vec<u8>,
    },
    /// A ship's mined back wall (background walls, G-0039): every room pixel of the ship (its picture, px from the
    /// top-left) whose back wall is gone. Sent whole when it changes, and to a guest when it joins. The host's own
    /// window reads its server.
    ShipBack { ship: u32, holes: Vec<(u16, u16)> },
    // ---- Background walls part B: mining crumbs (G-0039 step 11) ----
    /// This guest's own collected tally (crumbs pulled in, by material), whole, whenever it changes and when it
    /// joins. Only the guest it belongs to is sent it; the host's own window reads its server.
    Collected(crumbs::Tally),
    // ---- Room cargo slice 4 (plan G-0056; appended) ----
    /// Bodies whose room cargo (grains lying in their rooms) changed, each as its whole cargo grid in runs
    /// (`RoomCargoNews`; empty runs = it holds none now): sent with the room water news, at most every 4 ticks and
    /// only when something moved, and every body holding grains to a guest that has just joined. `tick` is the host's.
    /// World lane: cargo is matter (it weighs, you stand on it), not a look.
    RoomCargo {
        tick: u64,
        bodies: Vec<cargo_news::RoomCargoNews>,
    },
}

/// What a guest's F3 shows about the host (M7 step C, `ServerMsg::Stats`): what the host's outbox is doing for
/// this guest, and how busy the host's simulation is. Whole numbers only, so the message stays small (~30 B).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostStats {
    /// The host's tick when this was made.
    pub tick: u64,
    /// Bytes the host sent this guest in the last second, the most in any second so far, and the budget.
    pub sent_per_s: u32,
    pub peak_per_s: u32,
    pub budget_per_s: u32,
    /// Chunks still waiting to go to this guest, and the oldest wait in ticks.
    pub waiting_chunks: u32,
    pub oldest_wait: u32,
    /// The host's sand simulation: chunks awake, its time in the last tick (µs), pixels moved.
    pub active_chunks: u32,
    pub sim_us: u32,
    pub moved_px: u32,
    /// Falling pieces on the host, and how many are still moving.
    pub pieces: u32,
    pub pieces_awake: u32,
    /// Players in the game (the host included).
    pub players: u32,
}

/// What a guest needs to start (M7): its player, and how to build exactly the host's planet as it started.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Welcome {
    /// Your player id (the host is 0; guests 1, 2… in join order).
    pub player: PlayerId,
    /// The host's tick now.
    pub tick: u64,
    /// The scenario's name and its whole text (RON), so the guest needs no scenario file of its own.
    pub scenario_name: String,
    pub scenario: String,
    /// The host's materials table as text (RON, as in data/materials.ron).
    pub materials: String,
    /// The fingerprint of the host's world as it started. The guest builds the planet from the scenario and compares;
    /// if they differ it asks for every chunk (`ResyncAll`).
    pub start_fingerprint: u64,
    /// How many chunks and pieces are queued to catch this guest up (for its "Joining… %" line).
    pub catch_up_chunks: u32,
    pub catch_up_pieces: u32,
}

/// Where one falling piece is (M4 slice 2): the centre of its pixel picture in world pixels (x wrapped into the
/// strip, y down) and how far it has turned (radians, clockwise on screen).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PiecePose {
    pub id: u32,
    pub x: f64,
    pub y: f64,
    pub angle: f64,
}
