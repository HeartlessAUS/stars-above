//! # Crumble: islands break off, fall as pieces, and push sand and water aside (M4 slice 2)
//!
//! **What it's for.** The support check (`sa_sim::support`, slice 1) finds strong blocks that nothing holds up any
//! more. This file makes them FALL: once a block has stayed unsupported for the grace time, its whole island breaks
//! off. The island's rock pixels are MOVED out of the world into a piece's own bitmap (`piece.rs`), never copied, so
//! not one pixel is made or lost; sand and water in those blocks stay in the world and fall by themselves. The piece
//! becomes a Rapier body (`physics.rs`) that falls, tumbles and lands. Pieces stay pieces after landing until slice 3
//! turns them back into pixels.
//!
//! ```text
//!  support says "unsupported" ──► waited grace_ticks? ──► group into islands (linked blocks)
//!          │ no: wait                                         │
//!          ▼                                                  ▼
//!   (sand shuffling under a slab                rock pixels move into a bitmap; the world there is air;
//!    for a tick can't drop it)                  the sand simulation wakes round it; terrain colliders update
//!                                                             │
//!                                                             ▼
//!   every tick:  Rapier step ──► each piece's FOOTPRINT (the world pixels it covers) ──► sand and water treat it
//!                as solid; any sand or water inside it is pushed to the nearest free spot; a player caught inside
//!                is moved out; the client gets the new poses
//! ```
//!
//! **One tick, in order** (called from `Server::tick`): [`Crumble::step`] before the sand simulation (Rapier step,
//! footprints, pushing out), [`Crumble::break_off`] after the support check (the terrain colliders catch up with every
//! chunk that changed this tick, then new pieces), and [`Crumble::messages`] (what the clients need to know).
//!
//! **Finding islands cheaply.** A block can only turn unsupported in a support search that started next to a block
//! that changed, so every new island has a block within one block of a chunk that changed this tick: only those are
//! looked at (after a full sweep, the whole planet is). From there the island is followed along the support links.
//!
//! **Pushing aside** (`find_room`): a sand, gravel, water or crumb pixel inside a footprint goes sideways out of the
//! footprint and then up through loose stuff to the first free spot (it piles up beside the piece, like the rim of a
//! crater), or straight up if that's nearer; at most [`PUSH_REACH_PX`] away; never into another piece or a player.
//! Every move is a swap. A pixel with nowhere to go stays (slice 4 turns these into splashes).

use crate::meet::Thrown; // I-0161 run 2 S3
use crate::particles::{Particle, Spawn};
use crate::physics::{Physics, PhysicsStats, SeamBody};
use crate::piece::{Bitmap, Pose, bounds, footprint};
use crate::place::Places;
use crate::player::{PLAYER_H, PLAYER_W, Player, box_blocked, box_in_piece};
use crate::splash::SplashRule;
use crate::tuning::Tuning;
use sa_net::{PiecePose, ServerMsg};
use sa_sim::{PixelMask, Sim, Support, SupportKind};
use sa_world::{
    BLOCK_PX, BLOCKS_PER_CHUNK, Behaviour, LOOSE, Material, MaterialTable, World, WorldSize,
    is_held,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

mod chips;
mod crush;
mod displace;
// Spike 1 M0 (A2): placing a block into water pushes the water out with the same search a sinking piece uses.
pub(crate) use displace::homes_outside_block;
mod settle;
// Pieces and break-off's memory in a save (M6): `crumble/snapshot.rs`.
mod snapshot;
// Bodies built whole rather than broken off: M5's ship and crate (`crumble/bodies.rs`).
mod bodies;
// Spike 1 M3 (D2): ships' room pixels in the mask beside their hulls (`crumble/rooms_mask.rs`).
mod rooms_mask;
// What a piece is and what it may do (Spike 1 M3 A4): `crumble/kind.rs`.
mod kind;
// Spike 1 M3 run 5b (finding 3, Q-0032 option 1): floating and orbiting pieces' own budget.
mod budget;
// Fix run 8 (E-0041): water a floating body pushes aside goes out beside it, never up through it.
mod beside;
pub use kind::BodyKind;
// Plan G-0045 (one kind of body, slice 1): rooms, walking aboard and digging decided in one place.
mod caps;
pub use caps::BodyCaps;
// I-0161 run 2 S1 (plan G-0058): what a fast body pays for the grains it meets, flung grains, the momentum ledger.
#[cfg(test)]
mod dive_tests; // I-0161 run 2 S3: bodies thrown into a pool, through the real tick (`meet.rs`)
mod plough;
pub use plough::{PloughCounts, PloughEvent, PloughLedger, ThrownSum};
// I-0161 run 2 S2 (plan G-0058, "knock it loose"): small settled debris remembered, and broken off again by a fast body.
mod knock;
pub use knock::{KnockBlocked, KnockCounts, KnockEvent};
// HS-0: who made each body and who touched it last.
mod authors;
pub use authors::{Authors, CameLoose, How, Touch};

pub(crate) use settle::Motion;

/// How far (px) a sand or water pixel inside a piece may be pushed to find room.
pub const PUSH_REACH_PX: i64 = 64;

/// A piece whose centre is this far (px) below the bottom of the world is LOST: something let it fall through the
/// ground. It's frozen at its last pose inside the world and counted in [`CrumbleStats::lost_pieces`] (review V-0010,
/// H1). Not a setting: it's a safety net for a bug, not a feel number; 64 px is one chunk, far enough that a piece
/// resting on bedrock is never caught by it.
pub const LOST_BELOW_PX: f64 = 64.0;

/// How far (px) a player caught inside a piece may be moved to get them out.
const UNSTICK_REACH_PX: i64 = 32;

/// Rapier mass per square metre for a pixel of density 1 (water): a block of stone (2.6) is then about 2.6 kg, the
/// physics bench's scale (2 kg a block). Only the ratios matter (heavy pieces push light ones). Spike 1 M3 (C1): the
/// per-material masses (`physics/mass.rs`) and buoyancy (`physics/float.rs`) use the same scale.
pub(crate) const MASS_PER_DENSITY: f32 = 4.0;

/// A falling piece: its pixels, where they came from, and where it is now.
#[derive(Clone, Debug)]
pub struct Piece {
    pub id: u32,
    pub bitmap: Bitmap,
    /// The world pixel the bitmap's top-left came from (the client uses it so the piece keeps its look).
    pub origin: (i64, i64),
    pub pose: Pose,
    /// Rapier has put it to sleep (it's resting).
    pub asleep: bool,
    /// The world pixels it covers at `pose` (x not wrapped). Change it only with [`Piece::set_footprint`].
    pub footprint: Vec<(i64, i64)>,
    /// The footprint's bounds, kept with it (review V-0010, M2: worked out afresh they cost a pass over every
    /// footprint pixel, several times a tick, for every piece).
    footprint_bounds: (i64, i64, i64, i64),
    /// Moved this tick (its pose goes to the clients).
    moved: bool,
    /// Its last pose with its centre inside the world, and whether it has been frozen there by the lost-piece safety
    /// net ([`LOST_BELOW_PX`]).
    last_good: Pose,
    frozen: bool,
    /// What it is (Spike 1 M3 A4, `crumble/kind.rs`): debris settles back into pixels once it rests; M5's ships and
    /// crates, and pieces lost above the world, stay bodies however long they rest. Debris for every piece that
    /// breaks off. See [`Crumble::set_kind`].
    pub(crate) kind: BodyKind,
    /// How it moved last tick and how long it has been slow (the rest check, chips, splashes; `crumble/settle.rs`).
    pub(crate) motion: Motion,
    /// HS-0: which player made it and who touched it last (`crumble/authors.rs`). No rule reads it yet.
    pub authors: Authors,
}

impl Piece {
    /// The footprint's bounds (x0, y0, x1, y1), ends excluded, x not wrapped.
    pub fn bounds(&self) -> (i64, i64, i64, i64) {
        self.footprint_bounds
    }

    /// A new footprint, and its bounds with it.
    fn set_footprint(&mut self, footprint: Vec<(i64, i64)>) {
        self.footprint_bounds = bounds(&footprint).unwrap_or((0, 0, 0, 0));
        self.footprint = footprint;
    }

    /// The pose as a network message.
    fn net_pose(&self) -> PiecePose {
        PiecePose {
            id: self.id,
            x: self.pose.x,
            y: self.pose.y,
            angle: self.pose.angle,
        }
    }
}

/// Fix run 17: a piece of at least this many pixels settling counts as a BIG settle (`CrumbleStats::big_settled`).
/// WHY 1,000: a raft or a ship (raft-lab's dug raft is about 1,800-2,000 px) is well over it; chips, crumbs and the
/// small chunks a dig cuts off (tens to a few hundred px) are well under it.
pub const BIG_SETTLE_PX: u64 = 1000;

/// Numbers from the pieces' work (F5 Crumble tab, harness reports, the slice 2 measurements).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CrumbleStats {
    /// Pieces now, and how many Rapier has awake.
    pub pieces: usize,
    pub awake: usize,
    /// Pieces made since the start.
    pub broken_off: u64,
    /// Time of the last tick's piece step (Rapier, footprints, pushing aside) and of its break-off check (µs).
    pub step_us: u64,
    pub break_us: u64,
    /// Sand and water pixels pushed out of footprints since the start; footprint pixels that overlap rock now.
    pub pushed_px: u64,
    pub overlap_px: usize,
    /// Times a player had to be moved out of a piece.
    pub players_moved: u64,
    /// Piece pixels crushed into crumbs because a player inside the piece had no way out that didn't cross rock
    /// (review V-0010, H5; `crumble/crush.rs`).
    pub crushed_px: u64,
    /// Bytes the last tick's piece messages take on the wire (the real encoded size: `lib.rs` sets these from the
    /// outbox's news, M7), and in total.
    pub last_bytes: usize,
    pub total_bytes: u64,
    /// Unsupported strong blocks waiting (grace time, or no room under `max_pieces`).
    pub waiting: usize,
    /// Islands grouped (followed along the support links) since the start (review V-0010, M4: with the piece limit
    /// reached this used to happen to every waiting island every tick; now only when something changed).
    pub island_floods: u64,
    /// Pieces that fell more than [`LOST_BELOW_PX`] below the bottom of the world and were frozen at their last pose
    /// inside it (a safety net; review V-0010, H1). Should always stay 0: anything else is a bug, logged once.
    pub lost_pieces: u64,
    /// Spike 1 M1 (B3, V-0012 #8): pieces with no rider that flew above the lost-above line (`space.lost_above_px`)
    /// and were frozen there. Unlike `lost_pieces` this can happen in play (something thrown up fast enough).
    pub lost_above: u64,
    /// The physics world's own numbers.
    pub physics: PhysicsStats,
    // ---- M4 slices 3–4: settling, chips, splashes ----
    /// Pieces that settled back into pixels since the start; their pixels written into the world; pixels that
    /// clashed (flew as particles instead); settled pixels that became rubble (their block couldn't be held).
    pub settled: u64,
    pub settled_px: u64,
    pub clash_px: u64,
    pub rubble_px: u64,
    /// Settling pieces that slid onto the block grid.
    pub grid_snaps: u64,
    /// The angle (degrees) the last piece settled at, and how long it took from breaking off to settling (ticks),
    /// that one and the longest so far.
    pub last_settle_deg: f64,
    pub last_settle_ticks: u64,
    pub max_settle_ticks: u64,
    /// Fix run 17: pieces of at least [`BIG_SETTLE_PX`] pixels that settled back into the world since the start: a
    /// raft or a ship turning into blocks shows here; chips, crumbs and small dug-off chunks don't (harness
    /// `SettledBig`).
    pub big_settled: u64,
    /// Pixels knocked off pieces by hard landings, and the hardest landing seen (kg·m/s, for tuning `chip_impulse`).
    pub chipped_px: u64,
    pub max_impulse: f64,
    /// Water pixels thrown as splash particles by pieces.
    pub splashed_px: u64,
    /// The slowest tick's settling so far, in µs (shears, writing, the hold check): the report's "settle max".
    pub max_settle_us: u64,
    /// Pieces at rest that wait for the settle budget (`settle_px_per_tick`) after this tick, and the most there
    /// have been at once.
    pub settle_waiting: usize,
    pub max_settle_waiting: usize,
    /// Spike 1 M3 run 5b (finding 3): pieces afloat or orbiting at the last break-off check, counted only when the
    /// piece limit was in reach (else 0; `crumble/budget.rs`).
    pub permanent: usize,
    /// I-0161 run 2 S1: grains met, flung and pushed aside by fast bodies, this tick's momentum ledger and biggest
    /// plough event (`crumble/plough.rs`).
    pub plough: plough::PloughCounts,
    /// I-0161 run 2 S2: settled debris remembered and knocked loose (`crumble/knock.rs`).
    pub knock: knock::KnockCounts,
    /// HS-0: the biggest body this tick that broke off and has an author (`crumble/authors.rs`), for the log.
    pub came_loose: Option<CameLoose>,
}

