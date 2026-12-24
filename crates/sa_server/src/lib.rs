//! # sa_server: the GAME itself, one authoritative loop, even in single-player
//!
//! The server owns the real world. Clients send what their player is pressing ([`sa_net::ClientMsg`]); the server
//! runs fixed 60 Hz ticks ([`Server::tick`]) and answers with what changed ([`sa_net::ServerMsg`]). Because the
//! rules only ever run here, a second player (M7) sees exactly the same world.
//!
//! Files:
//! - `tuning.rs`: how the game feels (speeds, jump height, gravity, mining, sand, water, crumbs). Numbers, with what
//!   each one does; all changeable live from the debug panel (F5).
//! - `player.rs`: moving a player box through the pixel world (collisions, stepping up small bumps, jumping,
//!   swimming, and the player's body in sand: pushing it, sinking, struggling up; M3b).
//! - `sand.rs`: the pixel work behind the player's body in sand (how deep it is, pushing it aside).
//! - `water.rs`: the player's body in water (how deep it is, pushing water aside so pools rise; water-lite, G-0014).
//!   With `sa_sim`'s `motion/liquid.rs`, the only code that knows how water works.
//! - `edit.rs`: digging (chipping pixels) and placing 8×8 blocks, within reach; and the test bench tools Pour and
//!   Vacuum (M3b).
//! - `crumble.rs` (M4 slice 2): islands nothing holds up break off and fall as pieces; their footprints push sand and
//!   water aside and hold players up. With `piece.rs` (a piece's pixels, its collider rectangles, which world pixels
//!   it covers) and `physics.rs` (the Rapier world: terrain colliders, piece bodies, player boxes, the seam window;
//!   the only file that talks to Rapier).
//! - `held.rs`: the planet's own sand is generated HELD, like rock, until a change comes near it (Hearty, Q-0019).
//! - M4 slices 3–4 (G-0015): `crumble/settle.rs` (resting pieces turn back into pixels, or rubble), `shear.rs` (the
//!   exact three-shear turn they settle with), `crumble/chips.rs` (hard landings knock pixels off), `splash.rs` (fast
//!   bodies throw water), `particles.rs` (the one pixel-particle system all of those fly in) and
//!   `particle_tuning.rs` (the F5 Particles tab's numbers).
//! - `save.rs` (M6): [`Server::snapshot`] and [`Server::restore`]: everything needed to carry on exactly, out to a
//!   save and back (format: crate `sa_save`). Only chunks that changed since generation are saved
//!   ([`Server::changed_chunks`], also what a late-joining guest is sent). Flying particles are landed first
//!   ([`Server::land_all_particles`]), so a save never holds pixels in mid-air.
//! - `clients.rs` (M7): one outbox per player. The tick's news (changed chunks, pieces added, moved, gone, the
//!   particle frame) becomes each player's messages: everything at once for the player on this PC, near things first
//!   inside a byte budget for a guest.
//! - `guests.rs` (M7 step C): what a guest gets besides the world: the host's feel numbers (`Tuning`, after every
//!   change, the F5 Particles tab's numbers included), its materials after a reload, and its numbers for the guest's
//!   F3 (`Stats`, once a second).
//! - this file: the [`Server`] that ties them together, plus the sand simulation (crate `sa_sim`, M3).
//!
//! **One tick, in order:** players move (their bodies push sand and water aside; pieces are solid to them) and
//! dig/place → tiny islands left by mining become crumbs → **pieces** take a physics step; whatever their new
//! footprints cover is pushed aside, and a player caught inside one is moved out → **particles** made so far (chips,
//! splashes, flying crumbs) join the flying ones, and they all fly one tick and land → the sand simulation wakes where
//! pixels changed, and round any player who moved and had something resting against them → the simulation runs over
//! the awake chunks (players' boxes and pieces hold falling sand up) → every 30 ticks crumbs pack or fade → the
//! **support** check (M4 slice 1) recounts the blocks of every chunk that changed and finds what nothing holds up any
//! more → pieces that have rested long enough **settle** back into pixels, and what can't be held becomes rubble
//! (slice 3; their clashes become particles) → the physics terrain catches up with those chunks, and islands that have
//! waited the grace time **break off** (slice 2) → held generated sand near this tick's changes is let go (`held.rs`)
//! → changed chunks, piece news and the particle frame go into every player's **outbox** (M7); [`Server::tick`]
//! returns the local player's messages, and [`Server::messages_for`] each guest's. Turning F5 "push water" on or off
//! wakes the water round every player.
//!
//! **Players and outboxes** (M7): player 0 is the one on this PC (the local link: no byte budget). Guests (1, 2…)
//! join with [`Server::join_player`]: they get a `Welcome`, then every chunk that changed since the start and every
//! piece, near first, inside the budget. The server never sees a socket; whoever holds the link delivers. A world
//! loaded from a save (M6) counts its saved chunks as changed since the start, so a guest gets them too.
//!
//! Coming later: particle `Burst` events instead of whole particle frames (G-0017; the bursts are already collected
//! in [`Server::particle_news`]).

mod background;
mod clients; // background walls (G-0039): mining, building, saving and counting back walls
// Background walls part B (G-0039): every mined pixel drops a crumb; a block's worth near a player is collected.
mod collect;
pub use collect::{BlockWorth, CrumbStats, CrumbsTuning, MiningTuning, bank_block};
// Idea I-0162: while someone mines, loose crumbs near the mining point shuffle sideways (the cut opens).
mod rumble;
// Spike 1 M0 (G-0020): nothing made or lost, checked every tick (the tools' ledger).
mod conservation;
// Spike 1 M0 (G-0020, I-0075): the simulation zone, full speed near players and slower far away.
mod crumble;
mod edit;
// Spike 1 M3 (G-0024): floating, flooding and walking aboard; slice A: the test bench (`floating.rs`).
mod floating;
mod guests;
mod held;
mod meet; // I-0161 run 2 S3 (G-0058): a fast body pays for the water it hits, and where that water flies
pub use meet::{SplashWay, WaterMeet};
mod particle_search; // fix run 16 (E-0080): where a new particle starts, the same cell found faster
mod particle_tuning;
mod particles;
mod physics;
mod piece;
mod place;
mod player;
// Report key (G-0026 step 3): read-only views of a player for the gameplay log (`report_view.rs`).
mod report_view;
pub use floating::AboardStats;
pub use report_view::PlayerView; // report key: the gameplay log reads walking aboard's numbers through the session
mod sand;
mod save;
#[cfg(test)]
mod scale_review_tests;
#[cfg(test)]
mod settle_tests;
mod shear;
// Spike 1 bridge K2–K4 (G-0025): which sky chunks changed, for saves (`!sky`) and joining guests (`sky.rs`); run 3
// (L1–L3): the sky's sand gravity, the support band's line, the sky's counters; L5: its two settings.
mod sky;
mod sky_tuning;
pub use sky_tuning::SkyTuning;
// Plan G-0045 (one kind of body, slice 1): the `bodies.*` settings; `crumble/caps.rs` reads them.
pub mod bodies_tuning; // public for its wire form (`on_the_wire`), which the golden settings test reads
pub use bodies_tuning::{
    AboardRule, BodiesTuning, BodyModel, DigRule, GrainsRule, RoomsRule, WetSettle,
};
// Plan G-0056 (room cargo, slice 1): the `cargo.*` settings; `floating/room_cargo.rs` reads them.
mod cargo_tuning;
pub use cargo_tuning::{CargoModel, CargoTuning, DigInside};
// Spike 1 M4 (slice 1): the wind field and the weather, nothing pushed yet (`wind.rs`; the formula is `sa_sim::wind`).
pub mod wind;
// Spike 1 M1 (G-0022): flying to space: the ring maths, fading gravity, the F5 Space tab (`space.rs`).
pub mod space;
mod zone;
// M5 (G-0019): ships you get into with E and fly, and the crate in the hold (`ship.rs`).
mod ship;
mod splash;
mod tuning;
// Spike 1 bridge (G-0025 T1–T3): every world setting as one row (key, F5 tab, label, help, ⚠, range), the one
// place their ranges are enforced, and lenient reading of saved tunings.
pub mod tuning_table;
mod water;
// Fix run 2 (E-0007, G-0032): falling water never holds a player up, and carries them down (`water_fall.rs`).
mod water_fall;
// Fix run 9 (E-0049): water passes a standing player (`water_round.rs`).
mod water_round;
// Spike 1 M2 (G-0023): the water switches (`water_tuning.rs`) and the body-wide water step after the simulation
// (`water_tick.rs`: bodies and the leveller).
mod water_tick;
mod water_tuning;
// Spike 1 M2 run 2 (G-0023 D–E): surface waves and the current map, the server's side.
mod water_waves;
// Spike 1 M3 run 5b: where each tick's time went, part by part (stutter reports explain themselves).
mod tick_cost;
pub use sa_sim::water::{Spring, SpringParams, Springs, liquid_lut};
pub use tick_cost::{PARTS as TICK_PARTS, TickCost, TickPart};
pub use water_tick::WaterStats;
pub use water_tuning::WaterTuning;
pub use water_waves::WaveTick;
pub use water_waves::from_wire as wave_kick_from_wire; // gravity everywhere S2: a tick of waves with the gravity it stepped at
// Gravity everywhere (slice S0): the ONE "gravity here" every system asks, and the law table (`gravity_here.rs`).
pub mod gravity_here;
pub use gravity_here::{GravityHere, gravity_label};

pub use background::{BackgroundTuning, front_is_clear}; // background walls (G-0039)
pub use clients::{ClientNetStats, NewPiece, apply_chunk, player_chunk};
pub use conservation::{ConservationReport, Ledger, Mismatch};
pub use edit::{DIG_RADIUS_PX, Edits, REACH_PX, act_with, aim_point, mining_cells};
pub use floating::CargoNewsStats; // plan G-0056 slice 4: room cargo news to guests
pub use floating::DepthOff; // gravity everywhere S1 (detector #15)
pub use floating::RoomDownStats; // ship tests S4: the pull inside moving ships
pub use floating::RoomFinderStats; // plan G-0045 slice 2: rooms by shape (`floating/body_rooms.rs`)
pub use floating::RoomSpaceStats; // fix run 17 (E-0096): room pixels bodies cover, bodies in room water
pub use floating::ShipDigStats; // Spike 1 M3 run 5a (E0): digging ships
pub use floating::bitmap_parts; // plan G-0045 slice 4: a body's separate parts (`floating/body_dig.rs`)
pub use floating::{BodyCargo, CargoStats}; // plan G-0056: room cargo
pub use floating::{FloatInfo, FloatingStats, FloatingTuning, WATER_DRAG_PER_S};
pub use floating::{FloodStats, ONE_G_PX, RoomFlow}; // Spike 1 M3 run 4 (D4): flooding
pub use particle_tuning::ParticleTuning;
pub use particles::{Burst, BurstKind, Particle, ParticleStats, Particles};
pub use player::snapshot::saved_choices;
pub use player::{PLAYER_H, PLAYER_W, Player};
pub use sa_sim::{SimStats, SimTuning, Support, SupportKind, SupportStats, SupportTuning};
pub use ship::{
    Crate, Ship, ShipPlan, ShipStats, ShipTuning, TINY_SHIP, in_hollow, to_local, to_world,
};
pub use tuning::{
    DISPLACE_LIFT_MAX_PX, NET_BUDGET_MAX_KB, NET_BUDGET_MIN_KB, NetTuning, PLANET_G_MAX,
    PLANET_G_MIN, SUPPORT_BUDGET_MAX, Tuning, ZoneTuning,
}; // Spike 1 M3 (A5): `tuning.floating`

