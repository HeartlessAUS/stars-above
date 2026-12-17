//! # The ring: orbit maths, engine-free (Spike 1 M1, plan G-0022 part A1)
//!
//! **What it's for.** Our planet is a strip that wraps round. Seen from far away it's a **ring**: radius R = the
//! world's width ÷ 2π. A piece h px above the average ground is r = R + h from the planet's middle (below the average
//! ground r stays R: the ring is "flat" there, see WHY below). Everything about orbits is worked out here in plain
//! f64 maths at the game's 60 Hz tick, copied from experiment `spikes/001-orbit-feel` (its 7 tests moved here too,
//! names kept, in `ring/tests.rs`). Nothing here knows about Rapier, pixels or drawing:
//! - [`Ring::gravity`]: steady up to the hold height, then fading (distance², straight line, or never ⚠);
//! - [`Ring::l_of`] / [`Ring::vx_of`]: a piece's **stored angular momentum** L = r² vx ÷ R and back. WHY stored:
//!   experiment 1 showed that working the sideways slow-down out as a plain force each tick loses 162 px of height in
//!   two minutes, while keeping L and deriving the speed from it loses none;
//! - [`Ring::ring_push`]: going sideways fast pushes you up by L² ÷ r³ (what keeps an orbit up);
//! - [`Ring::apsides`], [`Ring::kepler_period`], [`Ring::circular_vx`], [`Ring::orbit_through`]: the orbit a piece
//!   is on, for the harness, the F5 "put my ship in orbit" button and (slice D) the path line;
//! - [`Ring::predict`]: the path ahead, flown with stored L at 60 Hz (no air, no thrust).
//!
//! ```text
//!        h (up)                             r = R + max(h, 0)
//!         │      ╭───── apo (highest) ─────╮         gravity(h) = g0                     h ≤ hold
//!         │     ╱                           ╲                   = g0 × ((R + hold) ÷ r)²  above (distance²)
//!   hold ─┼────╱── gravity fades above ──────╲─      ring push  = L² ÷ r³               (up)
//!         │   ╰──────── peri (lowest) ───────╯       ground speed vx = L × R ÷ r²
//!    0 ───┴──── average ground ─────────────────     L changes only when something pushes sideways
//! ```
//!
//! "vx" is always the speed OVER THE GROUND (px/s along the strip), which is what the screen shows and what Rapier
//! stores; the true speed round the ring is vx × r ÷ R.
//!
//! WHY the ring is flat below the average ground: the world reaches 1,434 px below the average ground, deeper than R
//! (1,304 px), so r = R + h would reach zero in deep caves. Nothing goes fast down there.
//!
//! **Same answer on every PC (outside review P-05, rule 1).** A client works some of this out itself and is never
//! sent the answer (the path line and flight numbers from [`Ring::predict`], slice D), so a host and a guest must get
//! the same bits. Everything here therefore uses only + − × ÷, `sqrt` and whole numbers, which IEEE 754 makes exact
//! the same everywhere: squares and cubes are written as products ([`sq`], [`cube`]), never `powi`/`powf`, and no
//! sin, cos, exp or atan2 (their last bit can differ between maths libraries). `TAU` is a constant, not worked out.
//! Server-only physics (`physics/ring.rs`) may use anything: its answers are sent.

use sa_world::{WorldSize, average_ground_y};
use std::f64::consts::TAU;

#[cfg(test)]
mod tests;

/// x² as a plain product (see "Same answer on every PC" in the file header).
fn sq(x: f64) -> f64 {
    x * x
}

/// x³ as plain products (see "Same answer on every PC" in the file header).
fn cube(x: f64) -> f64 {
    x * x * x
}

/// One server tick in seconds (the game's fixed 60 Hz, `crate::TICK_DT`).
pub const DT: f64 = crate::TICK_DT;

/// The planet's shape, from its world size: where the average ground is and the ring's radius. Kept in `Tuning` (not
/// saved: it always comes from the world), so `gravity_px_at(y)` needs only the height. The server sets it on every
/// new or loaded world; a guest sets it after decoding the host's `Tuning`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanetShape {
    /// The average ground's y (world px, y down): 614.4 on the Spike 0 planet.
    pub ground_y_px: f64,
    /// The ring's radius R (px): the world's width ÷ 2π, 1,303.8 on the Spike 0 planet.
    pub ring_r_px: f64,
}

