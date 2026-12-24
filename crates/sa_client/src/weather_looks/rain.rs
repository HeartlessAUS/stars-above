//! # Rain (looks only)
//!
//! **What it's for.** In a drizzle, a storm and a heavy storm drops fall across the view, slanted by the wind, and stop
//! where they'd hit something: the ground, a roof, water, a ship. They wet nothing.
//!
//! ```text
//!   one lane every few px of planet, all leaning the same way:       ╲ ╲ ╲ ╲
//!     where are its drops?   the clock × falling speed + the lane's own dice   (nothing to remember)     ╲ ╲▄▄▄▄
//!     where does it end?     follow it down to the first solid pixel                                  ╲ ╲   dry
//! ```
//!
//! WHY lanes and not free drops: a lane's end has to be found once, not for every drop on every tick, and the same
//! seed and tick always give the same rain. The lean follows the weather's own wind and not the gusts, or the whole
//! sheet of rain would rock from side to side.
//!
//! **Two sheets of drops share the lanes** (slice 4b). The weather says how hard it rains (`WeatherNow::rain`: a storm
//! = 1). A storm has the ordinary short drops. What goes past 1 is the **downpour**: long, fast, bright drops coming
//! down the same lanes. WHY not simply three times the drops: a few hundred long ones look heavier than thousands more
//! short ones, and cost less to draw. Less rain than that isn't a thin storm but single drips (`drizzle.rs`, slice 4c).
//!
//! **Ships, boats and loose pieces** (slice 4c, `bodies.rs`) move between two ticks, so the work is in two parts:
//!
//! ```text
//!   step, once a tick    which lanes have drops, and where each ends in the WORLD ──► lanes
//!                        which drops have just hit a body ──► riding: splashes that stay on their spot of the hull
//!   show, every frame    lanes, each cut off at the first body in its way AS DRAWN NOW ──► drops, splashes
//! ```

use super::bodies::{Drawn, Hit};
use super::drizzle::{self, DripLane};
use crate::grass::ViewRect;
use sa_sim::wind::{ShelterMap, WindField};
use sa_world::World;
use sa_world::noise::hash01;

const RAIN_SALT: u64 = 0x6EA5_5000_0000_0003;
/// One lane every this many px round the planet.
const LANE_PX: f64 = 3.0;
/// The share of the wind (at full height) drops drift at, and how far that leans the lanes at the most.
const DRIFT: f64 = 0.95;
pub const MOST_LEAN: f64 = 1.2;
/// Rain comes from this high above the average ground (px); above it you're over the clouds. The one place that says
/// how high weather goes.
const CLOUD_PX: f64 = 1100.0;
/// A lane is followed from this far above the view (px), so a roof just off the screen still keeps you dry.
pub const LOOK_UP_PX: f64 = 260.0;
/// Finding where a slanted lane ends means following it down pixel column by pixel column, which cost more than all
/// the grass. So each lane remembers its end and looks again this often (ticks; they take turns): a roof you build
/// keeps the rain off a quarter of a second later. A lane passing this close beside a body (px) looks again every tick,
/// because the body moves, and the water it lies in with it. (One that ends ON a body needn't: what is under the body
/// doesn't matter until it has gone.) WHY 16: the fastest ship moves about that far in a tick.
const LOOK_AGAIN_TICKS: u64 = 16;
const BESIDE_PX: f64 = 16.0;
const NEARBY_PX: i64 = 16;
/// How far (px) a lane by a body looks past the slit of air there is between a hull and the sea ([`surface_over`]).
const SLIT_PX: i64 = 4;
/// How far below the view (px) lanes are followed, so falling into the view's next part finds it known already.
const LOOK_DOWN_PX: f64 = 256.0;
/// How long a splash lasts (ticks).
pub const SPLASH_TICKS: f64 = 6.0;
/// After a hitch longer than this (ticks), drops that hit a body meanwhile leave no splash.
const MOST_MISSED_TICKS: u64 = 4;

/// One kind of drop (see the file header).
struct Sheet {
    /// The share of the lanes that have them when it rains this much (storm: 1; downpour: a heavy storm's).
    share: f64,
    /// How fast they fall (px a tick), and how far apart they follow each other down a lane (px, from – to).
    fall_px: f64,
    gap_px: (f64, f64),
    /// How long they are (px, from – to), and how many are brighter than the rest (0 to 1).
    len: (i64, i64),
    bright: f64,
    /// The most of them drawn: far zoomed out, fewer lanes have them.
    most: f64,
    /// The number of its first die, so the two sheets have nothing to do with each other.
    dice: i64,
    pour: bool,
}

