//! # Grass checks (Spike 1 M4, slice 4)
//!
//! **What it's for.** Grass is a picture each window makes for itself, so there is nothing in the world or a message to
//! check. Instead, in a script that asks about grass, the harness keeps the very same [`WindLooks`] a game window
//! keeps, for every client, looking at what that client's window would show (1280 × 720 at the scenario's zoom, on
//! their player). Scripts that don't ask about grass don't pay for it.
//!
//! ```text
//!   GrassLean(min_deg: 10, share: 90)             90% of the shoots in view lean at least 10 degrees with the wind
//!   GrassLean(max_deg: 2)                         every shoot is within 2 degrees of how it rests
//!   GrassLean(min_deg: 20, share: 50, near_px: 16)    … only those whose foot is within 16 px of the player's middle
//!   GrassRolls()                                  since the Mark, the pattern of who leans most slid downwind
//!   GrassSteps(max: 0)                            points moved on the last tick (0 = all at rest, costing nothing)
//!   GrassResets(max: 0)                           shoots that broke (detector #26 fires too)
//!   WindAgrees(client: 1)                         a guest's own wind is the server's, bit for bit, shelter included
//!   RainInside(max: 0)                            drops drawn in or under a ship or piece so far (#37 fires too; slice 4c)
//!   RainOnBodies(min: 50)                         drops that landed on ships and pieces since the Mark
//!   RainDrops(min: 1, max: 20)                    drops in view, on average over the ticks since the Mark
//!   SplashPeak(min: 250, min_wide: 80)            the most drops of water in the air at once since the Mark (fix run 22)
//! ```

use crate::{Check, Script, Step, net};
use sa_client::grass::ViewRect;
use sa_client::look::Look;
use sa_client::session::Session;
use sa_client::weather_looks::{LookChoices, Spray, WindLooks, WindSample};
use sa_server::{PLAYER_H, PLAYER_W};
use std::collections::VecDeque;

/// Lean patterns are kept this many ticks apart, in stretches of this many px, for this many each side of the player.
const PATTERN_TICKS: u64 = 12;
const CELL_PX: f64 = 16.0;
const CELLS: usize = 24;
/// The furthest slide looked for (cells), and how far from the player's middle `WindAgrees` looks (px).
const MOST_SLIDE: i64 = 5;
const SPOTS: [(f64, f64); 6] = [
    (0.0, 0.0),
    (0.0, -300.0),
    (-120.0, 12.0),
    (90.0, -10.0),
    (-330.0, 16.0),
    (0.0, 80.0),
];

/// One place the server was asked about: x, y and its wind there.
type Spot = (f64, f64, WindSample);

/// One window's rain since the last `Mark`.
#[derive(Clone, Copy, Default)]
struct RainSince {
    ticks: u64,
    drops: u64,
    landed: u64,
    /// Fix run 22: the tick with the most drops of water in the air, and the most of the window's own on any tick.
    splash: SplashTick,
    extra: u64,
}

/// The drops of water in the air on one tick: all of them, the window's own among them, and how far apart (px).
#[derive(Clone, Copy, Default)]
struct SplashTick {
    drops: u64,
    own: u64,
    wide: f64,
}

impl RainSince {
    /// Count this tick's drops of water, the server's and the window's own.
    fn see_splash(&mut self, s: &Session, look: &WindLooks) {
        let water = |cell: u8| sa_world::Material::from_u8(cell) == sa_world::Material::Water;
        let real = (s.particles.iter()).filter(|d| water(d.cell));
        let own = look.spray.drops.len() as u64;
        self.extra = self.extra.max(own);
        let drops = real.clone().count() as u64 + own;
        if drops > self.splash.drops {
            let xs = (real.map(|d| d.x as f64)).chain(look.spray.drops.iter().map(|d| d.x));
            let width = s.world.size().width_px() as f64;
            self.splash = SplashTick {
                drops,
                own,
                wide: Spray::spread(xs, s.me().x, width),
            };
        }
    }
}

