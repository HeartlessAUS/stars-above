//! # Mining crumbs: every mined pixel drops one; a block's worth near you is collected (plan G-0039 part B, I-0155)
//!
//! **What it's for.** Hearty: "foreground and background mining drops crumbs for every pixel ... if enough crumbs (the
//! full amount of pixels in a block) is in a tiny range around the player, they get pulled towards the player and (for
//! now) disappear, but ready and easily noted for expansion in spike 5". This file is the server's side of that:
//!
//! ```text
//!   mining a pixel (edit.rs, front)       ──► it stays where it was cut, as a LOOSE crumb of its material (marked
//!   mining a back wall (background.rs)    ──► a crumb of the back wall's material in front, where it was cut
//!        │                                     as a mining crumb, `sa_sim` fades set); falls like sand
//!        ▼
//!   crumbs land; a cell of them packs after `crumbs.pack_after_s` (sa_sim crumbs.rs); they never fade (A-bg2)
//!        ▼  every tick, per player, a local search round the player's box (only where the sim has crumbs)
//!   `crumbs.collect_px` (64) or more within `crumbs.collect_radius_px` (24; 48 before the crumbs rumble) of the box?
//!        ▼ yes: the nearest 64 leave the world as a HAUL
//!   pulled towards the player for `crumbs.collect_s` (drawn as dots in the particle frame, every window sees them)
//!        ▼
//!   bank_block(): + 1 block in the player's tally, named after the most common material; every pixel per material
//!   (the Spike 5 hook: there it becomes one weakly packed block in the inventory)
//! ```
//!
//! **Nothing made or lost.** A crumb in front is the same pixel as before (only its LOOSE flag is new), so front mining
//! writes nothing in the ledger; a back-wall crumb is a pixel that moved from the back-wall ledger (−1) to the world's
//! (+1, a tool made it). Hauled crumbs are counted in the world's totals while they fly ([`Server::haul_totals`]) and
//! go into the conservation check's own `collected` line when banked. Saves finish every haul first.
//!
//! **Speed.** No scan of every crumb: each player's search reads only the pixels round their box (about 1,600), and
//! only when a chunk there is on the crumb pass's list (`Sim::crumbs_near`). Its time and pixel count are in
//! [`CrumbStats`] (F3 and the flight log).

use crate::Server;
use crate::edit::Edits;
use sa_net::{ParticleDot, PlayerId, ServerMsg, Tally};
use sa_world::{ID_MASK, MATERIAL_IDS, is_loose};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

/// `Tuning.mining` (appended; a saved tuning from before mining crumbs loads with the defaults).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MiningTuning {
    /// Every mined pixel (front and back wall) drops a crumb of its material where it was cut (on, Hearty). Off = the
    /// old mining: a mined pixel is gone.
    pub drops_crumbs: bool,
}

impl Default for MiningTuning {
    fn default() -> Self {
        MiningTuning { drops_crumbs: true }
    }
}

/// `Tuning.crumbs` (appended): collecting mining crumbs and when they settle. Every number has a settings row (F5
/// Crumbs tab).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct CrumbsTuning {
    /// A block's worth: this many crumbs near a player are collected at once (64 = a block's pixels). 0 = never
    /// collect (then mining crumbs fade again, the M3 rule).
    pub collect_px: u32,
    /// How close (px) to a player's box a crumb must be to count (Hearty: "a tiny range around the player"). 24 since
    /// the crumbs rumble (I-0162; Hearty: the rumble "allows our pickup range to go back down"), measured on
    /// crumbs-cut: with the rumble on, 24 px keeps a 2-block tunnel 87% open and a 2-block pit beside you 89% open 3 s
    /// after mining; 12 leaves the pit full. It was 48 (about your mining reach, Hearty 22 Dec) before the rumble.
    pub collect_radius_px: f64,
    /// How long (s) the collected crumbs take to fly into the player (0 = at once).
    pub collect_s: f64,
    /// How long (s) a cell of landed mining crumbs stays loose before it packs (Hearty: "they settle after a
    /// while"). 0 = at once, the old rule (a block being mined would pack again under the cursor).
    pub pack_after_s: f64,
    /// Collect every loose crumb, not only those mining dropped (off). On also takes rubble from collapses and
    /// poured crumbs (a test bench's heap goes into your tally).
    pub collect_any: bool,
    // ---- Crumbs rumble (idea I-0162; `rumble.rs`). Appended. ----
    /// While someone mines, loose crumbs near the mining point shuffle sideways (on, Hearty: "crumbs are effected by
    /// mining, rumble randomly, move left and right a few pixels"), so a cut opens instead of staying full.
    pub rumble: bool,
    /// The furthest (px) one crumb moves sideways in one shake (2; 0 = none).
    pub rumble_px: u32,
    /// How far (px) from the mining point crumbs are shaken (16: two blocks round the point, the block being mined and
    /// the ones touching it). Fix run 15 (E-0082): 48 before (6 blocks), and Hearty saw crumbs on the grass 4 blocks
    /// away shuffle; measured, 16 opens a cut just as well (crumbs-rumble-opens-cut: 91 of 105 px open either way).
    pub rumble_radius_px: f64,
    /// Ticks between shakes (4: 15 a second).
    pub rumble_every_ticks: u32,
}

