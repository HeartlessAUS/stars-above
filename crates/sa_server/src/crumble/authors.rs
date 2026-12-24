//! # Who made this body, and who touched it last (server groundwork HS-0, row 2)
//!
//! **What it's for.** On a server with many players two questions come up that nobody can answer afterwards: whose raft
//! is that, and who brought the cliff down? So every body carries two player numbers, and they travel with it:
//!
//! ```text
//!   a player places a block  ──► that block of the ground is THEIRS (remembered until it is mined away)
//!   a player digs            ──► that spot was TOUCHED by them (remembered for a minute)
//!          │
//!          ▼  blocks lose their hold and break off
//!   the new body:  made by   = whoever placed most of it, if players placed at least half of its blocks
//!                  touched by = the newest dig in it or right beside it
//!          │
//!          ▼  it lands and settles back into the ground
//!   its blocks are its maker's again, and the spot counts as touched by whoever touched the body
//! ```
//!
//! **What counts as made by a player:** a body at least half of whose blocks players placed (a raft, a wall, a tower).
//! **Natural ground broken loose is made by nobody,** however it came down; the player who dug it free has only touched
//! it. The same goes for ships and crates a scenario starts with. "Nobody" is also what a save from before this says.
//!
//! **A body that breaks in two** passes both numbers to both parts. Today that happens through the ground: a body
//! settles, someone digs through it, and each half breaks off as a body of its own. When bodies split in the air
//! ([`Authors`] is a plain copy), each part takes its parent's.
//!
//! **Touched** also means: dug into, steered as a ship, or knocked loose by a body someone had touched.
//!
//! **What isn't remembered:** single grains (chips, crumbs, poured sand) have no author: a grain is one byte. And the
//! minute of touched spots isn't saved: a cliff dug free in the last tick before a save falls as nobody's afterwards.
//!
//! **It changes nothing in the world.** No rule reads it yet. It costs a few list entries for a dig or a placed block,
//! and a look through them when something breaks off; a planet where nobody digs pays nothing.
//!
//! A child of `crumble.rs`; saved in the optional section `authors` (`sa_save/src/authors.rs`).

use super::Crumble;
use sa_net::PlayerId;
use sa_save::{AuthorsSection, BodyAuthorSave, PlacedRun, TouchSave};
use sa_world::{BLOCK_PX, World, is_loose};
use std::collections::{BTreeMap, BTreeSet};

/// How long (ticks) a dug spot counts as touched: a minute. WHY not for ever: it answers "who brought this down", and a
/// cliff that falls an hour after someone dug nearby wasn't them. It also keeps the list short.
const TOUCH_TICKS: u64 = 3_600;

/// A block of the ground takes a settling body's maker if at least this many of its 64 pixels came from it. Half, the
/// same line at which a block holds others up.
const MOST_OF_A_BLOCK: u32 = 32;

/// How a player touched a body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// Dug into it, or dug it free.
    Dug,
    /// Steered it, or got into its seat.
    Steered,
    /// A body they had touched knocked it loose.
    Knocked,
}

impl How {
    /// The word used in F3 and the log.
    pub fn word(self) -> &'static str {
        match self {
            How::Dug => "dug",
            How::Steered => "steered",
            How::Knocked => "knocked loose",
        }
    }

    fn to_save(self) -> u8 {
        match self {
            How::Dug => 0,
            How::Steered => 1,
            How::Knocked => 2,
        }
    }

    /// A number a newer game wrote counts as the plainest touch: who and when still hold.
    fn from_save(n: u8) -> How {
        match n {
            1 => How::Steered,
            2 => How::Knocked,
            _ => How::Dug,
        }
    }
}

/// Who touched something, when (the planet's tick) and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Touch {
    pub who: PlayerId,
    pub tick: u64,
    pub how: How,
}

/// Who made a body and who touched it last. None = nobody (natural ground, a scenario's ship, an old save).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Authors {
    pub made_by: Option<PlayerId>,
    pub touched: Option<Touch>,
}

impl Authors {
    /// Nobody made it and nobody touched it.
    pub fn is_nobody(&self) -> bool {
        *self == Authors::default()
    }