/// The grass of every client's window, in a script that asks about it.
#[derive(Default)]
pub(crate) struct GrassWatch {
    /// None = this script doesn't ask.
    looks: Option<Vec<WindLooks>>,
    /// Client 0's lean patterns since the mark, each with the wind's direction.
    patterns: Vec<(Vec<f64>, f64)>,
    ticks: u64,
    /// Slice 4c, per client: ticks and drops in view (added up) since the mark, and the drops landed on bodies by then.
    rain: Vec<RainSince>,
    /// The server's wind at [`SPOTS`] on its latest ticks: a guest's window may be a few behind.
    server: VecDeque<(u64, Vec<Spot>)>,
}

/// `GrassLean`'s defaults: leaning however far, every shoot.
pub(crate) fn any_lean() -> f64 {
    180.0
}
pub(crate) fn all_of_them() -> f64 {
    100.0
}
/// `RainOnBodies`' default: no upper limit.
pub(crate) fn any_number() -> u64 {
    u64::MAX
}

/// Is this one of the checks here?
pub(crate) fn is_grass(c: &Check) -> bool {
    matches!(
        c,
        Check::GrassLean { .. }
            | Check::GrassRolls { .. }
            | Check::GrassSteps { .. }
            | Check::GrassResets { .. }
            | Check::WindAgrees { .. }
            | Check::RainInside { .. }
            | Check::RainOnBodies { .. }
            | Check::SplashPeak { .. }
            | Check::RainDrops { .. }
    )
}

/// The middle of client `s`'s player.
fn middle(s: &Session) -> (f64, f64) {
    let me = s.me();
    (me.x + PLAYER_W as f64 / 2.0, me.y + PLAYER_H as f64 / 2.0)
}

impl GrassWatch {
    pub(crate) fn new(script: &Script) -> GrassWatch {
        let asks = script.steps.iter().any(|s| match s {
            Step::Check(c) | Step::WaitUntil(c, _) => is_grass(c),
            _ => false,
        });
        GrassWatch {
            looks: asks.then(Vec::new),
            ..Default::default()
        }
    }

    /// A `Mark`: patterns and rain count from here.
    pub(crate) fn mark(&mut self) {
        self.patterns.clear();
        for (since, looks) in self.rain.iter_mut().zip(self.looks.iter().flatten()) {
            *since = RainSince {
                landed: looks.rain.landed,
                ..RainSince::default()
            };
        }
    }

    /// After every tick: every window's grass and rain. Returns how many shoots have broken so far, and how many drops
    /// were drawn inside a body, in all windows.
    pub(crate) fn observe(&mut self, host: &mut Session, guests: &mut net::Guests) -> (u64, u64) {
        let Some(looks) = &mut self.looks else {
            return (0, 0);
        };
        looks.resize_with(guests.count() + 1, WindLooks::default);
        self.rain.resize(looks.len(), RainSince::default());
        let choices = LookChoices::default();
        for (c, look) in looks.iter_mut().enumerate() {
            let s = match c {
                0 => &mut *host,
                _ => match guests.get_mut(c as u32) {
                    Some(g) => g,
                    None => continue,
                },
            };
            let zoom = s.scenario.zoom.max(0.5) as f64;
            let (x, y) = middle(s);
            let (w, h) = (640.0 / zoom, 360.0 / zoom);
            let view = ViewRect {
                x0: x - w,
                y0: y - h,
                x1: x + w,
                y1: y + h,
            };
            look.follow(s, view, &choices, &Look::default());
            self.rain[c].ticks += 1;
            self.rain[c].drops += look.rain.drops.len() as u64;
            self.rain[c].see_splash(s, look);
        }
        self.ticks += 1;
        if self.ticks.is_multiple_of(PATTERN_TICKS) {
            let blows = host.wind_seen().weather.base_px_s;
            self.patterns.push((pattern(&looks[0], host), blows));
        }
        let (x, y) = middle(host);
        let seen = (SPOTS.iter())
            .filter_map(|&(dx, dy)| Some((x + dx, y + dy, host.wind_from_player(dx, dy)?)))
            .collect();
        self.server.push_back((host.world_time(), seen));
        if self.server.len() > 60 {
            self.server.pop_front();
        }
        (looks.iter()).fold((0, 0), |(broken, inside), l| {
            (broken + l.grass.stats.resets, inside + l.rain_inside)
        })
    }

