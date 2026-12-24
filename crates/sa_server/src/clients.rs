//! # One outbox per player, inside the byte budget (M7 and M4 slice 5, G-0017)
//!
//! **What it's for.** Every tick the server works out what changed (the tick's **news**: chunks whose pixels
//! changed, pieces added, moved or gone). This file turns that news into each player's messages. Every player has a
//! [`ClientView`]: what that client already has, and what's still waiting to go. The local player (on the server's
//! own PC, through the in-process link) gets everything at once, exactly as before M7. A guest gets the most
//! important things first, inside a byte budget (90 KB a second by default), and the rest a moment later.
//!
//! ```text
//!  the tick's news ──► every outbox marks it waiting ──► each waiting item gains priority:
//!                                                         kind weight ÷ (1 + distance ÷ near radius)
//!  build (per player): must-send first (Welcome, joins and leaves)
//!                      ──► highest priority first while there are tokens (budget ÷ 60 a tick)
//!                          chunk: whole or XOR delta, whichever is smaller; at most every `chunk_gap` ticks
//!                          new piece: PieceAdded (with its newest pose)
//!                          pose: only once the client has the piece; at most every `pose_gap` ticks
//!                      ──► pieces gone, once the chunks they settled into have gone
//!                      ──► everyone's positions (every tick), then the chosen poses, then once-only extras (M7 step
//!                          C: the host's `Stats` for a guest's F3)
//!                      ──► the newest particle frame (M4 slices 3–4; a guest: inside `burst_share`, nearest first)
//!                      ──► bytes into the meter; whatever didn't fit keeps its priority and climbs
//! ```
//!
//! **Rules worth knowing** (the plan's "The outbox" section):
//! - Weights: new piece 8, pose 2, chunk 1. Distance is in chunks from that player, the short way round the planet
//!   (the larger of across and up/down). Ties go by key, so runs repeat exactly. A pose that only crept (no point of
//!   the piece moved a whole pixel since the client's copy) grows at 0.75 instead of 2 ([`WEIGHT_POSE_CREEP`]).
//! - The tokens may go below zero by one message and never save up more than one tick's worth, so any 1 s window
//!   stays under budget + one message ([`sa_net::budget::TokenBucket`]).
//! - The XOR base is the exact copy the client has: updated every time a chunk goes. A chunk whose pixels changed
//!   and changed back before it went isn't sent at all.
//! - Nothing here knows a socket, or calls anyone who does: whoever delivers says once a tick how many bytes each lane
//!   can still take ([`Room`], HS-0). An item that doesn't fit keeps waiting.
//!
//! **Proof:** the outbox exactness proptest at the bottom (random edits, pieces, budgets and gaps on a small
//! wrapping world; the client copy built only from its messages must equal the server), mutation-checked: three
//! deliberate breaks ([`Break`]) must each make it fail.

use crate::tuning::NetTuning;
use sa_net::budget::{Accumulator, ByteMeter, TokenBucket};
use sa_net::{
    Channel, ChunkEncoding, ParticleDot, PiecePose, PlayerId, PlayerState, Room, ServerMsg, codec,
    rle,
};
use sa_world::{CHUNK_PX, World, WorldSize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

mod player_news; // HS-0: whose position goes to whom, and how often

/// How fast each kind of waiting item gains priority (G-0017).
const WEIGHT_NEW_PIECE: f64 = 8.0;
const WEIGHT_POSE: f64 = 2.0;
const WEIGHT_CHUNK: f64 = 1.0;
/// A pose that only CREPT since the client's copy (no point of the piece's outline moved a whole pixel, see
/// [`pose_shift`]) gains priority at this rate instead of [`WEIGHT_POSE`]. WHY (after the M7 C–D merge,
/// `net-many-pieces` with settling on): every settling piece wakes the pieces resting against it, which then creep by
/// fractions of a pixel for a while; those invisible poses took about half a guest's budget for 6 s, and near chunks
/// waited 20 ticks (pass rule 4: 15). Measured with the settle budget at 256 px: 0.25 left creeping poses 43 ticks
/// behind (NearPiecesFresh: 30), 1.0 left near chunks 14 ticks behind, 0.75 gave 13 and 18. A creeping pose still
/// climbs, so it always goes in the end and the client ends exact.
const WEIGHT_POSE_CREEP: f64 = 0.75;

/// How far (px) any point of a piece's outline moved from pose `a` to pose `b`, at most: the centre's shift plus the
/// turn times `reach` (how far the outline reaches from the centre). Under 1 = a creep the client can't see.
fn pose_shift(a: &PiecePose, b: &PiecePose, reach: f64) -> f64 {
    (b.x - a.x).hypot(b.y - a.y) + (b.angle - a.angle).abs() * reach
}

/// Piece poses are split into messages of at most this many bytes (renet cuts anything bigger into 1,200 B
/// slices; an unreliable message in one piece is either there or not).
const POSES_MSG_BYTES: usize = 1200;

/// A particle frame for a guest is at most this many bytes (the same reason as poses): the particles nearest that
/// player are kept, the rest left out of that frame. The local player gets every particle.
const PARTICLE_MSG_BYTES: usize = 1200;

/// A particle frame older than this (ticks) is dropped instead of sent (G-0017: bursts are cosmetic; the particles'
/// real result arrives as chunk changes). An empty frame (the last particle landed) is never dropped.
pub const PARTICLE_MAX_AGE_TICKS: u64 = 6;

/// Spike 1 M2 run 2: wave kicks older than this (ticks) are dropped for a guest, like particle frames (looks).
pub const WAVE_MAX_AGE_TICKS: u64 = 6;

/// A waiting item. The order of the variants and fields is the tie-break order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Item {
    /// A piece this client hasn't been told about.
    NewPiece(u32),
    /// A known piece's newest pose.
    Pose(u32),
    /// A chunk whose pixels changed since it was last sent (cx, cy).
    Chunk(i64, i64),
}

/// A piece as the client is first told about it (becomes `ServerMsg::PieceAdded`).
#[derive(Clone, Debug, PartialEq)]
pub struct NewPiece {
    pub id: u32,
    pub w: i64,
    pub h: i64,
    /// `w` × `h` pixel bytes, row by row (plain; they're packed on the wire).
    pub cells: Vec<u8>,
    pub origin: (i64, i64),
    pub pose: PiecePose,
}

impl NewPiece {
    /// The message that tells a client about it.
    pub fn to_msg(&self) -> ServerMsg {
        ServerMsg::PieceAdded {
            id: self.id,
            w: self.w,
            h: self.h,
            cells: self.cells.clone(),
            origin: self.origin,
            pose: self.pose,
        }
    }

    /// How far its picture reaches from its centre (px): half its diagonal.
    fn reach(&self) -> f64 {
        (self.w as f64).hypot(self.h as f64) / 2.0
    }
}

/// A piece that's gone, and the chunks it settled into (M4 slice 3, filled in by [`News::settled_into`]; none for a
/// piece that went any other way). Its `PieceRemoved` waits until those chunks have gone to the client, so the client
/// never shows a gap.
#[derive(Clone, Debug, PartialEq)]
pub struct Gone {
    pub id: u32,
    pub chunks: Vec<(i64, i64)>,
}

/// What happened in one tick, for every outbox.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct News {
    /// Chunks whose pixels may have changed.
    pub chunks: BTreeSet<(i64, i64)>,
    pub added: Vec<NewPiece>,
    pub moved: Vec<PiecePose>,
    pub removed: Vec<Gone>,
    /// This tick's particle frame (M4 slices 3–4): the tick it shows and every flying particle (empty = the last
    /// one just landed, so clients clear theirs). None = nothing new to say.
    pub particles: Option<(u64, Vec<ParticleDot>)>,
    /// M5: pieces whose news weighs more in the queue (ships and crates, G-0017 "M5 (ship and crate): higher
    /// weight"): piece id → how many times an ordinary piece's weight. Empty = none.
    pub boost: BTreeMap<u32, f64>,
    /// Spike 1 M2 run 2 (D3): this tick's wave kicks (`water_waves.rs`), on every tick the springs moved. None =
    /// calm water. Gravity everywhere S2: with the gravity they stepped at.
    pub waves: Option<crate::water_waves::WaveTick>,
}

impl News {
    /// The tick's news from the changed chunks and the piece messages `crumble.rs` makes. WHY convert rather than
    /// change crumble: crumble keeps making ready-made messages (one place decides what a piece message holds); the
    /// outbox only decides who gets which, and when.
    pub fn from_piece_messages(chunks: BTreeSet<(i64, i64)>, msgs: Vec<ServerMsg>) -> News {
        let mut news = News {
            chunks,
            ..News::default()
        };
        for m in msgs {
            match m {
                ServerMsg::PieceAdded {
                    id,
                    w,
                    h,
                    cells,
                    origin,
                    pose,
                } => news.added.push(NewPiece {
                    id,
                    w,
                    h,
                    cells,
                    origin,
                    pose,
                }),
                ServerMsg::PiecePoses { poses, .. } => news.moved.extend(poses),
                ServerMsg::PieceRemoved { id } => news.removed.push(Gone { id, chunks: vec![] }),
                _ => {}
            }
        }
        news
    }

