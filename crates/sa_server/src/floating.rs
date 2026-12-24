//! # Floating, flooding and walking aboard (Spike 1 M3, plan G-0024)
//!
//! **What it's for.** M3 makes boats behave like boats and lets a player stand on one: you walk on a ship that slides
//! and rolls without slipping (simulated in the ship's own frame), planks float and stone sinks, and a ship's rooms
//! hold water that comes in through holes, so a holed boat lists and sinks. Every new rule sits behind the
//! `floating.model` setting (Spike 1 · Spike 0): with Spike 0 the game runs exactly as it did before M3.
//!
//! **Slice A (groundwork: nothing Hearty sees changes).** This folder holds:
//! - `tuning.rs`: `tuning.floating`, M3's world settings: `model` (Spike 1 · ⚠ Spike 0), which slices B–E read (the
//!   harness flag `--floating-model spike0` sets it); slice B adds `aboard` (walking aboard a ship).
//! - `test_path.rs`: the test bench. A script drives the scenario's first ship along a scripted path (spike 004's:
//!   hover, slide at 300 px/s, roll ±20°) and puts player 0 on its roof, so walking on a moving deck can be checked
//!   without a pilot. The script that does it, `walk-on-moving-ship`, passes since slice B.
//!
//! **Slice B (walking aboard, P8; never pinning a ship, PH-02).** `aboard_tick.rs`: a player standing on a ship is
//! moved into the ship's own frame (`place.rs` `transfer`) and walks on its own cells (`player/aboard.rs`); their box
//! in the physics world glides every substep, ignores what they stand on and weighs on it (`physics/players.rs`).
//!
//! **Slice C (density and buoyancy, P7's first half).** `loose.rs`: blocks a scenario drops in as pieces;
//! `waterline.rs`: the water's surface just beside a body; `buoyancy.rs` (`floating_before_physics`, before the
//! physics step): how much of each piece is under water, handed to the force pass (`physics/float.rs`), and which
//! pieces are afloat (they don't settle into blocks); `actions.rs`: `Tip`. A mixed piece's mass comes from its
//! pixels (`physics/mass.rs`).
//!
//! **Slice D (rooms and room water, P7's second half; run 3: D1–D3).** `rooms.rs`: each ship's rooms, found when
//! it's made (`sa_sim::rooms`, the region engine's second Rule) and put in the pieces' mask so world water keeps out
//! (`crumble/rooms_mask.rs`); `room_water.rs`: the water inside them, laid out deepest-first under the lagged roll
//! and weighing on the ship.
//!
//! **Run 4 (D4–D6).** `flooding.rs`: water in and out through a ship's openings (holes, doorways, between rooms);
//! `actions.rs` gains `OpenHole` (cut a block out of a hull: the scripts' hole until slice E digs ships);
//! `room_news.rs`: guests are told each ship's room map and room water, so every window draws it.
//!
//! ```text
//!  Server::handle  Debug(Floating(TestPath / PutOnDeck))  ──► floating_action: remembered in `FloatingState`
//!  Server::tick    … players move ─► ships_drive ─► floating_test_bench (here) ─► the physics step …
//!                  floating_test_bench: a path running? set the first ship's pose and speed for this tick;
//!                                       a PutOnDeck waiting? player 0 onto its roof, standing still
//! ```
//!
//! Coming in later slices (the plan's build order): the player in a ship's own frame (`player/aboard.rs`), buoyancy
//! and water drag (`physics/float.rs`), a ship's rooms and the water in them (`sa_sim` `rooms.rs`).