/// Everything about falling pieces (see the file header).
pub struct Crumble {
    size: WorldSize,
    physics: Option<Physics>,
    pieces: BTreeMap<u32, Piece>,
    next_id: u32,
    /// Unsupported strong blocks (wrapped block coordinates) and how many ticks they've waited.
    waiting: BTreeMap<(i64, i64), u32>,
    /// Every piece's footprint, for the sand simulation and players.
    mask: Arc<PixelMask>,
    /// Messages to send at the end of the tick (pieces added or removed).
    outbox: Vec<ServerMsg>,
    /// The support check's full-sweep counter when last looked at (a sweep can change anything).
    sweeps_seen: u64,
    /// Each chunk's change counter when last looked at (the planet's by index cy × chunks_x + cx; since Spike 1 bridge
    /// L2 the stored sky chunks' too, so islands in support's band break off as on the ground): a chunk whose counter
    /// moved has changed pixels, so its terrain colliders are recounted and islands are looked for round it.
    versions: crate::sky::ChunkVersions,
    /// Break-off was on last tick (switching it on looks at every unsupported block once).
    was_on: bool,
    /// Break-off has looked at the world at least once (the first look is the world as loaded).
    looked: bool,
    /// With `break_off_at_load` off: the blocks that were unsupported when the world loaded, each with a fingerprint
    /// of the pixels in it and its 8 neighbours. They don't break off until that fingerprint changes (something
    /// happened right next to them).
    dormant: BTreeMap<(i64, i64), u64>,
    /// With the piece limit reached: (pieces, max_pieces, waiting blocks) when the waiting islands were last grouped.
    /// While it stays the same and nothing new is unsupported, they aren't grouped again (see `break_off`).
    full_state: Option<(usize, u32, usize)>,
    /// World pixels pieces changed this tick (broke off from, pushed aside, covered held sand at, crushed crumbs
    /// to). The server lets go of held generated sand near them (`held.rs`, Hearty's Q-0019).
    disturbed: Vec<(i64, i64)>,
    /// Particles made this tick (clashes when settling, chips, splashes), waiting for the server to take them
    /// (`take_spawns`; they join the flying particles in `particles.rs`).
    spawns: Vec<Spawn>,
    /// Pieces that settled this tick, with the chunks their pixels were written into (`take_settled_chunks`; empty
    /// between ticks, so never saved).
    settled_chunks: Vec<(u32, Vec<(i64, i64)>)>,
    /// Ticks since the start (seeds the dice of chips and splashes; "time from break-off to settled").
    ticks: u64,
    /// Spike 1 M1 (B3): the ships someone rides this tick (`ship.rs` sets it before the step): at the lost-above line
    /// they meet a ceiling instead of freezing.
    ridden: BTreeSet<u32>,
    /// Spike 1 M1 run 2 (C2): every ship's piece (`ship.rs` sets it before the step): with `space.drag_on` = ships
    /// only, these are the pieces the air slows. Run 3: with the crates in each one's hold (slowed with it).
    drag_groups: BTreeMap<u32, Vec<u32>>,
    /// Plan G-0045 slice 1: the bodies players walk on in their own frame (`crumble/caps.rs` decides; the server sets
    /// it before every step). Split from `drag_groups`, which used to say both.
    walk_aboard: BTreeSet<u32>,
    /// Spike 1 M3 (A3): every walk-aboard body's frame (pose, speed, spin, accelerations) after the last physics step,
    /// so a player can be aboard one (`place.rs`). Updated by [`Crumble::update_places`].
    places: Places,
    /// Spike 1 M3 (C1): a new or reshaped mixed piece gets its mass from its pixels (`physics/mass.rs`); from
    /// `tuning.floating.per_material()`, noted at the start of every step.
    per_material: bool,
    /// Spike 1 M3 (C4): the pieces floating on water this tick, which may not settle into blocks (the server's
    /// floating step sets it before the physics step, `floating/buoyancy.rs`; `crumble/kind.rs`).
    afloat: BTreeSet<u32>,
    /// Spike 1 M3 run 5b (finding 3): pieces afloat or orbiting, counted before break-off near the limit
    /// (`crumble/budget.rs`); up to `max_permanent_pieces` of them don't count toward `max_pieces`.
    permanent: usize,
    /// Spike 1 M3 (D2): each ship's room pixels, in the mask beside its hull while Spike 1's floating is on
    /// (`crumble/rooms_mask.rs`); `rooms_on` is noted at the start of every step.
    rooms: BTreeMap<u32, rooms_mask::RoomShape>,
    rooms_on: bool,
    /// Fix run 8 (E-0041): the floating bodies whose pushed-aside water goes out beside them, never up through them
    /// (`crumble/beside.rs`; the server's floating step sets it before the physics step).
    water_beside: BTreeSet<u32>,
    /// Fix run 9 (E-0047/E-0051): for each of those bodies, the highest world row its pushed-aside water may go to
    /// (`crumble/beside.rs`; none = no limit).
    beside_ceiling: BTreeMap<u32, i64>,
    /// Plan G-0045 slice 2: pixels (picture px) chips and crushing took off bodies with rooms this tick; the server
    /// sends them through the rooms' dig rule after the step (`floating/body_settle.rs`).
    room_cuts: Vec<(u32, Vec<(i64, i64)>)>,
    /// Plan G-0045 slice 2 (wet settling, `crumble/settle.rs`): bodies holding room water that settle WITH it (their
    /// wet picture pixels), and bodies that may not settle while wet (`bodies.wet_settle: stay a body`). The server
    /// sets both before settling; `wet_settled` lists who settled with water (id, water pixels) for the server.
    wet: BTreeMap<u32, Vec<(i64, i64)>>,
    wet_keep: BTreeSet<u32>,
    wet_settled: Vec<(u32, u64)>,
    /// I-0161 run 2 S1: the bodies faster than the plough speed this tick (they meet the grains they cover;
    /// `crumble/plough.rs`), and last tick's momentum owed (the ledger's `due`).
    ploughing: plough::Ploughing,
    plough_due: (f64, f64),
    /// I-0161 run 2 S2: the small pieces that settled whole, so a fast body can knock them loose again
    /// (`crumble/knock.rs`; not saved).
    knock: knock::KnockMemory,
    /// I-0161 run 2 S3: the bodies faster than the meet speed this tick (they pay for the water they cover; `meet.rs`).
    wading: BTreeSet<u32>,
    /// HS-0: the blocks players placed and the spots they touched in the last minute (`crumble/authors.rs`).
    authors: authors::AuthorMemory,
    pub stats: CrumbleStats,
}

impl Crumble {
    /// Pieces for this world. Builds the terrain colliders now (about 45 ms for the Spike 0 planet) if break-off is
    /// on, so the first collapse doesn't stall the game.
    pub fn new(world: &World, table: &MaterialTable, t: &Tuning) -> Crumble {
        let mut c = Crumble {
            size: world.size(),
            physics: None,
            pieces: BTreeMap::new(),
            next_id: 1,
            waiting: BTreeMap::new(),
            // Every mask holds the sky (Spike 1 bridge K5): ships up there are solid to particles and players.
            mask: Arc::new(PixelMask::new(world.size())),
            outbox: Vec::new(),
            sweeps_seen: 0,
            versions: crate::sky::ChunkVersions::of(world),
            was_on: false,
            looked: false,
            dormant: BTreeMap::new(),
            full_state: None,
            disturbed: Vec::new(),
            spawns: Vec::new(),
            settled_chunks: Vec::new(),
            ticks: 0,
            ridden: BTreeSet::new(),
            drag_groups: BTreeMap::new(),
            walk_aboard: BTreeSet::new(),
            places: Places::new(world.size().width_px() as f64),
            per_material: t.floating.per_material(),
            afloat: BTreeSet::new(),
            permanent: 0,
            rooms: BTreeMap::new(),
            rooms_on: t.floating.rooms_on(),
            water_beside: BTreeSet::new(),
            beside_ceiling: BTreeMap::new(),
            room_cuts: Vec::new(),
            wet: BTreeMap::new(),
            wet_keep: BTreeSet::new(),
            wet_settled: Vec::new(),
            ploughing: plough::Ploughing::new(),
            plough_due: (0.0, 0.0),
            knock: knock::KnockMemory::default(),
            authors: authors::AuthorMemory::default(),
            wading: BTreeSet::new(),
            stats: CrumbleStats::default(),
        };
        if t.support.on && t.break_off {
            let physics = Physics::new(world, table, t.support.hold_px);
            // So the terrain's build time shows (F5, harness) before the first piece ever steps.
            c.stats.physics = physics.stats;
            c.physics = Some(physics);
        }
        c
    }

    /// Every piece's footprint (what sand, water and players treat as solid).
    pub fn mask(&self) -> Arc<PixelMask> {
        self.mask.clone()
    }

    /// The pieces, by id.
    pub fn pieces(&self) -> &BTreeMap<u32, Piece> {
        &self.pieces
    }