use clients::{Clients, News};
use crumble::Crumble;
pub use crumble::{BodyCaps, BodyKind, CrumbleStats, PUSH_REACH_PX, Piece};
// I-0161 run 2 S1: ploughing's numbers (the harness's `MomentumLedger`, `PloughBlocks`; the flight log).
pub use crumble::{PloughCounts, PloughEvent, PloughLedger, ThrownSum};
// I-0161 run 2 S2: knocking settled debris loose (the harness's `KnockedLoose`, the flight log, detectors #33 and #34).
pub use crumble::{KnockBlocked, KnockCounts, KnockEvent};
// HS-0: which player made a body and who touched it last (`crumble/authors.rs`).
pub use crumble::{Authors, CameLoose, How, Touch};
pub use physics::{PX_PER_M, PhysicsStats};
pub use physics::{PloughStats, is_loose_grain};
pub use piece::{Bitmap, Pose as PieceAt};
use sa_net::{ClientMsg, DebugCmd, PlayerId, PlayerInput, PlayerState, ServerMsg, Welcome};
use sa_sim::{Obstacle, Sim};
use sa_world::{BLOCK_PX, ID_MASK, Material, MaterialTable, World};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Instant;

/// Seconds per tick.
pub const TICK_DT: f64 = 1.0 / 60.0;

/// The player on the server's own PC (single-player, or the host). Its outbox has no byte budget.
pub const LOCAL_PLAYER: PlayerId = 0;

/// How to build this world from scratch, as a guest must (M7): the scenario's name and text, and the materials
/// text. The front end sets it after loading ([`Server::set_recipe`]); every `Welcome` carries it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recipe {
    pub scenario_name: String,
    pub scenario: String,
    pub materials: String,
}

/// The game server.
pub struct Server {
    world: World,
    players: Vec<Player>,
    /// The latest input from each player (kept until a newer one arrives).
    inputs: HashMap<PlayerId, PlayerInput>,
    tick: u64,
    /// Chunks changed since the last tick's messages.
    dirty: BTreeSet<(i64, i64)>,
    pub tuning: Tuning,
    /// What each material does (from data/materials.ron).
    materials: MaterialTable,
    /// The falling sand and water simulation (which chunks are awake, where the crumbs are).
    sim: Sim,
    /// F5 "step": run the paused simulation for one tick.
    step_once: bool,
    /// Time the simulation took in the last tick (all its steps plus the crumb check), microseconds.
    sim_us: u64,
    /// What holds each block up (M4 slice 1). None while F5 "crumble" is off: no tracking at all, the M3 world.
    support: Option<Support>,
    /// F5 "full sweep now": run one at the end of the next tick.
    sweep_now: bool,
    /// Time the support update took in the last tick, microseconds.
    support_us: u64,
    /// Falling pieces (M4 slice 2): break-off, the Rapier world, footprints. See `crumble.rs`.
    crumble: Crumble,
    /// Pixels players changed this tick (dug, placed, poured, vacuumed): held generated sand near them is let go at
    /// the end of the tick (`held.rs`, Hearty's Q-0019).
    held_changes: Vec<(i64, i64)>,
    /// Each chunk's change counter when the world was generated (or, after a load, when the untouched world was
    /// generated again): a chunk whose counter has moved since has changed. The ONE record of "changed since the
    /// start" (`save.rs` [`Server::changed_chunks`]): M6 saves exactly these chunks, and M7 sends exactly these to a
    /// guest that joins late (it rebuilds the rest from the scenario). The sky's are a map (Spike 1 bridge K2).
    base_versions: sky::ChunkVersions,
    // ---- M7: outboxes and joining (G-0017) ----
    /// Every player's outbox (see `clients.rs`).
    clients: Clients,
    /// The untouched world's fingerprint (a guest checks its rebuilt planet against it). After a load, the
    /// regenerated world's before the saved chunks were laid over it (`save.rs`): that's what a guest rebuilds.
    start_fingerprint: u64,
    /// How to build this world from scratch (None until the front end says).
    recipe: Option<Recipe>,
    /// HS-0: whose player number is whose in this world, for good (`sa_net` `people.rs`). Saved with it; whoever holds
    /// the link lends it to the link while guests say hello.
    pub people: sa_net::People,
    /// Time the outboxes took in the last tick (all players), microseconds.
    net_us: u64,
    /// Real encoded bytes of every piece message so far (`CrumbleStats::total_bytes`).
    piece_bytes_total: u64,
    // ---- M4 slices 3–4 (G-0015) ----
    /// Flying pixel particles (M4 slices 3–4): see `particles.rs`.
    particles: Particles,
    /// Particles the server itself made this tick (flying mining crumbs), waiting to join the flying ones.
    pending_spawns: Vec<particles::Spawn>,
    // ---- M7 step C ----
    /// What the guests were last sent besides the world: the feel numbers (M7 step C, `guests.rs`).
    extras: guests::GuestExtras,
    // ---- M5 (G-0019) ----
    /// Ships, crates and who is riding (`ship.rs`). A rider's player is kept there, out of `players`.
    ships: ship::Ships,
    // ---- Spike 1 M0 (G-0020) ----
    /// Nothing made or lost: the totals at the start and the tools' ledger (`conservation.rs`).
    conservation: conservation::Conservation,
    // ---- Spike 1 M2 (G-0023) ----
    /// Spike 1's water between ticks: the bodies of water and the water step's numbers (`water_tick.rs`).
    water: water_tick::WaterState,
    // ---- Spike 1 M1 (G-0022) ----
    /// The flown ship's laps since it was last put somewhere (`space/flight.rs`).
    laps: space::LapLog,
    /// Spike 1 M1 run 2: re-entry heat, driftmail's outbox and the space counters (`space/state.rs`).
    space: space::SpaceState,
    // ---- Spike 1 M3 (G-0024) ----
    /// Floating, flooding and walking aboard between ticks; slice A: the test bench's path (`floating.rs`).
    floating: floating::FloatingState,
    // ---- Spike 1 M3 run 5b ----
    /// Where the last tick's time went, part by part (`tick_cost.rs`).
    tick_cost: TickCost,
    // ---- Background walls (G-0039) ----
    /// The back-wall tools, the back walls' "nothing made or lost" ledger and their start (`background.rs`).
    back: background::BackState,
    // ---- Background walls part B: mining crumbs (G-0039) ----
    /// Every player's collected tally, the crumbs flying into players, and the crumb numbers (`collect.rs`).
    crumbs: collect::CrumbState,
    // ---- Spike 1 M4 (wind and weather) ----
    /// This tick's weather, the local wind sources and the shelter map (`wind.rs`).
    wind: wind::WindState,
}

impl Server {
    /// A server for this world, with no players yet, using the built-in materials. Counts every block for the
    /// support check straight away (about 20 ms on the Spike 0 planet), and builds the physics terrain (about 45 ms).
    pub fn new(world: World) -> Server {
        let mut tuning = Tuning::default();
        tuning.set_planet(world.size()); // Spike 1 M1: the planet's shape comes from its size
        let materials = MaterialTable::builtin();
        let support = (tuning.support.on).then(|| sky::support_for(&world, &materials, &tuning)); // bridge L2: band now
        let crumble = Crumble::new(&world, &materials, &tuning);
        Server {
            sim: Sim::new(world.size()),
            base_versions: save::chunk_versions(&world),
            start_fingerprint: world.fingerprint(),
            back: background::BackState::new(&world), // background walls (G-0039)
            world,
            players: vec![],
            inputs: HashMap::new(),
            tick: 0,
            dirty: BTreeSet::new(),
            tuning,
            materials,
            step_once: false,
            sim_us: 0,
            support,
            sweep_now: false,
            support_us: 0,
            crumble,
            held_changes: Vec::new(),
            clients: Clients::default(),
            recipe: None,
            people: sa_net::People::default(),
            net_us: 0,
            piece_bytes_total: 0,
            particles: Particles::new(),
            pending_spawns: Vec::new(),
            extras: guests::GuestExtras::default(),
            ships: ship::Ships::default(),
            conservation: conservation::Conservation::default(),
            water: water_tick::WaterState::default(),
            laps: space::LapLog::default(),
            space: space::SpaceState::default(),
            floating: floating::FloatingState::default(),
            tick_cost: TickCost::default(),
            crumbs: collect::CrumbState::default(), // part B: mining crumbs
            wind: wind::WindState::default(),       // Spike 1 M4
        }
    }

    /// Use these materials (loaded from data/materials.ron) instead of the built-in ones. If they change how
    /// anything is counted (which bytes are liquid), the physics terrain is counted again.
    pub fn set_materials(&mut self, table: MaterialTable) {
        let recount = !self.materials.moves_like(&table);
        self.materials = table;
        self.water.bodies = None; // which bytes are liquid may have changed: Spike 1's bodies are built again
        if recount {
            self.crumble
                .rebuild_terrain(&self.world, &self.materials, &self.tuning);
        }
    }

    /// The material table the server is using.
    pub fn materials(&self) -> &MaterialTable {
        &self.materials
    }

    /// Wake the sand simulation in a rectangle of world pixels (x0..x1, y0..y1): anything loose there settles.
    /// Used after a scenario builds its structures.
    pub fn wake_rect(&mut self, x0: i64, y0: i64, x1: i64, y1: i64) {
        self.sim.wake_rect(x0, y0, x1, y1);
    }

    /// What the simulation did in the last tick (for the F3 overlay and harness reports). `step_us` is the whole
    /// simulation time of the tick.
    pub fn sim_stats(&self) -> SimStats {
        SimStats {
            step_us: self.sim_us,
            crumb_chunks: self.sim.crumb_chunk_count(),
            ..self.sim.stats
        }
    }

    /// The chunks the simulation will look at next tick (for drawing them in the F3 overlay). Sky chunks woken but
    /// never stored are left out (Spike 1 bridge L1: they're all air, and the next step drops them).
    pub fn active_chunks(&self) -> Vec<(i64, i64)> {
        let all = self.sim.active_chunks();
        all.into_iter()
            .filter(|&(cx, cy)| self.steppable(cx, cy))
            .collect()
    }

    /// How many chunks the simulation will look at next tick (0 = everything is still).
    pub fn active_chunk_count(&self) -> usize {
        self.active_chunks().len()
    }

    /// What holds each block up (M4 slice 1). None while F5 "crumble" is off.
    pub fn support(&self) -> Option<&Support> {
        self.support.as_ref()
    }

    /// The support check's work and timing numbers; `last_us` is the whole support update of the last tick. All zero
    /// while crumble is off.
    pub fn support_stats(&self) -> SupportStats {
        match &self.support {
            Some(s) => SupportStats {
                last_us: self.support_us,
                ..s.stats()
            },
            None => SupportStats::default(),
        }
    }