    /// In words, for F3 and the log: "made by player 2, dug by player 0 3 s ago" or "nobody's". `now` = the tick.
    pub fn text(&self, now: u64) -> String {
        let made = self.made_by.map(|p| format!("made by player {p}"));
        let touched = self.touched.map(|t| {
            let ago = now.saturating_sub(t.tick) / 60;
            format!("{} by player {} {ago} s ago", t.how.word(), t.who)
        });
        match (made, touched) {
            (Some(m), Some(t)) => format!("{m}, {t}"),
            (Some(one), None) | (None, Some(one)) => one,
            (None, None) => "nobody's".into(),
        }
    }
}

/// A place in the ground someone touched: its blocks (sorted, x not wrapped) and the box round them (ends included).
#[derive(Clone, Debug)]
struct Spot {
    blocks: Vec<(i64, i64)>,
    bounds: (i64, i64, i64, i64),
    touch: Touch,
}

impl Spot {
    fn new(mut blocks: Vec<(i64, i64)>, touch: Touch) -> Option<Spot> {
        blocks.sort_unstable();
        blocks.dedup();
        let bounds = box_of(&blocks)?;
        Some(Spot {
            blocks,
            bounds,
            touch,
        })
    }

    /// Is any of this spot's blocks one of `island`'s (sorted), or right beside one (corners count)? `shift` = how many
    /// blocks to move the spot sideways first (a whole number of times round the planet).
    fn meets(&self, island: &[(i64, i64)], shift: i64) -> bool {
        // Look the shorter list's blocks up in the longer one.
        let (few, many, dx) = if self.blocks.len() <= island.len() {
            (self.blocks.as_slice(), island, shift)
        } else {
            (island, self.blocks.as_slice(), -shift)
        };
        few.iter().any(|&(x, y)| {
            (-1..=1).any(|ox| (-1..=1).any(|oy| many.binary_search(&(x + dx + ox, y + oy)).is_ok()))
        })
    }
}

/// The box round `blocks`, ends included. None for an empty list.
fn box_of(blocks: &[(i64, i64)]) -> Option<(i64, i64, i64, i64)> {
    let &(x, y) = blocks.first()?;
    Some(blocks.iter().fold((x, y, x, y), |b, &(x, y)| {
        (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y))
    }))
}

/// What the ground remembers, and the last tick's news for the log.
#[derive(Debug, Default)]
pub(super) struct AuthorMemory {
    /// Every block of the ground a player placed, as (row, column) so that runs lie side by side in a save.
    placed: BTreeMap<(i64, i64), PlayerId>,
    /// Spots touched in the last minute, oldest first.
    spots: Vec<Spot>,
}

impl AuthorMemory {
    /// The authors of a body made from `island` (sorted, x not wrapped) on a planet `width` blocks round.
    fn of_island(&self, island: &[(i64, i64)], width: i64, now: u64) -> Authors {
        Authors {
            made_by: self.maker_of(island, width),
            touched: self.last_touch(island, width, now),
        }
    }

    /// Whoever placed most of `island`, if players placed at least half of it (a tie goes to the lower number).
    fn maker_of(&self, island: &[(i64, i64)], width: i64) -> Option<PlayerId> {
        if self.placed.is_empty() {
            return None;
        }
        let mut by: BTreeMap<PlayerId, usize> = BTreeMap::new();
        for &(bx, by_row) in island {
            if let Some(&who) = self.placed.get(&(by_row, bx.rem_euclid(width))) {
                *by.entry(who).or_default() += 1;
            }
        }
        if by.values().sum::<usize>() * 2 < island.len() {
            return None;
        }
        // Walked from the highest number down, `max_by_key` keeps the last of equals: the lowest number.
        by.into_iter()
            .rev()
            .max_by_key(|&(_, n)| n)
            .map(|(who, _)| who)
    }

    /// The newest touch in `island` or right beside it.
    fn last_touch(&self, island: &[(i64, i64)], width: i64, now: u64) -> Option<Touch> {
        let (x0, y0, x1, y1) = box_of(island)?;
        let near = |s: &Spot| {
            let (sx0, sy0, sx1, sy1) = s.bounds;
            // The spot the short way round the planet from the island.
            let shift = width * ((x0 + x1 - sx0 - sx1) as f64 / (2 * width) as f64).round() as i64;
            let apart =
                sx1 + shift < x0 - 1 || sx0 + shift > x1 + 1 || sy1 < y0 - 1 || sy0 > y1 + 1;
            !apart && s.meets(island, shift)
        };
        (self.spots.iter())
            .filter(|s| now.saturating_sub(s.touch.tick) < TOUCH_TICKS)
            .filter(|s| near(s))
            .map(|s| s.touch)
            .max_by_key(|t| t.tick)
    }