impl Default for CrumbsTuning {
    fn default() -> Self {
        CrumbsTuning {
            collect_px: 64,
            collect_radius_px: 24.0, // I-0162: measured with the rumble on; was 48 (Hearty, 22 Dec)
            collect_s: 0.3,
            pack_after_s: 10.0,
            collect_any: false,
            rumble: true,
            rumble_px: 2,
            rumble_radius_px: 16.0, // fix run 15 (E-0082): was 48
            rumble_every_ticks: 4,
        }
    }
}

impl CrumbsTuning {
    /// Is collecting on?
    pub fn collecting(&self) -> bool {
        self.collect_px > 0
    }
}

/// The mining crumbs' numbers since the start (F3, the flight log, F9 reports, the harness).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrumbStats {
    /// Crumbs mining dropped, per material id (front and back walls).
    pub dropped: [u64; MATERIAL_IDS],
    /// Of those, how many came from back walls.
    pub dropped_back: u64,
    /// Back-wall pixels mined behind water whose crumb found no free spot (the pixel is gone, as before part B).
    pub back_no_room: u64,
    /// Pixels collected, per material id, all players.
    pub collected_px: [u64; MATERIAL_IDS],
    /// Blocks' worth collected, all players.
    pub collected_blocks: u64,
    /// Crumbs flying into a player right now.
    pub pulling: u32,
    /// The last tick's collection search: pixels read and time taken (µs).
    pub searched_px: u32,
    pub search_us: u32,
    // ---- Crumbs rumble (idea I-0162, `rumble.rs`). Appended. ----
    /// Crumbs the rumble has moved since the start (one per crumb per shake), and the pixels they moved.
    pub rumbled: u64,
    pub rumbled_px: u64,
    /// Shakes since the start (ticks the rumble ran with someone mining).
    pub rumble_shakes: u64,
    /// The last shake: crumbs looked at and moved.
    pub rumble_looked: u32,
    pub rumble_moved: u32,
    /// Mining points the rumble was handed for a player who wasn't mining on that tick (always 0; anything else is a
    /// bug that would keep crumbs jittering and chunks awake: detector #14 watches it). They are never shaken.
    pub rumble_strays: u64,
    /// Fix run 15 (E-0082): the furthest (px, rounded up) a crumb the rumble moved was from the mining point, since
    /// the start (F3, F9, the harness's `CrumbsRumbled(far: true)`): Hearty saw crumbs move 4 blocks away.
    pub rumble_far_px: u64,
}

impl Default for CrumbStats {
    fn default() -> Self {
        CrumbStats {
            dropped: [0; MATERIAL_IDS],
            dropped_back: 0,
            back_no_room: 0,
            collected_px: [0; MATERIAL_IDS],
            collected_blocks: 0,
            pulling: 0,
            searched_px: 0,
            search_us: 0,
            rumbled: 0,
            rumbled_px: 0,
            rumble_shakes: 0,
            rumble_looked: 0,
            rumble_moved: 0,
            rumble_strays: 0,
            rumble_far_px: 0,
        }
    }
}