mod test_path;
// The floating settings in `Tuning` (A5): `floating/tuning.rs`.
mod tuning;
pub use tuning::FloatingTuning;
// Slice B: walking aboard, the server's side (handovers, the player boxes, stepping a player aboard).
mod aboard_tick;
pub use aboard_tick::AboardStats;
pub(crate) use aboard_tick::{
    aboard_weight_kg, player_boxes, step_player, with_world_view, world_copy,
};
#[cfg(test)]
mod aboard_tests;
// Fix run 15 (E-0084): crumbs a bobbing ship carries into a player aboard are pushed out, not climbed.
mod aboard_crumbs;
// Room cargo (plan G-0056): crumbs pushed out of an aboard player may go into the ship's rooms as cargo.
mod aboard_cargo;
// Slice C (C0): loose pieces a scenario drops in at the start (`floating/loose.rs`).
mod loose;
// Slices C–D: the test bench's one-off actions, Tip (C5) and FillRoom (D3) (`floating/actions.rs`).
mod actions;
// Slice C (C2): the waterline beside a body, read from the water just outside it (`floating/waterline.rs`).
mod waterline;
// Slice C (C3–C4): which pieces water holds up and how much, before each physics step (`floating/buoyancy.rs`).
mod buoyancy;
pub use buoyancy::{FloatInfo, FloatingStats, WATER_DRAG_PER_S};
#[cfg(test)]
mod float_tests;
// Slice D (D1): each ship's rooms, found when it's made and kept (`floating/rooms.rs`).
mod rooms;
// Slice D (D3): water inside a ship's rooms, that weighs and slops (`floating/room_water.rs`).
mod room_water;
// Run 4 (D4): water in and out of rooms through a ship's openings (`floating/flooding.rs`).
mod flooding;
pub use flooding::{FloodStats, ONE_G_PX, RoomFlow};
// Run 4 (D6): telling guests about ships' rooms and their water (`floating/room_news.rs`).
mod room_news;
// Room cargo slice 4 (plan G-0056): telling guests about the grains in rooms (`floating/cargo_news.rs`).
mod cargo_news;
pub use cargo_news::CargoNewsStats;
// Spike 1 M3 run 5b (F2): ships' rooms and room water in saves (`!floating`, `floating/snapshot.rs`).
mod snapshot;
// Run 5a (E0): digging holes in ships' hulls (`floating/dig.rs`).
mod dig;
pub use dig::ShipDigStats;
// Run 5a (E2): sinking, and the switch that stops it (`floating/sinking.rs`).
mod sinking;
// Run 6a (E-0026): a slow floating body's own splash makes no waves, so a resting harbour falls asleep
// (`floating/own_splash.rs`).
mod own_splash;
// Fix run 8 (E-0041, E-0034): water standing on floating ships' decks, for logs and checks (`floating/deck_water.rs`).
mod deck_water;
// Fix run 9 (E-0047, E-0051): how high a floating body's pushed-aside water may go (`floating/beside_ceiling.rs`).
mod beside_ceiling;
// Fix run 10a (E-0051/E-0065): the player's push reads the same sea surface (`water.rs` `sea_ceiling`).
pub(crate) use beside_ceiling::{sea_surface_open, sea_top_at};
// Gravity everywhere S1 (G-0049, detector #15): a floating body resting at the wrong depth for its weight
// (`floating/depth_watch.rs`; watching only).
mod depth_watch;
pub use depth_watch::DepthOff;
// Gravity everywhere S1: a change of gravity or of the gravity model wakes the sleeping floating bodies
// (`floating/gravity_change.rs`).
mod gravity_change;
// Fix run 13 (item A): reading one world column a chunk at a time, for the sea-top scan (`floating/column_read.rs`).
mod column_read;
// Plan G-0045 slice 2 (one kind of body): rooms by shape for any enclosed body (`floating/body_rooms.rs`).
mod body_rooms;
pub use body_rooms::RoomFinderStats;
// Plan G-0045 slice 2: chips and crushing through the rooms' dig rule, and wet settling (`floating/body_settle.rs`).
mod body_settle;
// Plan G-0045 slice 3: walking aboard any big body; settling hands you back (`floating/aboard_bodies.rs`).
mod aboard_bodies;
// Plan G-0045 slice 4: digging any body: crumbs, a body dug to nothing, parts (`floating/body_dig.rs`).
mod body_dig;
pub use body_dig::bitmap_parts;
// Fix run 17 (E-0093, E-0094): water pouring into a room through an opening that faces up, and out through one that
// faces down (`floating/pour.rs`).
mod pour;
// Fix run 17 (E-0096): the room pixels loose bodies cover, and bodies floating in room water (`floating/room_space.rs`).
mod room_space;
pub use room_space::RoomSpaceStats;
// Room cargo (plan G-0056 slice 1): loose grains that reach a room's opening fall in and lie on its floor
// (`floating/room_cargo.rs`, the grid itself in `sa_sim::cargo`).
mod room_cargo;
pub use room_cargo::{BodyCargo, CargoStats};
// Plan G-0056 (the save part of slice 2): room cargo in the save's `!cargo` section.
mod cargo_snapshot;
// Ship tests S4: the pull a body's room water and cargo lie along, thrust and braking included (`floating/room_down.rs`).
mod room_down;
pub use room_down::RoomDownStats;