/// The ordinary drops, exactly as many as a storm has had since slice 4: 7 px a tick is 420 px/s.
const DROPS: Sheet = Sheet {
    share: 0.55,
    fall_px: 7.0,
    gap_px: (70.0, 170.0),
    len: (5, 10),
    bright: 0.3,
    most: 2_000.0,
    dice: 0,
    pour: false,
};

/// The downpour: with the ordinary drops, about three times the water of a storm (share × length ÷ gap).
const POUR: Sheet = Sheet {
    share: 0.6,
    fall_px: 11.0,
    gap_px: (90.0, 200.0),
    len: (13, 25),
    bright: 0.5,
    most: 1_800.0,
    dice: 10,
    pour: true,
};
/// The rain (a storm = 1) past the ordinary drops at which the downpour is the one described above: a heavy storm's 3.
const FULL_POUR: f64 = 2.0;

/// A drizzle's drips fall like a storm's drops, are as long as these (px, from – to), and half of them are bright: with
/// so few of them, each should be seen.
const DRIP_LEN: (i64, i64) = (5, 9);
const DRIP_BRIGHT: f64 = 0.5;

/// One drop: the pixel its head is in, how long its tail is (px), whether it is one of the brighter ones, whether it
/// belongs to the downpour, and how far it moves sideways for each pixel it falls (+ = right).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drop {
    pub x: f64,
    pub y: f64,
    pub len: i64,
    pub bright: bool,
    pub pour: bool,
    pub lean: f64,
}

/// A drop that has just hit: the pixel above what it hit, how long ago (ticks), and whether it was a downpour's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Splash {
    pub x: i64,
    pub y: i64,
    pub age: f64,
    pub pour: bool,
}

/// The rain in view now.
#[derive(Clone, Debug, Default)]
pub struct Rain {
    pub drops: Vec<Drop>,
    pub splashes: Vec<Splash>,
    /// How many of the splashes are on a ship, boat or loose piece, and how many drops have landed on one so far.
    pub on_bodies: usize,
    pub landed: u64,
    /// Where each lane round the planet ended when last looked.
    ends: Vec<LaneEnd>,
    /// The latest tick; its lanes that pass by a body (only those are gone over again between ticks); and how many of
    /// the drops and splashes are the other lanes'.
    now: Moment,
    lanes: Vec<Lane>,
    open_sky: (usize, usize),
    /// Splashes on bodies.
    riding: Vec<Riding>,
}

/// What one lane remembers: the tick it was looked at (0 = never), how far down, where it ended in the world (rows),
/// and on which tick it last ended on a body, and in which row.
#[derive(Clone, Copy, Debug, Default)]
struct LaneEnd {
    tick: u64,
    to: f64,
    end: f64,
    roof: (u64, i64),
}

/// What all lanes of one tick share.
#[derive(Clone, Copy, Debug, Default)]
struct Moment {
    view: ViewRect,
    seed: u64,
    ground_y: f64,
    time: u64,
    /// How far apart the lanes are (px).
    apart: f64,
}

/// One lane on one tick.
#[derive(Clone, Copy, Debug)]
struct Lane {
    /// Its number counted from the view on, which may lie past the seam, and round the planet.
    n: i64,
    number: i64,
    /// Where between its neighbours it is (0 to 1), and how far it leans for each px down (+ = right).
    at: f64,
    lean: f64,
    /// The row its rain comes from, the row it is followed from, and the row it ends in, in the world.
    cloud: f64,
    from: f64,
    end: f64,
    /// Where it met a body when the tick was worked out.
    roof: Option<Hit>,
    /// Which drops it has.
    drops: bool,
    pour: bool,
    drips: DripLane,
}

/// A splash on a body: a spot of the body's own picture, the pixel it hit, the tick it hit.
#[derive(Clone, Copy, Debug)]
struct Riding {
    hit: Hit,
    since: u64,
    pour: bool,
}

/// The weather one lane falls in.
#[derive(Clone, Copy, Debug)]
struct Falls {
    /// How far the lane leans, and how hard it rains there (a storm = 1).
    lean: f64,
    rain: f64,
}

/// What the lanes' weather is worked out from. Every lane asks [`Air::falls_at`], so weather that differs from place
/// to place would only have to change that one function (and how wide a stretch of lanes `step_over` looks through).
struct Air {
    everywhere: Falls,
}