impl CrumbStats {
    /// Every crumb dropped, all materials.
    pub fn dropped_total(&self) -> u64 {
        self.dropped.iter().sum()
    }

    /// Every pixel collected, all materials.
    pub fn collected_total(&self) -> u64 {
        self.collected_px.iter().sum()
    }
}

/// One block's worth of crumbs on its way into a player: whose, when it left the ground, and each crumb (its byte and
/// where it started).
#[derive(Clone, Debug, PartialEq)]
struct Haul {
    player: PlayerId,
    start: u64,
    crumbs: Vec<(u8, f64, f64)>,
}

/// The server's mining-crumb memory between ticks (see the file header).
#[derive(Clone, Debug, Default)]
pub(crate) struct CrumbState {
    /// Every player's collected tally (kept when they leave, saved with the world).
    pub(crate) tallies: BTreeMap<PlayerId, Tally>,
    hauls: Vec<Haul>,
    pub(crate) stats: CrumbStats,
    /// Guests whose tally changed this tick (they are sent it at the end of the tick).
    due: BTreeSet<PlayerId>,
    /// The last particle frame carried haul dots (so one more frame clears them when the hauls end).
    dots_sent: bool,
    /// Crumbs rumble (I-0162, `rumble.rs`): this tick's mining points, (player, x, y), noted while the players' tools
    /// run and used up by the shake in the same tick (so the rumble stops the tick mining stops).
    pub(crate) rumble_spots: Vec<(PlayerId, f64, f64)>,
}

/// One block's worth of collected crumbs: how many pixels of each material (index = material id).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockWorth {
    pub px: [u32; MATERIAL_IDS],
}

impl BlockWorth {
    /// The material the block is named after: the most common one (ties: the lower id). Idea I-0155's default for
    /// mixed crumbs ("collected as the most common material, tally keeps each").
    pub fn named(&self) -> u8 {
        let mut best = 0;
        for (m, &n) in self.px.iter().enumerate() {
            if n > self.px[best] {
                best = m;
            }
        }
        best as u8
    }
}

/// **The Spike 5 hook** (idea I-0155; Hearty: "a full block amount of crumbs in the area get vacuumed into one
/// (weakly packed, replaced will fall apart) block in the inventory, named the block or variant").
///
/// Today a block's worth of crumbs only adds to the player's tally: one block under [`BlockWorth::named`], and every
/// pixel under its own material. **In Spike 5, this function is where the block's worth becomes ONE weakly packed
/// block in the player's inventory**, named after `worth.named()` (or its variant); placing it again should make it
/// fall apart into crumbs. Finding, pulling and counting the crumbs (the rest of this file) stay as they are.
pub fn bank_block(tally: &mut Tally, worth: &BlockWorth) {
    tally.row_mut(worth.named()).blocks += 1;
    for (m, &n) in worth.px.iter().enumerate() {
        if n > 0 {
            tally.row_mut(m as u8).px += n as u64;
        }
    }
}

/// How far (px) the middle of pixel (x, y) is from the box x0..x1 × y0..y1, squared (0 inside it).
fn dist2_to_box(x: i64, y: i64, (x0, y0, x1, y1): (f64, f64, f64, f64)) -> f64 {
    let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
    let dx = (x0 - px).max(px - x1).max(0.0);
    let dy = (y0 - py).max(py - y1).max(0.0);
    dx * dx + dy * dy
}

impl Server {
    /// Hand the simulation the crumb settings it needs (every tick): how long mining crumbs wait to pack, and whether
    /// they are kept from fading (A-bg2: while collecting is on). WHY not in the saved `sim` tuning: these are the
    /// `crumbs.*` settings, and the sim's own numbers go out to guests and into saves byte for byte.
    pub(crate) fn copy_crumb_settings(&mut self) {
        let c = self.tuning.crumbs;
        let wait = (c.pack_after_s.max(0.0) * 60.0).round() as u64;
        self.sim.set_mining_crumb_rules(wait, c.collecting());
    }