use crate::Server;
use sa_net::FloatingCmd;
use std::collections::BTreeMap;

/// What M3's floating code keeps between ticks. Not saved: like the F5 panel's actions, a test path is part of a
/// test, not of the world; and slice B's felt accelerations are worked out again from the ships' motion.
#[derive(Clone, Debug, Default)]
pub(crate) struct FloatingState {
    /// The scripted path the scenario's first ship follows (None = no path: the physics moves it).
    path: Option<test_path::PathRun>,
    /// A `PutOnDeck` (ship number, u) waiting for the next tick's test bench step.
    put_on_deck: Option<(u32, f64)>,
    /// Slice B: each ship's accelerations as a player aboard feels them (smoothed), by piece id.
    felt: BTreeMap<u32, aboard_tick::Felt>,
    /// Slice B: each ship's frame last tick, so players aboard a ship that has just gone can be moved off it.
    last_frames: BTreeMap<u32, crate::place::Frame>,
    /// Slice B: walking aboard's work numbers.
    stats: AboardStats,
    /// Slice C (C0): the scenario's loose pieces, in the order it listed them (`floating/loose.rs`).
    loose: Vec<u32>,
    /// Slice C (C5): a `Tip` (ship number, degrees) waiting for the next tick's test bench step (`floating/actions.rs`).
    tip: Option<(u32, f64)>,
    /// Slice C (C3): what the floating step found for each piece touching water this tick, each one's waterline
    /// last tick (a move of a pixel or more wakes it), and the work numbers (`floating/buoyancy.rs`).
    bodies: BTreeMap<u32, buoyancy::FloatInfo>,
    last_waterline: BTreeMap<u32, f64>,
    float_stats: buoyancy::FloatingStats,
    /// Fix run 10a (E-0058): each floating piece's angle last tick and its recent net turn (radians, signed, fading
    /// over about 10 s), for the flight log and detector #12 (`floating/buoyancy.rs` `watch_turns`). Watching only.
    /// Fix run 11 (E-0070/E-0071): and the ticks since a player last touched it (turning a player causes isn't counted).
    turns: BTreeMap<u32, (f64, f64, u32)>,
    /// Slice D (D1): each ship's rooms, by piece id (`floating/rooms.rs`).
    rooms: BTreeMap<u32, sa_sim::rooms::ShipRooms>,
    /// Slice D (D3): each ship's room water, by piece id (`floating/room_water.rs`).
    water: BTreeMap<u32, room_water::ShipWater>,
    /// Run 4 (D4): flooding's work numbers and each ship's rooms' last tick (`floating/flooding.rs`).
    flood: flooding::FloodState,
    /// Run 4 (D6): what the guests were last told about each ship's rooms and room water (`floating/room_news.rs`).
    news: room_news::RoomNewsState,
    /// Run 5a (E0): each player's dig into a ship in progress, and digging ships' numbers (`floating/dig.rs`).
    digs: BTreeMap<sa_net::PlayerId, dig::ShipDig>,
    dig_stats: dig::ShipDigStats,
    /// Fix run 7 (E-0032): players who have just left a ship through one of its openings, by player: the ship. They
    /// can't come aboard it through an opening again until they've moved out of the opening's reach (the hysteresis
    /// that stops a swimmer dropping out of a hole from being handed back and forth every tick).
    left_through: BTreeMap<sa_net::PlayerId, u32>,
    /// Gravity everywhere S1 (detector #15): how long each floating body has been still (`floating/depth_watch.rs`).
    /// Watching only.
    depth_still: BTreeMap<u32, depth_watch::StillFor>,
    /// Gravity everywhere S1: the planet's gravity and the gravity model last tick (None before the first), so a
    /// change wakes the sleeping floating bodies (`floating/gravity_change.rs`).
    gravity_key: Option<gravity_change::GravityKey>,
    /// Plan G-0045 slice 2: the room finder's memory: bodies checked, and the queue (`floating/body_rooms.rs`).
    finder: body_rooms::RoomFinder,
    /// Fix run 17 (E-0096): each ship's room pixels free of loose bodies this tick, for ships some body covers
    /// (`floating/room_space.rs`), and its numbers.
    space: BTreeMap<u32, room_space::RoomSpace>,
    space_stats: room_space::RoomSpaceStats,
    /// Fix run 17 (E-0097): water columns beside floating bodies read dry because their water was falling, since the
    /// start (a `Cell` because the floating pass reads the water through `&self`; `FloatingStats::falling_dry_columns`).
    falling_dry: std::cell::Cell<u64>,
    /// Room cargo (plan G-0056 slice 1): each body's cargo grid (made when its first grain arrives), the grains
    /// waiting at openings, and the numbers (`floating/room_cargo.rs`).
    cargo: room_cargo::CargoState,
    /// Ship tests S4 (`floating/room_down.rs`): which way each body's room water and cargo lie, the numbers for the
    /// logs, and a script's steady push on a ship.
    downs: BTreeMap<u32, room_down::RoomDown>,
    down_stats: room_down::RoomDownStats,
    test_push: Option<room_down::TestPush>,
}