    /// Every strong block nothing holds up any more, as block coordinates (bx, by). Empty while crumble is off.
    pub fn unsupported_blocks(&self) -> Vec<(i64, i64)> {
        self.support
            .as_ref()
            .map_or(Vec::new(), Support::unsupported)
    }

    /// The falling pieces now, by id (M4 slice 2).
    pub fn pieces(&self) -> &BTreeMap<u32, Piece> {
        self.crumble.pieces()
    }

    /// The pieces' work and timing numbers (F5 Crumble tab, harness reports).
    pub fn crumble_stats(&self) -> CrumbleStats {
        self.crumble.stats
    }

    /// Every piece's collider rectangles as four corners each, in world pixels (collider debug drawing).
    pub fn piece_outlines(&self) -> Vec<[(f64, f64); 4]> {
        self.crumble
            .physics()
            .map_or(Vec::new(), |p| p.piece_outlines())
    }

    /// Is block (bx, by) solid in the physics terrain right now? (Collider debug drawing.)
    pub fn physics_solid_block(&self, bx: i64, by: i64) -> bool {
        self.crumble
            .physics()
            .is_some_and(|p| p.is_solid_block(bx, by))
    }

    /// The chunk column the physics seam window starts at (see `physics.rs`).
    pub fn physics_seam_col(&self) -> Option<i64> {
        self.crumble.physics().map(|p| p.seam_col())
    }

    /// How many pixels of each material there are in the world AND in every piece: what must stay the same when
    /// pieces break off and fall (M4 slice 2: "pixels conserved"). Index = material id (flags ignored). The world's
    /// part is the world's running count (Spike 1 M0), so this is cheap enough to ask every tick.
    pub fn material_totals(&self) -> [u64; 64] {
        let mut out = self.world.material_counts();
        for p in self.crumble.pieces().values() {
            for &c in p.bitmap.cells.iter().filter(|&&c| c != 0) {
                out[(c & ID_MASK) as usize] += 1;
            }
        }
        self.particles.add_totals(&mut out); // and every flying particle (slices 3–4)
        out[sa_world::Material::Water as usize] += self.room_water_total(); // Spike 1 M3 (D3): water in ships' rooms
        self.haul_totals(&mut out); // part B: mining crumbs flying into a player
        self.cargo_totals(&mut out); // plan G-0056: grains lying in bodies' rooms (`floating/room_cargo.rs`)
        out
    }

    /// A short number that summarises the world's pixels AND every piece (its pixels and exact pose): two runs with
    /// the same fingerprint ended the same (the harness checks runs repeat exactly).
    pub fn fingerprint(&self) -> u64 {
        let mut h = self.world.fingerprint();
        let mut mix = |v: u64| {
            h ^= v;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        };
        for p in self.crumble.pieces().values() {
            mix(p.id as u64);
            mix(p.pose.x.to_bits());
            mix(p.pose.y.to_bits());
            mix(p.pose.angle.to_bits());
            for &c in &p.bitmap.cells {
                mix(c as u64);
            }
        }
        for q in self.particles.iter() {
            mix(q.cell as u64);
            mix(q.x.to_bits());
            mix(q.y.to_bits());
        }
        let hauls = self.haul_hash(); // part B: crumbs flying into players (0 = none, nothing mixed)
        if hauls != 0 {
            mix(hauls);
        }
        let cargo = self.cargo_hash(); // plan G-0056: grains in rooms (0 = none, nothing mixed)
        if cargo != 0 {
            mix(cargo);
        }
        h
    }

    /// Add a player with its box's top-left at (x, y), moved up out of the ground if needed. It gets an outbox: player
    /// 0 ([`LOCAL_PLAYER`]) the local one without a byte budget, anyone else a guest's. The outbox starts empty: this
    /// is for a client that already has the world as it is now (single-player at the start). A guest joining later
    /// uses [`Server::join_player`].
    pub fn add_player(&mut self, id: PlayerId, x: f64, y: f64) -> PlayerState {
        let mut p = Player::new(id, x, y);
        p.unstick(&self.world);
        let s = p.state();
        // The same id again (a respawn): its old box leaves without walking away, so what rested on it may move now
        // (outside review WS-04). A new id has no old box, and nothing changes.
        let places = self.crumble.places();
        if let Some(old) =
            (self.players.iter().find(|q| q.id == id)).map(|q| obstacle_of(q, places))
        {
            let grow = self.tuning.sim.water_spread.max(1);
            self.sim.player_gone(id, Some(old), grow);
        }
        self.players.retain(|q| q.id != id);
        self.ships.forget_player(id); // M5: never both walking and riding
        self.players.push(p);
        self.clients.add(id, id == LOCAL_PLAYER);
        s
    }

    /// A guest joins now (M7): add its player at (x, y), queue its `Welcome` (if the front end has set the
    /// [`Recipe`]), then every chunk that changed since the start (or every chunk, with F5 "joining: stream") and
    /// every piece; tell the other players.
    pub fn join_player(&mut self, id: PlayerId, x: f64, y: f64) -> PlayerState {
        let state = self.add_player(id, x, y);
        let chunks: Vec<(i64, i64)> = match self.tuning.net.join_mode {
            // The chunks whose change counter moved since the start (the same list a save keeps, `save.rs`).
            sa_net::JoinMode::Rebuild => self.changed_chunks(),
            sa_net::JoinMode::StreamAll => self.all_chunks(),
        };
        // Background walls (G-0039): and every chunk whose back wall changed since the start (it goes with them).
        let mut chunks = chunks;
        for c in self.changed_back_chunks() {
            if !chunks.contains(&c) {
                chunks.push(c);
            }
        }
        let pieces: Vec<NewPiece> = self.crumble.pieces().values().map(new_piece).collect();
        let welcome = self.recipe.clone().map(|r| Welcome {
            player: id,
            tick: self.tick,
            scenario_name: r.scenario_name,
            scenario: r.scenario,
            materials: r.materials,
            start_fingerprint: self.start_fingerprint,
            catch_up_chunks: chunks.len() as u32,
            catch_up_pieces: pieces.len() as u32,
        });
        let size = self.world.size();
        if let Some(v) = self.clients.get_mut(id) {
            if let Some(w) = welcome {
                v.push_must(ServerMsg::Welcome(Box::new(w)));
            }
            v.catch_up(chunks, pieces, self.tick, size);
        }
        self.welcome_extras(id); // the host's feel numbers (M7 step C, `guests.rs`)
        self.welcome_heat(id); // Spike 1 M1 (C5): every hot ship's glow (`space/heat.rs`)
        self.welcome_rooms(id); // Spike 1 M3 run 4 (D6): ships' rooms and room water (`floating/room_news.rs`)
        self.welcome_ship_backs(id); // background walls (G-0039): ships' mined back walls
        self.welcome_collected(id); // part B: the guest's own collected tally, if it has one
        self.clients
            .tell_others(id, &ServerMsg::PlayerJoined { id });
        state
    }

    /// A player leaves (M7): its box, input and outbox go, and the others are told. Physics drops its box on the next
    /// piece step (`physics.rs` `set_players`). True if there was such a player.
    pub fn remove_player(&mut self, id: PlayerId) -> bool {
        // Its box leaves the world: sand resting on it, or water it held back, may move now (outside review WS-04).
        let places = self.crumble.places();
        let last_box = (self.players.iter().find(|p| p.id == id)).map(|p| obstacle_of(p, places));
        let had = self.players.iter().any(|p| p.id == id) | self.ships.forget_player(id); // M5: or riding
        self.players.retain(|p| p.id != id);
        self.inputs.remove(&id);
        self.clients.remove(id);
        self.sim
            .player_gone(id, last_box, self.tuning.sim.water_spread.max(1));
        if had {
            let tick = self.tick;
            (self.clients).tell_others(id, &ServerMsg::PlayerLeft { id, tick });
        }
        had
    }

    /// A guest's copy can't be trusted (`ResyncAll`, M7): send it every chunk, whole (every stored sky chunk too,
    /// Spike 1 bridge K4).
    pub fn resync_all(&mut self, id: PlayerId) {
        let size = self.world.size();
        let sky: Vec<(i64, i64)> = self
            .world
            .sky_chunks()
            .map(|(cx, cy, _)| (cx, cy))
            .chain(self.world.back_stored_chunks().map(|(cx, cy, _)| (cx, cy))) // background walls (G-0039)
            .collect();
        if let Some(v) = self.clients.get_mut(id) {
            v.resync(self.tick, size);
            v.catch_up(sky, Vec::new(), self.tick, size);
        }
    }

    /// Tell the server how this world was built (M7), so a guest's `Welcome` can carry it.
    pub fn set_recipe(&mut self, recipe: Recipe) {
        self.recipe = Some(recipe);
    }

    /// The `Welcome` recipe, if the front end has set one.
    pub fn recipe(&self) -> Option<&Recipe> {
        self.recipe.as_ref()
    }

    /// The world's fingerprint when the server started.
    pub fn start_fingerprint(&self) -> u64 {
        self.start_fingerprint
    }

    /// Every chunk of the world, row by row, then every sky chunk that matters (Spike 1 bridge K4, `sky.rs`).
    fn all_chunks(&self) -> Vec<(i64, i64)> {
        let size = self.world.size();
        let mut all: Vec<(i64, i64)> = (0..size.chunks_y as i64)
            .flat_map(|cy| (0..size.chunks_x as i64).map(move |cx| (cx, cy)))
            .collect();
        all.extend(self.sky_chunks_since_start(true));
        all
    }

    /// Player `id`'s outbox numbers (bytes per second, waiting chunks…), if it has one.
    pub fn client_stats(&self, id: PlayerId) -> Option<ClientNetStats> {
        self.clients.get(id).map(|v| v.stats(self.tick))
    }

    /// Every player with an outbox.
    pub fn client_ids(&self) -> Vec<PlayerId> {
        self.clients.ids()
    }

    /// Player `id`'s waiting chunks and how long each has waited, in ticks (harness `NearChunksFresh`).
    pub fn chunk_waits(&self, id: PlayerId) -> Vec<((i64, i64), u64)> {
        self.clients
            .get(id)
            .map_or(Vec::new(), |v| v.chunk_waits(self.tick))
    }

    /// Player `id`'s waiting pieces and poses: the chunk each is in and how long it has waited (harness).
    pub fn piece_waits(&self, id: PlayerId) -> Vec<((i64, i64), u64)> {
        self.clients
            .get(id)
            .map_or(Vec::new(), |v| v.piece_waits(self.tick))
    }

    /// Has player `id`'s client been sent everything (nothing waiting)?
    pub fn caught_up(&self, id: PlayerId) -> bool {
        self.clients.get(id).is_some_and(|v| v.is_caught_up())
    }

    /// Time the outboxes took in the last tick, all players (µs).
    pub fn net_us(&self) -> u64 {
        self.net_us
    }

