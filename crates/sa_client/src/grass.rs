//! # Grass shoots that show the wind (this window's looks only)
//!
//! **What it's for.** Grass ground grows shoots that sway in the wind, are knocked aside by whoever runs past, and
//! above all SHOW the wind: a gust is a stretch of stronger wind sliding over the land, so it rolls across a field of
//! long grass as a wave, not every shoot at once.
//!
//! **Looks only.** Nothing here is in the world, a save or a message. Every window works out the same shoots from the
//! planet's seed and its own copy of the ground, and the same wind from the shared formula. (How each one happens to
//! swing right now may differ a little between two windows: it depends on when it came on screen.)
//!
//! ```text
//!   shoots.rs   which grass pixels, how long, which flower        (seed + ground: pure)
//!   sway.rs     one shoot's points: wind, spring, knocks, walls   (pure)
//!   pixels.rs   a shoot as a few coloured rectangles              (pure)
//!   passers.rs  players, pieces and ships as boxes with a speed
//!   this file   GrassField: the chunks of ground on screen, each with its shoots (a "patch")
//!
//!   once a tick:  cover the view ──► a patch per chunk on screen; its shoots again if the ground there changed
//!                 step ───────────► ask the wind once per 8 px of ground, move the points, make the rectangles
//!   every frame:  the window draws the rectangles
//! ```
//!
//! **What it costs.** Only what is on screen (and a margin round it) exists at all. One look at the wind costs as much
//! as moving about ten shoots, so shoots on the same 8 px of ground share one, and each is asked every other tick (a
//! gust slides about 3 px a tick; the smallest is 96 px long). In calm weather a patch that has come to rest isn't
//! moved at all until something comes near it.

pub mod passers;
pub mod pixels;
pub mod shoots;
pub mod sway;

use crate::view::pixel_colour;
pub use passers::{Passer, passers};
use pixels::{Paint, Run};
use sa_sim::wind::WindField;
use sa_world::{CHUNK_PX, MaterialTable, World, shortest_dx};
use shoots::{Placer, headroom, roots_in, wall_beside};
use sway::{BRUSH_PX, Blade, Passing, drive_of, spring_of};

/// Shoots on the same this-many px of ground share one look at the wind.
const SHARE_PX: i64 = 8;
/// How far above the ground the wind is looked at (px), if there is room.
const LOOK_UP_PX: i64 = 16;
/// Grass this far (px) outside the view is alive too, so it is already swaying when it comes on screen.
const MARGIN_PX: f64 = 64.0;
/// A patch whose liveliest point moved less than this (px a tick) in still air has come to rest.
const AT_REST: f32 = 0.004;
/// The longest a shoot can be (the setting's limit), and the most points it can have.
pub const MOST_LEN: i64 = 48;
pub const MOST_NODES: usize = 12;

/// The grass settings (this window's own: `sa_settings` `grass.rs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrassLook {
    /// Points in a shoot, its foot included (2 to 12): more = wavier.
    pub nodes: usize,
    /// Share of grass pixels that grow a shoot.
    pub density: f64,
    /// Shortest and longest: ordinary grass, and long grass.
    pub short_px: (i64, i64),
    pub long_px: (i64, i64),
    /// Share of the ground that has long grass.
    pub long_share: f64,
    pub flower_chance: f64,
    /// How hard shoots stand back up; how hard passers knock them (1 = as made).
    pub stiffness: f64,
    pub knock: f64,
    /// How much paler blown-over grass gets (1 = as made, 0 = not at all).
    pub shine: f64,
    /// The most shoots that move; the rest (furthest from the middle of the view) stand still.
    pub max_shoots: usize,
}

impl Default for GrassLook {
    fn default() -> Self {
        GrassLook {
            nodes: 4,
            density: 0.5,
            short_px: (2, 5),
            long_px: (8, 24),
            long_share: 0.12,
            flower_chance: 0.03,
            stiffness: 1.0,
            knock: 1.0,
            shine: 1.0,
            max_shoots: 6_000,
        }
    }
}