impl PlanetShape {
    /// The shape of a world this size.
    pub fn of(size: WorldSize) -> PlanetShape {
        PlanetShape {
            ground_y_px: average_ground_y(size),
            ring_r_px: size.width_px() as f64 / TAU,
        }
    }
}

impl Default for PlanetShape {
    /// The Spike 0 planet (8,192 × 2,048 px), the only world size the game makes today.
    fn default() -> Self {
        PlanetShape::of(WorldSize::SPIKE0)
    }
}

/// How gravity fades above the hold height (the setting `space.gravity_fade`, with its number).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fade {
    /// g0 × ((R + hold) ÷ (R + h))²: a real planet; orbits are Kepler ellipses.
    DistanceSquared,
    /// A straight line from g0 at the hold height to 0 this many px above it.
    Straight(f64),
    /// ⚠ The same pull at every height (Spike 0): no orbits, no escape.
    Never,
}

/// The planet as orbit maths sees it: its ring and its gravity. All heights are px above the average ground (up +),
/// all speeds px/s, L in px²/s (per unit mass).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    /// The ring's radius R (px).
    pub r: f64,
    /// The average ground's y (world px, y down), where h = 0.
    pub ground_y: f64,
    /// Gravity up to the hold height (px/s², pulling down): 1 g × the planet's g.
    pub g0: f64,
    /// Height where gravity starts to fade (px above the average ground).
    pub hold: f64,
    /// How it fades above the hold height.
    pub fade: Fade,
}

/// A point body over the strip, for predicting paths and for tests: x along the strip (px), h up (px), vh up (px/s),
/// vx over the ground (px/s), l its stored angular momentum (kept in step with vx).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Body {
    pub x: f64,
    pub h: f64,
    pub vh: f64,
    pub vx: f64,
    pub l: f64,
}

/// How the sideways (Coriolis) part of a tick is done. The game always uses `StoredL`; `Coriolis` is kept for the
/// tests that prove a plain force fails the 1% check (experiment 1's finding 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Method {
    /// Keep L; derive the ground speed from it every tick (R-0010's recommendation; what the game does).
    StoredL,
    /// A plain Coriolis force at 60 Hz, split into this many substeps (1 = a force applied once a tick).
    Coriolis(u32),
}

impl Ring {
    /// A ring for this planet shape with this gravity.
    pub fn new(shape: PlanetShape, g0: f64, hold: f64, fade: Fade) -> Ring {
        Ring {
            r: shape.ring_r_px,
            ground_y: shape.ground_y_px,
            g0,
            hold,
            fade,
        }
    }

    /// The Spike 0 planet at 1 g (900 px/s²) with this hold height and distance² fading (the experiment's planet).
    pub fn spike0(hold: f64) -> Ring {
        Ring::new(PlanetShape::default(), 900.0, hold, Fade::DistanceSquared)
    }

    /// Once round the planet (px): the world's width.
    pub fn width(&self) -> f64 {
        TAU * self.r
    }

    /// Height above the average ground (px, up +) of world y (px, down +).
    pub fn height(&self, y: f64) -> f64 {
        self.ground_y - y
    }

    /// World y (px, down +) of a height above the average ground.
    pub fn y_at(&self, h: f64) -> f64 {
        self.ground_y - h
    }

    /// Distance from the planet's middle at height h: R + h, but never less than R (flat below the average ground).
    pub fn radius(&self, h: f64) -> f64 {
        self.r + h.max(0.0)
    }

    /// "GM" of the distance² fade: g0 × (R + hold)², so gravity is continuous at the hold height.
    pub fn gm(&self) -> f64 {
        self.g0 * sq(self.r + self.hold.max(0.0))
    }

    /// Gravity (px/s², pulling down) at height h. Exactly `g0` at and below the hold height (so Spike 0's numbers,
    /// which never fly that high, stay bit for bit the same).
    pub fn gravity(&self, h: f64) -> f64 {
        if h <= self.hold {
            return self.g0;
        }
        match self.fade {
            Fade::DistanceSquared => self.gm() / sq(self.radius(h)),
            Fade::Straight(fade_px) => {
                self.g0 * (1.0 - (h - self.hold) / fade_px.max(1.0)).max(0.0)
            }
            Fade::Never => self.g0,
        }
    }

    /// Gravity at world y (the one function `Tuning::gravity_px_at` asks).
    pub fn gravity_at_y(&self, y: f64) -> f64 {
        self.gravity(self.height(y))
    }