    /// After a player's tools ran: every crumb they dropped is a MINING crumb (it may be collected, it waits to pack),
    /// and the simulation is told about it (`Edits::dropped`; front crumbs were already told as written pixels).
    pub(crate) fn note_dropped_crumbs(&mut self, e: &Edits) {
        for &(x, y) in &e.dropped {
            let cell = self.world.get_cell(x, y);
            self.sim.pixel_written(x, y, cell);
            self.sim.set_may_fade(x, y, true);
            self.sim.wake_around(x, y);
            self.held_changes.push((x, y));
            self.crumbs.stats.dropped[(cell & ID_MASK) as usize] += 1;
        }
        self.crumbs.stats.dropped_back += e.back_dropped as u64;
        self.crumbs.stats.back_no_room += e.back_no_room as u64;
    }

    /// Once a tick, after the simulation: finish the hauls that have arrived, then look round every player for a
    /// block's worth of crumbs to haul in (see the file header).
    pub(crate) fn collect_crumbs(&mut self) {
        let started = Instant::now();
        self.finish_hauls(false);
        let c = self.tuning.crumbs;
        self.crumbs.stats.searched_px = 0;
        if c.collecting() {
            let places = self.crumble.places();
            let boxes: Vec<(PlayerId, sa_sim::Obstacle)> = (self.players.iter())
                .map(|p| (p.id, crate::obstacle_of(p, places)))
                .collect();
            for (id, b) in boxes {
                self.collect_round(id, b, &c);
            }
            self.collect_cargo(); // room cargo slice 2: players aboard collect cargo crumbs too
        }
        self.crumbs.stats.pulling = self
            .crumbs
            .hauls
            .iter()
            .map(|h| h.crumbs.len() as u32)
            .sum();
        self.crumbs.stats.search_us = started.elapsed().as_micros() as u32;
        if c.collect_s <= 0.0 {
            self.finish_hauls(false); // collect_s 0: banked in the same tick
        }
    }