impl Air {
    fn of(wind: &WindField) -> Air {
        let drift = wind.weather.base_px_s * DRIFT / 60.0;
        Air {
            everywhere: Falls {
                lean: (drift / DROPS.fall_px).clamp(-MOST_LEAN, MOST_LEAN),
                rain: wind.weather.rain,
            },
        }
    }

    /// The weather of the lane that meets the ground at `_x`: today the same all over the planet.
    fn falls_at(&self, _x: f64) -> Falls {
        self.everywhere
    }
}

impl Rain {
    /// [`Rain::step_over`] with no bodies about.
    pub fn step(
        &mut self,
        view: ViewRect,
        world: &World,
        map: &ShelterMap,
        wind: &WindField,
        amount: f64,
    ) {
        self.step_over(&[], view, world, map, wind, amount);
    }

    /// Work out this tick's rain in `view`, falling on `bodies` too. `map` is the window's own map of what is solid;
    /// `amount` is the setting.
    pub fn step_over(
        &mut self,
        bodies: &[Drawn],
        view: ViewRect,
        world: &World,
        map: &ShelterMap,
        wind: &WindField,
        amount: f64,
    ) {
        self.lanes.clear();
        self.drops.clear();
        self.splashes.clear();
        self.open_sky = (0, 0);
        let air = Air::of(wind);
        let Falls { lean, rain } = air.everywhere;
        if rain <= 0.0 || amount <= 0.0 {
            self.riding.clear();
            self.on_bodies = 0;
            return;
        }
        let rules = &wind.rules;
        let ground_y = rules.ground_y_px;
        // Lanes are numbered by where they cross the average ground line.
        let lanes = (rules.width_px / LANE_PX).round().max(1.0) as i64;
        let apart = rules.width_px / lanes as f64;
        let at_ground = |x: f64, y: f64| x + (ground_y - y) * lean;
        let corners = [
            at_ground(view.x0, view.y0),
            at_ground(view.x0, view.y1),
            at_ground(view.x1, view.y0),
            at_ground(view.x1, view.y1),
        ];
        let first = (corners.iter().fold(f64::MAX, |a, &b| a.min(b)) / apart).floor() as i64;
        let last = (corners.iter().fold(f64::MIN, |a, &b| a.max(b)) / apart).ceil() as i64;
        self.ends.resize(lanes as usize, LaneEnd::default());
        let rows = (view.y1.min(ground_y) - view.y0.max(ground_y - CLOUD_PX)).max(0.0);
        // The share of the lanes a sheet falls in, less when that would be more drops than may be drawn.
        let share_of = |sheet: &Sheet, much: f64| {
            let share = sheet.share * much * amount;
            let gap = (sheet.gap_px.0 + sheet.gap_px.1) / 2.0;
            let expect = (last - first).min(lanes) as f64 * share * rows / gap;
            share * (sheet.most / expect.max(1.0)).min(1.0)
        };
        let missed = wind.time.saturating_sub(self.now.time);
        self.now = Moment {
            view,
            seed: rules.seed ^ RAIN_SALT,
            ground_y,
            time: wind.time,
            apart,
        };
        let now = self.now;
        for n in first..=last.min(first + lanes) {
            let number = n.rem_euclid(lanes);
            let x = n as f64 * apart;
            let falls = air.falls_at(x);
            let has = |s: &Sheet, much: f64| {
                much > 0.0 && hash01(now.seed, number, s.dice) < share_of(s, much)
            };
            let mut lane = Lane {
                n,
                number,
                at: 0.0,
                lean: falls.lean,
                cloud: 0.0,
                from: 0.0,
                end: 0.0,
                roof: None,
                drops: has(&DROPS, drizzle::steady(falls.rain)),
                pour: has(&POUR, (falls.rain - 1.0).max(0.0) / FULL_POUR),
                drips: DripLane {
                    seed: now.seed,
                    number,
                    x,
                    width: rules.width_px,
                    likely: drizzle::drips(falls.rain) * amount,
                },
            };
            if !lane.drops && !lane.pour && lane.drip_rows(&now, view.y0, view.y1).next().is_none()
            {
                continue;
            }
            lane.at = hash01(now.seed, number, 1);
            lane.cloud = ground_y - CLOUD_PX + 200.0 * hash01(now.seed, number, 2);
            let beside = |b: &Drawn| b.near(lane.x_at(&now, b.middle_row()), lane.lean, BESIDE_PX);
            let by_a_body = bodies.iter().any(beside);
            if !self.find_end(&mut lane, by_a_body.then_some(bodies), world, map) {
                continue; // all of it is below the view
            }
            if by_a_body {
                self.lanes.push(lane);
            } else {
                self.fall(&lane, None);
            }
        }
        self.open_sky = (self.drops.len(), self.splashes.len());
        self.land(missed);
        self.show(bodies, true);
    }