    /// Potential energy per unit mass at height h: 0 infinitely far away for the fading shapes (so a negative total
    /// energy means bound in orbit), continuous everywhere. "Never fades" has no such zero: g0 × (h − hold).
    pub fn potential(&self, h: f64) -> f64 {
        let at_hold = match self.fade {
            Fade::DistanceSquared => -self.gm() / (self.r + self.hold.max(0.0)),
            Fade::Straight(f) => -self.g0 * f.max(1.0) / 2.0,
            Fade::Never => 0.0,
        };
        if h <= self.hold {
            return at_hold + self.g0 * (h - self.hold);
        }
        let d = h - self.hold;
        match self.fade {
            Fade::DistanceSquared => -self.gm() / self.radius(h),
            Fade::Straight(f) => at_hold + self.g0 * (d.min(f) - sq(d.min(f)) / (2.0 * f.max(1.0))),
            Fade::Never => self.g0 * d,
        }
    }

    /// Angular momentum per unit mass of ground speed vx at height h: L = r² vx ÷ R.
    pub fn l_of(&self, h: f64, vx: f64) -> f64 {
        sq(self.radius(h)) * vx / self.r
    }

    /// Ground speed from angular momentum l at height h: vx = L × R ÷ r².
    pub fn vx_of(&self, h: f64, l: f64) -> f64 {
        l * self.r / sq(self.radius(h))
    }

    /// The ring push (px/s², UP) on a piece with angular momentum l at height h: L² ÷ r³, which is vx² × r ÷ R²
    /// written with L. It's what holds an orbit up.
    pub fn ring_push(&self, h: f64, l: f64) -> f64 {
        l * l / cube(self.radius(h))
    }

    /// The effective potential: the sideways motion's energy (it only depends on height, because L is kept) plus the
    /// potential. Its bottom is the circular orbit for this L.
    fn u_eff(&self, h: f64, l: f64) -> f64 {
        l * l / (2.0 * sq(self.radius(h))) + self.potential(h)
    }

    /// Energy per unit mass: up/down motion plus the effective potential. Stays the same on a coasting orbit.
    pub fn energy(&self, h: f64, vh: f64, l: f64) -> f64 {
        0.5 * vh * vh + self.u_eff(h, l)
    }

    /// Ground speed (px/s) of a circular orbit at height h: vx² r ÷ R² = g(h).
    pub fn circular_vx(&self, h: f64) -> f64 {
        self.r * (self.gravity(h) / self.radius(h)).sqrt()
    }

    /// Seconds once round the planet on the circular orbit at height h.
    pub fn circular_lap(&self, h: f64) -> f64 {
        self.width() / self.circular_vx(h)
    }

    /// Kepler's period (s) of an orbit whose lowest and highest points are both above the hold height (distance²
    /// fading only; it's what an orbit's lap time should be).
    pub fn kepler_period(&self, peri: f64, apo: f64) -> f64 {
        let a = self.r + (peri + apo) / 2.0;
        TAU * (cube(a) / self.gm()).sqrt()
    }

    /// Escape speed (true speed round the ring, px/s) at height h. Meaningless with "never fades" (nothing escapes).
    pub fn escape_speed(&self, h: f64) -> f64 {
        (-2.0 * self.potential(h)).sqrt()
    }

    /// The lowest and highest heights of the coasting orbit through (h, vh, l); None = it escapes. A lowest point at
    /// or below 0 means it reaches the ground; at −R, that it falls straight in.
    ///
    /// WHY this shape of search: above the ground the effective potential has one bottom (the circular orbit), with
    /// the lowest point on its inner side and the highest on its outer side. Below the average ground the ring is
    /// flat, so there's no centrifugal barrier there: the potential just keeps falling, and an orbit that reaches the
    /// ground falls in.
    pub fn apsides(&self, h: f64, vh: f64, l: f64) -> Option<(f64, f64)> {
        let e = self.energy(h, vh, l);
        let f = |x: f64| self.u_eff(x, l) - e;
        let (lo, hi) = (-self.r + 1e-6, 1e12);
        if f(hi) <= 0.0 {
            return None; // it escapes
        }
        let hc = self.bottom(l);
        let peri = if f(0.0) > 0.0 {
            bisect(f, 0.0, hc)
        } else if f(lo) < 0.0 {
            lo
        } else {
            bisect(f, lo, 0.0)
        };
        Some((peri, bisect(f, hc, hi)))
    }

