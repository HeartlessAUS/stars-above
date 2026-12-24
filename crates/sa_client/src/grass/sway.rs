//! # How one grass shoot moves
//!
//! **What it's for.** A shoot is a chain of points: the first is stuck in the ground, the others are free. Every tick:
//!
//! ```text
//!   1. each point carries on as it was going, a little slower (Verlet: its speed is "where I am less where I was")
//!   2. the wind pushes it over, more the higher it is; its own spring pulls it back to how it stands at rest
//!   3. whoever is passing pushes it along, by how fast they go
//!   4. from the ground up, each point is put back at its proper distance from the one below (it can't stretch),
//!      and out of the ground and of a wall beside it
//! ```
//!
//! Prior art: Thomas Jakobsen, "Advanced Character Physics" (2001), the points and the fixed distances. He repeats
//! step 4 a few times, moving both ends; one pass from the ground up is enough here (a shoot has one free end) and
//! gives exact lengths.
//!
//! Everything is measured from the shoot's foot, x right and y UP, in pixels, so the planet's seam means nothing here.

use super::shoots::Wall;

/// The wind (px/s) that lays an average shoot over to about 45 degrees.
const BENDING_WIND: f32 = 100.0;
/// The most a wind can ask for (the tangent of the lean): about 72 degrees, so storm grass never lies in the ground.
const MOST_DRIVE: f32 = 3.0;
/// How fast a 16 px shoot swings by itself (swings a second); shorter ones are quicker. WHY not slower, which would
/// look softer: a storm's gust passes a shoot in half a second, and grass that can't follow it shows no wave at all.
const SWING_HZ: f32 = 2.1;
/// The share of its speed a point keeps each tick. Low enough to settle in a second or two, high enough to swing back
/// past upright after a knock.
const KEEP: f32 = 0.88;
/// The fastest a point may go (px a tick), whatever hits it.
const MOST_SPEED: f32 = 5.0;

/// One shoot's own numbers.
#[derive(Clone, Copy, Debug)]
pub struct Blade {
    pub len: f32,
    /// Where the tip hangs at rest (px sideways).
    pub rest: f32,
    /// How hard it springs (per tick, squared), from its length and its own dice.
    pub spring: f32,
    /// What stands beside it: left, right.
    pub walls: [Wall; 2],
}

/// How springy a shoot this long is; `own` is its share from the dice.
pub fn spring_of(len: f32, own: f32) -> f32 {
    let hz = SWING_HZ * (16.0 / len.max(1.0)).sqrt().min(2.6);
    let turn = std::f32::consts::TAU * hz / 60.0;
    turn * turn * own
}

/// How far over a wind of `speed` px/s (+ = right) pushes grass (the tangent of its lean at half height). WHY not
/// simply in step with the wind: drag grows with its square, and that is what makes a gust stand out as a wave; the
/// part that is in step keeps a breeze visible.
pub fn drive_of(speed: f32) -> f32 {
    let w = speed / BENDING_WIND;
    (w * (0.35 + 0.5 * w.abs())).clamp(-MOST_DRIVE, MOST_DRIVE)
}

impl Blade {
    /// Where point `t` (0 = foot, 1 = tip) wants to be: its rest shape, plus what the wind asks of it. The top is bent
    /// more than the foot.
    fn wants(&self, t: f32, drive: f32, stiffness: f32) -> [f32; 2] {
        let h = self.len * t;
        let bend = drive * (0.5 + 0.8 * t) / stiffness.max(0.05);
        [self.rest * t * t + h * bend.clamp(-6.0, 6.0), h]
    }

    /// Put the points `now` (foot left out) where they'd end up in a steady wind.
    pub fn settle(&self, now: &mut [[f32; 2]], drive: f32, stiffness: f32) {
        let n = now.len() as f32;
        for (j, p) in now.iter_mut().enumerate() {
            *p = self.wants((j + 1) as f32 / n, drive, stiffness);
        }
        self.keep_shape(now);
    }