    /// Remember a touched spot. Digging on in the same blocks only moves the time on.
    fn touch_spot(&mut self, blocks: Vec<(i64, i64)>, touch: Touch) {
        let Some(new) = Spot::new(blocks, touch) else {
            return;
        };
        let same = |s: &&mut Spot| s.touch.who == touch.who && s.blocks == new.blocks;
        // WHY only the last few: with 20 players digging at once their spots take turns at the end of the list.
        match self.spots.iter_mut().rev().take(32).find(same) {
            Some(s) => s.touch = touch,
            None => self.spots.push(new),
        }
    }

    /// Forget spots older than a minute. Called every tick; looks through the list once a second.
    fn forget_old(&mut self, now: u64) {
        if now.is_multiple_of(60) {
            self.spots
                .retain(|s| now.saturating_sub(s.touch.tick) < TOUCH_TICKS);
        }
    }
}

/// The blocks pixels lie in, each once.
fn blocks_of(pixels: impl IntoIterator<Item = (i64, i64)>) -> Vec<(i64, i64)> {
    let blocks: BTreeSet<(i64, i64)> = (pixels.into_iter())
        .map(|(x, y)| (x.div_euclid(BLOCK_PX), y.div_euclid(BLOCK_PX)))
        .collect();
    blocks.into_iter().collect()
}

/// Is there still anything firm in block (bx, by)?
fn anything_firm(world: &World, (bx, by): (i64, i64)) -> bool {
    (0..BLOCK_PX).any(|dy| {
        (0..BLOCK_PX).any(|dx| {
            let cell = world.get_cell(bx * BLOCK_PX + dx, by * BLOCK_PX + dy);
            !is_loose(cell) && sa_world::Material::from_u8(cell).is_solid()
        })
    })
}

impl Crumble {
    /// Player `who` dug the pixels `removed` out of the ground this tick (or vacuumed sand from under something).
    pub(crate) fn note_dug(&mut self, world: &World, who: PlayerId, removed: &[(i64, i64)]) {
        if removed.is_empty() {
            return;
        }
        let blocks = blocks_of(removed.iter().copied());
        if !self.authors.placed.is_empty() {
            for &(bx, by) in &blocks {
                let key = (by, bx.rem_euclid(self.size.width_blocks()));
                if self.authors.placed.contains_key(&key) && !anything_firm(world, (bx, by)) {
                    self.authors.placed.remove(&key);
                }
            }
        }
        let touch = self.touch_now(who, How::Dug);
        self.authors.touch_spot(blocks, touch);
    }

    /// Player `who` placed these blocks this tick.
    pub(crate) fn note_placed(&mut self, who: PlayerId, blocks: &[(i64, i64)]) {
        let width = self.size.width_blocks();
        let keys = blocks.iter().map(|&(bx, by)| (by, bx.rem_euclid(width)));
        self.authors.placed.extend(keys.map(|k| (k, who)));
    }

    /// Player `who` touched body `id` (dug into it, steered it).
    pub(crate) fn touch_body(&mut self, id: u32, who: PlayerId, how: How) {
        let touch = self.touch_now(who, how);
        if let Some(p) = self.pieces.get_mut(&id) {
            p.authors.touched = Some(touch);
        }
    }

    /// Body `hitter` knocked body `id` loose: whoever touched the hitter last has now touched `id` too.
    pub(super) fn pass_touch(&mut self, hitter: u32, id: u32) {
        let from = self.pieces.get(&hitter).and_then(|p| p.authors.touched);
        if let Some(t) = from {
            self.touch_body(id, t.who, How::Knocked);
        }
    }

    fn touch_now(&self, who: PlayerId, how: How) -> Touch {
        Touch {
            who,
            tick: self.ticks,
            how,
        }
    }