    /// The bottom of the effective potential above the ground for angular momentum l (its circular orbit's height),
    /// or 0 if it only climbs from the ground up (too slow to orbit at all).
    fn bottom(&self, l: f64) -> f64 {
        let slope = |x: f64| self.gravity(x) - l * l / cube(self.radius(x));
        if slope(0.0) >= 0.0 {
            return 0.0;
        }
        // WHY a top for the straight-line fade: above where it reaches 0 the slope turns negative again (the
        // potential's top), so the bottom must lie below it.
        let top = match self.fade {
            Fade::Straight(f) => self.hold + f.max(1.0),
            _ => 1e12,
        };
        if slope(top) <= 0.0 {
            return top;
        }
        bisect(slope, 0.0, top)
    }

    /// The angular momentum of the orbit whose lowest point is `low` and highest `high` (px above the average
    /// ground, both above it), or None if there's no such orbit (`low` > `high`, or below the ground). `low ==
    /// high` = the circular orbit there. At its lowest point the piece moves over the ground at `vx_of(low, L)`.
    pub fn orbit_through(&self, low: f64, high: f64) -> Option<f64> {
        if low < 0.0 || high < low {
            return None;
        }
        if high - low < 1e-9 {
            return Some(self.l_of(low, self.circular_vx(low)));
        }
        // Both are turning points with the same energy: L²/(2 r_lo²) + Φ(lo) = L²/(2 r_hi²) + Φ(hi).
        let (r1, r2) = (self.radius(low), self.radius(high));
        let l2 = 2.0 * (self.potential(high) - self.potential(low)) / (1.0 / sq(r1) - 1.0 / sq(r2));
        (l2 > 0.0).then(|| l2.sqrt())
    }

    /// The path ahead of `b` for `seconds`, flown at 60 Hz with stored L and nothing pushing (no air, no thrust):
    /// every tick's state, in order. For the path line and the flight numbers (slice D).
    pub fn predict(&self, b: Body, seconds: f64) -> Vec<Body> {
        let ticks = (seconds / DT).round().max(0.0) as usize;
        let mut out = Vec::with_capacity(ticks);
        let mut now = b;
        for _ in 0..ticks {
            tick(self, &mut now, Method::StoredL, (0.0, 0.0), true);
            out.push(now);
        }
        out
    }
}

impl Body {
    /// A body at height h moving over the ground at vx, not climbing, with its L to match.
    pub fn at(ring: &Ring, h: f64, vx: f64) -> Body {
        Body {
            x: 0.0,
            h,
            vh: 0.0,
            vx,
            l: ring.l_of(h, vx),
        }
    }
}

/// One 60 Hz tick of `b`. `push` is a TRUE acceleration (px/s²: up, sideways). `scaled` (the setting
/// `space.sideways_push`): a sideways push changes the ground speed by push × R ÷ r (consistent with a real ring)
/// instead of by the raw push.
pub fn tick(ring: &Ring, b: &mut Body, m: Method, push: (f64, f64), scaled: bool) {
    match m {
        Method::StoredL => {
            let r = ring.radius(b.h);
            let ah = ring.ring_push(b.h, b.l) - ring.gravity(b.h) + push.0;
            b.vh += ah * DT;
            // A sideways push changes angular momentum: true push a at radius r → dL = r a dt.
            let dl = if scaled {
                r * push.1
            } else {
                r * r / ring.r * push.1
            };
            b.l += dl * DT;
            b.h += b.vh * DT;
            b.vx = ring.vx_of(b.h, b.l);
            b.x += b.vx * DT;
        }
        Method::Coriolis(n) => {
            let n = n.max(1);
            let dt = DT / n as f64;
            for _ in 0..n {
                let r = ring.radius(b.h);
                let ah = b.vx * b.vx * r / (ring.r * ring.r) - ring.gravity(b.h) + push.0;
                let side = if scaled { push.1 * ring.r / r } else { push.1 };
                let ax = -2.0 * b.vx * b.vh / r + side;
                b.vh += ah * dt;
                b.vx += ax * dt;
                b.h += b.vh * dt;
                b.x += b.vx * dt;
            }
            b.l = ring.l_of(b.h, b.vx);
        }
    }
}

/// Root of f between a and b (f(a) and f(b) on opposite sides of 0), by halving 80 times (to f64's precision).
fn bisect(f: impl Fn(f64) -> f64, mut a: f64, mut b: f64) -> f64 {
    let fa = f(a);
    for _ in 0..80 {
        let m = 0.5 * (a + b);
        if (f(m) > 0.0) == (fa > 0.0) {
            a = m;
        } else {
            b = m;
        }
    }
    0.5 * (a + b)
}