    /// One tick (see the file header). `now` and `before` are the points without the foot; `push` is whoever is
    /// passing. Returns how far the liveliest point moved (px); None = something wasn't a number: it was stood up again.
    pub fn step(
        &self,
        now: &mut [[f32; 2]],
        before: &mut [[f32; 2]],
        drive: f32,
        stiffness: f32,
        mut push: impl FnMut(&mut [f32; 2]),
    ) -> Option<f32> {
        let n = now.len() as f32;
        // The spring itself is `spring × stiffness`; the wind's part must not grow with the stiffness, so that a
        // stiffer shoot leans less.
        let pull = self.spring * stiffness;
        for (j, (p, old)) in now.iter_mut().zip(before.iter_mut()).enumerate() {
            let t = (j + 1) as f32 / n;
            let want = self.wants(t, drive, 1.0);
            let still = self.wants(t, 0.0, 1.0);
            let was = *p;
            for k in 0..2 {
                let speed = ((p[k] - old[k]) * KEEP).clamp(-MOST_SPEED, MOST_SPEED);
                p[k] += speed + self.spring * (want[k] - still[k]) + pull * (still[k] - p[k]);
            }
            push(p);
            *old = was;
        }
        // Looked at before step 4, which would quietly turn "not a number" into an upright shoot.
        let sound = now.iter().flatten().all(|v| v.is_finite());
        self.keep_shape(now);
        let mut most = 0.0f32;
        for (p, old) in now.iter().zip(before.iter()) {
            most = most.max((p[0] - old[0]).abs().max((p[1] - old[1]).abs()));
        }
        let sound = sound
            && (now.iter()).all(|p| p[0].abs() <= self.len + 1.0 && p[1].abs() <= self.len + 1.0);
        if !sound {
            self.settle(now, 0.0, 1.0);
            before.copy_from_slice(now);
            return None;
        }
        Some(most)
    }

    /// Step 4: every point at its proper distance from the one below, above the ground, clear of the walls.
    fn keep_shape(&self, now: &mut [[f32; 2]]) {
        let part = self.len / now.len() as f32;
        let mut foot = [0.0f32, 0.0];
        for p in now.iter_mut() {
            let (dx, dy) = (p[0] - foot[0], p[1] - foot[1]);
            let d = (dx * dx + dy * dy).sqrt();
            *p = if d > 1e-4 {
                [foot[0] + dx * part / d, foot[1] + dy * part / d]
            } else {
                [foot[0], foot[1] + part]
            };
            p[1] = p[1].max(0.5);
            let [left, right] = self.walls;
            if p[0] < -left.free && p[1] < left.tall {
                p[0] = -left.free;
            } else if p[0] > right.free && p[1] < right.tall {
                p[0] = right.free;
            }
            foot = *p;
        }
    }

    /// How far the shoot leans from how it stands at rest (degrees, + = right).
    pub fn lean_deg(&self, tip: [f32; 2]) -> f32 {
        (tip[0].atan2(tip[1].max(0.01)) - self.rest.atan2(self.len)).to_degrees()
    }
}

/// Something passing through the grass: a box with a speed. Measured in the grass patch's own pixels, y DOWN.
#[derive(Clone, Copy, Debug)]
pub struct Passing {
    /// Its middle, and half its size.
    pub x: f32,
    pub y: f32,
    pub half_w: f32,
    pub half_h: f32,
    /// Its speed (px a tick).
    pub vx: f32,
    pub speed: f32,
}

/// Grass this close beside something passing is stirred too (px).
pub const BRUSH_PX: f32 = 5.0;
/// Slower than this sideways (px a tick) it isn't going anywhere: grass is parted to the nearer side instead.
const SLOW: f32 = 0.15;

impl Passing {
    /// Push point `p` of a shoot whose foot is at (`x`, `y`) (this patch's pixels, y down). Grass is carried along by
    /// how fast the thing goes (`knock` × that); something standing still only parts it, slowly.
    pub fn push(&self, p: &mut [f32; 2], (x, y): (f32, f32), knock: f32) {
        let dx = x + p[0] - self.x;
        let dy = y - p[1] - self.y;
        if dy.abs() > self.half_h + 1.0 || dx.abs() > self.half_w + BRUSH_PX {
            return;
        }
        let way = if self.vx.abs() > SLOW { self.vx } else { dx };
        let way = if way < 0.0 { -1.0 } else { 1.0 };
        let outside = dx.abs() - self.half_w;
        if outside > 0.0 {
            p[0] += way * 0.3 * self.speed * knock * (1.0 - outside / BRUSH_PX);
        } else {
            let room = self.half_w - dx * way; // to the side it's being pushed out of
            p[0] += way * (0.15 + 1.6 * self.speed * knock).min(room.max(0.0));
        }
    }
}