/// The part of the world on screen (world px; x may run past the seam either way).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewRect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl ViewRect {
    /// The same, `px` bigger on every side.
    pub fn grown(self, px: f64) -> ViewRect {
        ViewRect {
            x0: self.x0 - px,
            y0: self.y0 - px,
            x1: self.x1 + px,
            y1: self.y1 + px,
        }
    }

    /// Is `other` wholly inside this one?
    pub fn holds(&self, other: &ViewRect) -> bool {
        self.x0 <= other.x0 && self.y0 <= other.y0 && self.x1 >= other.x1 && self.y1 >= other.y1
    }
}

/// The window's copy of the ground.
#[derive(Clone, Copy)]
pub struct Ground<'a> {
    pub world: &'a World,
    pub materials: &'a MaterialTable,
    /// These two change when it is another world, or when the colours were loaded again.
    pub generation: u32,
    pub materials_version: u32,
}

/// What the grass did last tick (F3, reports, checks). The counts are the same on every run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GrassStats {
    /// Shoots on screen (margin included), and those that were moved.
    pub shoots: usize,
    pub moved: usize,
    /// Points moved, and looks at the wind taken.
    pub node_steps: usize,
    pub wind_looks: usize,
    /// Shoots that broke (something wasn't a number, or longer than it can be) and were stood up again, ever: a bug
    /// if it is ever more than 0.
    pub resets: u64,
}

/// One shoot in a patch.
#[derive(Clone, Debug)]
struct Shoot {
    /// Its foot's grass pixel (world; x wrapped).
    x: i64,
    y: i64,
    /// Its points in the patch's lists: `first..first + n` (foot left out).
    first: usize,
    n: usize,
    blade: Blade,
    /// Which of the patch's looks at the wind it uses.
    look: usize,
    /// Its own flutter: where it starts, and how fast (radians, radians a tick).
    phase: f32,
    flutter: f32,
    paint: Paint,
}

/// One look at the wind, shared by the shoots around it.
#[derive(Clone, Copy, Debug)]
struct Look {
    x: f64,
    y: f64,
    speed: f32,
}

/// One chunk's grass.
#[derive(Clone, Debug, Default)]
struct Patch {
    /// The chunk (x wrapped), and the change counters of the ground it was made from.
    at: (i64, i64),
    made_from: [u32; 4],
    shoots: Vec<Shoot>,
    looks: Vec<Look>,
    /// Every shoot's points: now, a tick ago, and the pixel each is drawn in.
    now: Vec<[f32; 2]>,
    before: Vec<[f32; 2]>,
    drawn: Vec<[i16; 2]>,
    runs: Vec<Run>,
    /// Nothing moves: skip it until the wind blows, or someone near moves, comes or goes.
    resting: bool,
    /// How many passers were near it last time.
    company: usize,
}

/// All the grass this window has now (see the file header).
#[derive(Clone, Debug, Default)]
pub struct GrassField {
    look: GrassLook,
    placer: Option<Placer>,
    /// Which world, colours and seed the patches were made for.
    made_for: (u32, u32, u64),
    /// By the world's chunk slots; None where there is no patch (off screen).
    patches: Vec<Option<Box<Patch>>>,
    /// The slots with a patch, nearest the middle of the view first.
    live: Vec<usize>,
    covered: Option<ViewRect>,
    ticks: u64,
    pub stats: GrassStats,
}

impl GrassField {
    /// Use these settings from now on (changed ones grow the grass afresh).
    pub fn set_look(&mut self, look: GrassLook) {
        if look != self.look {
            *self = GrassField {
                look,
                stats: self.stats,
                ticks: self.ticks,
                ..GrassField::default()
            };
        }
    }

    /// Does the grass that exists now cover `view`?
    pub fn covers(&self, view: &ViewRect) -> bool {
        self.covered.is_some_and(|c| c.holds(view))
    }