    /// Spike 1 M3 (A3): where players can be (the planet, and every ship's frame) as of the last physics step.
    pub(crate) fn places(&self) -> &Places {
        &self.places
    }

    /// Spike 1 M3 (A3): measure every walk-aboard body's frame after this tick's physics step (`dt` s): the bodies the
    /// server listed before the step (plan G-0045: `crumble/caps.rs`). Only reads the pieces; nothing moves.
    pub(crate) fn update_places(&mut self, dt: f64) {
        let aboard = &self.walk_aboard;
        let physics = self.physics.as_ref();
        self.places.update(
            &self.pieces,
            |p| aboard.contains(&p.id),
            |id| physics.map_or((0.0, 0.0), |p| p.path_bend_dv(id)),
            dt,
        );
    }

    /// The physics world (None until break-off has been on).
    pub fn physics(&self) -> Option<&Physics> {
        self.physics.as_ref()
    }

    /// The materials changed (or the hold line): count the terrain again.
    pub fn rebuild_terrain(&mut self, world: &World, table: &MaterialTable, t: &Tuning) {
        if let Some(p) = self.physics.as_mut() {
            p.rebuild_terrain(world, t.support.hold_px);
        } else if t.support.on && t.break_off {
            self.physics = Some(Physics::new(world, table, t.support.hold_px));
        }
        let _ = table;
    }

    // ---- 1. The piece step (before the sand simulation) ----