    /// One player's search: the collectable crumbs within the radius of their box, nearest first; whole blocks' worth
    /// of them leave the world as hauls.
    fn collect_round(&mut self, id: PlayerId, b: sa_sim::Obstacle, c: &CrumbsTuning) {
        let r = c.collect_radius_px.max(0.0);
        let ri = r.ceil() as i64;
        let (x0, y0, x1, y1) = (b.x - ri, b.y - ri, b.x + b.w + ri, b.y + b.h + ri);
        if !self.sim.crumbs_near(x0, y0, x1, y1) {
            return;
        }
        let edges = (
            b.x as f64,
            b.y as f64,
            (b.x + b.w) as f64,
            (b.y + b.h) as f64,
        );
        let mut near: Vec<(f64, i64, i64, u8)> = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                let cell = self.world.get_cell(x, y);
                if !is_loose(cell) || !(c.collect_any || self.sim.is_mining_crumb(x, y)) {
                    continue;
                }
                let d2 = dist2_to_box(x, y, edges);
                if d2 <= r * r {
                    near.push((d2, x, y, cell));
                }
            }
        }
        self.crumbs.stats.searched_px += ((x1 - x0) * (y1 - y0)) as u32;
        let per = c.collect_px.max(1) as usize;
        let blocks = near.len() / per;
        if blocks == 0 {
            return;
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.2, a.1).cmp(&(b.2, b.1))));
        for block in near[..blocks * per].chunks(per) {
            self.start_haul(id, block);
        }
    }

    /// Take one block's worth of crumbs out of the world and start pulling them into player `id`.
    fn start_haul(&mut self, id: PlayerId, block: &[(f64, i64, i64, u8)]) {
        let mut crumbs = Vec::with_capacity(block.len());
        for &(_, x, y, cell) in block {
            self.world.set_cell(x, y, 0);
            self.sim.pixel_written(x, y, 0); // its mining mark goes with it
            self.sim.wake_around(x, y); // what rested on it may fall now
            self.dirty.insert(self.world.chunk_of(x, y));
            self.held_changes.push((x, y));
            crumbs.push((cell, x as f64 + 0.5, y as f64 + 0.5));
        }
        self.crumbs.hauls.push(Haul {
            player: id,
            start: self.tick,
            crumbs,
        });
    }

    /// Room cargo slice 2 (plan G-0056, `floating/room_cargo/take.rs`): start pulling `crumbs` (each its byte and
    /// where it starts in the world), already taken out of a body's cargo, into player `id`, as one haul: from here
    /// on they are exactly a ground haul (counted while they fly, banked in the tally and the `collected` line).
    pub(crate) fn haul_into(&mut self, id: PlayerId, crumbs: Vec<(u8, f64, f64)>) {
        if crumbs.is_empty() {
            return;
        }
        self.crumbs.hauls.push(Haul {
            player: id,
            start: self.tick,
            crumbs,
        });
    }

    /// Bank every haul that has arrived (`all`: every haul now, as a save does): its block goes into the player's
    /// tally ([`bank_block`]) and its pixels into the conservation check's `collected` line.
    pub(crate) fn finish_hauls(&mut self, all: bool) {
        let ticks = (self.tuning.crumbs.collect_s.max(0.0) * 60.0).round() as u64;
        let now = self.tick;
        let (done, flying): (Vec<Haul>, Vec<Haul>) = std::mem::take(&mut self.crumbs.hauls)
            .into_iter()
            .partition(|h| all || now.saturating_sub(h.start) >= ticks);
        self.crumbs.hauls = flying;
        for h in done {
            let mut worth = BlockWorth {
                px: [0; MATERIAL_IDS],
            };
            for &(cell, _, _) in &h.crumbs {
                worth.px[(cell & ID_MASK) as usize] += 1;
                self.conservation.collected.add(cell, -1);
                self.crumbs.stats.collected_px[(cell & ID_MASK) as usize] += 1;
            }
            bank_block(self.crumbs.tallies.entry(h.player).or_default(), &worth);
            self.crumbs.stats.collected_blocks += 1;
            self.crumbs.due.insert(h.player);
        }
    }

    /// Pixels on their way into a player, per material (index = material id): part of the world's totals while they
    /// fly, so "nothing made or lost" holds.
    pub(crate) fn haul_totals(&self, out: &mut [u64; 64]) {
        for h in &self.crumbs.hauls {
            for &(cell, _, _) in &h.crumbs {
                out[(cell & ID_MASK) as usize] += 1;
            }
        }
    }

    /// The hauls in the fingerprint (who, when, each crumb's byte): two runs with the same fingerprint pulled the same.
    pub(crate) fn haul_hash(&self) -> u64 {
        let mut h: u64 = 0;
        for haul in &self.crumbs.hauls {
            for v in [haul.player as u64, haul.start]
                .into_iter()
                .chain(haul.crumbs.iter().map(|c| c.0 as u64))
            {
                h = (h ^ v).wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        h
    }

    /// Where each hauled crumb is drawn now: from where it was cut towards the player's middle, speeding up (eased in),
    /// as particle dots.
    fn haul_dots(&self) -> Vec<ParticleDot> {
        let ticks = (self.tuning.crumbs.collect_s.max(0.0) * 60.0).max(1.0);
        let places = self.crumble.places();
        let mut out = Vec::new();
        for h in &self.crumbs.hauls {
            let t = ((self.tick.saturating_sub(h.start)) as f64 / ticks).clamp(0.0, 1.0);
            let ease = t * t;
            let target =
                (self.players.iter().find(|p| p.id == h.player)).map(|p| p.world_centre(places));
            for &(cell, x, y) in &h.crumbs {
                let (tx, ty) = target.unwrap_or((x, y));
                let dx = sa_world::shortest_dx(x, tx, self.world.size().width_px() as f64);
                out.push(ParticleDot {
                    x: (x + dx * ease).floor() as i32,
                    y: (y + (ty - y) * ease).floor() as i32,
                    cell,
                });
            }
        }
        out
    }

    /// The particle frame for the end of this tick, with the hauled crumbs' dots added (so every window, guests
    /// included, sees them fly in). When the last haul has landed, one frame without them clears them away.
    pub(crate) fn with_haul_dots(
        &mut self,
        frame: Option<(u64, Vec<ParticleDot>)>,
    ) -> Option<(u64, Vec<ParticleDot>)> {
        let dots = self.haul_dots();
        if dots.is_empty() {
            if std::mem::take(&mut self.crumbs.dots_sent) {
                return Some(frame.unwrap_or((self.tick, Vec::new())));
            }
            return frame;
        }
        self.crumbs.dots_sent = true;
        let (tick, mut all) = frame.unwrap_or((self.tick, Vec::new()));
        all.extend(dots);
        Some((tick, all))
    }

    /// End of a tick: every guest whose tally changed is sent it (`ServerMsg::Collected`). The local window reads the
    /// server.
    pub(crate) fn send_collected_news(&mut self) {
        for id in std::mem::take(&mut self.crumbs.due) {
            self.send_tally_to(id);
        }
    }

    /// A guest has just joined: its tally, if it has one (it may have collected before, and left).
    pub(crate) fn welcome_collected(&mut self, id: PlayerId) {
        if self.crumbs.tallies.contains_key(&id) {
            self.send_tally_to(id);
        }
    }

    fn send_tally_to(&mut self, id: PlayerId) {
        let tally = self.crumbs.tallies.get(&id).cloned().unwrap_or_default();
        if let Some(v) = self.clients.get_mut(id).filter(|v| !v.is_local()) {
            v.push_must(ServerMsg::Collected(tally));
        }
    }

    /// Player `id`'s collected tally (empty if they have collected nothing).
    pub fn collected_of(&self, id: PlayerId) -> Tally {
        self.crumbs.tallies.get(&id).cloned().unwrap_or_default()
    }

    /// Every player's collected tally (the window's copy of the server, `ServerView`).
    pub fn collected_tallies(&self) -> BTreeMap<PlayerId, Tally> {
        self.crumbs.tallies.clone()
    }

    /// The mining crumbs' numbers since the start (F3, the flight log, reports, the harness).
    pub fn crumb_stats(&self) -> CrumbStats {
        self.crumbs.stats
    }

    /// The `crumbs` save section: every tally and the pack waits. Call after [`Server::finish_hauls`] (`snapshot`).
    pub(crate) fn crumbs_to_save(&self) -> sa_save::CrumbsSection {
        sa_save::CrumbsSection {
            players: (self.crumbs.tallies.iter())
                .filter(|(_, t)| !t.is_empty())
                .map(|(&id, t)| sa_save::CollectedSave {
                    id,
                    rows: t
                        .rows
                        .iter()
                        .map(|r| (r.material, r.blocks, r.px))
                        .collect(),
                })
                .collect(),
            pack_waits: self.sim.pack_waits(),
        }
    }

    /// After a load: the saved tallies and pack waits back.
    pub(crate) fn crumbs_from_save(&mut self, saved: &sa_save::CrumbsSection) {
        for p in &saved.players {
            let tally = self.crumbs.tallies.entry(p.id).or_default();
            for &(m, blocks, px) in &p.rows {
                let row = tally.row_mut(m & ID_MASK);
                row.blocks += blocks;
                row.px += px;
            }
        }
        self.sim.set_pack_waits(&saved.pack_waits);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_is_named_after_its_most_common_material_and_the_tally_keeps_each() {
        let mut worth = BlockWorth {
            px: [0; MATERIAL_IDS],
        };
        worth.px[2] = 60; // dirt
        worth.px[3] = 4; // stone
        assert_eq!(worth.named(), 2);
        let mut t = Tally::default();
        bank_block(&mut t, &worth);
        bank_block(&mut t, &worth);
        assert_eq!((t.blocks_of(2), t.px_of(2)), (2, 120));
        assert_eq!((t.blocks_of(3), t.px_of(3)), (0, 8));
    }

    #[test]
    fn distance_to_the_box_is_zero_inside_and_grows_outside() {
        let b = (10.0, 10.0, 20.0, 32.0);
        assert_eq!(dist2_to_box(12, 20, b), 0.0);
        assert_eq!(dist2_to_box(21, 20, b), 1.5 * 1.5);
        assert_eq!(dist2_to_box(20, 33, b), 0.5 * 0.5 + 1.5 * 1.5);
    }
}