    /// Is `c` true now? With the line for the log.
    pub(crate) fn check(&self, c: &Check, host: &Session, guests: &net::Guests) -> (bool, String) {
        let client = match c {
            Check::GrassLean { client, .. }
            | Check::GrassRolls { client }
            | Check::GrassSteps { client, .. }
            | Check::GrassResets { client, .. }
            | Check::RainInside { client, .. }
            | Check::RainOnBodies { client, .. }
            | Check::RainDrops { client, .. }
            | Check::SplashPeak { client, .. }
            | Check::WindAgrees { client } => *client,
            _ => unreachable!("not a grass check: {c:?}"),
        };
        let who = match client {
            0 => Some(host),
            n => guests.get(n),
        };
        let looks = self.looks.as_ref().and_then(|l| l.get(client as usize));
        let (Some(s), Some(looks)) = (who, looks) else {
            return (false, format!("{c:?}: client {client} has no window yet"));
        };
        let stats = looks.grass.stats;
        let since = self.rain.get(client as usize).copied().unwrap_or_default();
        match c {
            Check::RainInside { max, .. } => (
                looks.rain_inside <= *max,
                format!(
                    "RainInside at most {max} (client {client}): {} drops drawn in or under a body so far",
                    looks.rain_inside
                ),
            ),
            Check::RainOnBodies { min, max, .. } => {
                let landed = looks.rain.landed.saturating_sub(since.landed);
                (
                    (*min..=*max).contains(&landed),
                    format!(
                        "RainOnBodies {min}..{max} (client {client}): {landed} drops landed on ships and pieces since the mark"
                    ),
                )
            }
            Check::SplashPeak {
                min,
                min_wide,
                max_extra,
                ..
            } => {
                let p = since.splash;
                (
                    p.drops >= *min && p.wide >= *min_wide && since.extra <= *max_extra,
                    format!(
                        "SplashPeak at least {min} drops, {min_wide} px wide (client {client}): {} drops of water in the air at once since the mark, {:.0} px wide, {} of them the window's own; {} of those at most",
                        p.drops, p.wide, p.own, since.extra
                    ),
                )
            }
            Check::RainDrops { min, max, .. } => {
                let mean = since.drops as f64 / since.ticks.max(1) as f64;
                (
                    since.ticks > 0 && (*min..=*max).contains(&mean),
                    format!(
                        "RainDrops {min}..{max} (client {client}): {mean:.1} in view on average over {} ticks",
                        since.ticks
                    ),
                )
            }
            Check::GrassLean {
                min_deg,
                max_deg,
                share,
                near_px,
                ..
            } => lean(looks, s, (*min_deg, *max_deg), *share, *near_px),
            Check::GrassRolls { .. } => self.rolls(client),
            Check::GrassSteps { min, max, .. } => (
                (*min..=*max).contains(&stats.node_steps),
                format!(
                    "GrassSteps {min}..{max} (client {client}): {} points moved, {} of {} shoots, {} looks at the wind",
                    stats.node_steps, stats.moved, stats.shoots, stats.wind_looks
                ),
            ),
            Check::GrassResets { max, .. } => (
                stats.resets <= *max && stats.shoots > 0,
                format!(
                    "GrassResets at most {max} (client {client}): {} of {} shoots",
                    stats.resets, stats.shoots
                ),
            ),
            _ => self.agrees(client, s),
        }
    }