    /// One tick of falling pieces: players' boxes into Rapier, the seam window, the Rapier step, new footprints, sand and
    /// water pushed out of them, players moved out of them. Every changed pixel wakes the simulation and goes into
    /// `dirty`. `support` (None while F5 "crumble" is off) is what knocking settled debris loose breaks it off with.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        world: &mut World,
        table: &MaterialTable,
        support: Option<&Support>,
        sim: &mut Sim,
        players: &mut [Player],
        t: &Tuning,
        dirty: &mut BTreeSet<(i64, i64)>,
    ) {
        let started = Instant::now();
        // Spike 1 M3 (C1): pieces made or reshaped this tick use the density model; a switch re-masses every piece.
        if t.floating.per_material() != self.per_material {
            self.switch_density_model(table, t.floating.per_material());
        }
        self.rooms_on = t.floating.rooms_on(); // Spike 1 M3 (D2): ships' rooms in the mask (`crumble/rooms_mask.rs`)
        for p in self.pieces.values_mut() {
            p.moved = false;
        }
        let Some(physics) = self.physics.as_mut() else {
            return;
        };
        // The player's box in WHOLE pixels, as collisions and footprints see it (positions keep fractions for smooth
        // speed): a piece resting on a fractional box top would cover the box's top pixel row. Every tick, pieces or
        // not, so the box is never stale when the next piece appears (review V-0010, M7).
        // Spike 1 M3 (B1, B2): with the Spike 1 floating model the boxes glide every substep, ignore the piece their
        // player stands on (or the ship they're aboard) and weigh on it instead (`floating/aboard_tick.rs`
        // `player_boxes`, `physics/players.rs`). Spike 0: exactly as before.
        let box_xs: Vec<f64> = if t.floating.model == sa_net::FloatingModel::Spike0 {
            let boxes: Vec<(u32, f64, f64)> = players
                .iter()
                .map(|p| {
                    let (x, y) = p.world_box(&self.places);
                    (p.id, x as f64, y as f64)
                })
                .collect();
            physics.set_players(&boxes, PLAYER_W as f64, PLAYER_H as f64);
            boxes.iter().map(|b| b.1).collect()
        } else {
            let boxes =
                crate::floating::player_boxes(players, &self.places, &self.pieces, physics, t);
            physics.set_player_boxes(&boxes, PLAYER_W as f64, PLAYER_H as f64);
            (boxes.iter())
                .map(|b| b.centre.0 - PLAYER_W as f64 / 2.0)
                .collect()
        };
        // I-0161 run 2 S2 (`crumble/knock.rs`): settled debris in a fast body's way breaks off again, at rest, before
        // anything below looks at the pieces.
        self.knock_pass(world, table, support, sim, t, dirty);
        let Some(physics) = self.physics.as_mut() else {
            return;
        };
        if self.pieces.is_empty() {
            physics.settle_debts(); // I-0161 run 2 S1: no body left to pay (the ledger's world column)
            self.ploughing.clear();
            self.close_plough(None);
            self.stats.step_us = 0;
            return;
        }
        // Everything the seam window must keep clear of: pieces (awake ones need the margin, sleepers 1 px) and
        // players (always treated as moving).
        let mut bodies: Vec<SeamBody> = self
            .pieces
            .values()
            .map(|p| {
                let (x0, _, x1, _) = p.bounds();
                SeamBody {
                    x0: x0 as f64,
                    x1: x1 as f64,
                    awake: !p.asleep,
                }
            })
            .collect();
        bodies.extend(box_xs.iter().map(|&x| SeamBody {
            x0: x,
            x1: x + PLAYER_W as f64,
            awake: true,
        }));
        physics.keep_seam_clear(&bodies, t.seam_margin_px as f64);
        physics.set_max_substeps(t.piece_substeps);
        physics.set_ring_rule(t.ring_rule()); // Spike 1 M1 (B1): orbit maths on pieces (`physics/ring.rs`)
        // Spike 1 M1 run 2 (PH-04): only pieces that can hit something set the substeps (`physics/reach.rs`).
        physics
            .set_substeps_by_reach(t.space.substeps_from == sa_net::SubstepsFrom::CanHitSomething);
        // I-0161 run 2 S1 finish: each group of fast pieces takes its own substeps (`physics/apart.rs`). Not with Spike
        // 0's floating model, which is kept whole: it tells the player boxes their move another way.
        physics.set_step_apart(
            t.bodies.fast_step_apart && t.floating.model != sa_net::FloatingModel::Spike0,
        );
        physics.set_bounce(t.bounce_rule()); // I-0161 run 2 S2: bodies meeting fast bounce (`physics/bounce.rs`)
        // Spike 1 M1 (C2): air drag on every piece, or (space.drag_on = ships only, the default) on ships alone. Run 3:
        // a ship and the crates in its hold are slowed TOGETHER (the hull's drag spread over all their mass), so the
        // crate isn't pressed against the hull off-centre and the air never turns a level ship (`physics/ring.rs`
        // `plan_group_drag`). A crate thrown out still belongs to its ship (the safety net puts it back).
        let every_piece = t.space.drag_on == sa_net::DragOn::EveryPiece;
        let groups = crate::physics::DragGroups::new(self.drag_groups.clone());
        physics.set_air(t.air(), every_piece, groups);
        physics.set_flight(t.flight_rule()); // flight track (G-0027 A): m1a / m1b / m1c for ships in space
        // I-0161 run 2 S1 (`crumble/plough.rs`, `physics/plough.rs`): soft blocks ahead of fast bodies and on top of
        // awake ones switched off for this step; the bodies fast enough to meet grains noted.
        self.plough_pass(world, t);
        let Some(physics) = self.physics.as_mut() else {
            return;
        };
        physics.step_in(crate::TICK_DT, &|y| t.gravity_px_at(y)); // the one gravity function (Spike 1 M0)

        // New poses and footprints. WHY compare footprints, not poses: a piece settling can still creep by a
        // fraction of a pixel for a while; only a change in the pixels it covers matters to sand, water and players
        // (waking the simulation for nothing kept chunks awake).
        let mut covered_changed = false;
        let mut wake: Vec<(i64, i64, i64, i64)> = Vec::new();
        let lost_below = self.size.height_px() as f64 + LOST_BELOW_PX;
        let lost_above = t.lost_above_y(); // Spike 1 M1 (B3): the lost-above line (world y, px; far above the top)
        for p in self.pieces.values_mut() {
            if p.frozen {
                continue;
            }
            let Some((mut pose, asleep)) = physics.piece_pose(p.id) else {
                continue;
            };
            p.asleep = asleep;
            if pose.y > lost_below {
                // The safety net (V-0010, H1): it fell through the world. Freeze it where it last was inside it.
                pose = p.last_good;
                physics.freeze_piece(p.id, pose);
                p.frozen = true;
                p.asleep = true;
                self.stats.lost_pieces += 1;
                eprintln!(
                    "crumble: piece {} fell out of the bottom of the world; frozen at its last pose inside it ({:.0}, {:.0})",
                    p.id, pose.x, pose.y
                );
            } else if pose.y < lost_above {
                // Spike 1 M1 (B3, V-0012 #8): above the lost-above line. A ridden ship meets a ceiling there (its
                // upward speed removed, the rider keeps control); anything else is frozen there and counted. WHY
                // `BodyKind::Lost`: a frozen piece counts as resting, and it stays a body by choice: since the bridge
                // the sky up there is world too, but a piece frozen at the line is out of play, not wreckage to build
                // into the sky.
                if self.ridden.contains(&p.id) {
                    pose.y = lost_above;
                    physics.hold_under(p.id, lost_above);
                } else {
                    physics.freeze_piece(p.id, pose);
                    (p.frozen, p.asleep) = (true, true);
                    if p.kind == BodyKind::Debris {
                        p.kind = BodyKind::Lost; // a ship or crate stays what it is (kept either way)
                    }
                    self.stats.lost_above += 1;
                }
            } else if pose.y <= self.size.height_px() as f64 {
                p.last_good = pose;
            }
            if pose == p.pose {
                continue;
            }
            p.pose = pose;
            p.moved = true;
            let now = footprint(&p.bitmap, pose);
            if now == p.footprint {
                continue;
            }
            let was = p.bounds();
            p.set_footprint(now);
            covered_changed = true;
            let now = p.bounds();
            wake.push((
                was.0.min(now.0) - 2,
                was.1.min(now.1) - 2,
                was.2.max(now.2) + 2,
                was.3.max(now.3) + 2,
            ));
        }
        // Speeds, the rest check and chips (M4 slice 3; `crumble/settle.rs`, `crumble/chips.rs`). `old` is last
        // tick's footprints (what was already covered), taken before chips can change the mask.
        let old = self.mask.clone();
        let chipped = self.after_physics(table, t);
        let mut meeting = self.meeting(t); // I-0161 run 2 S1: fast bodies pay for the grains they meet
        if covered_changed || chipped {
            self.rebuild_mask();
            // Gravity everywhere S2: the planet's gravity (one rule for every piece this tick; `splash.rs`).
            let splash = SplashRule::new(&t.particles, self.ticks)
                .with_depth(t.water.splash_depth())
                .at_gravity(&t.gravity_planet(), t.water.splashes_follow_gravity);
            self.push_aside(
                world,
                table,
                players,
                sim,
                dirty,
                &old,
                t.push_search_cells as usize,
                &splash,
                meeting.as_mut(),
                t,
            );
            for (x0, y0, x1, y1) in wake {
                sim.wake_rect(x0, y0, x1, y1); // sand resting on a piece that moved may fall now
            }
        }
        self.close_plough(meeting); // I-0161 run 2 S1: debts to the physics, the momentum ledger
        self.note_blocked(world, table); // I-0161 run 2 S2: a fast body stopped by settled debris (detector #33)
        // Every tick, not only when a piece moved: a player can end up inside a resting piece too.
        self.free_players(world, table, sim, players, t.support.hold_px, dirty);
        sim.set_pieces(self.mask.clone());
        self.stats.pieces = self.pieces.len();
        self.stats.awake = self.pieces.values().filter(|p| !p.asleep).count();
        if let Some(physics) = self.physics.as_ref() {
            self.stats.physics = physics.stats;
        }
        self.stats.step_us = started.elapsed().as_micros() as u64;
    }

    /// Fill the mask with every piece's footprint again, and (Spike 1 M3, D2) every ship's room pixels.
    fn rebuild_mask(&mut self) {
        self.update_room_footprints();
        let mask = Arc::make_mut(&mut self.mask);
        mask.clear();
        for p in self.pieces.values() {
            for &(x, y) in &p.footprint {
                mask.insert(x, y);
            }
        }
        for r in self.rooms.values() {
            for &(x, y) in r.footprint() {
                mask.insert(x, y);
            }
        }
    }

    /// Move every player caught inside a piece out of it ([`unstick`]). A player with no way out that doesn't cross
    /// rock has the piece's pixels inside their box crushed into crumbs instead ([`Crumble::crush_box`]).
    pub(crate) fn free_players(
        &mut self,
        world: &mut World,
        table: &MaterialTable,
        sim: &mut Sim,
        players: &mut [Player],
        hold_px: u32,
        dirty: &mut BTreeSet<(i64, i64)>,
    ) {
        for i in 0..players.len() {
            if players[i].place != crate::place::Place::Planet {
                continue; // Spike 1 M3 (B3): aboard a ship, the player's own terrain keeps them out of pieces
            }
            match unstick(&mut players[i], world, &self.mask) {
                Unstick::Clear => {}
                Unstick::Moved => self.stats.players_moved += 1,
                Unstick::Trapped => {
                    let boxes: Vec<(i64, i64)> =
                        players.iter().map(|p| p.world_box(&self.places)).collect();
                    self.crush_box(world, table, sim, &boxes, boxes[i], hold_px, dirty);
                }
            }
        }
    }

    /// Push every sand, gravel, water and crumb pixel a piece that moved has newly covered out to the nearest free spot
    /// (see the file header). Rock inside a piece, in a block too weak to be solid for physics (the piece fell through
    /// it, e.g. the stub of a dug neck), is crushed: it turns into crumbs and is pushed out like sand, so it's never
    /// hidden inside a piece. Rock in a solid block (a piece only grazing the ground) is just counted. Pixels
    /// [`find_room`] can't place go to the nearest free spots further out (`crumble/displace.rs`).
    ///
    /// WHY only newly covered pixels (`old` = last tick's mask; review V-0010, M3): the rest had their turn when they
    /// were first covered. Retrying every pixel of a big piece every tick it moved cost 6.4 ms and placed nothing more.
    ///
    /// Splashes (M4 slice 4, `splash.rs`): a piece moving faster than `splash_speed` throws its `splash` share of the
    /// newly covered WATER out as particles instead of pushing it aside. I-0161 run 2 S3 (`meet.rs`): a piece faster than
    /// the meet speed pays for each water pixel first, whether it then flies or is pushed aside; which way it flies is
    /// worked out once the whole piece is done (its speed after paying).
    #[allow(clippy::too_many_arguments)]
    fn push_aside(
        &mut self,
        world: &mut World,
        table: &MaterialTable,
        players: &[Player],
        sim: &mut Sim,
        dirty: &mut BTreeSet<(i64, i64)>,
        old: &PixelMask,
        search_cells: usize,
        splash: &SplashRule,
        mut meeting: Option<&mut plough::Meeting>,
        t: &Tuning,
    ) {
        let boxes: Vec<(i64, i64)> = players.iter().map(|p| p.world_box(&self.places)).collect();
        let physics = self.physics.as_ref();
        let width = world.size().width_px() as f64;
        let mut overlap = 0;
        let mut pushed = 0;
        let mut stuck: Vec<(i64, i64, u8)> = Vec::new();
        let mut stuck_beside: BTreeMap<Option<i64>, Vec<(i64, i64, u8)>> = BTreeMap::new(); // fix run 8 / 9
        let mut drops: Vec<Particle> = Vec::new();
        let mut ploughed: Vec<Particle> = Vec::new(); // I-0161 run 2 S1: grains flung by fast bodies
        let free_side = t.water_flies_free(); // I-0161 run 2 S3 (`particles.splash_way`)
        for p in self.pieces.values().filter(|p| p.moved) {
            let v = (p.motion.vx, p.motion.vy);
            let floats = self.water_beside.contains(&p.id); // fix run 8: its water goes out beside it
            let ceiling = self.beside_ceiling.get(&p.id).copied(); // fix run 9: never above its sea
            let ploughs = self.ploughing.contains_key(&p.id); // I-0161 run 2 S1 (`crumble/plough.rs`)
            let wades = self.wading.contains(&p.id); // I-0161 run 2 S3 (`meet.rs`)
            let mut thrown: Vec<Thrown> = Vec::new(); // S3: this piece's flying water, its speed set below
            // I-0161 run 2 S1: its mass, so a light body can't pay more than it has (`Meeting::meet`).
            let mass = (physics.filter(|_| ploughs || wades))
                .and_then(|ph| ph.piece_motion(p.id))
                .map_or(0.0, |m| m.mass);
            // Spike 1 M3 (D2): a ship's room pixels push water out too (`crumble/rooms_mask.rs`).
            let rooms = self.rooms.get(&p.id).map_or(&[][..], |r| r.footprint());
            // The piece's centre on the same side of the wrap seam as the pixel at column x.
            let centre_by = |x: i64| {
                let off = (x as f64 + 0.5 - p.pose.x + width / 2.0).rem_euclid(width) - width / 2.0;
                (x as f64 + 0.5 - off, p.pose.y)
            };
            for &(x, y) in p.footprint.iter().chain(rooms) {
                let mut cell = world.get_cell(x, y);
                if cell == 0 {
                    continue;
                }
                let newly = !old.contains(x, y);
                let in_body = |bx: i64, by: i64| self.mask.contains(bx, by) || old.contains(bx, by);
                // I-0161 run 2 S3: a body faster than the meet speed pays for each water pixel it newly covers, before
                // anything is decided about where the water goes. (Water lying on a footprint last tick rides with that
                // body, as S1's grains do.) `air`: it was falling or hanging in the air, not held up by a pool.
                let water = newly && table.kind(cell) == Behaviour::Liquid;
                let mut fall = 0.0;
                let mut paid = false;
                let mut air = false;
                if water && (wades || (free_side && splash.fast(v))) {
                    let ticks = sim.falling().ticks_at(x, y, world.size().width_px());
                    air = crate::meet::in_the_air(world, table, (x, y), ticks, in_body);
                    if wades
                        && !old.contains(x, y + 1)
                        && let Some(m) = meeting.as_deref_mut()
                    {
                        fall = t.water_fall_speed(ticks);
                        let body = plough::MeetBody {
                            id: p.id,
                            v,
                            mass,
                            centre: centre_by(x),
                        };
                        m.meet_water(table, &body, (x, y), cell, fall);
                        paid = true;
                    }
                }
                if (newly
                    && splash.throws(table, cell, v, x, y)
                    && splash.near_surface(world, table, (x, y), in_body))
                    || (paid && air)
                {
                    world.set_cell(x, y, 0);
                    sim.wake_around(x, y);
                    dirty.insert(world.chunk_of(x, y));
                    self.disturbed.push((x, y));
                    thrown.push(Thrown {
                        cell,
                        at: (x, y),
                        fall,
                        paid,
                        air,
                    });
                    continue;
                }
                // I-0161 run 2 S1: a fast body pays for each loose grain it newly covers; the grain flies like an
                // impact, or (over the cap, or the fling share's dice) is pushed aside below as before. A grain that
                // rested ON a footprint last tick (the cell under it was covered) rides with that body: it already
                // moves at its speed, so meeting it again costs nothing and it is pushed aside as today. (A flung grain
                // that LANDED on the ground ahead is at rest again: meeting it again is paid, like any grain.)
                if newly
                    && ploughs
                    && !old.contains(x, y + 1)
                    && let Some(m) = meeting.as_deref_mut()
                    && crate::physics::is_loose_grain(table, cell)
                {
                    let body = plough::MeetBody {
                        id: p.id,
                        v,
                        mass,
                        centre: centre_by(x),
                    };
                    match m.meet(table, body, (x, y), cell) {
                        plough::Met::Flung(particle) => {
                            world.set_cell(x, y, 0);
                            sim.wake_around(x, y);
                            dirty.insert(world.chunk_of(x, y));
                            self.disturbed.push((x, y));
                            ploughed.push(particle);
                            continue;
                        }
                        plough::Met::Pushed(now) => {
                            if now != cell {
                                world.set_cell(x, y, now); // held sand let go: pushed aside as plain sand
                                cell = now;
                            }
                        }
                    }
                }
                if !movable(table, cell) {
                    if is_held(cell) {
                        // A piece pressing on held generated sand lets it go (Q-0019); pushed aside next tick.
                        self.disturbed.push((x, y));
                    }
                    let weak = physics.is_some_and(|ph| {
                        !ph.is_solid_block(x.div_euclid(BLOCK_PX), y.div_euclid(BLOCK_PX))
                    });
                    if !(weak && is_rock(table, cell) && newly) {
                        overlap += 1;
                        continue;
                    }
                    cell |= LOOSE; // crushed into crumbs
                    world.set_cell(x, y, cell);
                    dirty.insert(world.chunk_of(x, y));
                }
                if !newly {
                    continue;
                }
                // `move_cell` (Spike 1 M0): moves the byte as it is now (crushed above: LOOSE) or refuses.
                // Fix run 8: water a floating body covers skips the quick rule (its nearest spot was straight up
                // through the hull) and goes to the surface beside the body (`crumble/beside.rs`).
                if floats && table.kind(cell) == Behaviour::Liquid {
                    self.disturbed.push((x, y));
                    stuck_beside.entry(ceiling).or_default().push((x, y, cell));
                    continue;
                }
                if let Some((tx, ty)) = find_room(world, table, &self.mask, &boxes, x, y)
                    && world.move_cell((x, y), (tx, ty))
                {
                    for (px, py) in [(x, y), (tx, ty)] {
                        sim.wake_around(px, py);
                        dirty.insert(world.chunk_of(px, py));
                    }
                    self.disturbed.push((x, y));
                    pushed += 1;
                } else {
                    self.disturbed.push((x, y));
                    stuck.push((x, y, cell));
                }
            }
            // I-0161 run 2 S3: the water this piece threw, now its speed after paying is known (`meet.rs`).
            let after = (meeting.as_deref().and_then(|m| m.speed_after(p.id))).unwrap_or(v);
            let carry = t.bodies.meet_carry;
            let (x0, y0, x1, y1) = p.bounds();
            let half = ((x1 - x0) as f64 / 2.0, (y1 - y0) as f64 / 2.0);
            let beside = if free_side && thrown.iter().any(|d| !d.air) {
                let middle = ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0);
                crate::meet::surface_beside(world, table, middle, half)
            } else {
                [None; 2]
            };
            // Nothing solid but this tick's bodies from cell a to cell b (a straight line along x or y), and b is free: the
            // water thrown out at a hull's edge never jumps through a floor or into another body.
            let open = |a: (i64, i64), b: (i64, i64)| {
                let n = (b.0 - a.0).abs().max((b.1 - a.1).abs());
                let (dx, dy) = ((b.0 - a.0).signum(), (b.1 - a.1).signum());
                let clear = (1..=n).all(|k| {
                    let (x, y) = (a.0 + dx * k, a.1 + dy * k);
                    let cell = world.get_cell(x, y);
                    cell == 0 || table.kind(cell) == Behaviour::Liquid
                });
                clear && world.get_cell(b.0, b.1) == 0 && !self.mask.contains(b.0, b.1)
            };
            for d in thrown {
                let ((x, y), i) = (d.at, drops.len());
                let centre = centre_by(x);
                let flight = if free_side {
                    let hull = crate::meet::Hull {
                        v,
                        after,
                        centre,
                        half,
                        carry,
                        beside,
                    };
                    crate::meet::free_side(splash, &hull, (x, y), i, d.air, &open)
                } else {
                    crate::meet::Flight {
                        u: splash.velocity(v, centre, (x, y), i),
                        from: None,
                        glide: None,
                    }
                };
                let u = flight.u;
                if d.paid
                    && let Some(m) = meeting.as_deref_mut()
                {
                    let kg = table.density(d.cell) as f64 / 64.0;
                    m.throw_water(p.id, &d, kg, u);
                }
                let (px, py) = (flight.from).unwrap_or((x as f64 + 0.5, y as f64 + 0.5));
                let mut drop = Particle::new(d.cell, px.rem_euclid(width), py, u.0, u.1);
                if let Some(glide) = flight.glide {
                    // Carried along with the hull it glides clear first; then the air holds it back and the hull leaves it
                    // behind.
                    drop.air_drag = t.particles.spray_air_drag;
                    drop.glide = glide;
                }
                drops.push(drop);
            }
        }
        let lists = std::iter::once((&stuck, false, None))
            .chain(stuck_beside.iter().map(|(c, l)| (l, true, *c)));
        for (list, beside, ceiling) in lists {
            if list.is_empty() {
                continue;
            }
            pushed += displace::push_far(
                world,
                table,
                &self.mask,
                &boxes,
                list,
                search_cells,
                sim,
                dirty,
                beside,
                ceiling,
            );
        }
        self.stats.pushed_px += pushed;
        self.stats.overlap_px = overlap;
        if !drops.is_empty() {
            self.stats.splashed_px += drops.len() as u64;
            self.spawns.push(Spawn {
                kind: crate::particles::BurstKind::Splash,
                particles: drops,
            });
        }
        if !ploughed.is_empty() {
            self.spawns.push(Spawn {
                kind: crate::particles::BurstKind::Plough,
                particles: ploughed,
            });
        }
    }

    // ---- 2. Break-off (after the support check) ----

    /// Every chunk whose pixels changed since the last call (its change counter moved).
    fn take_changed(&mut self, world: &World) -> BTreeSet<(i64, i64)> {
        let cxs = self.size.chunks_x as i64;
        let mut out = BTreeSet::new();
        for (i, v) in self.versions.planet.iter_mut().enumerate() {
            let (cx, cy) = (i as i64 % cxs, i as i64 / cxs);
            // Background walls (G-0039): a back-wall change counts too (a mined built back wall can leave the block in
            // front unsupported). Mixed in so a chunk whose back wall never changed has exactly its old counter.
            let now = (world.chunk_version(cx, cy))
                .wrapping_add(world.back_version(cx, cy).wrapping_mul(0x9e37_79b1));
            if now != *v {
                *v = now;
                out.insert((cx, cy));
            }
        }
        self.versions.take_sky_changed(world, &mut out); // Spike 1 bridge L2 (`sky.rs`)
        out
    }

    /// After the support check: the terrain colliders catch up with every chunk that changed this tick, then blocks
    /// nothing holds up wait `grace_ticks` and their island breaks off (at most `max_pieces` pieces at once).
    pub fn break_off(
        &mut self,
        world: &mut World,
        table: &MaterialTable,
        support: Option<&Support>,
        sim: &mut Sim,
        t: &Tuning,
        dirty: &mut BTreeSet<(i64, i64)>,
    ) {
        let started = Instant::now();
        let changed = self.take_changed(world);
        if let Some(p) = self.physics.as_mut() {
            // Blocks a piece covers never switch on around it (V-0010, M8); blocks carved out for a piece (H2) go
            // back to the terrain once no piece covers them.
            let mask = &self.mask;
            let covered = |bx: i64, by: i64| {
                mask.any_in(
                    bx * BLOCK_PX,
                    by * BLOCK_PX,
                    (bx + 1) * BLOCK_PX,
                    (by + 1) * BLOCK_PX,
                )
            };
            p.sync_chunks(world, changed.iter().copied(), covered);
            p.release_carved(world, covered);
        }
        let Some(support) = support.filter(|_| t.break_off) else {
            self.waiting.clear();
            self.stats.waiting = 0;
            self.was_on = false;
            return;
        };
        if self.physics.is_none() {
            self.physics = Some(Physics::new(world, table, t.support.hold_px));
        }
        // 1. Which blocks to look at: near the chunks that changed, or everywhere after a full sweep or when
        // break-off has just been switched on. The very first look is the world as it was loaded: with
        // `break_off_at_load` off those blocks wait until something changes next to them.
        let sweeps = support.stats().full_sweeps;
        let first_look = !self.looked;
        self.looked = true;
        if first_look && !t.break_off_at_load {
            for b in support.unsupported() {
                self.dormant.insert(b, area_fingerprint(world, b));
            }
        }
        let mut found: BTreeSet<(i64, i64)> = BTreeSet::new();
        if sweeps != self.sweeps_seen || !self.was_on {
            self.sweeps_seen = sweeps;
            self.was_on = true;
            found.extend(support.unsupported());
        } else {
            for &(cx, cy) in &changed {
                let (bx0, by0) = (cx * BLOCKS_PER_CHUNK - 1, cy * BLOCKS_PER_CHUNK - 1);
                for by in by0..by0 + BLOCKS_PER_CHUNK + 2 {
                    for bx in bx0..bx0 + BLOCKS_PER_CHUNK + 2 {
                        if support.is_unsupported(bx, by) {
                            found.insert(self.wrap_block(bx, by));
                        }
                    }
                }
            }
        }
        // Blocks left unsupported by the world as loaded stay put until something changes right next to them.
        found.retain(|b| match self.dormant.get(b) {
            Some(&print) if print == area_fingerprint(world, *b) => false,
            Some(_) => {
                self.dormant.remove(b);
                true
            }
            None => true,
        });
        self.waiting.retain(|b, _| support.is_unsupported(b.0, b.1));
        // WHY skip (review V-0010, M4): with the piece limit reached nothing can break off, and grouping thousands of
        // waiting blocks into islands every tick cost over a millisecond, for ever. Group again only when something
        // could have changed: a newly unsupported block, a waiting block held up again, a piece gone, the limit
        // moved. The waiting blocks keep counting their grace time meanwhile. Run 5b (finding 3): "pieces" here are the
        // ones that count toward the limit (`crumble/budget.rs`: floating and orbiting pieces have their own budget).
        let counted = self.counted_pieces(t);
        let full = counted >= t.max_pieces as usize;
        let state = (counted, t.max_pieces, self.waiting.len());
        if full && found.is_empty() && self.full_state == Some(state) {
            for v in self.waiting.values_mut() {
                *v += 1;
            }
            self.stats.waiting = self.waiting.len();
            self.stats.break_us = started.elapsed().as_micros() as u64;
            return;
        }
        self.full_state = full.then_some(state);
        // 2. Group into islands; every block of an island starts waiting together.
        let mut seeds: BTreeSet<(i64, i64)> = self.waiting.keys().copied().collect();
        seeds.extend(found);
        let mut islands: Vec<Vec<(i64, i64)>> = Vec::new();
        let mut seen: BTreeSet<(i64, i64)> = BTreeSet::new();
        for seed in seeds {
            if seen.contains(&seed) {
                continue;
            }
            let island = self.island(support, seed, &mut seen);
            self.stats.island_floods += 1;
            for &(bx, by) in &island {
                self.waiting.entry(self.wrap_block(bx, by)).or_insert(0);
            }
            islands.push(island);
        }
        for v in self.waiting.values_mut() {
            *v += 1;
        }
        // 3. Islands whose every block has waited the grace time break off, while there's room.
        for island in islands {
            if self.counted_pieces(t) >= t.max_pieces as usize {
                break;
            }
            let ready = island.iter().all(|&(bx, by)| {
                self.waiting
                    .get(&self.wrap_block(bx, by))
                    .is_some_and(|&n| n > t.grace_ticks)
            });
            if ready {
                for &(bx, by) in &island {
                    self.waiting.remove(&self.wrap_block(bx, by));
                }
                let chunks =
                    self.make_piece(world, table, support, sim, t.support.hold_px, &island);
                dirty.extend(chunks);
            }
        }
        self.stats.waiting = self.waiting.len();
        self.stats.break_us = started.elapsed().as_micros() as u64;
    }

    /// Block (bx, by) with bx wrapped into the planet.
    fn wrap_block(&self, bx: i64, by: i64) -> (i64, i64) {
        (bx.rem_euclid(self.size.width_blocks()), by)
    }

    /// The island of unsupported strong blocks linked to `seed`, in UNWRAPPED block coordinates (measured from the
    /// seed, so an island across the wrap seam stays in one piece). Marks them in `seen` (wrapped).
    fn island(
        &self,
        support: &Support,
        seed: (i64, i64),
        seen: &mut BTreeSet<(i64, i64)>,
    ) -> Vec<(i64, i64)> {
        let mut out = Vec::new();
        let mut stack = vec![seed];
        seen.insert(seed);
        while let Some((bx, by)) = stack.pop() {
            out.push((bx, by));
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny) = (bx + dx, by + dy);
                let key = self.wrap_block(nx, ny);
                if !seen.contains(&key)
                    && support.is_unsupported(nx, ny)
                    && support.linked(bx, by, dx, dy)
                {
                    seen.insert(key);
                    stack.push((nx, ny));
                }
            }
        }
        out.sort();
        out
    }

    /// Break `island` (unwrapped block coordinates) off: move its rock pixels into a new piece, wake the
    /// simulation round it, update the terrain colliders, and start the body. Returns the chunks that changed.
    fn make_piece(
        &mut self,
        world: &mut World,
        table: &MaterialTable,
        support: &Support,
        sim: &mut Sim,
        hold_px: u32,
        island: &[(i64, i64)],
    ) -> BTreeSet<(i64, i64)> {
        let Some((bitmap, origin, chunks)) = extract(world, table, Some(support), island) else {
            return BTreeSet::new();
        };
        let (w, h) = (bitmap.w, bitmap.h);
        // A piece breaking off is a change: held generated sand next to it lets go (Q-0019, `held.rs`).
        for ly in 0..h {
            for lx in (0..w).filter(|&lx| bitmap.get(lx, ly) != 0) {
                self.disturbed.push((origin.0 + lx, origin.1 + ly));
            }
        }
        // Wake the simulation round it: generated sand that hung under it falls too, instead of holding it up.
        sim.wake_rect(
            origin.0 - BLOCK_PX,
            origin.1 - BLOCK_PX,
            origin.0 + w + BLOCK_PX,
            origin.1 + h + BLOCK_PX,
        );
        let Some(physics) = self.physics.as_mut() else {
            return chunks; // can't happen: break_off builds the physics world first
        };
        // The blocks the piece's pixels came from stay OUT of the physics terrain while the piece covers them, even if
        // the sand left in them would count them solid (review V-0010, H2; see `Physics::carve`).
        physics.carve(bitmap_blocks(&bitmap, origin));
        let mask = &self.mask;
        physics.sync_chunks(world, chunks.iter().copied(), |bx, by| {
            mask.any_in(
                bx * BLOCK_PX,
                by * BLOCK_PX,
                (bx + 1) * BLOCK_PX,
                (by + 1) * BLOCK_PX,
            )
        });
        let pose = Pose {
            x: (origin.0 as f64 + w as f64 / 2.0).rem_euclid(world.size().width_px() as f64),
            y: origin.1 as f64 + h as f64 / 2.0,
            angle: 0.0,
        };
        let density = average_density(table, &bitmap) * MASS_PER_DENSITY;
        let id = self.next_id;
        self.next_id += 1;
        physics.add_piece(id, &bitmap, pose, hold_px, density);
        physics.use_pixel_mass(id, &bitmap, table, self.per_material); // Spike 1 M3 (C1): mixed pieces
        let mut piece = Piece {
            id,
            footprint: Vec::new(),
            footprint_bounds: (0, 0, 0, 0),
            bitmap,
            origin,
            pose,
            asleep: false,
            moved: false, // its pose goes out with PieceAdded
            last_good: pose,
            frozen: false,
            kind: BodyKind::Debris,
            motion: Motion {
                born: self.ticks,
                ..Motion::default()
            },
            authors: self.authors_of_island(island), // HS-0: whoever built it, and whoever dug it free
        };
        self.note_came_loose(id, piece.bitmap.count(), piece.authors);
        piece.set_footprint(footprint(&piece.bitmap, pose));
        self.outbox.push(ServerMsg::PieceAdded {
            id,
            w,
            h,
            cells: piece.bitmap.cells.clone(),
            origin,
            pose: piece.net_pose(),
        });
        self.stats.last_bytes += 40 + piece.bitmap.run_length_bytes();
        let mask = Arc::make_mut(&mut self.mask);
        for &(x, y) in &piece.footprint {
            mask.insert(x, y);
        }
        sim.set_pieces(self.mask.clone());
        self.pieces.insert(id, piece);
        self.stats.broken_off += 1;
        self.stats.pieces = self.pieces.len();
        chunks
    }

    // ---- 3. Messages ----

    /// The pieces' messages for this tick: pieces added or removed, then the poses of every piece that moved.
    pub fn messages(&mut self, tick: u64) -> Vec<ServerMsg> {
        let mut out = std::mem::take(&mut self.outbox);
        let poses: Vec<PiecePose> = self
            .pieces
            .values()
            .filter(|p| p.moved)
            .map(Piece::net_pose)
            .collect();
        if !poses.is_empty() {
            // id + x + y + angle as 4-byte numbers, plus the tick.
            self.stats.last_bytes += 8 + 16 * poses.len();
            out.push(ServerMsg::PiecePoses { tick, poses });
        }
        self.stats.total_bytes += self.stats.last_bytes as u64;
        out
    }

    /// Start a new tick's byte count (called first thing every tick).
    pub fn begin_tick(&mut self) {
        self.stats.last_bytes = 0;
        self.ticks += 1;
        self.authors_begin_tick(); // HS-0 (`crumble/authors.rs`)
    }

    /// The world pixels pieces changed since the last call (see the `disturbed` field).
    pub(crate) fn take_disturbed(&mut self) -> Vec<(i64, i64)> {
        std::mem::take(&mut self.disturbed)
    }

    /// The particles pieces made since the last call (settle clashes, chips, splashes; `particles.rs` flies them).
    pub(crate) fn take_spawns(&mut self) -> Vec<Spawn> {
        std::mem::take(&mut self.spawns)
    }

    /// The pieces that settled this tick and the chunks each one's pixels went into (M4 slice 3 for M7's outbox: a
    /// client is only told a piece is gone once those chunks have reached it, `clients.rs` `Gone`).
    pub(crate) fn take_settled_chunks(&mut self) -> Vec<(u32, Vec<(i64, i64)>)> {
        std::mem::take(&mut self.settled_chunks)
    }

    /// Spike 1 M1 (B3): the ships someone rides this tick (at the lost-above line they meet a ceiling instead of
    /// freezing). `ship.rs` sets it before every physics step.
    pub(crate) fn set_ridden(&mut self, ships: BTreeSet<u32>) {
        self.ridden = ships;
    }

    /// Spike 1 M4 slice 2: the ships with the crates in their holds, for the wind (the same groups the air slows).
    pub(crate) fn drag_groups(&self) -> &BTreeMap<u32, Vec<u32>> {
        &self.drag_groups
    }

    /// Spike 1 M1 run 2 (C2): every ship's piece with the crates in its hold (run 3), for air drag. `ship.rs` sets it
    /// before every step.
    pub(crate) fn set_drag_groups(&mut self, ships: BTreeMap<u32, Vec<u32>>) {
        self.drag_groups = ships;
    }

    /// Plan G-0045 slice 1: the bodies that get a frame to walk aboard in (`crumble/caps.rs` decides which). The server
    /// sets it before every step and after a load.
    pub(crate) fn set_walk_aboard(&mut self, ids: BTreeSet<u32>) {
        self.walk_aboard = ids;
    }

    /// Plan G-0045 slice 2: the pixels chips and crushing took off bodies with rooms since the last call (picture px),
    /// for the rooms' dig rule (`floating/body_settle.rs`).
    pub(crate) fn take_room_cuts(&mut self) -> Vec<(u32, Vec<(i64, i64)>)> {
        std::mem::take(&mut self.room_cuts)
    }

    /// Plan G-0045 slice 2 (wet settling): before settling, which bodies settle WITH their room water (`wet`: each
    /// one's wet picture pixels) and which may not settle while wet (`keep`). Set every tick by the server.
    pub(crate) fn set_wet(&mut self, wet: BTreeMap<u32, Vec<(i64, i64)>>, keep: BTreeSet<u32>) {
        (self.wet, self.wet_keep) = (wet, keep);
    }

    /// Plan G-0045 slice 2: the bodies that settled with their room water since the last call (id, water pixels
    /// written into the world or thrown as drops).
    pub(crate) fn take_wet_settled(&mut self) -> Vec<(u32, u64)> {
        std::mem::take(&mut self.wet_settled)
    }
}

