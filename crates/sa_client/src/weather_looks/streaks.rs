//! # Wind streaks (looks only)
//!
//! **What it's for.** Short pale lines carried along by the wind, so you can see which way and how hard it blows
//! where there is no grass. Each one is let go somewhere in view, rides the wind that blows there (none in the
//! shelter of a wall or under a roof), and fades after a second or so.
//!
//! **They end at ships, boats and loose pieces** (fix run 22), as the rain does: a streak that runs into one is gone, one
//! that a hull moves across is cut off there, and none starts in a hull or a room. Bodies aren't pixels of the world, so
//! they are asked for where THIS frame draws them (`bodies.rs`), also on the frames between two ticks.

use super::bodies::Drawn;
use crate::grass::ViewRect;
use sa_sim::wind::WindField;
use sa_world::World;
use sa_world::noise::hash01;

const STREAK_SALT: u64 = 0x6EA5_5000_0000_0004;
/// One streak for this many square px of view, when the wind blows at `FULL_WIND` px/s.
const PER_STREAK: f64 = 9_000.0;
const FULL_WIND: f64 = 200.0;
/// Under this wind (px/s) there are none, and never more than this many.
const LEAST_WIND: f64 = 18.0;
const MOST: usize = 60;
/// They run a little ahead of the wind, or they'd look slower than it.
const HURRY: f64 = 1.7;

/// One streak: its front end (world px), how long it is now, and how clearly it shows (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Streak {
    pub x: f64,
    pub y: f64,
    /// Its speed (px a tick, + = right).
    pub speed: f64,
    age: f64,
    life: f64,
    /// How far it wanders up and down (px), and where in that it started.
    wander: f64,
    phase: f64,
    /// How many of its pixels, from the front, are free of bodies this frame.
    free: i64,
}

impl Streak {
    /// How long it is (px): longer in a stronger wind.
    pub fn len(&self) -> f64 {
        (self.speed.abs() * 8.0).clamp(6.0, 40.0) * (self.age / 12.0).min(1.0)
    }

    /// Its pixels, from the front back, that show this frame: up to the first body in the way.
    pub fn pixels(&self) -> impl Iterator<Item = (i64, i64)> + '_ {
        self.whole().take(self.free.max(0) as usize)
    }

    /// All its pixels, from the front back.
    fn whole(&self) -> impl Iterator<Item = (i64, i64)> + '_ {
        let (from, back) = (self.x.floor(), -self.speed.signum());
        (0..self.len().round() as i64).map(move |k| {
            let x = from + back * k as f64;
            (x as i64, self.row_at(x))
        })
    }

    /// How clearly it shows: it fades in and out.
    pub fn shows(&self) -> f64 {
        ((self.age / 10.0).min((self.life - self.age) / 20.0)).clamp(0.0, 1.0)
    }

    /// The row of the streak's line at column `x`: a long, gentle wave that stands still while the streak runs
    /// along it, so it curls like air and doesn't slide like a ruler.
    pub fn row_at(&self, x: f64) -> i64 {
        (self.y + self.wander * (x * 0.045 + self.phase).sin()).floor() as i64
    }
}

/// All the streaks in view.
#[derive(Clone, Debug, Default)]
pub struct Streaks {
    pub list: Vec<Streak>,
    /// How many were ever let go: the next one's dice.
    made: i64,
}

impl Streaks {
    /// One tick: carry them along, let new ones go. `amount` is the setting (0 = none). Nothing but the ground is in
    /// their way.
    pub fn step(&mut self, view: ViewRect, world: &World, wind: &WindField, amount: f64) {
        self.step_past(&[], view, world, wind, amount);
    }

    /// [`Streaks::step`] with `bodies` in the way as well.
    pub fn step_past(
        &mut self,
        bodies: &[Drawn],
        view: ViewRect,
        world: &World,
        wind: &WindField,
        amount: f64,
    ) {
        self.carry(bodies, view, world, wind);
        if wind.blows() && amount > 0.0 {
            self.let_go(bodies, view, world, wind, amount);
        }
        self.show_past(bodies);
    }

    /// Every frame: cut each one off at the first body in its way, where this frame draws it.
    pub fn show_past(&mut self, bodies: &[Drawn]) {
        for s in &mut self.list {
            s.free = i64::MAX;
            if !bodies.is_empty() {
                let free = s.whole().take_while(|&(x, y)| !taken(bodies, x, y));
                s.free = free.count() as i64;
            }
        }
    }

    /// Carry them along with the wind; those that run into something, or are over, go.
    fn carry(&mut self, bodies: &[Drawn], view: ViewRect, world: &World, wind: &WindField) {
        self.list.retain_mut(|s| {
            s.age += 1.0;
            // Every fourth tick is often enough to ask the wind again.
            if (s.age as u64).is_multiple_of(4) {
                s.speed = wind.at(s.x, s.y).vx * HURRY / 60.0;
            }
            let from = s.x;
            s.x += s.speed;
            let blown = s.speed.abs() * 60.0 / HURRY > LEAST_WIND * 0.5;
            let free = world.get_cell(s.x.floor() as i64, s.row_at(s.x)) == 0;
            // (Every column it crossed: a thin hull must not be jumped over in one tick.)
            let columns = s.x.min(from).floor() as i64..=s.x.max(from).floor() as i64;
            let met =
                !bodies.is_empty() && { columns }.any(|x| taken(bodies, x, s.row_at(x as f64)));
            blown && free && !met && s.age < s.life && view.grown(60.0).holds(&spot(s.x, s.y))
        });
    }

    /// Let new ones go, up to as many as this wind has in this view.
    fn let_go(
        &mut self,
        bodies: &[Drawn],
        view: ViewRect,
        world: &World,
        wind: &WindField,
        amount: f64,
    ) {
        let (w, h) = (view.x1 - view.x0, view.y1 - view.y0);
        let base = wind.weather.base_px_s.abs();
        let want = (w * h / PER_STREAK * (base / FULL_WIND) * amount).min(MOST as f64);
        // At most a few new ones a tick, so they never come in a row.
        for _ in 0..3 {
            if self.list.len() as f64 >= want {
                break;
            }
            self.made += 1;
            let dice = |k: i64| hash01(wind.rules.seed ^ STREAK_SALT, self.made, k);
            let (x, y) = (view.x0 + w * dice(0), view.y0 + h * dice(1));
            let at = wind.at(x, y);
            if at.vx.abs() < LEAST_WIND || world.get_cell(x.floor() as i64, y.floor() as i64) != 0 {
                continue;
            }
            let new = Streak {
                x,
                y,
                speed: at.vx * HURRY / 60.0,
                age: 0.0,
                life: 45.0 + 45.0 * dice(2),
                wander: 1.0 + 3.0 * dice(3),
                phase: std::f64::consts::TAU * dice(4),
                free: i64::MAX,
            };
            if !taken(bodies, x.floor() as i64, new.row_at(x)) {
                self.list.push(new);
            }
        }
    }
}

/// Is world pixel (x, y) in the hull or a room of one of `bodies`?
fn taken(bodies: &[Drawn], x: i64, y: i64) -> bool {
    bodies.iter().any(|b| b.holds(x, y))
}

/// A point as a view with no size.
fn spot(x: f64, y: f64) -> ViewRect {
    ViewRect {
        x0: x,
        y0: y,
        x1: x,
        y1: y,
    }
}