    /// `island` (unwrapped blocks, sorted) breaks off: the new body's authors. The blocks leave the ground, so they are
    /// nobody's there any more, and the hole they leave counts as touched too: what falls next because of it is the
    /// same player's doing.
    pub(super) fn authors_of_island(&mut self, island: &[(i64, i64)]) -> Authors {
        let width = self.size.width_blocks();
        let authors = self.authors.of_island(island, width, self.ticks);
        if !self.authors.placed.is_empty() {
            for &(bx, by) in island {
                self.authors.placed.remove(&(by, bx.rem_euclid(width)));
            }
        }
        if let Some(touch) = authors.touched {
            self.authors.touch_spot(island.to_vec(), touch);
        }
        authors
    }

    /// A body by `authors` settled into the pixels `written`: its blocks are its maker's, its spot was touched by
    /// whoever touched it (`crumble/settle.rs`).
    pub(super) fn authors_settled(&mut self, authors: Authors, written: &[(i64, i64, u8)]) {
        if authors.is_nobody() && self.authors.placed.is_empty() {
            return;
        }
        let width = self.size.width_blocks();
        let mut share: BTreeMap<(i64, i64), u32> = BTreeMap::new();
        for &(x, y, _) in written {
            *share
                .entry((x.div_euclid(BLOCK_PX), y.div_euclid(BLOCK_PX)))
                .or_default() += 1;
        }
        for (&(bx, by), _) in share.iter().filter(|&(_, &n)| n >= MOST_OF_A_BLOCK) {
            let key = (by, bx.rem_euclid(width));
            match authors.made_by {
                Some(who) => self.authors.placed.insert(key, who),
                None => self.authors.placed.remove(&key),
            };
        }
        if let Some(touch) = authors.touched {
            self.authors.touch_spot(share.into_keys().collect(), touch);
        }
    }

    /// Start of a tick: forget what is too old, and last tick's news.
    pub(super) fn authors_begin_tick(&mut self) {
        self.stats.came_loose = None;
        self.authors.forget_old(self.ticks);
    }

    /// A body that someone made or touched broke off: keep the biggest of this tick for the log.
    pub(super) fn note_came_loose(&mut self, id: u32, px: usize, authors: Authors) {
        let bigger = self.stats.came_loose.is_none_or(|c| px > c.px);
        if !authors.is_nobody() && bigger {
            self.stats.came_loose = Some(CameLoose { id, px, authors });
        }
    }

    /// For a save: who made and touched each body, and the blocks of the ground players placed.
    pub(crate) fn authors_to_save(&self) -> AuthorsSection {
        let bodies = (self.pieces.values())
            .filter(|p| !p.authors.is_nobody())
            .map(|p| BodyAuthorSave {
                id: p.id,
                made_by: p.authors.made_by,
                touched: p.authors.touched.map(|t| TouchSave {
                    who: t.who,
                    tick: t.tick,
                    how: t.how.to_save(),
                }),
            });
        let mut placed: Vec<PlacedRun> = Vec::new();
        for (&(by, bx), &who) in &self.authors.placed {
            match placed.last_mut() {
                Some(r) if (r.by, r.who) == (by, who) && r.bx + r.len as i64 == bx => r.len += 1,
                _ => placed.push(PlacedRun {
                    by,
                    bx,
                    len: 1,
                    who,
                }),
            }
        }
        AuthorsSection {
            bodies: bodies.collect(),
            placed,
        }
    }

    /// Put back what [`Crumble::authors_to_save`] wrote. Bodies or blocks that aren't there are left out: a damaged
    /// section costs names, never a world.
    pub(crate) fn authors_from_save(&mut self, s: &AuthorsSection) {
        self.authors = AuthorMemory::default();
        for b in &s.bodies {
            if let Some(p) = self.pieces.get_mut(&b.id) {
                p.authors = Authors {
                    made_by: b.made_by,
                    touched: b.touched.map(|t| Touch {
                        who: t.who,
                        tick: t.tick,
                        how: How::from_save(t.how),
                    }),
                };
            }
        }
        let width = self.size.width_blocks();
        for r in &s.placed {
            for bx in (r.bx.max(0)..width).take(r.len as usize) {
                self.authors.placed.insert((r.by, bx), r.who);
            }
        }
    }

    /// How many blocks of the ground players placed (F3, tests).
    pub fn placed_blocks(&self) -> usize {
        self.authors.placed.len()
    }
}

/// A body that broke off with an author, for the log ([`super::CrumbleStats::came_loose`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameLoose {
    pub id: u32,
    pub px: usize,
    pub authors: Authors,
}

#[cfg(test)]
mod tests;