    /// Player `id`'s messages for this tick, inside its byte budget (M7). Call once per tick per guest, after
    /// [`Server::tick`]. `room` = the bytes the player's link can still take on each lane (HS-0: read once from the link
    /// by whoever holds it); whatever doesn't fit keeps waiting.
    pub fn messages_for(&mut self, id: PlayerId, room: sa_net::Room) -> Vec<ServerMsg> {
        let started = Instant::now();
        self.queue_stats(id); // every `stats_every` ticks, the guest's F3 numbers (M7 step C, `guests.rs`)
        let players = self.players();
        let msgs = match self.clients.get_mut(id) {
            Some(v) => v.build(&self.world, &players, self.tick, &self.tuning.net, room),
            None => Vec::new(),
        };
        self.net_us += started.elapsed().as_micros() as u64;
        msgs
    }

    /// Spike 1 M3 run 5b (E-0023): since which tick chunk `c` has been waiting to go to player `id` (None = it isn't
    /// waiting, or there's no such player). For the harness's `GuestsBehind` check.
    pub fn chunk_waiting_since(&self, id: PlayerId, c: (i64, i64)) -> Option<u64> {
        self.clients.get(id)?.chunk_waiting_since(c)
    }

    /// The real world (read-only; changes go through player actions).
    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn tick_count(&self) -> u64 {
        self.tick
    }

    /// Take in a message from a client. `Hello`, `ResyncAll` and `Bye` are about the connection: whoever holds the link
    /// handles them (and calls [`Server::resync_all`] or [`Server::remove_player`]), so they're ignored here.
    pub fn handle(&mut self, msg: ClientMsg) {
        match msg {
            ClientMsg::Input(id, input) => {
                self.inputs.insert(id, input);
            }
            ClientMsg::Hello { .. } | ClientMsg::ResyncAll | ClientMsg::Bye => {}
            // A guest's input history (M7 step C): the link (`sa_link`) turns it into one `Input` with the guest's id
            // before it gets here; on its own it says nothing about whose input it is.
            ClientMsg::Inputs { .. } => {}
            ClientMsg::Debug(DebugCmd::SimStep) => self.step_once = true,
            ClientMsg::Debug(DebugCmd::SupportFullSweep) => self.sweep_now = true,
            // Spike 1 M1: the F5 Space tab's actions (SetOrbit, PlaceShip) move a ship (`space/actions.rs`).
            ClientMsg::Debug(DebugCmd::Space(c)) if c.is_action() => self.space_action(c),
            // Spike 1 M3 (A1): the floating test bench's actions (TestPath, PutOnDeck) wait for the next tick
            // (`floating.rs`).
            ClientMsg::Debug(DebugCmd::Floating(c)) if c.is_action() => self.floating_action(c),
            ClientMsg::Debug(DebugCmd::Wind(c)) => self.wind_command(c), // Spike 1 M4: local winds (`wind.rs`)
            ClientMsg::Debug(cmd) => self.change_tuning(|t| t.apply(cmd)),
            // Spike 1 M1 run 2 (C9): a preset, the whole tuning at once. The planet's shape isn't in it: it always comes
            // from this world. Spike 1 bridge (T3, GP-07): every number is held to its settings-table range first, so a
            // guest's (or a hand-edited preset's) out-of-range or NaN numbers never reach the game.
            ClientMsg::SetTuning { data } => match sa_net::codec::from_bytes::<Tuning>(&data) {
                Ok(new) => {
                    let size = self.world.size();
                    let (new, warnings) = new.sanitized();
                    for w in warnings {
                        eprintln!("a preset's number was out of range: {w}");
                    }
                    self.change_tuning(|t| {
                        *t = new;
                        t.set_planet(size);
                    });
                }
                Err(e) => eprintln!("a preset's numbers couldn't be read: {e}"),
            },
        }
    }

    /// Change the feel numbers (`change`: one F5 command, or a whole preset) and do what a change needs straight
    /// away: let held sand go, count the physics terrain again for a new hold line, wake water round players. Which
    /// settings need what is in the settings table (each row's `after`); the effects run in a fixed order.
    fn change_tuning(&mut self, change: impl FnOnce(&mut Tuning)) {
        let before = self.tuning;
        change(&mut self.tuning);
        self.stamp_weather_change(&before); // Spike 1 M4: a new weather eases in from what blows now (`wind.rs`)
        for effect in tuning_table::effects_of_change(&before, &self.tuning) {
            self.after_tuning_change(effect);
        }
    }

    /// Carry out one effect of a setting change (see [`tuning_table::After`]).
    fn after_tuning_change(&mut self, effect: tuning_table::After) {
        use tuning_table::After;
        match effect {
            // Q-0019 switched off: the planet's sand falls like before (switching it on affects only new worlds).
            After::LetGoHeldSand if !self.tuning.held_sand => self.let_go_all_held(),
            After::RebuildTerrain => {
                // The hold line changed: the physics terrain counts blocks against it too. WHY not on switching
                // crumble off or on (review V-0010, L4): the terrain keeps up with every changed chunk every tick
                // whether crumble is on or not, so a rebuild (about 40 ms on the planet) bought nothing.
                self.crumble
                    .rebuild_terrain(&self.world, &self.materials, &self.tuning);
            }
            After::WakeWaterRoundPlayers => {
                // "Push water" changed, so a player's box now means something else to water: wake the water
                // round every player, or a dry hole (switched off) would wait for someone to move (V-0007,
                // finding 8). Switching it on doesn't need this (the next push moves the water and wakes where it
                // went), but it does no harm.
                let places = self.crumble.places();
                let boxes: Vec<Obstacle> = self
                    .players
                    .iter()
                    .map(|p| obstacle_of(p, places))
                    .collect();
                self.sim
                    .wake_round(&boxes, self.tuning.sim.water_spread.max(1));
            }
            _ => {}
        }
    }

    /// Run one 1/60 s tick (order in the file header) and return the local player's messages (none if there's no
    /// player 0). Guests' messages come from [`Server::messages_for`].
    pub fn tick(&mut self) -> Vec<ServerMsg> {
        // Spike 1 M3 run 5b: each part's time goes into this tick's TickCost (`tick_cost.rs`); timing only.
        use tick_cost::TickPart as T;
        let mut clock = tick_cost::Clock::start();
        self.conservation_begin(); // Spike 1 M0: the totals at the start are taken before the first tick changes anything
        self.back_conservation_begin(); // background walls (G-0039): the back walls' totals too
        // Background walls (G-0039): the support numbers carry the back-wall hold line (its setting is appended at
        // the end of `Tuning`, so it's copied here, like `sim.gravity_g` from `planet_g`).
        self.tuning.support.background_hold_px = self.tuning.background.hold_px;
        // Fix run 10c (E-0062): the sky band's headroom, set in `Tuning.sky` (appended there), copied the same way.
        self.tuning.support.band_headroom_rows = self.tuning.sky.band_headroom_rows;
        self.copy_crumb_settings(); // part B: mining crumbs' pack wait, and kept from fading (`collect.rs`)
        self.tick += 1;
        self.wind_begin_tick(); // Spike 1 M4: this tick's weather and the shelter map (`wind.rs`)
        self.crumble.begin_tick();
        self.particles.begin_tick();
        self.ships_interact(); // M5: E gets players into and out of ships (`ship.rs`)
        self.water_before_players(); // Spike 1 M2 run 2: currents carry swimmers (`water_waves.rs`)
        let removed = self.move_players_and_edit();
        self.loosen_crumbs(&removed); // the crumb check (and, with F5 "crumbs fly", they fly: `particles.rs`)
        self.rumble_crumbs(); // I-0162: crumbs near anyone mining shuffle sideways (`rumble.rs`)
        self.ships_drive(); // M5: riders' thrust and tilt, for this physics step
        self.floating_test_bench(); // Spike 1 M3 (A1): a scripted ship path, if a script asked (`floating.rs`)
        clock.lap(T::Players);
        // Plan G-0045 slice 5: the room finder on its own lap, so a stutter from finding a big body's rooms shows as
        // "rooms" in the flight log and F9 (it ran inside `floating_before_physics` before; same order, same work).
        self.find_body_rooms();
        clock.lap(T::Rooms);
        self.floating_before_physics(); // Spike 1 M3 (C3): the waterline beside every piece; buoyancy for the step
        clock.lap(T::FloatBefore);
        self.crumble.step(
            &mut self.world,
            &self.materials,
            self.support.as_ref(), // I-0161 run 2 S2: settled debris knocked loose breaks off (`crumble/knock.rs`)
            &mut self.sim,
            &mut self.players,
            &self.tuning,
            &mut self.dirty,
        );
        clock.lap(T::Pieces);
        self.rooms_follow_cuts(); // G-0045 slice 2: chips/crushing on bodies with rooms → their dig rule (`floating/`)
        self.crumble.update_places(TICK_DT); // Spike 1 M3 (A3): every ship's frame after the step (`place.rs`)
        self.floating_after_physics(); // Spike 1 M3 (B3): felt accelerations; handovers planet ⇄ ship (`floating/`)
        self.ships_after_physics(); // M5: riders move with their ships; a crate thrown out of its hold goes back
        self.space_after_physics(); // Spike 1 M1: the flown ship's laps (`space/flight.rs`)
        clock.lap(T::FloatAfter);
        self.step_particles(); // chips, splashes and crumbs join the flying particles; they all fly a tick
        clock.lap(T::Particles);
        // With `held_spreads` on, what the simulation moves counts as a change near held sand too (`held.rs`).
        let before = self
            .tuning
            .held_spreads
            .then(|| held::snapshot(&self.world, &self.sim));
        self.water_before_sim(); // Spike 1 M2: this tick's water rules (`water_tick.rs`)
        self.run_sim();
        self.collect_crumbs(); // part B: a block's worth of crumbs near a player is pulled in (`collect.rs`)
        clock.lap(T::Sim);
        self.run_water(); // Spike 1 M2: bodies catch up and level (`water_tick.rs`)
        clock.lap(T::Water);
        if let Some(before) = before {
            let moved = held::moved_since(&self.world, &before);
            self.held_changes.extend(moved);
        }
        self.update_support();
        clock.lap(T::Support);
        // Resting pieces settle back into pixels; what can't be held becomes rubble (slice 3, `crumble/settle.rs`).
        self.prepare_wet_settle(); // G-0045 slice 2: bodies holding room water settle with it (`floating/body_settle.rs`)
        let settled = self.crumble.settle(
            &mut self.world,
            &self.materials,
            self.support.as_mut(),
            &mut self.sim,
            &self.players,
            &self.tuning,
            &mut self.dirty,
        );
        for went in &settled {
            if self.floating.cargo_grid(went.id).is_some() {
                self.crumble.forget_settled(went.id); // I-0161 run 2 S2: a loaded body never comes back an empty one
            }
        }
        self.after_settle(&settled); // G-0045 slice 2: their rooms, water records and cargo go in the same tick
        self.hand_back_from_gone_bodies(); // G-0045 slice 3: aboard a body that just settled → the planet, now
        clock.lap(T::Settle);
        self.collect_particles(); // settle clashes join the flying particles now, so no pixel is between places
        // Fix run 16 (E-0080): its own part, because finding where each clash starts was the 30 ms wet-settle tick.
        clock.lap(T::SettleDrops);
        self.note_permanent(); // run 5b (finding 3): floating and orbiting pieces' own budget (`crumble/budget.rs`)
        self.crumble.break_off(
            &mut self.world,
            &self.materials,
            self.support.as_ref(),
            &mut self.sim,
            &self.tuning,
            &mut self.dirty,
        );
        // Held generated sand near this tick's changes lets go (Q-0019) BEFORE the news goes out: the chunks it
        // changes join this tick's dirty set, so every outbox gets them.
        self.let_go_held_near_changes();
        clock.lap(T::BreakOff);
        self.water_end_of_tick(); // Spike 1 M2 run 2: waves step; the bodies note this tick's changes (`water_tick.rs`)
        clock.lap(T::Waves);
        let out = self.send_news();
        clock.lap(T::News);
        self.tick_cost = clock.finish();
        out
    }