    /// Pieces that settled this tick (M4 slice 3) and the chunks their pixels went into: each one's `PieceRemoved`
    /// waits for those chunks (see [`Gone`]).
    pub fn settled_into(&mut self, settled: Vec<(u32, Vec<(i64, i64)>)>) {
        for (id, chunks) in settled {
            if let Some(g) = self.removed.iter_mut().find(|g| g.id == id) {
                g.chunks = chunks;
            }
        }
    }

    /// Exactly how many bytes the piece news takes as messages (V-0010 M5: `CrumbleStats::last_bytes` is this, the
    /// real encoded size, no longer an estimate).
    pub fn piece_bytes(&self, tick: u64) -> usize {
        let added: usize = self
            .added
            .iter()
            .map(|p| codec::encoded_len(&p.to_msg()))
            .sum();
        let removed: usize = self
            .removed
            .iter()
            .map(|g| codec::encoded_len(&ServerMsg::PieceRemoved { id: g.id }))
            .sum();
        let moved = if self.moved.is_empty() {
            0
        } else {
            codec::encoded_len(&ServerMsg::PiecePoses {
                tick,
                poses: self.moved.clone(),
            })
        };
        added + moved + removed
    }
}

/// Numbers about one player's outbox (F3, the harness's checks and reports).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClientNetStats {
    pub player: PlayerId,
    /// The player on the server's own PC (no budget unless F5 "budget my own view" is on).
    pub local: bool,
    /// Bytes sent in the last second (an exact 60-tick window), the highest that has been, in the last tick, and in
    /// total.
    pub bytes_per_s: u64,
    pub peak_per_s: u64,
    pub last_tick_bytes: u64,
    pub total_bytes: u64,
    /// Chunks waiting now, and the oldest wait in ticks.
    pub waiting_chunks: usize,
    pub oldest_wait: u64,
    /// Pieces the client hasn't been told about, and poses waiting.
    pub waiting_pieces: usize,
    pub waiting_poses: usize,
    /// Whole chunks and XOR deltas sent, and their bytes (the plan's "message mix").
    pub whole_chunks: u64,
    pub whole_bytes: u64,
    pub delta_chunks: u64,
    pub delta_bytes: u64,
    /// Poses sent, and the bytes of the `PiecePoses` and `Players` messages.
    pub poses_sent: u64,
    pub pose_bytes: u64,
    pub players_bytes: u64,
    /// Particle frames sent and their bytes; frames dropped (too old, or the link was full); particles left out of
    /// guests' frames to keep each under its size, in total (M4 slices 3–4).
    pub particle_frames: u64,
    pub particle_bytes: u64,
    pub particle_frames_dropped: u64,
    pub particles_cut: u64,
    /// Spike 1 M2 run 2 (D3): wave-kick messages sent and their bytes (`send_waves`).
    pub wave_msgs: u64,
    pub wave_bytes: u64,
}

/// Deliberate breaks, for the mutation check of the exactness proptest (tests only): each must make it fail.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Break {
    #[default]
    None,
    /// After sending a delta, keep the old XOR base.
    SkipXorBase,
    /// Ignore `chunk_gap`.
    NoGap,
    /// Count a new piece as told without sending its `PieceAdded`.
    ForgetPieceAdded,
}

/// One player's outbox: what the client has, and what's waiting (see the file header).
#[derive(Clone, Debug)]
pub struct ClientView {
    player: PlayerId,
    local: bool,
    tokens: TokenBucket,
    waiting: Accumulator<Item>,
    /// The tick each waiting chunk started waiting (for "oldest wait"), and each waiting pose.
    chunk_since: BTreeMap<(i64, i64), u64>,
    pose_since: BTreeMap<u32, u64>,
    /// The tick each chunk was last sent (for the gap).
    last_sent: HashMap<(i64, i64), u64>,
    /// Each chunk exactly as this client has it after our last message: the XOR base.
    copies: HashMap<(i64, i64), Vec<u8>>,
    /// Pieces whose `PieceAdded` has gone.
    known: BTreeSet<u32>,
    /// Pieces waiting for their `PieceAdded` (their pose kept up to date while they wait).
    new_pieces: BTreeMap<u32, NewPiece>,
    /// Each known piece's newest pose that hasn't gone yet, and the tick a pose last went.
    poses: BTreeMap<u32, PiecePose>,
    pose_sent: BTreeMap<u32, u64>,
    /// The chunk each piece is in (for its distance).
    piece_chunk: BTreeMap<u32, (i64, i64)>,
    /// `PieceRemoved` waiting for the chunks the piece settled into.
    gone: Vec<Gone>,
    /// World messages that go before anything else (Welcome, joins and leaves).
    must: Vec<ServerMsg>,
    /// The newest particle frame not sent yet (M4 slices 3–4): the tick it shows and its particles. A newer frame
    /// replaces it (only where particles are NOW matters).
    particle_frame: Option<(u64, Vec<ParticleDot>)>,
    /// The last frame this client got had particles in it, so an empty one must still reach it to clear them.
    shows_particles: bool,
    /// The burst share's own tokens (budgeted outboxes): particle frames never take more than `burst_share` of the
    /// budget (they're spent from the main tokens too).
    burst_tokens: TokenBucket,
    /// Fast-lane messages that go once, after the positions and poses (M7 step C: the host's `Stats` for a guest's
    /// F3).
    fast_once: Vec<ServerMsg>,
    /// Each known piece's pose as this client has it (from its `PieceAdded` or the last `PiecePoses` that went), and
    /// how far its outline reaches from its centre (px): to tell a pose that moved from one that only crept
    /// ([`WEIGHT_POSE_CREEP`]).
    client_pose: BTreeMap<u32, (PiecePose, f64)>,
    meter: ByteMeter,
    stats: ClientNetStats,
    /// M5: the last tick's [`News::boost`] (ships and crates climb the queue faster).
    boost: BTreeMap<u32, f64>,
    /// Spike 1 M2 run 2 (D3): wave kicks not sent yet, oldest first (`ServerMsg::Waves`, see [`ClientView::send_waves`]).
    wave_news: Vec<crate::water_waves::WaveTick>,
    /// Background walls (G-0039): each chunk's back-wall counter as this client last got it (`ServerMsg::ChunkBack`).
    /// A chunk missing here and stored on the server is sent once when its chunk is next handled.
    back_had: HashMap<(i64, i64), u32>,
    /// HS-0: when each player's position last went to this client (`clients/player_news.rs`).
    player_news: player_news::PlayerNews,
    #[cfg(test)]
    pub(crate) breaks: Break,
}

impl ClientView {
    /// An outbox for `player`. `local` = on the server's own PC (no budget unless asked).
    pub fn new(player: PlayerId, local: bool) -> ClientView {
        ClientView {
            player,
            local,
            tokens: TokenBucket::default(),
            waiting: Accumulator::new(),
            chunk_since: BTreeMap::new(),
            pose_since: BTreeMap::new(),
            last_sent: HashMap::new(),
            copies: HashMap::new(),
            known: BTreeSet::new(),
            new_pieces: BTreeMap::new(),
            poses: BTreeMap::new(),
            pose_sent: BTreeMap::new(),
            piece_chunk: BTreeMap::new(),
            gone: Vec::new(),
            must: Vec::new(),
            particle_frame: None,
            shows_particles: false,
            burst_tokens: TokenBucket::default(),
            fast_once: Vec::new(),
            client_pose: BTreeMap::new(),
            meter: ByteMeter::default(),
            stats: ClientNetStats {
                player,
                local,
                ..ClientNetStats::default()
            },
            boost: BTreeMap::new(),
            wave_news: Vec::new(),
            back_had: HashMap::new(),
            player_news: Default::default(),
            #[cfg(test)]
            breaks: Break::None,
        }
    }

    /// Does this outbox live inside the byte budget? Guests always; the local player only with F5 "budget my own
    /// view" (to feel what a guest sees).
    fn budgeted(&self, t: &NetTuning) -> bool {
        !self.local || t.budget_own_view
    }

    /// Take in one tick's news: mark changed chunks and new pieces waiting, keep poses up to date, forget pieces
    /// that are gone.
    pub fn note(&mut self, news: &News, tick: u64, size: WorldSize) {
        for &c in &news.chunks {
            self.wait_chunk(c, tick);
        }
        for p in &news.added {
            self.wait_piece(p.clone(), tick, size);
        }
        for pose in &news.moved {
            self.piece_moved(*pose, tick, size);
        }
        for g in &news.removed {
            self.piece_gone(g);
        }
        if let Some(frame) = &news.particles {
            self.particle_frame = Some(frame.clone()); // newest wins: an older frame still waiting is out of date
        }
        if let Some(w) = &news.waves {
            self.wave_news.push(w.clone()); // every tick's kicks count (each window steps its springs on them)
        }
        self.boost.clone_from(&news.boost); // M5
    }

    /// Mark chunk `c` waiting (an item already waiting keeps its priority and its start tick).
    fn wait_chunk(&mut self, c: (i64, i64), tick: u64) {
        self.waiting.insert(Item::Chunk(c.0, c.1));
        self.chunk_since.entry(c).or_insert(tick);
    }

    /// Mark a piece this client hasn't heard of waiting.
    fn wait_piece(&mut self, p: NewPiece, tick: u64, size: WorldSize) {
        self.piece_chunk
            .insert(p.id, chunk_at(p.pose.x, p.pose.y, size));
        self.waiting.insert(Item::NewPiece(p.id));
        self.pose_since.entry(p.id).or_insert(tick);
        self.new_pieces.insert(p.id, p);
    }

