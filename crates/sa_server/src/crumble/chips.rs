//! # Chips: a hard landing knocks pixels off a piece (M4 slice 3, G-0015)
//!
//! **What it's for.** When a falling piece lands hard, a few pixels on the side that hit fly off as particles:
//! the "debris" of a collapse. They land back in the grid as loose crumbs (rubble), so nothing is made or lost.
//!
//! ```text
//!   after each physics step (`settle.rs`, `after_physics`):
//!     impulse = mass (kg) × the speed it lost this tick (m/s), if it was moving faster than rest_speed before
//!     the hit's direction = the change of speed gravity didn't cause (it points AWAY from what was hit)
//!        │ impulse over chip_impulse?
//!        ▼
//!     how many: 1 just over the line, half of chip_max_px at twice the line, creeping up to chip_max_px
//!        │
//!        ▼
//!     which: outline pixels (an empty side) on the face towards the hit, the most "forward" first; a
//!            repeatable dice roll picks among the 3× nearest candidates so the chips look scattered
//!        │
//!        ▼
//!     they leave the bitmap (the piece gets a new collider and client copy, like `crush.rs`) and fly: the piece's
//!     own speed plus a bounce away from the hit (chip_speed_share × the speed lost), fanned out sideways
//! ```
//!
//! WHY measure the speed lost and not Rapier's contact forces: it needs no extra Rapier bookkeeping, works the same
//! with substeps, and "speed lost × mass" is what a hard landing IS. WHY only when it was moving: a piece lying
//! still is held up against gravity every tick, and a heavy slab's tiny jitter times its tonne of mass would chip it
//! away for ever (found by the slab-into-water test: it chipped 5,000 px into a heap under itself).

use super::Crumble;
use super::settle::{Impact, debris_byte};
use crate::particles::{BurstKind, Particle, Spawn, dice};
use crate::piece::{Bitmap, Pose};
use crate::tuning::Tuning;
use sa_world::MaterialTable;

/// Salt for the chips' dice (which candidates, how fast), so they don't line up with other random choices.
const CHIP_SALT: u64 = 0x0c41_9000;

impl Crumble {
    /// Knock chips off every piece in `impacts` (see the file header). Returns true if any piece lost pixels.
    pub(super) fn chip(&mut self, impacts: Vec<Impact>, table: &MaterialTable, t: &Tuning) -> bool {
        let mut any = false;
        for hit in impacts {
            let Some(p) = self.pieces.get(&hit.id) else {
                continue;
            };
            // M5: a body that never settles (a ship's hull, its crate) never chips either: the rule and its WHY are
            // `BodyKind::can_chip` (`crumble/kind.rs`).
            if !p.kind.can_chip() {
                continue;
            }
            let n = chip_count(
                hit.impulse,
                t.particles.chip_impulse,
                t.particles.chip_max_px,
            );
            let size = hit.dv.0.hypot(hit.dv.1);
            if n == 0 || size <= 0.0 {
                continue;
            }
            let away = (hit.dv.0 / size, hit.dv.1 / size); // the way the hit pushed the piece
            // Plan G-0045 slice 2: on a body with rooms, chips come off its OUTSIDE only (a pixel beside a room isn't
            // an edge: a chip thrown into a room would start inside the mask), and what they take goes through the
            // rooms' dig rule (`room_cuts`, `floating/body_settle.rs`).
            let rooms = self.rooms.get(&hit.id).map(|r| r.cells());
            let chosen = chip_pixels(
                &p.bitmap,
                rooms,
                p.pose.angle,
                (-away.0, -away.1),
                n,
                self.ticks ^ hit.id as u64,
            );
            if chosen.is_empty() {
                continue;
            }
            if rooms.is_some() {
                self.room_cuts.push((hit.id, chosen.clone()));
            }
            let (mut bitmap, pose, vel) = (p.bitmap.clone(), p.pose, (p.motion.vx, p.motion.vy));
            let kick = hit.lost * t.particles.chip_speed_share;
            let mut flying = Vec::with_capacity(chosen.len());
            for (i, &(lx, ly)) in chosen.iter().enumerate() {
                let cell = bitmap.get(lx, ly);
                bitmap.set(lx, ly, 0);
                let (wx, wy) = local_to_world(&bitmap, pose, lx, ly);
                let along = kick * (0.5 + 0.5 * dice(self.ticks, CHIP_SALT, lx, ly, i));
                let across = kick * (dice(self.ticks, CHIP_SALT ^ 1, lx, ly, i) - 0.5);
                // `away` and the direction square to it, (−away.y, away.x), make the fan.
                let vx = vel.0 + away.0 * along - away.1 * across;
                let vy = vel.1 + away.1 * along + away.0 * across;
                flying.push(Particle::new(debris_byte(cell), wx, wy, vx, vy));
            }
            self.stats.chipped_px += flying.len() as u64;
            self.spawns.push(Spawn {
                kind: BurstKind::Chip,
                particles: flying,
            });
            self.reshape(hit.id, bitmap, table, t.support.hold_px);
            any = true;
        }
        if any {
            self.rebuild_mask();
        }
        any
    }
}