    /// Where the last tick's time went, part by part (Spike 1 M3 run 5b, `tick_cost.rs`). Timing only: never steers
    /// the game.
    pub fn tick_cost(&self) -> TickCost {
        self.tick_cost
    }

    /// The end of a tick (M7): the changed chunks, the piece news and the particle frame go into every outbox; the
    /// local player's messages come back. Also counts the real bytes of the piece messages for `CrumbleStats`
    /// (V-0010 M5).
    fn send_news(&mut self) -> Vec<ServerMsg> {
        let started = Instant::now();
        let dirty = std::mem::take(&mut self.dirty);
        // (No "changed since start" bookkeeping here: each chunk's change counter already says it, `save.rs`.)
        let mut news = News::from_piece_messages(dirty, self.crumble.messages(self.tick));
        // A piece that settled (M4 slice 3) is only removed on a client once the chunks it settled into have gone
        // there, so a guest never sees a gap where it was (G-0017 "Working beside slices 3–4").
        news.settled_into(self.crumble.take_settled_chunks());
        news.boost = self.ships.net_boost(self.tuning.ship.net_weight); // M5: ships and crates go sooner
        // Every flying particle (M4 slices 3–4). WHY through the outboxes, not straight to the local player as on
        // the slices 3–4 branch: then a guest sees particles too, inside its budget (`clients.rs`). The real result
        // of a particle (where it lands) is an ordinary chunk change, so nothing depends on a frame arriving.
        news.particles = self.particles.frame(self.tick).and_then(|m| match m {
            ServerMsg::ParticleFrame { tick, dots } => Some((tick, dots)),
            _ => None,
        });
        news.particles = self.with_haul_dots(news.particles); // part B: crumbs flying into players (`collect.rs`)
        self.send_collected_news(); // part B: guests whose collected tally changed
        news.waves = self.take_wave_news(); // Spike 1 M2 run 2: this tick's wave kicks (`water_waves.rs`)
        // WHY overwrite: crumble.rs still adds up its own estimate (40 B + a run count per piece); the real number is
        // the encoded size, which only exists once the messages are made (here).
        let piece_bytes = news.piece_bytes(self.tick);
        self.piece_bytes_total += piece_bytes as u64;
        self.crumble.stats.last_bytes = piece_bytes;
        self.crumble.stats.total_bytes = self.piece_bytes_total;
        self.send_tuning_if_changed(); // an F5 change reaches the guests (M7 step C, `guests.rs`)
        self.send_seats_if_changed(); // a ship made or gone: the guests' seats (M5 + M7 merge, `guests.rs`)
        self.send_heat_if_changed(); // Spike 1 M1 (C5): ships' heat, at most every 6 ticks (`space/heat.rs`)
        self.send_room_news(); // Spike 1 M3 run 4 (D6): room maps and room water (`floating/room_news.rs`)
        self.send_ship_back_news(); // background walls (G-0039): ships' mined back walls (`background/ships.rs`)
        let players = self.players();
        let size = self.world.size();
        (self.clients).note_and_grow(&news, &players, self.tick, &self.tuning.net, size);
        let out = match self.clients.get_mut(LOCAL_PLAYER) {
            Some(v) => v.build(
                &self.world,
                &players,
                self.tick,
                &self.tuning.net,
                sa_net::Room::plenty(), // the in-process link never fills up
            ),
            None => Vec::new(),
        };
        self.net_us = started.elapsed().as_micros() as u64;
        out
    }

    /// Every player's current state, riders included (M5: in their seats, `ship.rs`).
    pub fn players(&self) -> Vec<PlayerState> {
        self.player_states()
    }

    /// Tell the simulation about every pixel a player's tools wrote (outside review WS-03): a "may fade" mark there is
    /// dropped (whatever is there now wasn't mined loose), and a crumb written there is seen by the crumb pass.
    fn tell_sim_pixels_written(&mut self, e: &edit::Edits) {
        let blocks = e.placed.iter().flat_map(|&(bx, by)| {
            let (x, y) = (bx * BLOCK_PX, by * BLOCK_PX);
            (y..y + BLOCK_PX).flat_map(move |py| (x..x + BLOCK_PX).map(move |px| (px, py)))
        });
        let pixels = (e
            .removed
            .iter()
            .chain(&e.poured)
            .chain(&e.vacuumed)
            .chain(&e.moved))
        .copied();
        for (x, y) in pixels.chain(blocks) {
            self.sim.pixel_written(x, y, self.world.get_cell(x, y));
        }
    }

    /// Move every player (their bodies may push sand) and apply their digging and placing. Wakes the simulation
    /// wherever pixels changed. Returns every pixel that mining removed (for the crumb check).
    fn move_players_and_edit(&mut self) -> Vec<(i64, i64)> {
        // Falling pieces are solid to players (you can stand on one).
        let pieces = (!self.crumble.pieces().is_empty()).then(|| self.crumble.mask());
        let mut removed = Vec::new();
        for i in 0..self.players.len() {
            // Every OTHER player's box where it is right now (players earlier in the list have already moved): the
            // water this player pushes aside never lands inside one (V-0007, finding 3).
            let others: Vec<(i64, i64)> = (self.players.iter().enumerate())
                .filter(|&(j, _)| j != i)
                .map(|(_, q)| q.world_box(self.crumble.places()))
                .collect();
            let wind = self.wind_on_player(i); // Spike 1 M4 slices 2 and 2b (`wind/players.rs`; None in calm)
            let p = &mut self.players[i];
            p.wind = wind;
            p.pieces = pieces.clone();
            // Fix run 2 (E-0007): the simulation's fall counters round the box, so falling water never holds the
            // player up and carries them down (`water_fall.rs`). None while nothing near them is falling. Fix run 3
            // (E-0008): aboard a ship too, round the box's spot in the world: a player on a deck reads the world's
            // water there (`player/aboard.rs`), so the same rule applies (this comment used to say "its frame has no
            // world water rules", which was wrong).
            let corner = match p.place {
                place::Place::Planet => p.pixel(),
                place::Place::Ship(_) => p.world_box(self.crumble.places()),
            };
            p.falling_near = water_fall::FallingNear::round_box(
                self.sim.falling(),
                self.world.size().width_px(),
                corner,
                &water_fall::FallRule::of(&self.tuning), // fix run 3 (I-0144): the window reaches the rule's looks
            );
            let input = self.inputs.get(&p.id).copied().unwrap_or_default();
            let stood = self.stands_in_wind(i, &input); // detector #38 (`wind/players.rs`)
            let p = &mut self.players[i];
            let was = obstacle_of(p, self.crumble.places());
            // Spike 1 M3 (B3): aboard a ship the player walks on its own cells; on the planet, `step_with` as before
            // (`floating/aboard_tick.rs`).
            floating::step_player(
                p,
                &mut self.world,
                &self.crumble,
                &self.floating,
                &self.materials,
                &input,
                &self.tuning,
                &others,
            )
            .note_in(&mut self.floating); // fix run 15 (E-0084): crumbs pushed out of a player aboard
            self.wind.note_slide(p, stood);
            let now = obstacle_of(p, self.crumble.places());
            if (was.x, was.y) != (now.x, now.y) {
                // Sand or water that was resting against THIS player may be able to move now (only round them).
                self.sim
                    .player_moved(&self.world, was, now, self.tuning.sim.water_spread.max(1));
            }
            for (x, y) in std::mem::take(&mut p.touched) {
                self.sim.wake_around(x, y); // sand the player pushed may fall or slide now
                self.dirty.insert(self.world.chunk_of(x, y));
            }
            // Every player's box where it is NOW (this player has just moved; earlier ones too). WHY not the boxes
            // from before anyone moved (outside review GP-03): a player could then place a block into the space they
            // had just jumped into, and the next tick's unstick lifted them up through the rock above.
            let boxes: Vec<(f64, f64)> = (self.players.iter())
                .map(|q| q.world_pos(self.crumble.places()))
                .collect();
            // Spike 1 M3 run 5a (E0): aiming at a ship's hull digs the ship, not the world behind it
            // (`floating/dig.rs`): the world's tools then see the dig key up for this tick.
            let ship_dig = self.ship_dig_target(i, &input);
            // Background walls (G-0039): aiming at a ship's room mines the SHIP's back wall, not the world's behind
            // it (`background/ships.rs`).
            let ship_back = self.ship_back_target(i, &input);
            let back_input = PlayerInput {
                place: input.place && ship_back.is_none(),
                ..input
            };
            let world_input = PlayerInput {
                dig: input.dig && ship_dig.is_none(),
                ..input
            };
            let p = &mut self.players[i];
            // Spike 1 M3 (B3): edits measure a player aboard at their world spot (`floating/aboard_tick.rs`).
            let e = floating::with_world_view(p, self.crumble.places(), |p| {
                let mut e = edit::act_with(
                    &mut self.world,
                    &self.materials,
                    p,
                    &world_input,
                    &boxes,
                    &self.tuning,
                    self.tick,
                );
                // Background walls (G-0039): the back-wall tool, at the same world spot (`background.rs`).
                let tool = self.back.tools.entry(p.id).or_default();
                let (w, m, t) = (&mut self.world, &self.materials, &self.tuning);
                background::act(w, m, p, tool, &back_input, t, &mut e, &boxes);
                e
            });
            self.note_back_edits(&e);
            for &(x, y) in &e.removed {
                self.sim.wake_around(x, y);
            }
            for &(bx, by) in &e.placed {
                let (x, y) = (bx * BLOCK_PX, by * BLOCK_PX);
                self.sim.wake_rect(x, y, x + BLOCK_PX, y + BLOCK_PX);
                // Held sand near a placed block lets go (Q-0019).
                self.held_changes.extend(
                    (y..y + BLOCK_PX).flat_map(|py| (x..x + BLOCK_PX).map(move |px| (px, py))),
                );
            }
            // Pour and Vacuum (test bench tools): wake the simulation where pixels appeared or went; and (Spike 1 M0)
            // both ends of every water pixel a placed block pushed aside.
            for &(x, y) in e.poured.iter().chain(&e.vacuumed).chain(&e.moved) {
                self.sim.wake_around(x, y);
            }
            self.tell_sim_pixels_written(&e);
            self.note_dropped_crumbs(&e); // part B: each dropped crumb is a mining crumb (`collect.rs`)
            self.note_mining_spot(self.players[i].id, e.mining_at); // I-0162: the rumble's centre (`rumble.rs`)
            self.held_changes
                .extend(e.removed.iter().chain(&e.poured).chain(&e.vacuumed));
            self.conservation.ledger.merge(&e.ledger.0); // what the tools made and removed (Spike 1 M0)
            self.dirty.extend(e.chunks);
            let who = self.players[i].id;
            // HS-0: who dug and who placed what (`crumble/authors.rs`); nothing in the world depends on it.
            self.crumble.note_dug(&self.world, who, &e.removed);
            self.crumble.note_dug(&self.world, who, &e.vacuumed);
            self.crumble.note_placed(who, &e.placed);
            removed.extend(e.removed);
            self.dig_ship(who, ship_dig); // run 5a (E0): `floating/dig.rs`
            self.mine_ship_back(who, ship_back); // background walls (G-0039): `background/ships.rs`
        }
        removed
    }