/// The world blocks (bx, by) holding at least one of a new piece's pixels: its bitmap is block-aligned, with its
/// top-left at world pixel `origin`.
fn bitmap_blocks(bitmap: &Bitmap, origin: (i64, i64)) -> Vec<(i64, i64)> {
    let (bx0, by0) = (origin.0.div_euclid(BLOCK_PX), origin.1.div_euclid(BLOCK_PX));
    let mut out = Vec::new();
    for cy in 0..(bitmap.h + BLOCK_PX - 1) / BLOCK_PX {
        for cx in 0..(bitmap.w + BLOCK_PX - 1) / BLOCK_PX {
            let any = (0..BLOCK_PX).any(|dy| {
                (0..BLOCK_PX).any(|dx| bitmap.get(cx * BLOCK_PX + dx, cy * BLOCK_PX + dy) != 0)
            });
            if any {
                out.push((bx0 + cx, by0 + cy));
            }
        }
    }
    out
}

/// A fingerprint of the pixels in block `b` (wrapped block coordinates) and its 8 neighbours: changes whenever any
/// of those pixels does.
fn area_fingerprint(world: &World, b: (i64, i64)) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for y in (b.1 - 1) * BLOCK_PX..(b.1 + 2) * BLOCK_PX {
        for x in (b.0 - 1) * BLOCK_PX..(b.0 + 2) * BLOCK_PX {
            h ^= world.get_cell(x, y) as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

/// Is this pixel byte rock that breaks off with its block: a material that stays put (not sand, gravel or water),
/// not a loose crumb, not bedrock (the planet's anchor never moves)? The same "rock" the support rule counts.
fn is_rock(table: &MaterialTable, cell: u8) -> bool {
    let m = Material::from_u8(cell);
    m != Material::Air
        && m != Material::Bedrock
        && cell & LOOSE == 0
        && table.get(m).behaviour == Behaviour::Static
}

/// Is this pixel byte something a piece pushes aside: anything that moves (sand, gravel, water, crumbs)?
fn movable(table: &MaterialTable, cell: u8) -> bool {
    cell != 0 && table.kind(cell) != Behaviour::Static
}

/// What [`extract`] hands back: the piece's bitmap, the world pixel of its top-left, and the chunks that changed.
type Extracted = (Bitmap, (i64, i64), BTreeSet<(i64, i64)>);

/// Move the rock pixels of `island` (unwrapped block coordinates) out of the world into a bitmap, together with the
/// rock of weak blocks next to it that hangs only on the island (the weak-block rule, see [`weak_rock_that_goes`]).
/// Returns the bitmap, the world pixel of its top-left, and the chunks that changed. None if there were no rock
/// pixels at all. Rock left floating in those weak blocks afterwards turns into crumbs (`LOOSE`), so nothing floats.
fn extract(
    world: &mut World,
    table: &MaterialTable,
    support: Option<&Support>,
    island: &[(i64, i64)],
) -> Option<Extracted> {
    let island_set: BTreeSet<(i64, i64)> = island.iter().copied().collect();
    // 1. Every pixel that goes: the island's rock, plus weak neighbours' rock that hangs only on it.
    let mut pixels: Vec<(i64, i64)> = Vec::new();
    for &(bx, by) in island {
        for dy in 0..BLOCK_PX {
            for dx in 0..BLOCK_PX {
                let (x, y) = (bx * BLOCK_PX + dx, by * BLOCK_PX + dy);
                if is_rock(table, world.get_cell(x, y)) {
                    pixels.push((x, y));
                }
            }
        }
    }
    let weak = weak_neighbours(support, &island_set);
    pixels.extend(weak_rock_that_goes(world, table, &island_set, &weak));
    // 2. The bitmap covers every block those pixels are in (block-aligned, so its collider cells are real blocks).
    let bx0 = pixels.iter().map(|p| p.0.div_euclid(BLOCK_PX)).min()?;
    let by0 = pixels.iter().map(|p| p.1.div_euclid(BLOCK_PX)).min()?;
    let bx1 = pixels.iter().map(|p| p.0.div_euclid(BLOCK_PX)).max()?;
    let by1 = pixels.iter().map(|p| p.1.div_euclid(BLOCK_PX)).max()?;
    let (x0, y0) = (bx0 * BLOCK_PX, by0 * BLOCK_PX);
    let mut bitmap = Bitmap::new((bx1 - bx0 + 1) * BLOCK_PX, (by1 - by0 + 1) * BLOCK_PX);
    let mut chunks = BTreeSet::new();
    for &(x, y) in &pixels {
        bitmap.set(x - x0, y - y0, world.get_cell(x, y));
        world.set_cell(x, y, 0);
        chunks.insert(world.chunk_of(x, y));
    }
    // 3. Whatever rock is left in those weak blocks touching nothing at all now falls as crumbs (the M3 rule).
    for (x, y) in floating_rock(world, table, &weak) {
        world.set_cell(x, y, world.get_cell(x, y) | LOOSE);
        chunks.insert(world.chunk_of(x, y));
    }
    Some((bitmap, (x0, y0), chunks))
}

/// The blocks next to an island (4 sides; unwrapped coordinates like the island) that aren't strong or anchors: the
/// ones the weak-block rule looks at.
fn weak_neighbours(
    support: Option<&Support>,
    island: &BTreeSet<(i64, i64)>,
) -> BTreeSet<(i64, i64)> {
    let mut out = BTreeSet::new();
    for &(bx, by) in island {
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let n = (bx + dx, by + dy);
            let weakish = support
                .is_none_or(|s| matches!(s.kind(n.0, n.1), SupportKind::Weak | SupportKind::Heap));
            if !island.contains(&n) && weakish {
                out.insert(n);
            }
        }
    }
    out
}

/// The rock pixels of the weak blocks `weak` that go with the island (the weak-block rule, question 4's default):
/// split the rock of ALL the weak blocks into pieces that touch along pixel sides; a piece of rock that touches the
/// island's rock and nothing else solid goes with it. One that also touches other ground stays. (One that touches
/// nothing turns into crumbs afterwards, in [`floating_rock`].)
/// WHY all the weak blocks together (review V-0010, L1): split block by block, a stalactite hanging across a block
/// border was two parts, each touching the other ("other ground"), so neither went and the stalactite hung in the
/// air until it crumbled.
fn weak_rock_that_goes(
    world: &World,
    table: &MaterialTable,
    island: &BTreeSet<(i64, i64)>,
    weak: &BTreeSet<(i64, i64)>,
) -> Vec<(i64, i64)> {
    let block_of = |x: i64, y: i64| (x.div_euclid(BLOCK_PX), y.div_euclid(BLOCK_PX));
    let island_rock =
        |x: i64, y: i64| island.contains(&block_of(x, y)) && is_rock(table, world.get_cell(x, y));
    let mut out = Vec::new();
    for part in rock_parts(world, table, weak) {
        let (mut touches_island, mut touches_other) = (false, false);
        for &(x, y) in &part {
            for (nx, ny) in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                if part.contains(&(nx, ny)) {
                    continue;
                }
                if island_rock(nx, ny) {
                    touches_island = true;
                } else if is_solid(table, world.get_cell(nx, ny)) {
                    touches_other = true;
                }
            }
        }
        if touches_island && !touches_other {
            out.extend(part);
        }
    }
    out
}