/// How many pixels a landing with this `impulse` knocks off: 0 at or under `threshold`; 1 just over it; half of
/// `max` at twice the threshold; creeping up to `max` for very hard landings (max × (1 − threshold / impulse),
/// rounded up).
pub(super) fn chip_count(impulse: f64, threshold: f64, max: u32) -> usize {
    if max == 0 || impulse <= threshold {
        return 0;
    }
    let share = 1.0 - threshold.max(0.0) / impulse;
    ((max as f64 * share).ceil() as usize).clamp(1, max as usize)
}

/// Which `n` bitmap pixels chip off: outline pixels (one of their 4 sides empty) on the face towards `contact` (a
/// unit direction in WORLD coordinates, y down; the piece is turned by `angle`). The 3n most forward are the
/// candidates; a dice roll seeded by `seed` and the position picks n of them. Sorted, so the order repeats.
/// `rooms` (plan G-0045 slice 2: a body with rooms; its room pixels, the bitmap's size): a side that is a room pixel
/// doesn't count as empty, so only the outside's outline chips. None: exactly as before.
pub(super) fn chip_pixels(
    bitmap: &Bitmap,
    rooms: Option<&Bitmap>,
    angle: f64,
    contact: (f64, f64),
    n: usize,
    seed: u64,
) -> Vec<(i64, i64)> {
    // The contact direction in the bitmap's own frame: turned back by the piece's angle.
    let (s, c) = angle.sin_cos();
    let (dx, dy) = (
        contact.0 * c + contact.1 * s,
        -contact.0 * s + contact.1 * c,
    );
    let (hw, hh) = (bitmap.w as f64 / 2.0, bitmap.h as f64 / 2.0);
    let mut outline: Vec<(f64, i64, i64)> = Vec::new();
    for ly in 0..bitmap.h {
        for lx in 0..bitmap.w {
            if bitmap.get(lx, ly) == 0 {
                continue;
            }
            let edge = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(ox, oy)| {
                let (nx, ny) = (lx + ox, ly + oy);
                bitmap.get(nx, ny) == 0 && rooms.is_none_or(|r| r.get(nx, ny) == 0)
            });
            if edge {
                let forward = (lx as f64 + 0.5 - hw) * dx + (ly as f64 + 0.5 - hh) * dy;
                outline.push((forward, ly, lx));
            }
        }
    }
    outline.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.1, a.2).cmp(&(b.1, b.2))));
    outline.truncate(3 * n);
    outline.sort_by(|a, b| {
        let roll = |p: &(f64, i64, i64)| dice(seed, CHIP_SALT, p.2, p.1, 0);
        roll(a)
            .total_cmp(&roll(b))
            .then((a.1, a.2).cmp(&(b.1, b.2)))
    });
    let mut out: Vec<(i64, i64)> = outline
        .iter()
        .take(n)
        .map(|&(_, ly, lx)| (lx, ly))
        .collect();
    out.sort();
    out
}

/// The world position (px) of the centre of bitmap pixel (lx, ly) when the piece is at `pose`: turn the pixel's
/// offset from the bitmap's centre by the pose's angle (clockwise on screen) and add the pose's centre.
fn local_to_world(bitmap: &Bitmap, pose: Pose, lx: i64, ly: i64) -> (f64, f64) {
    let (u, v) = (
        lx as f64 + 0.5 - bitmap.w as f64 / 2.0,
        ly as f64 + 0.5 - bitmap.h as f64 / 2.0,
    );
    let (s, c) = pose.angle.sin_cos();
    (pose.x + u * c - v * s, pose.y + u * s + v * c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chip_count_grows_with_the_impact() {
        assert_eq!(chip_count(100.0, 400.0, 12), 0, "under the line");
        assert_eq!(chip_count(410.0, 400.0, 12), 1, "just over it");
        assert_eq!(chip_count(800.0, 400.0, 12), 6, "twice the line: half");
        assert_eq!(chip_count(1e9, 400.0, 12), 12, "never more than the most");
        assert_eq!(chip_count(1e9, 400.0, 0), 0, "0 = no chips");
    }

    #[test]
    fn chips_come_off_the_face_that_hit() {
        // A 16 × 8 solid piece, unturned, that hit the ground (the contact is straight down): chips come off its
        // bottom row. Turned upside down (180°), the same hit takes them off the bitmap's TOP row.
        let mut b = Bitmap::new(16, 8);
        for y in 0..8 {
            for x in 0..16 {
                b.set(x, y, 3);
            }
        }
        let chips = chip_pixels(&b, None, 0.0, (0.0, 1.0), 4, 7);
        assert_eq!(chips.len(), 4);
        assert!(chips.iter().all(|&(_, y)| y == 7), "{chips:?}");
        let flipped = chip_pixels(&b, None, std::f64::consts::PI, (0.0, 1.0), 4, 7);
        assert!(flipped.iter().all(|&(_, y)| y == 0), "{flipped:?}");
        // The same call gives the same chips (repeatable).
        assert_eq!(chips, chip_pixels(&b, None, 0.0, (0.0, 1.0), 4, 7));
        // A pixel's world position: the bitmap's top-left pixel of a piece centred at (100, 50).
        let pose = Pose {
            x: 100.0,
            y: 50.0,
            angle: 0.0,
        };
        assert_eq!(local_to_world(&b, pose, 0, 0), (92.5, 46.5));
    }
}