    /// Run the sand and water simulation for this tick (paused / single step / speed from the F5 panel), and the
    /// crumb check every `crumb_check_ticks`.
    fn run_sim(&mut self) {
        let started = Instant::now();
        let steps = if self.tuning.sim_paused {
            std::mem::take(&mut self.step_once) as u32
        } else {
            self.tuning.sim_speed
        };
        let places = self.crumble.places();
        let obstacles: Vec<Obstacle> = self
            .players
            .iter()
            .map(|p| obstacle_of(p, places))
            .collect();
        let sim_tick = |server_tick: u64, k: u32| server_tick * 4 + k as u64; // a fresh random seed per step
        // Sand falls with the planet's gravity (M3b): the simulation gets the same g as the players. Gravity
        // everywhere (S0): read from the one source (`gravity_here.rs`; exactly `planet_g`).
        self.tuning.sim.gravity_g = self.tuning.gravity_planet().g;
        self.sky_gravity_rows(); // Spike 1 bridge L1: and each sky row its own (`sky/gravity.rs`)
        let zone = self.sim_zone_noted(); // fix run 18: also takes in far flooding bodies (`zone.rs`)
        self.sim.set_zone(zone);
        for k in 0..steps {
            let changed = self.sim.step(
                &mut self.world,
                &self.materials,
                &self.tuning.sim,
                &obstacles,
                sim_tick(self.tick, k),
            );
            self.dirty.extend(changed);
        }
        if steps > 0
            && self
                .tick
                .is_multiple_of(self.tuning.sim.crumb_check_ticks.max(1))
        {
            let changed = self.sim.crumb_pass(
                &mut self.world,
                &self.materials,
                &self.tuning.sim,
                &obstacles,
                self.tick,
            );
            self.dirty.extend(changed);
            let faded = self.sim.take_ledger(); // crumbs that faded (or, ⚠ pack-fills, were made): Spike 1 M0
            self.note_ledger(&faded);
        }
        self.sim_us = started.elapsed().as_micros() as u64;
    }

    /// Bring the support check up to date with everything that changed this tick (edits, crumbs, sand and water have
    /// all moved by now). It only FINDS what nothing holds up; nothing falls yet (M4 slice 2). F5 "crumble" off = no
    /// tracking at all (the M3 world); switching it back on counts every block afresh.
    fn update_support(&mut self) {
        let started = Instant::now();
        let t = self.tuning.support;
        let sweep_now = std::mem::take(&mut self.sweep_now);
        let line = sky::sky_line(&self.tuning); // Spike 1 bridge L2: where the band ends (`sky.rs`)
        if !t.on {
            self.support = None;
        } else if let Some(s) = self.support.as_mut() {
            s.set_sky_line(line);
            s.update(&self.world, &self.materials, &t);
            if sweep_now {
                s.full_sweep();
            }
        } else {
            self.support = Some(sky::support_for(&self.world, &self.materials, &self.tuning)); // bridge L2: with its band
        }
        self.support_us = started.elapsed().as_micros() as u64;
    }
}

/// A player's box as the simulation sees it: whose it is, and the whole WORLD pixels it covers (wherever the player
/// is: Spike 1 M3 A3, `place.rs`).
fn obstacle_of(p: &Player, places: &place::Places) -> Obstacle {
    let (x, y) = p.world_box(places);
    Obstacle {
        id: p.id,
        x,
        y,
        w: PLAYER_W,
        h: PLAYER_H,
    }
}

/// A piece as a late joiner is first told about it (its pixels, where they came from, where it is now).
fn new_piece(p: &Piece) -> NewPiece {
    NewPiece {
        id: p.id,
        w: p.bitmap.w,
        h: p.bitmap.h,
        cells: p.bitmap.cells.clone(),
        origin: p.origin,
        pose: sa_net::PiecePose {
            id: p.id,
            x: p.pose.x,
            y: p.pose.y,
            angle: p.pose.angle,
        },
    }
}

/// Materials a player can place (cycled with the "next/previous material" keys). Water and gravel arrived in M3.
pub const PLACEABLE: [Material; 5] = [
    Material::Dirt,
    Material::Stone,
    Material::Sand,
    Material::Gravel,
    Material::Water,
];

#[cfg(test)]
mod tests {
    use super::*;
    use sa_world::{WorldSize, generate};

    /// Switch a test server to the slice 2 world: settling off (a piece that lands stays a piece) and chips off. For
    /// the slice 2 tests, which look at pieces resting for a long time (slice 3–4 have their own, `settle_tests.rs`).
    pub(crate) fn slice2(s: &mut Server) {
        s.handle(ClientMsg::Debug(DebugCmd::Particles(
            sa_net::ParticleCmd::Settle(false),
        )));
        s.handle(ClientMsg::Debug(DebugCmd::Particles(
            sa_net::ParticleCmd::ChipMaxPx(0),
        )));
    }