/// The rock pixels of the blocks `blocks` in parts that touch nothing solid outside themselves (they'd float).
fn floating_rock(
    world: &World,
    table: &MaterialTable,
    blocks: &BTreeSet<(i64, i64)>,
) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    for part in rock_parts(world, table, blocks) {
        let touches = part.iter().any(|&(x, y)| {
            [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]
                .iter()
                .any(|&(nx, ny)| {
                    !part.contains(&(nx, ny)) && is_solid(table, world.get_cell(nx, ny))
                })
        });
        if !touches {
            out.extend(part);
        }
    }
    out
}

/// The rock pixels of the blocks `blocks`, split into parts that touch along pixel sides (a part may run from one of
/// the blocks into another).
fn rock_parts(
    world: &World,
    table: &MaterialTable,
    blocks: &BTreeSet<(i64, i64)>,
) -> Vec<BTreeSet<(i64, i64)>> {
    let inside =
        |x: i64, y: i64| blocks.contains(&(x.div_euclid(BLOCK_PX), y.div_euclid(BLOCK_PX)));
    let mut seen: BTreeSet<(i64, i64)> = BTreeSet::new();
    let mut parts = Vec::new();
    for &(bx, by) in blocks {
        let (x0, y0) = (bx * BLOCK_PX, by * BLOCK_PX);
        for y in y0..y0 + BLOCK_PX {
            for x in x0..x0 + BLOCK_PX {
                if seen.contains(&(x, y)) || !is_rock(table, world.get_cell(x, y)) {
                    continue;
                }
                let mut part = BTreeSet::new();
                let mut stack = vec![(x, y)];
                seen.insert((x, y));
                while let Some((px, py)) = stack.pop() {
                    part.insert((px, py));
                    for n in [(px + 1, py), (px - 1, py), (px, py + 1), (px, py - 1)] {
                        if inside(n.0, n.1)
                            && !seen.contains(&n)
                            && is_rock(table, world.get_cell(n.0, n.1))
                        {
                            seen.insert(n);
                            stack.push(n);
                        }
                    }
                }
                parts.push(part);
            }
        }
    }
    parts
}