    /// A piece moved: if the client hasn't been told about it yet its `PieceAdded` will carry the new pose;
    /// otherwise the new pose waits to go.
    fn piece_moved(&mut self, pose: PiecePose, tick: u64, size: WorldSize) {
        self.piece_chunk
            .insert(pose.id, chunk_at(pose.x, pose.y, size));
        if let Some(np) = self.new_pieces.get_mut(&pose.id) {
            np.pose = pose;
        } else if self.known.contains(&pose.id) {
            self.poses.insert(pose.id, pose);
            self.waiting.insert(Item::Pose(pose.id));
            self.pose_since.entry(pose.id).or_insert(tick);
        }
    }

    /// A piece is gone: if the client never heard of it, forget it quietly; otherwise its `PieceRemoved` waits.
    fn piece_gone(&mut self, g: &Gone) {
        self.piece_chunk.remove(&g.id);
        self.pose_sent.remove(&g.id);
        self.pose_since.remove(&g.id);
        self.client_pose.remove(&g.id);
        if self.new_pieces.remove(&g.id).is_some() {
            self.waiting.remove(&Item::NewPiece(g.id));
        } else if self.known.contains(&g.id) {
            self.waiting.remove(&Item::Pose(g.id));
            self.poses.remove(&g.id);
            self.gone.push(g.clone());
        }
    }

    /// Spike 1 M3 run 5b (E-0023): since which tick chunk `c` has been waiting to go to this client, if it is (it
    /// changed after the client's copy was sent). The harness's `GuestsBehind` check: a chunk the client has wrong
    /// must be one of these, and not for long.
    pub fn chunk_waiting_since(&self, c: (i64, i64)) -> Option<u64> {
        if !self.waiting.contains(&Item::Chunk(c.0, c.1)) {
            return None;
        }
        self.chunk_since.get(&c).copied()
    }

    /// A late joiner (or a resync): these chunks and pieces wait as if they had just changed.
    pub fn catch_up(
        &mut self,
        chunks: impl IntoIterator<Item = (i64, i64)>,
        pieces: Vec<NewPiece>,
        tick: u64,
        size: WorldSize,
    ) {
        for c in chunks {
            self.wait_chunk(c, tick);
        }
        for p in pieces {
            self.wait_piece(p, tick, size);
        }
    }

    /// The client already has these pieces as they are now, without being told (M6: the session on the server's own
    /// PC copies a loaded world and its pieces straight from the server). WHY: an outbox only sends poses and
    /// `PieceRemoved` for pieces it knows the client has, so without this the loaded pieces would stand still on
    /// that client. Their pose goes on the next move, like any known piece's.
    pub fn already_has_pieces(&mut self, pieces: &[NewPiece], size: WorldSize) {
        for p in pieces {
            self.known.insert(p.id);
            self.piece_chunk
                .insert(p.id, chunk_at(p.pose.x, p.pose.y, size));
            self.client_pose.insert(p.id, (p.pose, p.reach()));
        }
    }

    /// The client's copy can't be trusted (its rebuilt planet didn't match): forget every XOR base and send every
    /// chunk of the world whole.
    pub fn resync(&mut self, tick: u64, size: WorldSize) {
        self.copies.clear();
        self.back_had.clear(); // background walls: every stored back wall goes again too
        for cy in 0..size.chunks_y as i64 {
            for cx in 0..size.chunks_x as i64 {
                self.wait_chunk((cx, cy), tick);
            }
        }
    }

    /// A world message that goes before anything else next time (Welcome, a join or a leave).
    pub fn push_must(&mut self, m: ServerMsg) {
        self.must.push(m);
    }

    /// A fast-lane message that goes once, next time, after the positions and poses (M7 step C: `Stats`). Dropped if
    /// the link is full then: it's replaced by the next one anyway.
    pub fn push_fast_once(&mut self, m: ServerMsg) {
        self.fast_once.push(m);
    }

    /// The player on the server's own PC (the local link), not a guest.
    pub fn is_local(&self) -> bool {
        self.local
    }

    /// One tick passes: every waiting item gains priority, and a budgeted outbox gets this tick's tokens. `me` is
    /// the chunk this player is in (None: no player yet, everything counts as near).
    pub fn grow(&mut self, me: Option<(i64, i64)>, t: &NetTuning, size: WorldSize) {
        let near = t.near_radius.max(1) as f64;
        let piece_chunk = &self.piece_chunk;
        let poses = &self.poses;
        let client_pose = &self.client_pose;
        // M5: ships and crates are boosted (net_weight). Merge note: the boost multiplies on top of main's creep
        // rule, so a creeping ship pose grows at WEIGHT_POSE_CREEP × boost (still faster than a creeping rock, still
        // slower than a ship that really moved).
        let boost = |id: &u32| self.boost.get(id).copied().unwrap_or(1.0);
        self.waiting.grow(|item| {
            let (weight, at) = match *item {
                Item::NewPiece(id) => {
                    (WEIGHT_NEW_PIECE * boost(&id), piece_chunk.get(&id).copied())
                }
                Item::Pose(id) => {
                    // Under a pixel since the client's copy: a creep it can't see, less urgent.
                    let creep = match (poses.get(&id), client_pose.get(&id)) {
                        (Some(now), Some((had, reach))) => pose_shift(had, now, *reach) < 1.0,
                        _ => false,
                    };
                    let w = if creep {
                        WEIGHT_POSE_CREEP
                    } else {
                        WEIGHT_POSE
                    };
                    (w * boost(&id), piece_chunk.get(&id).copied())
                }
                Item::Chunk(cx, cy) => (WEIGHT_CHUNK, Some((cx, cy))),
            };
            weight / (1.0 + chunk_distance(me, at, size) as f64 / near)
        });
        if self.budgeted(t) {
            self.tokens.refill(t.budget_bytes_per_s);
            let share = (t.budget_bytes_per_s as f64 * t.burst_share.clamp(0.0, 1.0)) as u32;
            self.burst_tokens.refill(share);
        }
    }

    /// This tick's messages for this player (see the file header for the order). `room` = the bytes the link can still
    /// take on each lane (HS-0); whatever doesn't fit keeps waiting.
    pub fn build(
        &mut self,
        world: &World,
        players: &[PlayerState],
        tick: u64,
        t: &NetTuning,
        mut room: Room,
    ) -> Vec<ServerMsg> {
        let room = &mut room;
        let budgeted = self.budgeted(t);
        let mut out = Outgoing::default();
        self.send_must(&mut out, budgeted, room);
        let known_before = self.known.clone();
        let mut poses = Vec::new();
        for item in self.waiting.by_priority() {
            if budgeted && !self.tokens.has_room() {
                break;
            }
            match item {
                Item::Chunk(cx, cy) => {
                    self.try_chunk((cx, cy), world, tick, t, budgeted, room, &mut out);
                }
                Item::NewPiece(id) => self.try_new_piece(id, tick, budgeted, room, &mut out),
                Item::Pose(id) => {
                    if let Some(p) = self.take_pose(id, &known_before, tick, t, budgeted) {
                        poses.push(p);
                    }
                }
            }
        }
        self.send_gone(&mut out, budgeted, room);
        // HS-0: a guest hears about people far away less often (`clients/player_news.rs`).
        let due = if budgeted {
            (self.player_news).due(self.player, players, tick, t, world.size())
        } else {
            players.to_vec()
        };
        if self.send_fast(due.clone(), poses, tick, budgeted, room, &mut out) {
            self.player_news.went(&due, players, tick);
        }
        self.send_particles(
            players,
            world.size().width_px(),
            tick,
            budgeted,
            room,
            &mut out,
        );
        self.send_waves(tick, budgeted, room, &mut out);
        self.meter.add(tick, out.bytes);
        out.msgs
    }

    /// Spike 1 M2 run 2 (D3): the waiting wave kicks, oldest first, last on the fast lane (looks, like particles).
    /// The local player gets every tick's, every tick, so its springs match the server's exactly. A guest gets them
    /// while its main and burst-share tokens have room; any older than [`WAVE_MAX_AGE_TICKS`] are dropped (that
    /// guest's ripples then differ a little until they calm: looks only).
    fn send_waves(&mut self, tick: u64, budgeted: bool, room: &mut Room, out: &mut Outgoing) {
        let waiting = std::mem::take(&mut self.wave_news);
        for (i, w) in waiting.iter().enumerate() {
            if budgeted && tick.saturating_sub(w.tick) > WAVE_MAX_AGE_TICKS {
                continue;
            }
            let msg = ServerMsg::Waves {
                tick: w.tick,
                kicks: w.kicks.clone(),
                g: w.g, // gravity everywhere S2: the gravity these springs stepped at
            };
            let len = codec::encoded_len(&msg);
            let tokens = !budgeted || (self.tokens.has_room() && self.burst_tokens.has_room());
            if !tokens || !room.take(Channel::Fast, len) {
                self.wave_news = waiting[i..].to_vec(); // these wait for next tick
                return;
            }
            if budgeted {
                self.burst_tokens.spend(len);
            }
            self.spend(budgeted, len);
            self.stats.wave_msgs += 1;
            self.stats.wave_bytes += len as u64;
            out.push(msg, len);
        }
    }