    /// A small flat test world: air above row 200 (pixels), dirt from 200 down, bedrock at the bottom.
    pub(crate) fn flat_world() -> World {
        let size = WorldSize {
            chunks_x: 16,
            chunks_y: 8,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for by in 25..64 {
            for bx in 0..size.width_blocks() {
                w.fill_block(
                    bx,
                    by,
                    if by >= 62 {
                        Material::Bedrock
                    } else {
                        Material::Dirt
                    },
                );
            }
        }
        w
    }

    fn input() -> PlayerInput {
        PlayerInput {
            place_material: Material::Dirt as u8,
            ..Default::default()
        }
    }

    /// On the real planet, find single-block steps up (to the right, with flat ground after) and walk into them:
    /// the softened terrain plus the 5 px step-up must carry the player up without jumping.
    #[test]
    fn the_player_walks_up_single_block_steps_on_the_real_planet() {
        let size = WorldSize::SPIKE0;
        let world = generate(1, size);
        let blocks: Vec<i64> = (0..size.width_blocks())
            .map(|bx| sa_world::surface_block(1, size, bx))
            .collect();
        let steps: Vec<i64> = (2..blocks.len() - 4)
            .filter(|&b| {
                blocks[b - 2] == blocks[b - 1]
                    && blocks[b] == blocks[b - 1] - 1
                    && blocks[b + 1] == blocks[b]
                    && blocks[b + 2] == blocks[b]
            })
            .map(|b| b as i64)
            .take(5)
            .collect();
        assert!(!steps.is_empty(), "seed 1 should have some 1-block steps");
        for b in steps {
            let mut s = Server::new(world.clone());
            let start_x = (b - 2) as f64 * 8.0;
            s.add_player(
                0,
                start_x,
                (blocks[b as usize - 2] * 8 - PLAYER_H - 1) as f64,
            );
            for _ in 0..60 {
                s.tick(); // settle
            }
            s.handle(ClientMsg::Input(
                0,
                PlayerInput {
                    move_x: 1,
                    ..Default::default()
                },
            ));
            for _ in 0..30 {
                s.tick(); // half a second of running, no jump
            }
            let p = s.players()[0];
            assert!(
                p.x > (b * 8 + 8) as f64,
                "stuck at the step at block {b}: x {:.1}",
                p.x
            );
            assert!(
                p.y.floor() as i64 + PLAYER_H <= blocks[b as usize] * 8 + 1,
                "climbed onto the step at block {b}"
            );
        }
    }

    #[test]
    fn a_dropped_player_lands_on_the_ground() {
        let mut s = Server::new(flat_world());
        s.add_player(0, 100.0, 100.0);
        for _ in 0..120 {
            s.tick();
        }
        let p = s.players()[0];
        assert!(p.on_ground, "{p:?}");
        assert_eq!(
            p.y.floor() as i64 + PLAYER_H,
            200,
            "feet should rest on the ground's top row"
        );
    }

    #[test]
    fn digging_sends_the_changed_chunk_and_a_client_copy_stays_identical() {
        let world = flat_world();
        let mut client_copy = world.clone();
        let mut s = Server::new(world);
        s.add_player(0, 100.0, 178.0);
        for _ in 0..30 {
            s.tick(); // settle
        }
        let feet = s.players()[0].y + PLAYER_H as f64;
        s.handle(ClientMsg::Input(
            0,
            PlayerInput {
                dig: true,
                aim_x: 110.0,
                aim_y: feet + 4.0,
                ..input()
            },
        ));
        let mut chunk_msgs = 0;
        for _ in 0..30 {
            for m in s.tick() {
                if apply_chunk(&mut client_copy, &m).is_some() {
                    chunk_msgs += 1;
                }
            }
        }
        assert!(chunk_msgs > 0, "digging must report changed chunks");
        assert_eq!(
            client_copy.fingerprint(),
            s.world().fingerprint(),
            "the client's copy must match the server"
        );
    }

    #[test]
    fn a_placed_sand_block_falls_and_the_client_copy_follows() {
        let world = flat_world();
        let mut client_copy = world.clone();
        let mut s = Server::new(world);
        s.add_player(0, 100.0, 178.0);
        for _ in 0..30 {
            s.tick();
        }
        // Place sand in the air, two blocks up and two to the right of the player: cell (15, 22).
        s.handle(ClientMsg::Input(
            0,
            PlayerInput {
                place: true,
                aim_x: 124.0,
                aim_y: 180.0,
                place_material: Material::Sand as u8,
                ..Default::default()
            },
        ));
        let mut apply = |msgs: Vec<ServerMsg>| {
            for m in msgs {
                apply_chunk(&mut client_copy, &m);
            }
        };
        apply(s.tick());
        s.handle(ClientMsg::Input(0, input()));
        for _ in 0..120 {
            apply(s.tick());
        }
        let sand_in = |w: &World, y0: i64, y1: i64| {
            (y0..y1)
                .flat_map(|y| (100..150).map(move |x| (x, y)))
                .filter(|&(x, y)| w.get(x, y) == Material::Sand)
                .count()
        };
        assert_eq!(
            sand_in(s.world(), 176, 184),
            0,
            "nothing left where it was placed"
        );
        assert_eq!(
            sand_in(s.world(), 184, 200),
            64,
            "all 64 pixels landed on the ground"
        );
        assert_eq!(client_copy.fingerprint(), s.world().fingerprint());
        assert_eq!(
            s.active_chunk_count(),
            0,
            "and the simulation went back to sleep"
        );
    }

    #[test]
    fn pausing_the_simulation_freezes_sand_and_step_runs_one_tick() {
        let mut world = flat_world();
        for x in 300..308 {
            for y in 100..108 {
                world.set(x, y, Material::Sand);
            }
        }
        let mut s = Server::new(world);
        s.wake_rect(300, 100, 308, 108);
        s.handle(ClientMsg::Debug(DebugCmd::SimPause(true)));
        let before = s.world().fingerprint();
        for _ in 0..10 {
            s.tick();
        }
        assert_eq!(s.world().fingerprint(), before, "paused: nothing moves");
        s.handle(ClientMsg::Debug(DebugCmd::SimStep));
        s.tick();
        assert_ne!(s.world().fingerprint(), before, "one step moved it");
        let after_step = s.world().fingerprint();
        s.tick();
        assert_eq!(s.world().fingerprint(), after_step, "and only one");
    }

    #[test]
    fn mining_next_to_a_tiny_overhang_drops_it_as_crumbs() {
        let mut world = flat_world();
        // A 1-block dirt ledge in the air at cell (14, 22), with a 2×2 nub hanging off its right side.
        world.fill_block(14, 22, Material::Dirt);
        for (x, y) in [(120, 180), (121, 180), (120, 181), (121, 181)] {
            world.set(x, y, Material::Dirt);
        }
        let mut s = Server::new(world);
        // The ledge floats from the start, so with break-off on it would fall as a piece before it's mined. This
        // test is about the crumb rule, so break-off is off.
        s.handle(ClientMsg::Debug(DebugCmd::BreakOff(false)));
        s.add_player(0, 100.0, 178.0);
        s.handle(ClientMsg::Input(
            0,
            PlayerInput {
                dig: true,
                aim_x: 116.0,
                aim_y: 180.0,
                ..input()
            },
        ));
        for _ in 0..90 {
            s.tick(); // mine the ledge away (about a second)
        }
        s.handle(ClientMsg::Input(0, input()));
        for _ in 0..60 {
            s.tick();
        }
        let loose_on_ground = (100..140)
            .flat_map(|x| (190..200).map(move |y| (x, y)))
            .filter(|&(x, y)| sa_world::is_loose(s.world().get_cell(x, y)))
            .count();
        assert!(
            loose_on_ground >= 4,
            "the nub fell as crumbs: {loose_on_ground} loose pixels on the ground"
        );
        assert!(
            (176..184).all(|y| (120..122).all(|x| s.world().get(x, y) == Material::Air)),
            "nothing floats where the nub was"
        );
    }

    /// The flat test world with a stone tank (inside x 60..200) holding water from row `top` down to the ground
    /// (row 200). Returns the world and its water count.
    pub(crate) fn pool_world(top: i64) -> (World, usize) {
        let mut world = flat_world();
        for y in 100..200 {
            for x in (56..60).chain(200..204) {
                world.set(x, y, Material::Stone);
            }
        }
        for y in top..200 {
            for x in 60..200 {
                world.set(x, y, Material::Water);
            }
        }
        let n = water_in(&world, 0, 0, 400, 260);
        (world, n)
    }

    /// Water pixels in the rectangle x0..x1, y0..y1.
    pub(crate) fn water_in(w: &World, x0: i64, y0: i64, x1: i64, y1: i64) -> usize {
        (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .filter(|&(x, y)| w.get(x, y) == Material::Water)
            .count()
    }

    /// How many chunk messages `ticks` ticks send to the local player.
    fn chunk_messages(s: &mut Server, ticks: u32) -> usize {
        (0..ticks)
            .flat_map(|_| s.tick())
            .filter(|m| matches!(m, ServerMsg::ChunkRle { .. } | ServerMsg::ChunkDelta { .. }))
            .count()
    }

    #[test]
    fn two_players_standing_close_in_a_pool_settle_and_stop_sending_chunks() {
        // V-0007 finding 3: pushed water used to land inside the other player's box (it's dry inside), who pushed
        // it straight back: the two passed the same water to and fro for ever, sending chunks every tick.
        let (world, water) = pool_world(160); // 40 px deep
        let mut s = Server::new(world);
        s.add_player(0, 120.0, 170.0);
        s.add_player(1, 132.0, 170.0); // 2 px between the boxes
        for _ in 0..600 {
            s.tick();
        }
        assert_eq!(chunk_messages(&mut s, 60), 0, "settled: nothing to send");
        assert_eq!(s.active_chunk_count(), 0, "and asleep");
        assert_eq!(
            water_in(s.world(), 0, 0, 400, 260),
            water,
            "nothing made or lost"
        );
        for p in s.players() {
            let (x0, y0) = (p.x.floor() as i64, p.y.floor() as i64);
            assert_eq!(
                water_in(s.world(), x0, y0, x0 + PLAYER_W, y0 + PLAYER_H),
                0,
                "both boxes dry: {p:?}"
            );
        }
    }

    #[test]
    fn switching_push_water_off_lets_the_water_back_into_your_box() {
        // V-0007 finding 8: standing still in a pool with push-water on, your box is dry and everything sleeps.
        // Switching it off used to leave that dry hole until someone moved; now the water round you wakes and
        // flows in, like the M3 water.
        let (world, water) = pool_world(160);
        let mut s = Server::new(world);
        s.add_player(0, 120.0, 170.0);
        for _ in 0..600 {
            s.tick();
        }
        let p = s.players()[0];
        let (x0, y0) = (p.x.floor() as i64, p.y.floor() as i64);
        let in_box = |s: &Server| water_in(s.world(), x0, y0, x0 + PLAYER_W, y0 + PLAYER_H);
        assert_eq!(in_box(&s), 0, "dry with push-water on");
        assert_eq!(s.active_chunk_count(), 0, "and asleep");
        s.handle(ClientMsg::Debug(DebugCmd::WaterDisplace(false)));
        for _ in 0..120 {
            s.tick();
        }
        assert!(
            in_box(&s) > 100,
            "the water came back in: {} px",
            in_box(&s)
        );
        assert_eq!(
            water_in(s.world(), 0, 0, 400, 260),
            water,
            "nothing made or lost"
        );
    }

    /// Spike 1 bridge T2: switching push-water off through the settings table's `Set` wakes the water round you
    /// exactly as the old command did (the row's `after` effect): the two worlds stay identical.
    #[test]
    fn switching_push_water_off_through_set_does_the_same() {
        let (world, _) = pool_world(160);
        let mut old = Server::new(world.clone());
        let mut new = Server::new(world);
        for s in [&mut old, &mut new] {
            s.add_player(0, 120.0, 170.0);
            for _ in 0..600 {
                s.tick();
            }
        }
        old.handle(ClientMsg::Debug(DebugCmd::WaterDisplace(false)));
        new.handle(ClientMsg::Debug(DebugCmd::Set {
            key: "sim.water_displace".into(),
            value: sa_net::TuneValue::Bool(false),
        }));
        assert!(new.active_chunk_count() > 0, "the water round you woke");
        assert_eq!(new.active_chunk_count(), old.active_chunk_count());
        for _ in 0..120 {
            old.tick();
            new.tick();
        }
        assert_eq!(old.world().fingerprint(), new.world().fingerprint());
    }

    /// Hold (or don't hold) jump for `ticks` ticks; return the highest the player's feet got, in px above the
    /// ground (row 200). In `pool_world(150)` the water's surface is 50 px up (a little more with you in it).
    fn feet_peak(s: &mut Server, jump: bool, ticks: u32) -> f64 {
        s.handle(ClientMsg::Input(0, PlayerInput { jump, ..input() }));
        let mut top = f64::MAX;
        for _ in 0..ticks {
            s.tick();
            top = top.min(s.players()[0].y);
        }
        200.0 - (top + PLAYER_H as f64)
    }

    /// A player on the bottom of a 50 px deep tank of water.
    fn swimmer(dunk_to_rearm: bool) -> Server {
        let (world, _) = pool_world(150);
        let mut s = Server::new(world).in_calm(); // or the wind carries them out of the tank between jumps
        s.handle(ClientMsg::Debug(DebugCmd::DunkToRearm(dunk_to_rearm)));
        s.add_player(0, 120.0, 178.0);
        feet_peak(&mut s, false, 60); // sink to the bottom
        s
    }

    #[test]
    fn the_exit_jump_is_the_same_height_from_any_depth_and_needs_a_dunk_to_rearm() {
        // X-0017 (Hearty): leaving the water gives a normal jump's height, the same every time; holding jump at the
        // surface after that only treads water until you've been fully under again.
        let mut s = swimmer(true);
        let t = Tuning::default();
        let first = feet_peak(&mut s, true, 70);
        let normal = t.jump_speed * t.jump_speed / (2.0 * t.gravity);
        assert!(
            (first - 52.0 - normal).abs() < 4.0,
            "feet peak about a normal jump ({normal:.0} px) above the surface: {first:.1}"
        );
        let treading = feet_peak(&mut s, true, 240);
        assert!(
            treading < 52.0,
            "still holding jump: no second launch, the feet stay in the water ({treading:.1})"
        );
        feet_peak(&mut s, false, 12); // let go: the dunk (not to the bottom)
        let p = s.players()[0];
        let feet = 200.0 - (p.y + PLAYER_H as f64);
        assert!(
            feet > 5.0 && feet < 50.0 - PLAYER_H as f64,
            "under, mid-pool: feet {feet:.1} px up"
        );
        let second = feet_peak(&mut s, true, 70);
        assert!(
            (second - first).abs() <= 1.0,
            "the same height from a different depth: {first:.1} then {second:.1}"
        );
    }

    #[test]
    fn treading_water_holds_still_with_the_head_out() {
        let mut s = swimmer(true);
        feet_peak(&mut s, true, 150); // swim up, exit jump, fall back in, tread
        // Spike 1 M2 run 2: tread 30 ticks more before measuring. WHY (re-measured, not loosened): the leveller's
        // run-2 fallback (open issue 2) and the current map each shift the landing after the exit jump by about 15
        // ticks, so the old window caught the end of the landing (135.5 → 138.5, then 137.0 for good). Treading
        // itself still holds within 1 px; the window just starts once the swimmer has landed.
        feet_peak(&mut s, true, 30);
        let mut ys = Vec::new();
        for _ in 0..60 {
            s.tick();
            ys.push(s.players()[0].y);
        }
        let (lo, hi) = ys
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), &y| (a.min(y), b.max(y)));
        assert!(hi - lo <= 1.0, "no bobbing: y from {lo} to {hi}");
        assert!(hi < 150.0, "the head is out of the water: top at {hi}");
        assert!(200.0 - (lo + PLAYER_H as f64) < 50.0, "the feet are in it");
    }

    #[test]
    fn with_dunk_to_rearm_off_swimming_is_the_old_rule() {
        let mut s = swimmer(false);
        let peak = feet_peak(&mut s, true, 150);
        assert!(
            peak < 50.0 + 8.0,
            "no exit jump: swimming stops at the half-way line ({peak:.1})"
        );
    }