    /// Where `lane` ends in the world on this tick: remembered, or looked up again. False: all of it is below the view.
    /// `bodies`: those about, if it passes by any.
    fn find_end(
        &mut self,
        lane: &mut Lane,
        bodies: Option<&[Drawn]>,
        world: &World,
        map: &ShelterMap,
    ) -> bool {
        let (now, view) = (self.now, self.now.view);
        let at = *lane;
        let x_of = |y: f64| at.x_at(&now, y);
        // From above the view, or from above the planet's own ground when the view is down in a cave.
        let ground = &world.natural_back().top;
        let column = (x_of(view.y0).floor() as i64).rem_euclid(world.size().width_px());
        let ground = ground.get(column as usize).map_or(f64::MAX, |&g| g as f64);
        let from = view.y0.min(ground) - LOOK_UP_PX;
        if from.max(lane.cloud) >= view.y1 {
            return false;
        }
        lane.from = from;
        lane.roof = bodies.and_then(|b| lane.meets(&now, b));
        let beside = bodies.is_some() && lane.roof.is_none();
        let known = &mut self.ends[lane.number as usize];
        let my_turn = (now.time + lane.number as u64).is_multiple_of(LOOK_AGAIN_TICKS);
        let old = known.tick == 0
            || now.time < known.tick
            || now.time - known.tick > LOOK_AGAIN_TICKS
            || known.to < view.y1; // the view went further down than was looked
        if my_turn || old || beside {
            let to = (view.y1 + LOOK_DOWN_PX).ceil();
            // Beside a body it is nearly always the water that has gone up or down a little.
            let moved = if my_turn || old {
                None
            } else {
                end_nearby(world, &x_of, known.end)
            };
            *known = LaneEnd {
                tick: now.time.max(1),
                to,
                end: moved
                    .unwrap_or_else(|| lane_end(world, map, &x_of, lane.lean, from.floor(), to)),
                ..*known
            };
        }
        lane.end = known.end;
        if let Some(bodies) = bodies {
            let stops = lane.roof.map_or(known.end, |r| known.end.min(r.row as f64));
            let hit = (lane.roof).and_then(|r| bodies.iter().find(|b| b.id == r.body));
            let dry = |x: i64, row: i64| hit.is_some_and(|b| b.in_room(x, row));
            lane.end = (lane.end).min(surface_over(world, dry, &x_of, stops, from));
        }
        true
    }

    /// The drops that have hit a body since the last tick, `missed` ticks ago, leave a splash that stays on it.
    ///
    /// A drop has just hit if it is past the roof now and wasn't past where the roof was then. So a roof rising into
    /// the rain catches more of it, and one that falls faster than the rain none at all.
    fn land(&mut self, missed: u64) {
        let now = self.now;
        self.riding
            .retain(|r| now.time.saturating_sub(r.since) < SPLASH_TICKS as u64);
        let before_landing = self.riding.len();
        for lane in &self.lanes {
            let Some(hit) = lane.roof.filter(|h| (h.row as f64) < lane.end) else {
                continue;
            };
            let known = &mut self.ends[lane.number as usize];
            let last = std::mem::replace(&mut known.roof, (now.time, hit.row));
            let before = if last.0 + missed == now.time {
                last.1
            } else {
                hit.row
            };
            if missed == 0 || missed > MOST_MISSED_TICKS || hit.row as f64 <= lane.cloud {
                continue;
            }
            let row = hit.row as f64;
            let reach = |fall_px: f64| before as f64 + fall_px * missed as f64; // past this it had hit before
            for sheet in lane.sheets() {
                if lane.sheet_rows(&now, sheet, row).next() < Some(reach(sheet.fall_px)) {
                    self.riding.push(Riding {
                        hit,
                        since: now.time,
                        pour: sheet.pour,
                    });
                }
            }
            let drips = lane.drip_rows(&now, row, reach(DROPS.fall_px));
            self.riding.extend(drips.map(|_| Riding {
                hit,
                since: now.time,
                pour: false,
            }));
        }
        self.landed += (self.riding.len() - before_landing) as u64;
    }

    /// The rain for a frame between two ticks: the drops where they were, the bodies where they are drawn now.
    pub fn show_between(&mut self, bodies: &[Drawn]) {
        if !self.lanes.is_empty() || !self.riding.is_empty() {
            self.show(bodies, false);
        }
    }