    /// Have a patch for every chunk in `view` (and its margin), made again where the ground changed; drop the others.
    /// New grass starts bent as the wind there bends it, not upright: a storm's edge of the screen looks stormy.
    pub fn cover(&mut self, view: ViewRect, ground: Ground, wind: &WindField) {
        let (world, size) = (ground.world, ground.world.size());
        let width = size.width_px() as f64;
        let made_for = (
            ground.generation,
            ground.materials_version,
            world.seed() ^ size.width_px() as u64,
        );
        if self.placer.is_none() || self.made_for != made_for {
            self.made_for = made_for;
            self.placer = Some(Placer::new(self.look, world.seed(), width));
            self.patches.clear();
            self.live.clear();
        }
        let area = view.grown(MARGIN_PX);
        let chunk = |v: f64| (v / CHUNK_PX as f64).floor() as i64;
        let (cx0, cx1) = (chunk(area.x0), chunk(area.x1));
        let cx1 = cx1.min(cx0 + size.chunks_x as i64 - 1); // never the same chunk twice
        let top = world.top_px() / CHUNK_PX;
        let (cy0, cy1) = (
            chunk(area.y0).max(top),
            chunk(area.y1).min(size.chunks_y as i64 - 1),
        );
        self.patches.resize_with(world.slot_count(), || None);
        let was = std::mem::take(&mut self.live);
        let mut kept: Vec<(i64, usize)> = Vec::with_capacity(was.len());
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                let Some(slot) = world.slot(cx, cy) else {
                    continue; // empty sky
                };
                let versions = [
                    world.chunk_version(cx, cy),
                    world.chunk_version(cx, cy - 1),
                    world.chunk_version(cx - 1, cy),
                    world.chunk_version(cx + 1, cy),
                ];
                let at = (cx.rem_euclid(size.chunks_x as i64), cy);
                let old = self.patches[slot].take();
                let patch = match old {
                    Some(p) if p.at == at && p.made_from == versions => p,
                    old => Box::new(self.grow(at, versions, ground, wind, old.as_deref())),
                };
                if !patch.shoots.is_empty() {
                    kept.push(((2 * cx - cx0 - cx1).abs(), slot));
                }
                self.patches[slot] = Some(patch);
            }
        }
        // What was alive and isn't in view any more is forgotten.
        let in_view = |p: &Patch| {
            let dx = (p.at.0 - cx0).rem_euclid(size.chunks_x as i64);
            dx <= cx1 - cx0 && (cy0..=cy1).contains(&p.at.1)
        };
        for slot in was {
            if self.patches[slot].as_deref().is_some_and(|p| !in_view(p)) {
                self.patches[slot] = None;
            }
        }
        kept.sort_unstable();
        self.live = kept.into_iter().map(|(_, slot)| slot).collect();
        self.covered = Some(area);
        self.stats.shoots = (self.live_patches()).map(|p| p.shoots.len()).sum();
    }

    /// One tick: cover the view, then move everything (see the file header).
    pub fn step(&mut self, view: ViewRect, ground: Ground, wind: &WindField, passers: &[Passer]) {
        self.cover(view, ground, wind);
        self.ticks += 1;
        let width = ground.world.size().width_px() as f64;
        let mut room = self.look.max_shoots;
        let mut did = GrassStats {
            shoots: self.stats.shoots,
            resets: self.stats.resets,
            ..GrassStats::default()
        };
        for k in 0..self.live.len() {
            let Some(patch) = self.patches[self.live[k]].as_deref_mut() else {
                continue;
            };
            if patch.shoots.len() > room {
                break; // too much grass: the furthest stands still
            }
            room -= patch.shoots.len();
            patch.step(&self.look, wind, passers, (width, self.ticks), &mut did);
        }
        self.stats = did;
    }

    /// The rectangles to draw: each patch's top-left corner (world px; x wrapped) and its runs.
    pub fn runs(&self) -> impl Iterator<Item = ((i64, i64), &[Run])> {
        self.live_patches()
            .map(|p| ((p.at.0 * CHUNK_PX, p.at.1 * CHUNK_PX), p.runs.as_slice()))
    }

    /// Every shoot's foot (world px), length (px) and lean from how it rests (degrees, + = right): for checks.
    pub fn leans(&self) -> impl Iterator<Item = (i64, i64, f64, f64)> {
        self.live_patches().flat_map(|p| {
            p.shoots.iter().map(|s| {
                let tip = p.now[s.first + s.n - 1];
                (s.x, s.y, s.blade.len as f64, s.blade.lean_deg(tip) as f64)
            })
        })
    }

    fn live_patches(&self) -> impl Iterator<Item = &Patch> {
        self.live
            .iter()
            .filter_map(|&slot| self.patches[slot].as_deref())
    }

    /// Make chunk `at`'s patch from the ground as it is now. Shoots that were there before (`old`) go on as they were.
    fn grow(
        &self,
        at: (i64, i64),
        made_from: [u32; 4],
        ground: Ground,
        wind: &WindField,
        old: Option<&Patch>,
    ) -> Patch {
        let Some(placer) = &self.placer else {
            return Patch::default();
        };
        let world = ground.world;
        let mut patch = Patch {
            at,
            made_from,
            ..Patch::default()
        };
        let (left, top) = (at.0 * CHUNK_PX, at.1 * CHUNK_PX);
        let mut roots = roots_in(world, at.0, at.1);
        // Neighbours that share a look at the wind come one after another.
        let place = |(x, y): (i64, i64)| (x / SHARE_PX, y.div_euclid(SHARE_PX), x, y);
        roots.sort_unstable_by_key(|&r| place(r));
        let height_px = world.size().height_px();
        for (x, y) in roots {
            let Some(plan) = placer.at(x) else {
                continue;
            };
            let air = headroom(world, x, y, plan.len.max(LOOK_UP_PX));
            let len = plan.len.min(air);
            if len < 2 && plan.len >= 2 {
                continue; // squeezed under something
            }
            let last = patch.shoots.last();
            let share = last.filter(|l| {
                let (a, b) = (place((l.x, l.y)), place((x, y)));
                (a.0, a.1) == (b.0, b.1)
            });
            let look = match share {
                Some(l) => l.look,
                None => {
                    // WHY that high up: one-block steps are everywhere, and grass behind each of them would stand in
                    // its shelter while the field round it bends.
                    let (wx, wy) = (x as f64 + 0.5, (y - air.min(LOOK_UP_PX)) as f64);
                    patch.looks.push(Look {
                        x: wx,
                        y: wy,
                        speed: felt(wind, wx, wy),
                    });
                    patch.looks.len() - 1
                }
            };
            let n = (self.look.nodes.clamp(2, MOST_NODES) - 1).min(len as usize);
            let first = patch.now.len();
            let blade = Blade {
                len: len as f32,
                rest: plan.rest * len as f32,
                spring: spring_of(len as f32, plan.spring),
                walls: [
                    wall_beside(world, x, y, -1, len),
                    wall_beside(world, x, y, 1, len),
                ],
            };
            let was = old.and_then(|o| {
                let k = o
                    .shoots
                    .binary_search_by_key(&place((x, y)), |s| place((s.x, s.y)))
                    .ok()?;
                let s = &o.shoots[k];
                (s.n == n && s.blade.len == blade.len).then_some((o, s.first..s.first + s.n))
            });
            if let Some((o, range)) = was {
                patch.now.extend_from_slice(&o.now[range.clone()]);
                patch.before.extend_from_slice(&o.before[range.clone()]);
                patch.drawn.extend_from_slice(&o.drawn[range]);
            } else {
                patch.now.resize(first + n, [0.0; 2]);
                let drive = drive_of(patch.looks[look].speed);
                blade.settle(&mut patch.now[first..], drive, self.look.stiffness as f32);
                patch.before.extend_from_slice(&patch.now[first..]);
                patch.drawn.resize(first + n, [i16::MAX; 2]); // nowhere yet
            }
            patch.shoots.push(Shoot {
                x,
                y,
                first,
                n,
                blade,
                look,
                phase: plan.phase,
                flutter: 0.17 + 0.09 * plan.spring,
                paint: Paint {
                    foot: ((x - left) as i16, (y - top - 1) as i16),
                    wide: plan.wide,
                    len: len as f32,
                    rgb: {
                        let c = pixel_colour(world, ground.materials, x, y, 0, height_px);
                        c.map(|c| (c as i16 + plan.tint).clamp(0, 255) as u8)
                    },
                    shine: 0.0,
                    flower: plan.flower.filter(|_| len >= 3),
                },
            });
        }
        patch.paint(self.look.shine as f32);
        patch
    }
}