    /// The flat test world with a 1-block stone pillar standing on the ground at block column 20 (rows 19..25),
    /// and a player next to it.
    fn pillar_server() -> Server {
        let mut world = flat_world();
        for by in 19..25 {
            world.fill_block(20, by, Material::Stone);
        }
        let mut s = Server::new(world);
        s.add_player(0, 140.0, 178.0);
        for _ in 0..30 {
            s.tick(); // settle
        }
        s
    }

    #[test]
    fn with_break_off_off_digging_out_a_pillars_base_leaves_it_unsupported_and_nothing_falls() {
        let mut s = pillar_server();
        // The slice 1 world (F5 "break off" off): found, shown red, nothing falls. Slice 2's falling is tested below.
        s.handle(ClientMsg::Debug(DebugCmd::BreakOff(false)));
        assert!(
            s.unsupported_blocks().is_empty(),
            "the pillar stands on the ground"
        );
        s.handle(ClientMsg::Input(
            0,
            PlayerInput {
                dig: true,
                aim_x: 164.0, // the middle of the pillar's bottom block (20, 24)
                aim_y: 196.0,
                ..input()
            },
        ));
        for _ in 0..150 {
            s.tick();
        }
        s.handle(ClientMsg::Input(0, input()));
        s.tick();
        assert_eq!(
            s.unsupported_blocks(),
            (19..24).map(|by| (20, by)).collect::<Vec<_>>(),
            "the 5 blocks above the dug base"
        );
        assert_eq!(
            s.support_stats().full_sweeps,
            1,
            "found by searching (the 1 is the start)"
        );
        // Slice 1 only finds them: the pillar's stone stays exactly where it is (counting firm stone, not crumbs,
        // which may still be settling after the mining).
        let pillar_stone = |s: &Server| {
            (152..192)
                .flat_map(|y| (160..168).map(move |x| (x, y)))
                .filter(|&(x, y)| s.world().get_cell(x, y) == Material::Stone as u8)
                .count()
        };
        let before = pillar_stone(&s);
        assert!(before > 300, "{before}");
        for _ in 0..60 {
            s.tick();
        }
        assert_eq!(pillar_stone(&s), before, "nothing falls");
        assert_eq!(s.unsupported_blocks().len(), 5);
    }

    #[test]
    fn crumble_off_stops_all_tracking_and_on_counts_afresh() {
        let mut s = pillar_server();
        assert!(s.support().is_some());
        s.handle(ClientMsg::Debug(DebugCmd::Crumble(false)));
        s.tick();
        assert!(
            s.support().is_none(),
            "off: no tracking at all (the M3 world)"
        );
        assert_eq!(s.support_stats(), SupportStats::default());
        s.handle(ClientMsg::Debug(DebugCmd::Crumble(true)));
        s.tick();
        assert!(s.support().is_some_and(|sup| sup.is_grounded(20, 19)));
        s.handle(ClientMsg::Debug(DebugCmd::SupportFullSweep));
        s.tick();
        assert_eq!(
            s.support_stats().full_sweeps,
            2,
            "the fresh count, then the F5 button"
        );
    }

    /// Is any player's box overlapping a piece's footprint?
    fn player_in_piece(s: &Server) -> bool {
        s.players().iter().any(|p| {
            let (x0, y0) = (p.x.floor() as i64, p.y.floor() as i64);
            s.pieces().values().any(|pc| {
                pc.footprint.iter().any(|&(x, y)| {
                    (x - x0).rem_euclid(s.world().size().width_px()) < PLAYER_W
                        && y >= y0
                        && y < y0 + PLAYER_H
                })
            })
        })
    }

    #[test]
    fn digging_out_a_pillars_base_breaks_it_off_and_every_pixel_lands_somewhere() {
        let mut s = pillar_server();
        // Crumbs never fade, so every pixel can be counted.
        s.handle(ClientMsg::Debug(DebugCmd::CrumbFadeS(0.0)));
        // The old mining (no crumbs, part B off): this test is about the base going and the pillar breaking off;
        // with crumbs on, the mined base would stay full of crumbs where it was cut.
        s.tuning.mining.drops_crumbs = false;
        // Plan G-0045 slice 4: digging stays the ground's here. The dig is held for 150 ticks, and since slice 4 it
        // would go on into the pillar once it breaks off (any body can be dug); this test counts the pillar's pixels.
        s.tuning.bodies.dig = crate::bodies_tuning::DigRule::ShipsOnly;
        // The slice 2 world: the piece stays a piece once it lands (slice 3's settling is tested in settle_tests.rs).
        slice2(&mut s);
        s.handle(ClientMsg::Input(
            0,
            PlayerInput {
                dig: true,
                aim_x: 164.0, // the middle of the pillar's bottom block (20, 24)
                aim_y: 196.0,
                ..input()
            },
        ));
        for _ in 0..150 {
            s.tick();
        }
        s.handle(ClientMsg::Input(0, input()));
        s.tick();
        assert_eq!(
            s.crumble_stats().broken_off,
            1,
            "the 5 blocks above the dug base broke off as one piece"
        );
        let piece = s.pieces().values().next().unwrap();
        assert_eq!(piece.bitmap.w, 8);
        assert!(
            [40, 48].contains(&piece.bitmap.h),
            "the 5 blocks, plus any of the dug base block's rock that hung only on them (weak-block rule)"
        );
        let n = piece.bitmap.count();
        assert!(
            (5 * 64 - 8..=6 * 64).contains(&n),
            "the stone pixels of the 5 blocks (the digging may chip one or two): {n}"
        );
        // From now on nothing is mined: every material's total (world + pieces) stays exactly the same.
        let totals = s.material_totals();
        for t in 0..240 {
            s.tick();
            assert_eq!(s.material_totals(), totals, "tick {t}: pixels conserved");
            assert!(
                !player_in_piece(&s),
                "tick {t}: the player is never inside a piece"
            );
        }
        let piece = s.pieces().values().next().unwrap();
        let (_, _, _, bottom) = piece.bounds();
        assert!(bottom >= 199, "it fell to the ground: bottom at {bottom}");
        assert!(piece.asleep, "and came to rest");
        assert!(s.unsupported_blocks().is_empty(), "nothing floats");
    }

    #[test]
    fn a_floating_island_waits_the_grace_time_then_breaks_off() {
        let mut world = flat_world();
        for (bx, by) in [(30, 10), (31, 10), (30, 11), (31, 11)] {
            world.fill_block(bx, by, Material::Stone);
        }
        let mut s = Server::new(world);
        // The slice 2 world: the piece stays a piece once it lands (slice 3's settling is tested in settle_tests.rs).
        slice2(&mut s);
        let grace = s.tuning.grace_ticks as usize;
        for t in 0..grace {
            s.tick();
            assert!(s.pieces().is_empty(), "tick {t}: still waiting");
            assert_eq!(s.crumble_stats().waiting, 4);
        }
        s.tick();
        assert_eq!(s.pieces().len(), 1, "one piece of all 4 blocks");
        assert_eq!(s.pieces().values().next().unwrap().bitmap.count(), 4 * 64);
        assert!(s.unsupported_blocks().is_empty() || s.crumble_stats().waiting == 0);
        let totals = s.material_totals();
        for _ in 0..120 {
            s.tick();
        }
        assert_eq!(s.material_totals(), totals);
        let (_, _, _, bottom) = s.pieces().values().next().unwrap().bounds();
        assert_eq!(bottom, 200, "resting on the ground at row 200");
        // Determinism: the same world twice ends exactly the same.
        let run = || {
            let mut w = flat_world();
            for (bx, by) in [(30, 10), (31, 10), (30, 11), (31, 11)] {
                w.fill_block(bx, by, Material::Stone);
            }
            let mut s = Server::new(w);
            for _ in 0..90 {
                s.tick();
            }
            s.fingerprint()
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn with_break_off_off_a_floating_island_stays() {
        let mut world = flat_world();
        world.fill_block(30, 10, Material::Stone);
        let mut s = Server::new(world);
        s.handle(ClientMsg::Debug(DebugCmd::BreakOff(false)));
        for _ in 0..30 {
            s.tick();
        }
        assert!(s.pieces().is_empty());
        assert_eq!(s.unsupported_blocks(), vec![(30, 10)]);
        // Switching it back on looks at every unsupported block once.
        s.handle(ClientMsg::Debug(DebugCmd::BreakOff(true)));
        for _ in 0..10 {
            s.tick();
        }
        assert_eq!(s.pieces().len(), 1);
    }

    /// Merge of M6 and M7: the ONE "changed since the start" list ([`Server::changed_chunks`], each chunk's change
    /// counter) is what M7 kept its own set for. Every chunk whose pixels moved away from the start was sent to the
    /// client, so a late joiner sent exactly these (on top of the rebuilt start) is in step; and the client copy built
    /// from the messages equals the server.
    #[test]
    fn the_changed_chunks_are_exactly_what_a_client_needs_on_top_of_the_start() {
        let mut world = flat_world();
        for (bx, by) in [(30, 10), (31, 10), (30, 11), (31, 11)] {
            world.fill_block(bx, by, Material::Stone); // breaks off, falls and lands
        }
        for x in 300..308 {
            for y in 100..108 {
                world.set(x, y, Material::Sand); // falls
            }
        }
        let start = world.clone();
        let mut copy = world.clone();
        let mut s = Server::new(world);
        s.wake_rect(300, 100, 308, 108);
        s.add_player(0, 100.0, 178.0);
        s.handle(ClientMsg::Input(
            0,
            PlayerInput {
                dig: true,
                aim_x: 110.0,
                aim_y: 204.0,
                ..input()
            },
        ));
        let mut sent = BTreeSet::new();
        for _ in 0..240 {
            for m in s.tick() {
                if let Some(c) = apply_chunk(&mut copy, &m) {
                    sent.insert(c);
                }
            }
        }
        let changed: BTreeSet<(i64, i64)> = s.changed_chunks().into_iter().collect();
        assert!(
            changed.len() >= 3,
            "the dig, the sand and the piece: {changed:?}"
        );
        assert!(
            changed.is_subset(&sent),
            "every changed chunk reached the client: missing {:?}",
            changed.difference(&sent).collect::<Vec<_>>()
        );
        for &(cx, cy) in sent.difference(&changed) {
            assert_eq!(
                s.world().chunk_cells(cx, cy),
                start.chunk_cells(cx, cy),
                "chunk ({cx}, {cy}) was sent but is as it started"
            );
        }
        // The late joiner's view: the start, with only the changed chunks laid over it, is the server's world.
        let mut joiner = start.clone();
        for &(cx, cy) in &changed {
            joiner.set_chunk_cells(cx, cy, s.world().chunk_cells(cx, cy));
        }
        assert_eq!(joiner.fingerprint(), s.world().fingerprint());
        assert_eq!(copy.fingerprint(), s.world().fingerprint());
    }

    #[test]
    fn works_on_a_generated_planet_too() {
        let world = generate(1, WorldSize::SPIKE0);
        let x = 4000;
        let ground = world.surface_y(x);
        let mut s = Server::new(world);
        s.add_player(0, x as f64, (ground - 40) as f64);
        for _ in 0..180 {
            s.tick();
        }
        assert!(s.players()[0].on_ground);
    }
}