/// Is this pixel byte something that holds other things (anything but air and water)?
fn is_solid(table: &MaterialTable, cell: u8) -> bool {
    cell != 0 && table.kind(cell) != Behaviour::Liquid
}

/// The average density of a bitmap's pixels (water = 1).
fn average_density(table: &MaterialTable, bitmap: &Bitmap) -> f32 {
    let (sum, n) = bitmap
        .cells
        .iter()
        .filter(|&&c| c != 0)
        .fold((0.0f32, 0u32), |(s, n), &c| (s + table.density(c), n + 1));
    if n == 0 {
        1.0
    } else {
        (sum / n as f32).max(0.1)
    }
}

/// Where a sand or water pixel at (x, y), inside a piece's footprint, can go (see the file header): sideways out of
/// the footprint then up through loose stuff, either side, or straight up; the nearest free spot (air, no piece, no
/// player) within [`PUSH_REACH_PX`]. None if there's nowhere.
fn find_room(
    world: &World,
    table: &MaterialTable,
    mask: &PixelMask,
    players: &[(i64, i64)],
    x: i64,
    y: i64,
) -> Option<(i64, i64)> {
    let width = world.size().width_px();
    let in_player = |px: i64, py: i64| {
        players.iter().any(|&(bx, by)| {
            (px - bx).rem_euclid(width) < PLAYER_W && py >= by && py < by + PLAYER_H
        })
    };
    let free = |px: i64, py: i64| {
        world.holds_row(py) // the sky counts (Spike 1 bridge K5)
            && world.get_cell(px, py) == 0
            && !mask.contains(px, py)
            && !in_player(px, py)
    };
    let through =
        |px: i64, py: i64| mask.contains(px, py) || movable(table, world.get_cell(px, py));
    let mut best: Option<((i64, i64), i64)> = None;
    // Up a column from (cx, cy), having already come `dist` px.
    let climb = |cx: i64, cy: i64, dist: i64, best: &mut Option<((i64, i64), i64)>| {
        let mut d = dist;
        let mut py = cy;
        while d <= PUSH_REACH_PX && best.is_none_or(|b| d < b.1) {
            if free(cx, py) {
                *best = Some(((cx, py), d));
                return;
            }
            if !through(cx, py) {
                return;
            }
            py -= 1;
            d += 1;
        }
    };
    for dir in [-1, 1] {
        let mut px = x + dir;
        let mut d = 1;
        while mask.contains(px, y) && d < PUSH_REACH_PX {
            px += dir;
            d += 1;
        }
        climb(px, y, d, &mut best);
    }
    climb(x, y - 1, 1, &mut best);
    best.map(|b| b.0)
}

/// What [`unstick`] did for a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unstick {
    /// Not inside a piece: nothing to do.
    Clear,
    /// Moved out to a free spot.
    Moved,
    /// Inside a piece with nowhere to go along a clear path (see [`Crumble::crush_box`]).
    Trapped,
}