    /// The particle frame (M4 slices 3–4), last on the fast lane: the lowest priority of all (G-0017: weight 0.5,
    /// cosmetic). The local player gets every frame, whole, every tick. A budgeted outbox (a guest) sends the newest
    /// frame only while both its main tokens and its `burst_share` tokens have room, at most
    /// [`PARTICLE_MSG_BYTES`] (the particles nearest the player first), and drops one older than
    /// [`PARTICLE_MAX_AGE_TICKS`]. An empty frame ("all landed") always goes to a client still showing particles:
    /// it's 4 bytes, and without it a guest would keep drawing them.
    /// TODO(G-0017): send `Burst` events (area, spread, seed, count) that clients animate, instead of every position.
    fn send_particles(
        &mut self,
        players: &[PlayerState],
        width: i64,
        tick: u64,
        budgeted: bool,
        room: &mut Room,
        out: &mut Outgoing,
    ) {
        let Some((made, dots)) = self.particle_frame.take() else {
            return;
        };
        if dots.is_empty() {
            if self.shows_particles || !budgeted {
                let msg = ServerMsg::ParticleFrame { tick: made, dots };
                let len = codec::encoded_len(&msg);
                if room.take(Channel::Fast, len) {
                    self.push_particles(msg, len, budgeted, out);
                } else {
                    self.particle_frame = Some((made, Vec::new())); // try again next tick
                }
            }
            return;
        }
        if budgeted && tick.saturating_sub(made) > PARTICLE_MAX_AGE_TICKS {
            self.stats.particle_frames_dropped += 1;
            return;
        }
        if budgeted && !(self.tokens.has_room() && self.burst_tokens.has_room()) {
            self.particle_frame = Some((made, dots)); // waits (a newer frame will replace it)
            return;
        }
        let dots = if budgeted {
            let me = players.iter().find(|p| p.id == self.player);
            nearest_dots(
                dots,
                me,
                width,
                PARTICLE_MSG_BYTES,
                &mut self.stats.particles_cut,
            )
        } else {
            dots
        };
        let msg = ServerMsg::ParticleFrame { tick: made, dots };
        let len = codec::encoded_len(&msg);
        if !room.take(Channel::Fast, len) {
            self.stats.particle_frames_dropped += 1; // the link is full: the next frame replaces it anyway
            return;
        }
        if budgeted {
            self.burst_tokens.spend(len);
        }
        self.push_particles(msg, len, budgeted, out);
    }

    /// Send a particle frame: spend, count, remember whether the client now shows particles.
    fn push_particles(&mut self, msg: ServerMsg, len: usize, budgeted: bool, out: &mut Outgoing) {
        self.shows_particles =
            matches!(&msg, ServerMsg::ParticleFrame { dots, .. } if !dots.is_empty());
        self.spend(budgeted, len);
        self.stats.particle_frames += 1;
        self.stats.particle_bytes += len as u64;
        out.push(msg, len);
    }

    /// Must-send world messages first; any the link can't take now wait for the next tick, in order.
    fn send_must(&mut self, out: &mut Outgoing, budgeted: bool, room: &mut Room) {
        let must = std::mem::take(&mut self.must);
        let mut rest = must.into_iter();
        for m in rest.by_ref() {
            let len = codec::encoded_len(&m);
            if !room.take(Channel::World, len) {
                self.must.push(m);
                break;
            }
            self.spend(budgeted, len);
            out.push(m, len);
        }
        self.must.extend(rest);
    }

    /// Send chunk `c` if its gap allows (whole or delta, whichever is smaller).
    #[allow(clippy::too_many_arguments)]
    fn try_chunk(
        &mut self,
        c: (i64, i64),
        world: &World,
        tick: u64,
        t: &NetTuning,
        budgeted: bool,
        room: &mut Room,
        out: &mut Outgoing,
    ) {
        // Unbudgeted (the local player): no gap at all, so it gets every change at once, even a second time in the
        // same tick (a save lands the flying particles between ticks and sends their chunks now, `send_news_now`;
        // merge of M4 slices 3–4 with M6/M7). Once a tick otherwise, as before.
        let gap = if budgeted {
            t.chunk_gap.max(1) as u64
        } else {
            0
        };
        #[cfg(test)]
        let gap = if self.breaks == Break::NoGap {
            gap.min(1)
        } else {
            gap
        };
        if self
            .last_sent
            .get(&c)
            .is_some_and(|&last| tick < last + gap)
        {
            return; // too soon: keeps waiting, and climbing
        }
        let cells = world.chunk_cells(c.0, c.1);
        // Background walls (G-0039): the chunk's back wall goes too if this client's copy is older.
        let back = self.back_message(c, world);
        if self.copies.get(&c).is_some_and(|old| old[..] == *cells) {
            if let Some((msg, version)) = back {
                let len = codec::encoded_len(&msg);
                if !room.take(Channel::World, len) {
                    return; // keeps waiting
                }
                self.back_had.insert(c, version);
                self.spend(budgeted, len);
                out.push(msg, len);
            }
            self.forget_chunk(c); // changed and changed back: the client already has it
            return;
        }
        let msg = self.chunk_message(c, cells, t.chunk_encoding);
        let len = codec::encoded_len(&msg);
        if !room.take(Channel::World, len) {
            return;
        }
        let delta = matches!(msg, ServerMsg::ChunkDelta { .. });
        if delta {
            self.stats.delta_chunks += 1;
            self.stats.delta_bytes += len as u64;
        } else {
            self.stats.whole_chunks += 1;
            self.stats.whole_bytes += len as u64;
        }
        #[cfg(test)]
        let keep_base = delta && self.breaks == Break::SkipXorBase;
        #[cfg(not(test))]
        let keep_base = false;
        if !keep_base {
            self.copies.insert(c, cells.to_vec()); // the XOR base: exactly what the client has now
        }
        self.last_sent.insert(c, tick);
        self.forget_chunk(c);
        self.spend(budgeted, len);
        out.push(msg, len);
        // Background walls (G-0039): right after its chunk, the back wall if this client's copy is older (a full
        // link just leaves it for the chunk's next news: `back_had` still says the client lacks it).
        if let Some((msg, version)) = back {
            let len = codec::encoded_len(&msg);
            if room.take(Channel::World, len) {
                self.back_had.insert(c, version);
                self.spend(budgeted, len);
                out.push(msg, len);
            } else {
                self.wait_chunk(c, tick);
            }
        }
    }

    /// Background walls (G-0039): the `ChunkBack` for chunk `c` and the counter it carries, if the server stores a
    /// back wall for that chunk and this client's copy is older (or it never got one).
    fn back_message(&self, c: (i64, i64), world: &World) -> Option<(ServerMsg, u32)> {
        let cells = world.back_stored(c.0, c.1)?;
        let version = world.back_version(c.0, c.1);
        if self.back_had.get(&c) == Some(&version) {
            return None;
        }
        let msg = ServerMsg::ChunkBack {
            cx: c.0,
            cy: c.1,
            data: rle::encode(cells),
        };
        Some((msg, version))
    }

    /// The message for chunk `c`: the whole chunk packed, or a packed XOR delta against the client's copy if that's
    /// smaller (and allowed).
    fn chunk_message(&self, c: (i64, i64), cells: &[u8], enc: ChunkEncoding) -> ServerMsg {
        let whole = rle::encode(cells);
        if enc == ChunkEncoding::SmallerOf
            && let Some(old) = self.copies.get(&c)
        {
            let delta = rle::encode_xor(old, cells);
            if delta.len() < whole.len() {
                return ServerMsg::ChunkDelta {
                    cx: c.0,
                    cy: c.1,
                    data: delta,
                };
            }
        }
        ServerMsg::ChunkRle {
            cx: c.0,
            cy: c.1,
            data: whole,
        }
    }

    /// Chunk `c` is no longer waiting.
    fn forget_chunk(&mut self, c: (i64, i64)) {
        self.waiting.remove(&Item::Chunk(c.0, c.1));
        self.chunk_since.remove(&c);
    }

    /// Tell the client about piece `id` (its `PieceAdded`, with its newest pose).
    fn try_new_piece(
        &mut self,
        id: u32,
        tick: u64,
        budgeted: bool,
        room: &mut Room,
        out: &mut Outgoing,
    ) {
        let Some(p) = self.new_pieces.get(&id) else {
            self.waiting.remove(&Item::NewPiece(id));
            return;
        };
        let msg = p.to_msg();
        let len = codec::encoded_len(&msg);
        if !room.take(Channel::World, len) {
            return;
        }
        self.client_pose.insert(id, (p.pose, p.reach()));
        self.new_pieces.remove(&id);
        self.waiting.remove(&Item::NewPiece(id));
        self.pose_since.remove(&id);
        self.known.insert(id);
        self.pose_sent.insert(id, tick); // its pose went with it
        #[cfg(test)]
        if self.breaks == Break::ForgetPieceAdded {
            return;
        }
        self.spend(budgeted, len);
        out.push(msg, len);
    }

    /// Take piece `id`'s waiting pose if it may go now: the client must have had the piece since an earlier tick,
    /// and the pose gap must have passed. Spends the pose's own bytes (the message header is spent when it goes).
    fn take_pose(
        &mut self,
        id: u32,
        known_before: &BTreeSet<u32>,
        tick: u64,
        t: &NetTuning,
        budgeted: bool,
    ) -> Option<PiecePose> {
        let gap = if budgeted {
            t.pose_gap.max(1) as u64
        } else {
            1
        };
        if !known_before.contains(&id) || self.pose_sent.get(&id).is_some_and(|&s| tick < s + gap) {
            return None;
        }
        self.waiting.remove(&Item::Pose(id));
        self.pose_since.remove(&id);
        let p = self.poses.remove(&id)?;
        self.pose_sent.insert(id, tick);
        self.spend(budgeted, codec::encoded_len(&p));
        Some(p)
    }