    /// `GrassRolls`: between one pattern and the next, which slide makes the old one look most like the new one?
    fn rolls(&self, client: u32) -> (bool, String) {
        if client != 0 {
            return (false, "GrassRolls only watches client 0".into());
        }
        // Each stretch against its own average: grass in a wall's shelter always leans less, and that never moves.
        let n = self.patterns.len().max(1) as f64;
        let usual: Vec<f64> = (0..CELLS)
            .map(|k| self.patterns.iter().map(|p| p.0[k]).sum::<f64>() / n)
            .collect();
        let gusts: Vec<(Vec<f64>, f64)> = (self.patterns.iter())
            .map(|(p, blows)| {
                let above = p.iter().zip(&usual).map(|(v, u)| v - u).collect();
                (above, *blows)
            })
            .collect();
        let mut slides = Vec::new();
        for pair in gusts.windows(2) {
            let ((old, blows), (new, _)) = (&pair[0], &pair[1]);
            let like = |by: i64| -> f64 {
                (MOST_SLIDE..new.len() as i64 - MOST_SLIDE)
                    .map(|k| (new[k as usize] - old[(k - by) as usize]).powi(2))
                    .sum()
            };
            let best = (-MOST_SLIDE..=MOST_SLIDE).min_by(|&a, &b| like(a).total_cmp(&like(b)));
            slides.push(best.unwrap_or(0) * blows.signum() as i64);
        }
        let with_it = slides.iter().filter(|&&s| s > 0).count();
        (
            slides.len() >= 5 && with_it * 4 >= slides.len() * 3,
            format!(
                "GrassRolls: in {with_it} of {} steps of {PATTERN_TICKS} ticks the lean's pattern slid downwind (stretches of {CELL_PX} px: {slides:?})",
                slides.len()
            ),
        )
    }

    /// `WindAgrees`: this window's wind at the spots the server was asked about on the same tick.
    fn agrees(&self, client: u32, s: &Session) -> (bool, String) {
        let field = s.own_wind();
        let Some((_, spots)) = self.server.iter().find(|(t, _)| *t == field.time) else {
            let why = format!(
                "WindAgrees(client {client}): no server tick {} seen",
                field.time
            );
            return (false, why);
        };
        let wrong: Vec<String> = (spots.iter())
            .filter(|(x, y, theirs)| field.at(*x, *y) != *theirs)
            .map(|(x, y, theirs)| {
                let ours = field.at(*x, *y);
                format!("({x:.0}, {y:.0}): {:.3} and not {:.3}", ours.vx, theirs.vx)
            })
            .collect();
        let sheltered = spots.iter().filter(|s| s.2.shelter < 1.0).count();
        (
            wrong.is_empty() && !spots.is_empty(),
            format!(
                "WindAgrees(client {client}): {} spots on tick {}, {sheltered} of them sheltered; differ: {wrong:?}",
                spots.len(),
                field.time
            ),
        )
    }
}

/// How far client 0's grass leans, averaged over stretches of [`CELL_PX`] fixed to the world round the player.
fn pattern(looks: &WindLooks, s: &Session) -> Vec<f64> {
    let width = s.world.size().width_px() as f64;
    let from = (middle(s).0 / CELL_PX).floor() * CELL_PX - CELLS as f64 / 2.0 * CELL_PX;
    let mut sum = vec![(0.0, 0); CELLS];
    for (x, _, _, lean) in looks.grass.leans() {
        let k = ((x as f64 - from).rem_euclid(width) / CELL_PX) as usize;
        if let Some(cell) = sum.get_mut(k) {
            cell.0 += lean;
            cell.1 += 1;
        }
    }
    sum.iter().map(|&(s, n)| s / n.max(1) as f64).collect()
}

/// `GrassLean`: with the wind (+) while one blows, whichever way in calm.
fn lean(
    looks: &WindLooks,
    s: &Session,
    (min, max): (f64, f64),
    share: f64,
    near_px: f64,
) -> (bool, String) {
    let width = s.world.size().width_px() as f64;
    let blows = s.wind_seen().weather.base_px_s;
    let x = middle(s).0;
    let leans: Vec<f64> = (looks.grass.leans())
        .filter(|l| {
            near_px <= 0.0 || sa_world::shortest_dx(x, l.0 as f64 + 0.5, width).abs() <= near_px
        })
        .map(|l| {
            if blows == 0.0 || near_px > 0.0 {
                l.3.abs()
            } else {
                l.3 * blows.signum()
            }
        })
        .collect();
    let n = leans.len();
    let good = leans.iter().filter(|l| (min..=max).contains(*l)).count();
    let part = 100.0 * good as f64 / n.max(1) as f64;
    let mean = leans.iter().sum::<f64>() / n.max(1) as f64;
    (
        n > 0 && part >= share,
        format!(
            "GrassLean {min}..{max} degrees for {share}%: {part:.0}% of {n} shoots, {mean:.1} on average"
        ),
    )
}