impl Server {
    /// Do one floating action (`TestPath`, `PutOnDeck`; see `sa_net`'s `floating.rs`). Both wait for the next tick's
    /// [`Server::floating_test_bench`], so they happen at the same point of the tick as the path itself.
    pub(crate) fn floating_action(&mut self, c: FloatingCmd) {
        match c {
            FloatingCmd::TestPath(shape) => self.floating.path = test_path::PathRun::start(shape),
            FloatingCmd::PutOnDeck { ship, u } => self.floating.put_on_deck = Some((ship, u)),
            FloatingCmd::Tip { ship, deg } => self.floating.tip = Some((ship, deg)),
            FloatingCmd::FillRoom { ship, room, px } => self.fill_room(ship, room, px),
            FloatingCmd::OpenHole { ship, bx, by } => self.open_hole(ship, bx, by), // run 4 (D4)
            // Room cargo (plan G-0056 slice 1): grains straight into a room (`floating/room_cargo.rs`).
            FloatingCmd::FillCargo {
                ship,
                room,
                grain,
                px,
            } => self.fill_cargo(ship, room, grain, px),
            FloatingCmd::Model(_) => {} // a setting, not an action (`Tuning::apply`, `floating/tuning.rs`)
        }
    }

    /// The test bench's step of the tick (after `ships_drive`, before the physics step): the scripted path sets the
    /// first ship's pose and speed, then a waiting `PutOnDeck` puts player 0 on that ship's roof. Nothing happens
    /// unless a script asked for it, so every other script runs exactly as before.
    pub(crate) fn floating_test_bench(&mut self) {
        let placed = self.drive_test_path();
        if let Some((ship, u)) = self.floating.put_on_deck.take() {
            self.put_on_deck(ship, u, placed);
        }
        self.apply_tip(); // slice C (C5): a waiting Tip turns a ship (`floating/actions.rs`)
    }
}