/// The wind (px/s, + = right) as grass feels it at (x, y): the real one, with its gusts drawn larger than life (the
/// gust counted three times). WHY: the difference between a gust and a lull is what you should see. The wind that pushes
/// things (everyone's, `sa_sim`) isn't touched.
fn felt(wind: &WindField, x: f64, y: f64) -> f32 {
    let w = wind.at(x, y);
    (w.vx * w.gust * w.gust) as f32
}

impl Patch {
    /// One tick of this chunk's grass; `width` is once round the planet, `tick` counts the field's own ticks.
    fn step(
        &mut self,
        look: &GrassLook,
        wind: &WindField,
        passers: &[Passer],
        (width, tick): (f64, u64),
        did: &mut GrassStats,
    ) {
        // The wind, every other look each tick.
        let mut still = true;
        for (k, l) in self.looks.iter_mut().enumerate() {
            if !wind.blows() {
                l.speed = 0.0;
            } else if (k as u64 + tick).is_multiple_of(2) {
                l.speed = felt(wind, l.x, l.y);
                did.wind_looks += 1;
            }
            still &= l.speed == 0.0;
        }
        let near = self.passing(passers, width);
        let same = near.len() == self.company && near.iter().all(|m| m.speed < 0.01);
        if still && self.resting && same {
            return;
        }
        self.company = near.len();
        let (stiffness, knock) = (look.stiffness as f32, look.knock as f32);
        let mut liveliest = 0.0f32;
        for s in &self.shoots {
            let speed = self.looks[s.look].speed;
            // A little flutter of its own, stronger in a stronger wind. (The tick is cut short so the number stays
            // small enough for `sin` to be smooth after hours of play.)
            let turn = s.phase + (tick % 65_536) as f32 * s.flutter;
            let drive = drive_of(speed) * (1.0 + 0.12 * turn.sin());
            let points = s.first..s.first + s.n;
            let foot = (
                s.paint.foot.0 as f32 + 0.5 * s.paint.wide as f32,
                s.paint.foot.1 as f32 + 1.0,
            );
            let moved = s.blade.step(
                &mut self.now[points.clone()],
                &mut self.before[points],
                drive,
                stiffness,
                |p| {
                    for m in &near {
                        m.push(p, foot, knock);
                    }
                },
            );
            match moved {
                Some(m) => liveliest = liveliest.max(m),
                None => did.resets += 1,
            }
            did.node_steps += s.n;
        }
        did.moved += self.shoots.len();
        self.resting = still && same && liveliest < AT_REST;
        self.paint(look.shine as f32);
    }