    /// `PieceRemoved` for every gone piece whose settled chunks have all gone to the client.
    fn send_gone(&mut self, out: &mut Outgoing, budgeted: bool, room: &mut Room) {
        let gone = std::mem::take(&mut self.gone);
        for g in gone {
            let chunks_sent = g
                .chunks
                .iter()
                .all(|&(cx, cy)| !self.waiting.contains(&Item::Chunk(cx, cy)));
            let msg = ServerMsg::PieceRemoved { id: g.id };
            let len = codec::encoded_len(&msg);
            if chunks_sent && room.take(Channel::World, len) {
                self.known.remove(&g.id);
                self.spend(budgeted, len);
                out.push(msg, len);
            } else {
                self.gone.push(g);
            }
        }
    }

    /// The fast lane: everyone's positions (every tick), then the chosen poses in messages of at most 1,200 B, then the
    /// once-only extras (M7 step C: the host's `Stats`). The particle frame comes after all of these
    /// ([`ClientView::send_particles`]): cosmetic, so last. WHY this order (merge of M7 C–D with slices 3–4): what a
    /// guest needs to play (where everyone and everything is) before numbers for its F3, before decoration.
    /// Returns whether the positions went (HS-0): if not, the same players are due again.
    fn send_fast(
        &mut self,
        players: Vec<PlayerState>,
        poses: Vec<PiecePose>,
        tick: u64,
        budgeted: bool,
        room: &mut Room,
        out: &mut Outgoing,
    ) -> bool {
        let msg = ServerMsg::Players { tick, players };
        let len = codec::encoded_len(&msg);
        let players_went = room.take(Channel::Fast, len);
        if players_went {
            self.spend(budgeted, len);
            self.stats.players_bytes += len as u64;
            out.push(msg, len);
        }
        for batch in split_poses(poses) {
            let pose_part: usize = batch.iter().map(codec::encoded_len).sum();
            let n = batch.len() as u64;
            let msg = ServerMsg::PiecePoses {
                tick,
                poses: batch.clone(),
            };
            let len = codec::encoded_len(&msg);
            if room.take(Channel::Fast, len) {
                self.spend(budgeted, len - pose_part); // the poses themselves were spent when chosen
                self.stats.poses_sent += n;
                self.stats.pose_bytes += len as u64;
                for p in &batch {
                    if let Some(had) = self.client_pose.get_mut(&p.id) {
                        had.0 = *p; // what the client has now (for telling moves from creeps)
                    }
                }
                out.push(msg, len);
            } else {
                for p in batch {
                    self.poses.insert(p.id, p); // the link is full: they wait again
                    self.waiting.insert(Item::Pose(p.id));
                    self.pose_since.entry(p.id).or_insert(tick);
                }
            }
        }
        for msg in std::mem::take(&mut self.fast_once) {
            let len = codec::encoded_len(&msg);
            if room.take(Channel::Fast, len) {
                self.spend(budgeted, len);
                out.push(msg, len);
            }
        }
        players_went
    }

    fn spend(&mut self, budgeted: bool, bytes: usize) {
        if budgeted {
            self.tokens.spend(bytes);
        }
    }

    /// Numbers about this outbox now (`tick` = the server's tick, for the oldest wait).
    pub fn stats(&self, tick: u64) -> ClientNetStats {
        ClientNetStats {
            bytes_per_s: self.meter.per_second(),
            peak_per_s: self.meter.peak(),
            last_tick_bytes: self.meter.last_tick(),
            total_bytes: self.meter.total(),
            waiting_chunks: self.chunk_since.len(),
            oldest_wait: self
                .chunk_since
                .values()
                .map(|&s| tick.saturating_sub(s))
                .max()
                .unwrap_or(0),
            waiting_pieces: self.new_pieces.len(),
            waiting_poses: self.poses.len(),
            ..self.stats
        }
    }

    /// Every waiting chunk and how many ticks it has waited (for the harness's `NearChunksFresh`).
    pub fn chunk_waits(&self, tick: u64) -> Vec<((i64, i64), u64)> {
        (self.chunk_since.iter())
            .map(|(&c, &s)| (c, tick.saturating_sub(s)))
            .collect()
    }

    /// Every piece waiting for its first message or a pose, the chunk it's in, and how many ticks it has waited (for
    /// the harness's `NearPiecesFresh`).
    pub fn piece_waits(&self, tick: u64) -> Vec<((i64, i64), u64)> {
        let at = |id: &u32| self.piece_chunk.get(id).copied().unwrap_or((0, 0));
        (self.pose_since.iter())
            .map(|(id, &s)| (at(id), tick.saturating_sub(s)))
            .collect()
    }

    /// Nothing waiting at all (the client is up to date).
    pub fn is_caught_up(&self) -> bool {
        self.waiting.is_empty() && self.must.is_empty() && self.gone.is_empty()
    }
}

/// Messages chosen this tick, and their bytes.
#[derive(Default)]
struct Outgoing {
    msgs: Vec<ServerMsg>,
    bytes: usize,
}

impl Outgoing {
    fn push(&mut self, m: ServerMsg, len: usize) {
        self.bytes += len;
        self.msgs.push(m);
    }
}

/// Split poses into groups whose `PiecePoses` message stays under [`POSES_MSG_BYTES`].
fn split_poses(poses: Vec<PiecePose>) -> Vec<Vec<PiecePose>> {
    let mut out: Vec<Vec<PiecePose>> = Vec::new();
    let mut size = 0;
    for p in poses {
        let len = codec::encoded_len(&p);
        if out.is_empty() || size + len > POSES_MSG_BYTES - 16 {
            out.push(Vec::new());
            size = 0;
        }
        size += len;
        if let Some(last) = out.last_mut() {
            last.push(p);
        }
    }
    out
}

/// The particles of a frame that fit in `max_bytes`, nearest to `me` first (the short way round the planet; ties
/// keep the frame's order, so runs repeat exactly). Adds how many were left out to `cut`. With no player, the
/// frame's first ones.
fn nearest_dots(
    mut dots: Vec<ParticleDot>,
    me: Option<&PlayerState>,
    width: i64,
    max_bytes: usize,
    cut: &mut u64,
) -> Vec<ParticleDot> {
    let all: usize = dots.iter().map(codec::encoded_len).sum();
    if all + 16 <= max_bytes {
        return dots;
    }
    if let Some(p) = me {
        let (px, py) = (
            (p.x + crate::PLAYER_W as f64 / 2.0) as i64,
            (p.y + crate::PLAYER_H as f64 / 2.0) as i64,
        );
        dots.sort_by_key(|d| {
            let dx = (d.x as i64 - px).rem_euclid(width.max(1));
            let dx = dx.min(width - dx);
            let dy = d.y as i64 - py;
            dx * dx + dy * dy
        });
    }
    let mut size = 16; // the message, the tick and the count (at most)
    let mut keep = Vec::new();
    for d in &dots {
        size += codec::encoded_len(d);
        if size > max_bytes {
            break;
        }
        keep.push(*d);
    }
    *cut += (dots.len() - keep.len()) as u64;
    keep
}

/// The chunk holding world pixel (x, y), x wrapped.
fn chunk_at(x: f64, y: f64, size: WorldSize) -> (i64, i64) {
    let cx = (x.floor() as i64).div_euclid(CHUNK_PX);
    (
        cx.rem_euclid(size.chunks_x as i64),
        (y.floor() as i64).div_euclid(CHUNK_PX),
    )
}

/// Chunks between a player's chunk and `at`: the larger of across (the short way round) and up/down. 0 if either
/// is unknown.
fn chunk_distance(me: Option<(i64, i64)>, at: Option<(i64, i64)>, size: WorldSize) -> i64 {
    let (Some(a), Some(b)) = (me, at) else {
        return 0;
    };
    let w = size.chunks_x as i64;
    let dx = (b.0 - a.0).rem_euclid(w);
    dx.min(w - dx).max((b.1 - a.1).abs())
}

/// The chunk a player stands in (the middle of its box).
pub fn player_chunk(p: &PlayerState, size: WorldSize) -> (i64, i64) {
    chunk_at(
        p.x + crate::PLAYER_W as f64 / 2.0,
        p.y + crate::PLAYER_H as f64 / 2.0,
        size,
    )
}

/// Every player's outbox.
#[derive(Clone, Debug, Default)]
pub struct Clients {
    views: BTreeMap<PlayerId, ClientView>,
}

impl Clients {
    /// A new outbox for `player` (replacing any old one).
    pub fn add(&mut self, player: PlayerId, local: bool) {
        self.views.insert(player, ClientView::new(player, local));
    }

    /// Drop `player`'s outbox. True if there was one.
    pub fn remove(&mut self, player: PlayerId) -> bool {
        self.views.remove(&player).is_some()
    }

    pub fn get(&self, player: PlayerId) -> Option<&ClientView> {
        self.views.get(&player)
    }

    pub fn get_mut(&mut self, player: PlayerId) -> Option<&mut ClientView> {
        self.views.get_mut(&player)
    }

    /// Every player with an outbox.
    pub fn ids(&self) -> Vec<PlayerId> {
        self.views.keys().copied().collect()
    }