    /// Put the rain of the lanes that pass by a body into [`Rain::drops`] and [`Rain::splashes`], after the open sky's,
    /// and the splashes on bodies. `fresh`: the lanes' roofs were found for these very bodies.
    fn show(&mut self, bodies: &[Drawn], fresh: bool) {
        let now = self.now;
        self.drops.truncate(self.open_sky.0);
        self.splashes.truncate(self.open_sky.1);
        for k in 0..self.lanes.len() {
            let lane = self.lanes[k];
            let roof = if fresh {
                lane.roof
            } else {
                lane.meets(&now, bodies)
            };
            self.fall(&lane, roof.map(|h| h.row as f64));
        }
        let on_ground = self.splashes.len();
        for r in &self.riding {
            let Some(body) = bodies.iter().find(|b| b.id == r.hit.body) else {
                continue; // gone, or out of view
            };
            if let Some((x, y)) = body.point_at(r.hit.above, r.hit.pixel) {
                self.splashes.push(Splash {
                    x,
                    y,
                    age: now.time.saturating_sub(r.since) as f64,
                    pour: r.pour,
                });
            }
        }
        self.on_bodies = self.splashes.len() - on_ground;
    }

    /// How many drops are drawn on a solid pixel of a body or under one, inside its outline (detector #37: always 0).
    pub fn inside(&self, bodies: &[Drawn]) -> usize {
        (bodies.iter())
            .map(|b| b.covered(self.drops.iter().map(|d| (d.x, d.y, d.lean))))
            .sum()
    }

    /// One lane's drops, and its splashes on the ground. `roof` is the row where a body is in its way.
    fn fall(&mut self, lane: &Lane, roof: Option<f64>) {
        let now = self.now;
        let view = now.view;
        let end = roof.map_or(lane.end, |r| r.min(lane.end));
        let on_ground = end == lane.end && end >= view.y0; // (what lands on a body is in `riding`)
        let mut add = |y: f64, fall_px: f64, looks: &dyn Fn() -> (i64, bool), pour: bool| {
            if y < end {
                if y > lane.cloud {
                    let (len, bright) = looks();
                    self.drops.push(Drop {
                        x: lane.x_at(&now, y.floor()),
                        y: y.floor(),
                        len,
                        bright,
                        pour,
                        lean: lane.lean,
                    });
                }
            } else if on_ground {
                self.splashes.push(Splash {
                    x: lane.x_at(&now, end).floor() as i64,
                    y: end as i64 - 1,
                    age: (y - end) / fall_px,
                    pour,
                });
            }
        };
        let length =
            |(least, most): (i64, i64), die: f64| least + (die * (most - least) as f64) as i64;
        for sheet in lane.sheets() {
            let dice = |k: i64| hash01(now.seed, lane.number, sheet.dice + k);
            let last = view.y1.min(end + SPLASH_TICKS * sheet.fall_px);
            for y in lane
                .sheet_rows(&now, sheet, view.y0)
                .take_while(|&y| y < last)
            {
                let looks = || (length(sheet.len, dice(5)), dice(6) < sheet.bright);
                add(y, sheet.fall_px, &looks, sheet.pour);
            }
        }
        let last = view.y1.min(end + SPLASH_TICKS * DROPS.fall_px);
        for (y, die) in lane.drip_rows(&now, view.y0, last) {
            // (One die for both: a longer drip isn't likelier to be a bright one, whichever half it is in.)
            let looks = || (length(DRIP_LEN, die * 2.0 % 1.0), die < DRIP_BRIGHT);
            add(y, DROPS.fall_px, &looks, false);
        }
    }
}

impl Lane {
    /// Where the lane is on row `y`.
    fn x_at(&self, now: &Moment, y: f64) -> f64 {
        (self.n as f64 + self.at) * now.apart - (now.ground_y - y) * self.lean
    }