    /// The passers close enough to touch this patch's grass, in its own pixels.
    fn passing(&self, passers: &[Passer], width: f64) -> Vec<Passing> {
        let (left, top) = ((self.at.0 * CHUNK_PX) as f64, (self.at.1 * CHUNK_PX) as f64);
        let (half, reach) = (CHUNK_PX as f64 / 2.0, MOST_LEN as f64 + BRUSH_PX as f64);
        (passers.iter())
            .filter_map(|p| {
                let dx = shortest_dx(left + half, p.x, width); // from the chunk's middle
                let dy = p.y - (top + half);
                let near = dx.abs() < half + p.half_w + reach && dy.abs() < half + p.half_h + reach;
                near.then_some(Passing {
                    x: (dx + half) as f32,
                    y: (dy + half) as f32,
                    half_w: p.half_w as f32,
                    half_h: p.half_h as f32,
                    vx: (p.vx / 60.0) as f32,
                    speed: (p.vx.hypot(p.vy) / 60.0) as f32,
                })
            })
            .collect()
    }

    /// Make the rectangles from where the points are now.
    fn paint(&mut self, shine: f32) {
        self.runs.clear();
        for s in &self.shoots {
            let points = s.first..s.first + s.n;
            for k in points.clone() {
                self.drawn[k] = pixels::shown(self.now[k], self.drawn[k]);
            }
            let over = self.now[points.end - 1][0].abs() / s.blade.len;
            let paint = Paint {
                shine: 58.0 * shine * over * over,
                ..s.paint
            };
            paint.runs(&self.drawn[points], &mut self.runs);
        }
    }
}

#[cfg(test)]
mod tests;