    /// One tick: every outbox takes in the news, and its waiting items gain priority (distance from its player).
    pub fn note_and_grow(
        &mut self,
        news: &News,
        players: &[PlayerState],
        tick: u64,
        t: &NetTuning,
        size: WorldSize,
    ) {
        for v in self.views.values_mut() {
            v.note(news, tick, size);
            let me = (players.iter())
                .find(|p| p.id == v.player)
                .map(|p| player_chunk(p, size));
            v.grow(me, t, size);
        }
    }

    /// A message to every outbox except `but`'s (a join or a leave).
    pub fn tell_others(&mut self, but: PlayerId, m: &ServerMsg) {
        for v in self.views.values_mut().filter(|v| v.player != but) {
            v.push_must(m.clone());
        }
    }
}

/// Apply a chunk message to a client's copy of the world (the receiving end of [`ClientView`]). Returns the chunk it
/// changed, or None for any other message, or a broken one (which changes nothing).
pub fn apply_chunk(world: &mut World, m: &ServerMsg) -> Option<(i64, i64)> {
    // Background walls (G-0039): a chunk's back wall, whole.
    if let ServerMsg::ChunkBack { cx, cy, data } = m {
        let cells = rle::decode(data).ok()?;
        return world
            .set_back_chunk_cells(*cx, *cy, &cells)
            .then_some((*cx, *cy));
    }
    let (cx, cy, cells) = match m {
        ServerMsg::ChunkRle { cx, cy, data } => (*cx, *cy, rle::decode(data).ok()?),
        ServerMsg::ChunkDelta { cx, cy, data } => {
            let mut cells = world.chunk_cells(*cx, *cy).to_vec();
            rle::apply_xor(data, &mut cells).ok()?;
            (*cx, *cy, cells)
        }
        ServerMsg::Chunk { cx, cy, cells } => (*cx, *cy, cells.clone()),
        _ => return None,
    };
    world.set_chunk_cells(cx, cy, &cells).then_some((cx, cy))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use sa_world::Material;

    const SIZE: WorldSize = WorldSize {
        chunks_x: 4,
        chunks_y: 2,
    };

    /// A tiny random number generator, so a seed always gives the same run.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.0 >> 33
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n.max(1)
        }
    }

    /// The client's side: its copy of the world and its pieces, built only from messages.
    struct Copy {
        world: World,
        pieces: BTreeMap<u32, (Vec<u8>, PiecePose)>,
        problems: Vec<String>,
    }

    impl Copy {
        fn apply(&mut self, m: &ServerMsg) {
            if apply_chunk(&mut self.world, m).is_some() {
                return;
            }
            match m {
                ServerMsg::PieceAdded {
                    id, cells, pose, ..
                } => {
                    self.pieces.insert(*id, (cells.clone(), *pose));
                }
                ServerMsg::PiecePoses { poses, .. } => {
                    for p in poses {
                        match self.pieces.get_mut(&p.id) {
                            Some(piece) => piece.1 = *p,
                            None => self
                                .problems
                                .push(format!("pose before PieceAdded: {}", p.id)),
                        }
                    }
                }
                ServerMsg::PieceRemoved { id } => {
                    self.pieces.remove(id);
                }
                _ => {}
            }
        }
    }

    /// One random run: `steps` ticks of random edits, piece events and setting changes, then quiet ticks until the
    /// budgeted outbox has caught up. Checks every rule; `Err` says which broke.
    fn run_case(seed: u64, steps: u32, brk: Break) -> Result<(), String> {
        let mut rng = Rng(seed);
        // A noisy start, so whole chunks are big and deltas pay (that's what the XOR break needs to show).
        let mut world = World::new_filled(SIZE, 0, Material::Air);
        for y in 0..SIZE.height_px() {
            for x in 0..SIZE.width_px() {
                world.set_cell(x, y, (rng.below(3) * rng.below(2)) as u8);
            }
        }
        let mut local = Copy {
            world: world.clone(),
            pieces: BTreeMap::new(),
            problems: vec![],
        };
        let mut guest = Copy {
            world: world.clone(),
            pieces: BTreeMap::new(),
            problems: vec![],
        };
        let mut clients = Clients::default();
        clients.add(0, true);
        clients.add(1, false);
        if let Some(v) = clients.get_mut(1) {
            v.breaks = brk;
        }
        let mut t = NetTuning::default();
        let mut pieces: BTreeMap<u32, NewPiece> = BTreeMap::new();
        let mut next_id = 1;
        let mut players = vec![
            PlayerState::default(),
            PlayerState {
                id: 1,
                ..PlayerState::default()
            },
        ];
        let mut sent_at: HashMap<(i64, i64), u64> = HashMap::new();
        let mut per_tick: Vec<(u64, usize, usize)> = Vec::new(); // bytes, biggest message, budget
        let mut tick = 0;
        let quiet_after = steps as u64;
        loop {
            tick += 1;
            let mut news = News::default();
            if tick <= quiet_after {
                random_events(
                    &mut rng,
                    &mut world,
                    &mut news,
                    &mut pieces,
                    &mut next_id,
                    &mut t,
                );
                players[1].x = rng.below(SIZE.width_px() as u64) as f64;
            }
            clients.note_and_grow(&news, &players, tick, &t, SIZE);
            let msgs0 =
                clients
                    .get_mut(0)
                    .unwrap()
                    .build(&world, &players, tick, &t, Room::plenty());
            let msgs1 =
                clients
                    .get_mut(1)
                    .unwrap()
                    .build(&world, &players, tick, &t, Room::plenty());
            for m in &msgs0 {
                local.apply(m);
            }
            let (mut bytes, mut biggest) = (0, 0);
            for m in &msgs1 {
                let len = codec::encoded_len(m);
                bytes += len;
                biggest = biggest.max(len);
                if let ServerMsg::ChunkRle { cx, cy, .. } | ServerMsg::ChunkDelta { cx, cy, .. } = m
                {
                    if let Some(&last) = sent_at.get(&(*cx, *cy))
                        && tick < last + t.chunk_gap as u64
                    {
                        return Err(format!(
                            "chunk ({cx}, {cy}) sent {} ticks after the last (gap {})",
                            tick - last,
                            t.chunk_gap
                        ));
                    }
                    sent_at.insert((*cx, *cy), tick);
                }
                guest.apply(m);
            }
            per_tick.push((bytes as u64, biggest, t.budget_bytes_per_s as usize));
            // The reference: the local outbox sends everything every tick, so its copy equals the server ALWAYS.
            if local.world.fingerprint() != world.fingerprint() {
                return Err(format!(
                    "tick {tick}: the local copy differs from the server"
                ));
            }
            if tick > quiet_after && clients.get(1).unwrap().is_caught_up() {
                break;
            }
            if tick > quiet_after + 20_000 {
                return Err("the guest never caught up".into());
            }
        }
        if let Some(p) = guest.problems.first().or(local.problems.first()) {
            return Err(p.clone());
        }
        if guest.world.fingerprint() != world.fingerprint() {
            return Err("after catching up, the guest's world differs from the server".into());
        }
        let want: BTreeMap<u32, (Vec<u8>, PiecePose)> = pieces
            .values()
            .map(|p| (p.id, (p.cells.clone(), p.pose)))
            .collect();
        if guest.pieces != want || local.pieces != want {
            return Err(format!(
                "pieces differ: server {:?}, guest {:?}",
                want.keys().collect::<Vec<_>>(),
                guest.pieces.keys().collect::<Vec<_>>()
            ));
        }
        // The window bound: any 60 ticks hold at most the budget + the biggest message + this tick's positions.
        for w in per_tick.windows(60) {
            let sum: u64 = w.iter().map(|x| x.0).sum();
            let budget = w.iter().map(|x| x.2).max().unwrap_or(0) as u64;
            let biggest = w.iter().map(|x| x.1).max().unwrap_or(0) as u64;
            if sum > budget + 2 * biggest + 200 {
                return Err(format!("a second held {sum} B with a {budget} B/s budget"));
            }
        }
        Ok(())
    }

    /// One tick's random world edits, piece events and setting changes, written into the server's world and `news`.
    fn random_events(
        rng: &mut Rng,
        world: &mut World,
        news: &mut News,
        pieces: &mut BTreeMap<u32, NewPiece>,
        next_id: &mut u32,
        t: &mut NetTuning,
    ) {
        for _ in 0..rng.below(4) {
            // A small rectangle of one value, often in the same few chunks (so deltas and gaps get exercised).
            let (x0, y0) = (
                rng.below(96) as i64 + 100,
                rng.below(SIZE.height_px() as u64) as i64,
            );
            let v = rng.below(5) as u8;
            for y in y0..y0 + rng.below(6) as i64 + 1 {
                for x in x0..x0 + rng.below(6) as i64 + 1 {
                    // Below the floor nothing is written (Spike 1 M0: writing a material outside the world now stops
                    // a debug build); the random numbers drawn stay the same, so every case is the one it was.
                    if y < SIZE.height_px() && world.set_cell(x, y, v) {
                        news.chunks.insert(world.chunk_of(x, y));
                    }
                }
            }
        }
        match rng.below(10) {
            0 => {
                let (w, h) = (rng.below(16) as i64 + 1, rng.below(16) as i64 + 1);
                let p = NewPiece {
                    id: *next_id,
                    w,
                    h,
                    cells: (0..w * h).map(|_| rng.below(3) as u8).collect(),
                    origin: (0, 0),
                    pose: random_pose(rng, *next_id),
                };
                *next_id += 1;
                news.added.push(p.clone());
                pieces.insert(p.id, p);
            }
            1..=4 if !pieces.is_empty() => {
                let k = *pieces
                    .keys()
                    .nth(rng.below(pieces.len() as u64) as usize)
                    .unwrap();
                let pose = random_pose(rng, k);
                pieces.get_mut(&k).unwrap().pose = pose;
                news.moved.push(pose);
            }
            5 if !pieces.is_empty() => {
                let k = *pieces
                    .keys()
                    .nth(rng.below(pieces.len() as u64) as usize)
                    .unwrap();
                pieces.remove(&k);
                news.removed.push(Gone {
                    id: k,
                    chunks: vec![],
                });
            }
            6 => t.budget_bytes_per_s = 10_000 + rng.below(50) as u32 * 2_000,
            7 => t.chunk_gap = rng.below(5) as u32 + 1,
            8 => t.pose_gap = rng.below(3) as u32 + 1,
            _ => {
                t.chunk_encoding = if rng.below(4) == 0 {
                    ChunkEncoding::WholeOnly
                } else {
                    ChunkEncoding::SmallerOf
                }
            }
        }
    }

    fn random_pose(rng: &mut Rng, id: u32) -> PiecePose {
        PiecePose {
            id,
            x: rng.below(SIZE.width_px() as u64) as f64 + 0.5,
            y: rng.below(SIZE.height_px() as u64) as f64,
            angle: rng.below(7) as f64 * 0.1,
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]
        /// The outbox exactness property (required by G-0017): whatever happens, once the budgeted outbox has caught
        /// up, the client copy built only from its messages equals the server, and so does the unbudgeted
        /// reference after every tick; gaps hold; no pose comes before its piece; any second stays in budget.
        #[test]
        fn the_outbox_is_exact(seed in any::<u64>(), steps in 20u32..160) {
            prop_assert_eq!(run_case(seed, steps, Break::None), Ok(()));
        }
    }

    /// The mutation check: each deliberate break must make the property fail for some seed (a property test that
    /// never fails proves nothing). Run with `--nocapture` to see what caught each one.
    #[test]
    fn each_deliberate_break_is_caught() {
        for brk in [Break::SkipXorBase, Break::NoGap, Break::ForgetPieceAdded] {
            let caught = (1..=40u64).find_map(|seed| run_case(seed * 7919, 120, brk).err());
            assert!(caught.is_some(), "{brk:?} was never caught");
            println!("{brk:?} caught: {}", caught.unwrap_or_default());
        }
        assert_eq!(
            run_case(7919, 120, Break::None),
            Ok(()),
            "and unbroken passes"
        );
    }

    #[test]
    fn the_local_outbox_sends_every_change_at_once_and_counts_its_bytes() {
        let mut world = World::new_filled(SIZE, 0, Material::Air);
        let mut copy = world.clone();
        let mut v = ClientView::new(0, true);
        let t = NetTuning::default();
        world.set(10, 10, Material::Stone);
        world.set(200, 70, Material::Sand);
        let news = News {
            chunks: [(0, 0), (3, 1)].into(),
            ..News::default()
        };
        v.note(&news, 1, SIZE);
        v.grow(Some((0, 0)), &t, SIZE);
        let msgs = v.build(&world, &[PlayerState::default()], 1, &t, Room::plenty());
        for m in &msgs {
            apply_chunk(&mut copy, m);
        }
        assert_eq!(copy.fingerprint(), world.fingerprint());
        let bytes: usize = msgs.iter().map(codec::encoded_len).sum();
        assert_eq!(v.stats(1).last_tick_bytes, bytes as u64);
        assert!(v.is_caught_up());
    }

    #[test]
    fn near_chunks_go_before_far_ones_under_a_tight_budget() {
        let size = WorldSize {
            chunks_x: 64,
            chunks_y: 2,
        };
        let mut world = World::new_filled(size, 0, Material::Air);
        // Noise in a near chunk (1, 0) and a far one (32, 0): raw-sized, so only one fits a tick.
        for (cx, seed) in [(1i64, 3u64), (32, 5)] {
            let mut rng = Rng(seed);
            for y in 0..64 {
                for x in 0..64 {
                    world.set_cell(cx * 64 + x, y, rng.below(200) as u8);
                }
            }
        }
        let mut v = ClientView::new(1, false);
        let t = NetTuning {
            budget_bytes_per_s: 60_000, // 1,000 B a tick
            ..NetTuning::default()
        };
        let news = News {
            chunks: [(32, 0), (1, 0)].into(),
            ..News::default()
        };
        v.note(&news, 1, size);
        v.grow(Some((0, 0)), &t, size);
        let me = [PlayerState {
            id: 1,
            ..PlayerState::default()
        }];
        let first = v.build(&world, &me, 1, &t, Room::plenty());
        assert!(
            matches!(first[0], ServerMsg::ChunkRle { cx: 1, .. }),
            "the near chunk first: {:?}",
            first.iter().map(std::mem::discriminant).collect::<Vec<_>>()
        );
        assert_eq!(
            v.stats(1).waiting_chunks,
            1,
            "the far one waits (tokens spent)"
        );
        let mut waited = 0;
        while !v.is_caught_up() {
            waited += 1;
            v.note(&News::default(), 1 + waited, size);
            v.grow(Some((0, 0)), &t, size);
            v.build(&world, &me, 1 + waited, &t, Room::plenty());
        }
        assert!(
            (2..=8).contains(&waited),
            "and goes a few ticks later: {waited}"
        );
    }

    #[test]
    fn a_chunk_changed_ten_times_while_waiting_goes_once() {
        let mut world = World::new_filled(SIZE, 0, Material::Air);
        let mut v = ClientView::new(1, false);
        let t = NetTuning::default(); // gap 3
        let me = [PlayerState::default()];
        let mut chunk_msgs = 0;
        for tick in 1..=10u64 {
            world.set_cell(5, 5, tick as u8 + 1); // a different byte every tick
            v.note(
                &News {
                    chunks: [(0, 0)].into(),
                    ..News::default()
                },
                tick,
                SIZE,
            );
            v.grow(Some((0, 0)), &t, SIZE);
            let msgs = v.build(&world, &me, tick, &t, Room::plenty());
            chunk_msgs += msgs
                .iter()
                .filter(|m| matches!(m, ServerMsg::ChunkRle { .. } | ServerMsg::ChunkDelta { .. }))
                .count();
        }
        assert_eq!(chunk_msgs, 4, "ticks 1, 4, 7 and 10: at most every 3 ticks");
    }

    #[test]
    fn the_link_saying_full_keeps_things_waiting() {
        let mut world = World::new_filled(SIZE, 0, Material::Air);
        world.set(1, 1, Material::Stone);
        let mut v = ClientView::new(1, false);
        let t = NetTuning::default();
        v.note(
            &News {
                chunks: [(0, 0)].into(),
                ..News::default()
            },
            1,
            SIZE,
        );
        v.grow(None, &t, SIZE);
        let full = Room {
            world: 0,
            ..Room::plenty()
        };
        let msgs = v.build(&world, &[], 1, &t, full);
        assert!(msgs.iter().all(|m| sa_net::channel_of(m) == Channel::Fast));
        assert_eq!(v.stats(1).waiting_chunks, 1);
    }

    /// HS-0: a tick's messages TOGETHER stay inside the room that was left when it began (each used to be asked about by
    /// itself, before any of them had reached the link), and whatever didn't fit goes later.
    #[test]
    fn one_ticks_messages_together_never_go_over_the_room_left() {
        let mut world = World::new_filled(SIZE, 0, Material::Air);
        for cx in 0..4 {
            world.set(cx * CHUNK_PX + 1, 1, Material::Stone);
        }
        let mut v = ClientView::new(1, false);
        let t = NetTuning::default();
        let news = News {
            chunks: (0..4).map(|cx| (cx, 0)).collect(),
            ..News::default()
        };
        v.note(&news, 1, SIZE);
        v.grow(None, &t, SIZE);
        let one = codec::encoded_len(&ServerMsg::ChunkRle {
            cx: 0,
            cy: 0,
            data: rle::encode(world.chunk_cells(0, 0)),
        });
        let two = Room {
            world: 2 * one + 1,
            ..Room::plenty()
        };
        v.build(&world, &[], 1, &t, two);
        assert_eq!(v.stats(1).waiting_chunks, 2, "two of the four went");
        v.note(&News::default(), 2, SIZE);
        v.grow(None, &t, SIZE);
        v.build(&world, &[], 2, &t, Room::plenty());
        assert_eq!(v.stats(2).waiting_chunks, 0);
    }

    #[test]
    fn crumble_messages_become_news_and_their_real_size() {
        let added = ServerMsg::PieceAdded {
            id: 4,
            w: 160,
            h: 160,
            cells: vec![4; 160 * 160],
            origin: (0, 0),
            pose: PiecePose::default(),
        };
        let news = News::from_piece_messages(
            BTreeSet::new(),
            vec![added.clone(), ServerMsg::PieceRemoved { id: 2 }],
        );
        assert_eq!(news.added.len(), 1);
        assert_eq!(
            news.removed,
            vec![Gone {
                id: 2,
                chunks: vec![]
            }]
        );
        // V-0010 M5: a 20 × 20 block slab was 25.6 KB raw; packed it's a few dozen bytes, and that's what's counted.
        let bytes = news.piece_bytes(1);
        assert_eq!(bytes, codec::encoded_len(&added) + 2);
        assert!(bytes < 60, "{bytes}");
    }

    /// A settled piece (M4 slice 3) is only removed once the chunks it settled into have gone.
    #[test]
    fn a_settled_piece_waits_for_its_chunks() {
        let mut news = News::from_piece_messages(
            [(0, 0)].into(),
            vec![
                ServerMsg::PieceRemoved { id: 2 },
                ServerMsg::PieceRemoved { id: 3 },
            ],
        );
        news.settled_into(vec![(2, vec![(0, 0), (1, 0)])]);
        assert_eq!(news.removed[0].chunks, vec![(0, 0), (1, 0)]);
        assert!(news.removed[1].chunks.is_empty(), "piece 3 didn't settle");
    }

    /// `n` particles in a row starting at (x, 10).
    fn dots(n: usize, x: i32) -> Vec<ParticleDot> {
        (0..n)
            .map(|i| ParticleDot {
                x: x + i as i32,
                y: 10,
                cell: 4,
            })
            .collect()
    }

    /// Particle frames through the outboxes (the slices 3–4 merge): the local player gets every frame whole, every
    /// tick; a guest gets frames of at most 1,200 B, the particles nearest it first, and over a second never more
    /// than `burst_share` of the budget (plus one frame's overdraft).
    #[test]
    fn the_local_player_gets_every_particle_and_a_guest_its_share() {
        let size = WorldSize {
            chunks_x: 32, // 2,048 px round, so "nearest" doesn't wrap
            chunks_y: 2,
        };
        let world = World::new_filled(size, 0, Material::Air);
        let t = NetTuning::default(); // 90,000 B/s, burst share 0.1: 9,000 B/s for particles
        let (mut local, mut guest) = (ClientView::new(0, true), ClientView::new(1, false));
        let me = [
            PlayerState::default(),
            PlayerState {
                id: 1,
                x: 560.0,
                ..PlayerState::default()
            },
        ];
        let (mut local_frames, mut guest_bytes, mut guest_frames) = (0, 0, 0);
        for tick in 1..=60u64 {
            let news = News {
                particles: Some((tick, dots(600, 0))),
                ..News::default()
            };
            for v in [&mut local, &mut guest] {
                v.note(&news, tick, size);
                v.grow(None, &t, size);
            }
            for m in local.build(&world, &me, tick, &t, Room::plenty()) {
                if let ServerMsg::ParticleFrame { dots, .. } = m {
                    assert_eq!(dots.len(), 600, "the local player: every particle");
                    local_frames += 1;
                }
            }
            for m in guest.build(&world, &me, tick, &t, Room::plenty()) {
                if let ServerMsg::ParticleFrame { ref dots, .. } = m {
                    let len = codec::encoded_len(&m);
                    assert!(len <= PARTICLE_MSG_BYTES, "{len} B");
                    assert!(dots.len() < 600, "a guest: part of them");
                    assert!(
                        dots.iter().all(|d| d.x >= 250),
                        "nearest the guest (x 560) first"
                    );
                    guest_bytes += len;
                    guest_frames += 1;
                }
            }
        }
        assert_eq!(local_frames, 60, "every tick");
        assert!(
            guest_frames >= 5,
            "a guest sees particles: {guest_frames} frames"
        );
        assert!(
            guest_bytes <= 9_000 + PARTICLE_MSG_BYTES,
            "inside the burst share: {guest_bytes} B in a second"
        );
        let s = guest.stats(60);
        assert_eq!(s.particle_frames, guest_frames as u64);
        assert_eq!(s.particle_bytes, guest_bytes as u64);
        assert!(s.particles_cut > 0);
    }

    /// A frame older than 6 ticks is dropped for a guest (cosmetic; where they land comes as chunk changes); the
    /// empty frame that clears them always goes to a guest that was shown some.
    #[test]
    fn an_old_particle_frame_is_dropped_and_the_empty_one_still_goes() {
        let world = World::new_filled(SIZE, 0, Material::Air);
        let t = NetTuning::default();
        let mut guest = ClientView::new(1, false);
        let me = [PlayerState {
            id: 1,
            ..PlayerState::default()
        }];
        let frames = |v: &mut ClientView, tick: u64, frame: Option<(u64, Vec<ParticleDot>)>| {
            let news = News {
                particles: frame,
                ..News::default()
            };
            v.note(&news, tick, SIZE);
            v.grow(None, &t, SIZE);
            (v.build(&world, &me, tick, &t, Room::plenty()).into_iter())
                .filter_map(|m| match m {
                    ServerMsg::ParticleFrame { tick, dots } => Some((tick, dots.len())),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(frames(&mut guest, 1, Some((1, dots(3, 0)))), vec![(1, 3)]);
        // A frame made at tick 2 that only gets to the outbox at tick 9 (7 ticks old): dropped.
        assert_eq!(frames(&mut guest, 9, Some((2, dots(3, 0)))), vec![]);
        assert_eq!(guest.stats(9).particle_frames_dropped, 1);
        // All landed: the empty frame goes, then nothing more.
        assert_eq!(frames(&mut guest, 10, Some((10, vec![]))), vec![(10, 0)]);
        assert_eq!(frames(&mut guest, 11, None), vec![]);
        // An empty frame to a guest that was never shown any: nothing to clear, not sent.
        let mut fresh = ClientView::new(2, false);
        assert_eq!(frames(&mut fresh, 12, Some((12, vec![]))), vec![]);
    }

    /// After the M7 C–D merge (`net-many-pieces` with settling on): a pose that only crept since the client's copy
    /// (no point of the piece moved a whole pixel) gains priority at [`WEIGHT_POSE_CREEP`], one that really moved at
    /// [`WEIGHT_POSE`]. Creeping adds up: once the client's copy is a pixel or more off, it's a real move again. And
    /// a creeping pose still goes in the end, so the client ends with the exact pose.
    #[test]
    fn a_pose_that_only_crept_gains_priority_slower_than_one_that_moved() {
        let world = World::new_filled(SIZE, 0, Material::Air);
        let t = NetTuning::default();
        let mut v = ClientView::new(1, false);
        let me = [PlayerState {
            id: 1,
            ..PlayerState::default()
        }];
        let pose = |id, x, y, angle| PiecePose { id, x, y, angle };
        let piece = |id, x| NewPiece {
            id,
            w: 16,
            h: 16,
            cells: vec![1; 256],
            origin: (0, 0),
            pose: pose(id, x, 20.0, 0.0),
        };
        // Both pieces in chunk (0, 0), like the player: the same distance, so only the weights differ.
        let news = News {
            added: vec![piece(1, 20.0), piece(2, 40.0)],
            ..News::default()
        };
        v.note(&news, 1, SIZE);
        v.grow(Some((0, 0)), &t, SIZE);
        v.build(&world, &me, 1, &t, Room::plenty());
        assert!(v.known.contains(&1) && v.known.contains(&2), "both told");
        // Piece 1 creeps (0.2 px across and a turn that moves its rim 0.2 px: 0.4 px); piece 2 falls 3 px.
        let news = News {
            moved: vec![pose(1, 20.2, 20.0, 0.018), pose(2, 40.0, 23.0, 0.0)],
            ..News::default()
        };
        v.note(&news, 2, SIZE);
        v.grow(Some((0, 0)), &t, SIZE);
        let creep = v.waiting.priority(&Item::Pose(1)).unwrap();
        let moved = v.waiting.priority(&Item::Pose(2)).unwrap();
        assert_eq!(
            (creep, moved),
            (WEIGHT_POSE_CREEP, WEIGHT_POSE),
            "a creep is less urgent"
        );
        // Five more creeps of 0.2 px without sending: the client's copy is now 1.2 px off, a real move.
        let mut last = pose(1, 20.2, 20.0, 0.018);
        for tick in 3..8u64 {
            last = pose(1, last.x + 0.2, 20.0, 0.018);
            let news = News {
                moved: vec![last],
                ..News::default()
            };
            v.note(&news, tick, SIZE);
        }
        let before = v.waiting.priority(&Item::Pose(1)).unwrap();
        v.grow(Some((0, 0)), &t, SIZE);
        let gained = v.waiting.priority(&Item::Pose(1)).unwrap() - before;
        assert!(
            (gained - WEIGHT_POSE).abs() < 1e-9,
            "added up to a pixel: {gained}"
        );
        // Everything goes (the link has room): the client now has piece 1 exactly where it is.
        v.build(&world, &me, 8, &t, Room::plenty());
        assert_eq!(v.client_pose[&1].0, last);
        assert!(!v.waiting.contains(&Item::Pose(1)));
    }

    #[test]
    fn pose_shift_counts_the_turn_at_the_rim() {
        let a = PiecePose {
            id: 1,
            x: 0.0,
            y: 0.0,
            angle: 0.0,
        };
        let b = PiecePose {
            x: 3.0,
            y: 4.0,
            angle: 0.1,
            ..a
        };
        assert!(
            (pose_shift(&a, &b, 20.0) - 7.0).abs() < 1e-9,
            "5 px + 0.1 rad × 20 px"
        );
        assert_eq!(pose_shift(&a, &a, 20.0), 0.0);
    }
}