    /// The steady sheets of drops it has.
    fn sheets(&self) -> impl Iterator<Item = &'static Sheet> + use<> {
        let (drops, pour) = (self.drops, self.pour);
        drops
            .then_some(&DROPS)
            .into_iter()
            .chain(pour.then_some(&POUR))
    }

    /// The rows one sheet's drops are in, from the first at or below `top` on, without end.
    fn sheet_rows(
        &self,
        now: &Moment,
        sheet: &Sheet,
        top: f64,
    ) -> impl Iterator<Item = f64> + use<> {
        let dice = |k: i64| hash01(now.seed, self.number, sheet.dice + k);
        let gap = sheet.gap_px.0 + (sheet.gap_px.1 - sheet.gap_px.0) * dice(3);
        let fallen = now.time as f64 * sheet.fall_px + dice(4) * gap;
        let first = top + (fallen - top).rem_euclid(gap);
        std::iter::successors(Some(first), move |y| Some(y + gap))
    }

    /// The rows its drips are in between two rows, each with a die for its looks.
    fn drip_rows(
        &self,
        now: &Moment,
        top: f64,
        bottom: f64,
    ) -> impl Iterator<Item = (f64, f64)> + use<> {
        (self.drips).rows(now.time as f64 * DROPS.fall_px, top, bottom)
    }

    /// The first thing of a body in its way.
    fn meets(&self, now: &Moment, bodies: &[Drawn]) -> Option<Hit> {
        let from = self.from.max(self.cloud).floor() as i64;
        (bodies.iter())
            .filter(|b| b.near(self.x_at(now, b.middle_row()), self.lean, 1.0))
            .filter_map(|b| b.first_hit(|y| self.x_at(now, y), from))
            .min_by_key(|hit| hit.row)
    }
}

/// Where a lane that ended in row `end` ends now, if that is no more than [`NEARBY_PX`] away: a few pixels looked at
/// instead of the whole lane. None: it has to be followed again.
fn end_nearby(world: &World, x_of: &impl Fn(f64) -> f64, end: f64) -> Option<f64> {
    let stops = |row: i64| {
        let column = x_of(row as f64).floor() as i64;
        world.get(column, row) != sa_world::Material::Air
    };
    let end = end as i64;
    let now = if stops(end) {
        (end - NEARBY_PX..=end).rev().find(|&row| !stops(row - 1))
    } else {
        (end + 1..=end + NEARBY_PX).find(|&row| stops(row))
    };
    now.map(|row| row as f64)
}

/// For a lane by a body, stopped in row `stops`: the surface of the water over that, if there is any, or else `f64::MAX`.
///
/// WHY not the plain climb of [`lane_end`]: the sea reaches all the way through a hull in the world's own pixels, but
/// for a slit of air one px wide along the hull's edge, and a climb that comes to the slit takes it for the open air. So
/// here water up to [`SLIT_PX`] to either side or above counts as well. And the sea isn't in a boat's rooms, whatever the
/// world's pixels say there: `dry` = is this spot in a room of the body the lane ends on?
fn surface_over(
    world: &World,
    dry: impl Fn(i64, i64) -> bool,
    x_of: &impl Fn(f64) -> f64,
    stops: f64,
    from: f64,
) -> f64 {
    let wet = |row: i64| {
        let x = x_of(row as f64).floor() as i64;
        [0, -SLIT_PX, SLIT_PX]
            .iter()
            .any(|side| world.get(x + side, row) == sa_world::Material::Water)
            && !dry(x, row)
    };
    let stops = stops as i64;
    // (Two rows and not all of them: this is asked for every lane by a body on every tick.)
    let Some(mut row) = [stops - 1, stops - SLIT_PX].into_iter().find(|&r| wet(r)) else {
        return f64::MAX;
    };
    while row as f64 > from && wet(row - 1) {
        row -= 1;
    }
    row as f64
}

/// The row where a lane ends: its first solid or water pixel from row `from` down, or `to` if there is none.
fn lane_end(
    world: &World,
    map: &ShelterMap,
    x_of: &impl Fn(f64) -> f64,
    lean: f64,
    from: f64,
    to: f64,
) -> f64 {
    let (mut y, mut end) = (from, to);
    while y < to {
        // The lane stays in one pixel column for a few rows; the map finds a column's first solid pixel at once.
        let x = x_of(y);
        let column = x.floor();
        let left_of_it = if lean > 0.0 {
            column + 1.0 - x
        } else {
            x - column
        };
        let rows = (left_of_it / lean.abs().max(1e-6)).ceil().max(1.0);
        let next = (y + rows).min(to);
        if let Some(hit) = map.first_solid(column as i64, y as i64, next as i64) {
            end = hit as f64;
            break;
        }
        y = next;
    }
    // Water isn't in the map: from what stopped the lane, climb out of any water lying on it.
    let mut row = end as i64 - 1;
    while row as f64 > from
        && world.get(x_of(row as f64).floor() as i64, row) == sa_world::Material::Water
    {
        row -= 1;
    }
    (row + 1) as f64
}