/// If player `p`'s box overlaps a piece, move it to the nearest spot clear of pieces and ground, at most
/// [`UNSTICK_REACH_PX`] away: sideways, or away from the piece vertically (down if the piece is on the upper half of
/// the box, up if it's on the lower half). WHY never towards it: moving up "out" of a piece that landed on your head
/// would put you on top of it, through it.
///
/// The box moves out 1 px at a time in each direction, and a direction stops at the first box that touches rock
/// (review V-0010, H5: checking only the end spot jumped players through thin walls). WHY the start is exempt: if
/// the box already touches rock (rare), every first step would too, and the player could never be freed.
fn unstick(p: &mut Player, world: &World, mask: &PixelMask) -> Unstick {
    let in_piece = |x: f64, y: f64| box_in_piece(mask, x, y);
    if !in_piece(p.x, p.y) {
        return Unstick::Clear;
    }
    // Where the overlap is: the lowest overlapping row, measured from the top of the box.
    let (x0, y0) = (p.x.floor() as i64, p.y.floor() as i64);
    let lowest = (0..PLAYER_H)
        .rev()
        .find(|&r| (x0..x0 + PLAYER_W).any(|x| mask.contains(x, y0 + r)))
        .unwrap_or(0);
    let vertical = if lowest < PLAYER_H / 2 { 1.0 } else { -1.0 };
    let directions = [(-1.0, 0.0), (1.0, 0.0), (0.0, vertical)];
    // Per direction: has the path so far been clear of rock (since leaving any rock the box started in), and has
    // it hit rock after that (closed)?
    let mut clear_so_far = [!box_blocked(world, p.x, p.y); 3];
    let mut closed = [false; 3];
    for d in 1..=UNSTICK_REACH_PX {
        let d = d as f64;
        for (i, (sx, sy)) in directions.into_iter().enumerate() {
            if closed[i] {
                continue;
            }
            let (nx, ny) = (p.x + sx * d, p.y + sy * d);
            if box_blocked(world, nx, ny) {
                closed[i] = clear_so_far[i]; // rock in the way: no further this way
                continue;
            }
            clear_so_far[i] = true;
            if !in_piece(nx, ny) {
                p.x = nx.rem_euclid(world.size().width_px() as f64);
                p.y = ny;
                p.vy = p.vy.max(0.0);
                return Unstick::Moved;
            }
        }
    }
    Unstick::Trapped
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::flat_world;
    use sa_world::FIXED;

    #[test]
    fn extracting_an_island_moves_its_rock_and_leaves_its_sand() {
        let mut w = flat_world();
        for by in 20..23 {
            w.fill_block(10, by, Material::Stone);
        }
        w.set(84, 170, Material::Sand); // a sand pixel in block (10, 21)
        let before: usize = (0..260)
            .flat_map(|y| (0..200).map(move |x| (x, y)))
            .filter(|&(x, y)| w.get(x, y) == Material::Stone)
            .count();
        let table = MaterialTable::builtin();
        let (b, origin, chunks) =
            extract(&mut w, &table, None, &[(10, 20), (10, 21), (10, 22)]).unwrap();
        assert_eq!((b.w, b.h, origin), (8, 24, (80, 160)));
        assert_eq!(b.count(), 191, "every stone pixel, not the sand one");
        assert_eq!(
            w.get(84, 170),
            Material::Sand,
            "the sand stays in the world"
        );
        let after: usize = (0..260)
            .flat_map(|y| (0..200).map(move |x| (x, y)))
            .filter(|&(x, y)| w.get(x, y) == Material::Stone)
            .count();
        assert_eq!(after + b.count(), before, "moved, not copied");
        assert_eq!(chunks.into_iter().collect::<Vec<_>>(), vec![(1, 2)]);
    }

    #[test]
    fn a_pieces_bitmap_keeps_every_pixel_byte_exactly_and_puts_back_the_same() {
        // Two blocks of mixed rock, with the FIXED flag on some stone (flags must survive the trip).
        let mut w = flat_world();
        for (i, (x, y)) in (80..88)
            .flat_map(|x| (160..176).map(move |y| (x, y)))
            .enumerate()
        {
            let cell = match i % 3 {
                0 => Material::Stone as u8,
                1 => Material::Dirt as u8,
                _ => Material::Stone as u8 | FIXED,
            };
            w.set_cell(x, y, cell);
        }
        let before: Vec<u8> = (160..176)
            .flat_map(|y| (80..88).map(move |x| (x, y)))
            .map(|(x, y)| w.get_cell(x, y))
            .collect();
        let table = MaterialTable::builtin();
        let (b, (ox, oy), _) = extract(&mut w, &table, None, &[(10, 20), (10, 21)]).unwrap();
        assert_eq!((ox, oy, b.w, b.h), (80, 160, 8, 16));
        // Out of the world into the bitmap: byte for byte.
        let in_bitmap: Vec<u8> = (0..16)
            .flat_map(|y| (0..8).map(move |x| (x, y)))
            .map(|(x, y)| b.get(x, y))
            .collect();
        assert_eq!(in_bitmap, before, "material and flags kept exactly");
        assert!((160..176).all(|y| (80..88).all(|x| w.get_cell(x, y) == 0)));
        // And back (what slice 3 will do when a piece settles): the world is as it was.
        for y in 0..b.h {
            for x in 0..b.w {
                w.set_cell(ox + x, oy + y, b.get(x, y));
            }
        }
        let back: Vec<u8> = (160..176)
            .flat_map(|y| (80..88).map(move |x| (x, y)))
            .map(|(x, y)| w.get_cell(x, y))
            .collect();
        assert_eq!(back, before);
    }

    #[test]
    fn the_weak_block_rule_takes_what_hangs_only_on_the_island() {
        // An island block (10, 20) with three nubs in the weak blocks round it:
        // - right (block 11, 20): 2 × 2 px touching only the island → goes with the piece;
        // - left (block 9, 20): a strip touching the island AND a ground pillar at x 70 → stays;
        // - below (block 10, 21): a 1 × 1 px dot touching nothing → becomes a crumb.
        let mut w = flat_world();
        let table = MaterialTable::builtin();
        w.fill_block(10, 20, Material::Stone);
        for (x, y) in [(88, 162), (89, 162), (88, 163), (89, 163)] {
            w.set(x, y, Material::Dirt);
        }
        for x in 70..80 {
            w.set(x, 165, Material::Dirt);
        }
        for y in 166..200 {
            w.set(70, y, Material::Dirt); // the strip's pillar down to the ground
        }
        w.set(84, 174, Material::Stone);
        let (b, origin, _) = extract(&mut w, &table, None, &[(10, 20)]).unwrap();
        assert_eq!(origin, (80, 160));
        assert_eq!(
            (b.w, b.h),
            (16, 8),
            "the bitmap grew to take the right-hand block"
        );
        assert_eq!(b.count(), 64 + 4);
        assert_eq!(w.get(88, 162), Material::Air, "the hanging nub went");
        assert_eq!(w.get(75, 165), Material::Dirt, "the strip stays");
        assert!(!sa_world::is_loose(w.get_cell(75, 165)));
        assert!(
            sa_world::is_loose(w.get_cell(84, 174)),
            "the dot is a crumb now"
        );
    }

    /// V-0010 L1: a stalactite hanging across the border between two weak blocks goes with the piece. Each block's
    /// half used to see the other half as "other ground", so both stayed (and fell as crumbs later).
    #[test]
    fn a_stalactite_across_a_block_border_goes_with_the_piece() {
        let mut w = flat_world();
        let table = MaterialTable::builtin();
        w.fill_block(10, 20, Material::Stone);
        w.fill_block(11, 20, Material::Stone);
        for y in 168..174 {
            for x in 86..90 {
                w.set(x, y, Material::Stone); // 4 × 6 px, half in block (10, 21), half in block (11, 21)
            }
        }
        let (b, _, _) = extract(&mut w, &table, None, &[(10, 20), (11, 20)]).unwrap();
        assert_eq!(
            b.count(),
            128 + 24,
            "the whole stalactite went with the piece"
        );
        assert_eq!(w.get(87, 170), Material::Air);
        assert_eq!(w.get(88, 170), Material::Air);
    }

    #[test]
    fn sand_inside_a_footprint_goes_out_beside_it_and_up() {
        let mut w = flat_world();
        let table = MaterialTable::builtin();
        // A sand bed rows 190..200; a footprint 16 wide over rows 186..194 (dug 4 px into the sand).
        for y in 190..200 {
            for x in 80..140 {
                w.set(x, y, Material::Sand);
            }
        }
        let mut mask = PixelMask::new(w.size());
        for y in 186..194 {
            for x in 100..116 {
                mask.insert(x, y);
            }
        }
        let room = find_room(&w, &table, &mask, &[], 101, 192).unwrap();
        assert_eq!(room, (99, 189), "out the left side, up to the surface");
        let room = find_room(&w, &table, &mask, &[], 114, 192).unwrap();
        assert_eq!(room, (116, 189), "out the right side");
        // A player standing right there: not into their box.
        let room = find_room(&w, &table, &mask, &[(95, 168)], 101, 192).unwrap();
        assert_ne!(room, (99, 189));
    }

    #[test]
    fn a_player_caught_inside_a_piece_is_moved_out() {
        let w = flat_world();
        let mut mask = PixelMask::new(w.size());
        for y in 170..182 {
            for x in 95..125 {
                mask.insert(x, y);
            }
        }
        let mut p = Player::new(0, 100.0, 178.0); // feet on the ground at 200, head inside the piece
        assert_eq!(unstick(&mut p, &w, &mask), Unstick::Moved);
        let (x0, y0) = (p.x.floor() as i64, p.y.floor() as i64);
        assert!(!mask.any_in(x0, y0, x0 + PLAYER_W, y0 + PLAYER_H));
        assert!(!box_blocked(&w, p.x, p.y));
    }

    /// V-0010 H5: two 4 px stone walls 16 px apart, the player between them, a piece over their head reaching past
    /// both walls. The nearest spot clear of the piece is past a wall; the player must not be moved THROUGH it (the
    /// old rule only checked the end spot, so it jumped 23 px through the wall).
    #[test]
    fn moving_a_player_out_of_a_piece_never_goes_through_a_thin_wall() {
        let mut w = flat_world();
        for y in 168..200 {
            for x in (96..100).chain(116..120) {
                w.set(x, y, Material::Stone);
            }
        }
        let mut mask = PixelMask::new(w.size());
        for y in 170..182 {
            for x in 86..130 {
                mask.insert(x, y);
            }
        }
        let start = (103.0, 178.0);
        let mut p = Player::new(0, start.0, start.1);
        let result = unstick(&mut p, &w, &mask);
        // Every box between the old spot and the new one (1 px steps) is clear of rock.
        let steps = (p.x - start.0).abs().max((p.y - start.1).abs()) as i64;
        for i in 0..=steps {
            let f = if steps == 0 {
                0.0
            } else {
                i as f64 / steps as f64
            };
            let (x, y) = (start.0 + (p.x - start.0) * f, start.1 + (p.y - start.1) * f);
            assert!(
                !box_blocked(&w, x, y),
                "the box at ({x}, {y}) is inside a wall"
            );
        }
        assert_eq!(
            result,
            Unstick::Trapped,
            "nowhere to go without crossing rock"
        );
        assert_eq!((p.x, p.y), start, "a trapped player isn't moved");
    }

    /// Spike 1 M0 (C3, V-0012 #3), moved up by the bridge (K5): a player standing on a ship's deck 5,000 px ABOVE
    /// y = 0 stays on it for two seconds (the deck is held still). Before M0 the piece mask ignored the sky; M0's sky
    /// band stopped as many rows up as the world has (512 px in this test world, 2,048 px on Spike 0), so up here the
    /// player still fell through. Since the bridge every mask holds the whole sky.
    #[test]
    fn a_player_on_a_deck_far_above_the_old_top_edge_stays_on() {
        let mut s = crate::Server::new(flat_world());
        let mut deck = Bitmap::new(96, 8);
        for y in 0..8 {
            for x in 0..96 {
                deck.set(x, y, Material::Stone as u8);
            }
        }
        let t = s.tuning;
        let id = (s.crumble).add_body(
            deck,
            (100, -5000),
            BodyKind::Ship,
            &s.materials,
            &t,
            &s.world,
        );
        // Hold the deck still (as the lost-piece safety net does), so only the player can move.
        let piece = s.crumble.pieces.get_mut(&id).unwrap();
        piece.frozen = true;
        let pose = piece.pose;
        s.crumble.physics.as_mut().unwrap().freeze_piece(id, pose);
        let on_deck = -5000.0 - crate::player::PLAYER_H as f64;
        s.add_player(crate::LOCAL_PLAYER, 140.0, on_deck);
        for _ in 0..120 {
            s.tick();
        }
        let y = s.players()[0].y;
        assert!(
            (y - on_deck).abs() < 1.0,
            "still standing on the deck (y {y}, deck top -5000)"
        );
    }
}
