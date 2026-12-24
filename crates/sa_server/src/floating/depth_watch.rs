//! # Floats at the wrong depth: the watch behind detector #15 (gravity everywhere S1, plan G-0049)
//!
//! **What it's for.** Hearty's F9 reports said ships "aren't affected by the gravity setting". With real physics a
//! floating body rests with (its weight ÷ the weight of the water its whole outline would push aside) under water:
//! planks 70 %, the test boat about 62 %, on every planet; with the ⚠ arcade model that share × g. If buoyancy ever
//! read a stale gravity, or 1 g where it should read the live one, a body would rest at the wrong depth. This watch
//! looks for exactly that, once a tick, and hands the worst one to the flight log and detector #15. **Watching only:
//! nothing here moves anything.**
//!
//! ```text
//!   every body the floating step found in water this tick (floating/buoyancy.rs)
//!     still for floating.depth_watch_still_s (2 s)?  afloat (nothing solid under it)?
//!     nobody touching it, no other piece against it, not a held-up unsinkable ship?
//!        │ yes
//!        ▼
//!   expected % = 100 × (its mass + its room water) ÷ FloatInfo::full_kg     (skip: 98 % or more, it sinks)
//!   off = | its share under water, averaged over the still spell − expected |  ──► the worst: FloatingStats::depth
//!        ──► flight log "floats at the wrong depth" / detector #15 at dev.float_depth_pts (25 points)
//! ```
//!
//! WHY only still bodies: a bobbing body is deeper and shallower than its rest depth by turns; at rest the two must
//! agree within a few points (measured: the boat 62.1 % vs 62.1 %, planks 69.9 % vs 70 %). WHY skip touched bodies: a
//! player standing on a deck or a stone lying on it adds weight the body's own mass doesn't know about.

use super::buoyancy::{FloatInfo, touches};
use crate::Server;
use crate::physics::FloatPlan;
use sa_world::{Behaviour, MaterialTable, World};
use std::collections::BTreeMap;

/// How far (px) a body's middle may move in one tick and still count as still (0.05 px a tick = 3 px/s).
const STILL_PX: f64 = 0.05;
/// How far (radians) it may turn in one tick and still count as still (0.002 a tick ≈ 7° a second).
const STILL_RAD: f64 = 0.002;
/// A body whose weight needs this share of its outline under water (or more) sinks or hangs awash: it isn't floating
/// at a depth, so it isn't compared.
const SINKS_PCT: f64 = 98.0;
/// The most a body may be tilted from level (or from a quarter turn: a square block on its side is level too) and
/// still be compared: 10° (see `watch_depths`).
const MAX_TILT_RAD: f64 = 10.0 * std::f64::consts::PI / 180.0;

/// How far `angle` (radians) is from the nearest quarter turn (0, 90°, 180°, 270°), radians, 0 to 45°.
fn tilt_off_level(angle: f64) -> f64 {
    let quarter = std::f64::consts::FRAC_PI_2;
    let r = angle.rem_euclid(quarter);
    r.min(quarter - r)
}

/// The worst floating body at the wrong depth this tick (all 0: none still, or every one where it should be).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DepthOff {
    /// Its piece id (0: none).
    pub id: u32,
    /// Its share under water now, percent (the server's own `FloatInfo::submerged_pct`).
    pub under_pct: f64,
    /// The share its weight says it should have under, percent (see the file header).
    pub expected_pct: f64,
}

impl DepthOff {
    /// How many percentage points it floats off where its weight says (0 with no body).
    pub fn off_pts(&self) -> f64 {
        if self.id == 0 {
            0.0
        } else {
            (self.under_pct - self.expected_pct).abs()
        }
    }
}

/// One body's stillness record between ticks: its y and angle last tick, the ticks in a row it has been still, and
/// its share under water averaged over those still ticks (percent). WHY an average: on the Moon the water round a
/// resting boat sloshes slowly, and its share under water read off the local waterline swings ±15 points tick to tick
/// while the boat itself doesn't move (measured); the average over the still spell is its real depth.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct StillFor {
    y: f64,
    angle: f64,
    ticks: u32,
    avg_under_pct: f64,
}

impl Server {
    /// The watch (see the file header), after every plan has its room water's weight in it. Updates each body's
    /// stillness and returns the worst body at the wrong depth.
    pub(crate) fn watch_depths(&mut self, plans: &BTreeMap<u32, FloatPlan>) -> DepthOff {
        let need = (self.tuning.floating.depth_watch_still_s.max(0.0) * 60.0).round() as u32;
        let boxes = self.player_world_boxes();
        let width = self.world.size().width_px();
        let held_up_ships = !self.tuning.floating.ships_can_sink;
        let ships: Vec<u32> = self.ships().iter().map(|s| s.id).collect();
        let mut still = BTreeMap::new();
        let mut worst = DepthOff::default();
        for (&id, info) in &self.floating.bodies {
            let Some(p) = self.crumble.pieces().get(&id) else {
                continue;
            };
            // The test bench (`test_path.rs`) holds the scenario's first ship where its path says, not where water
            // does: it never counts as still (and its stillness starts again when the bench lets go).
            let driven = self.floating.path.is_some() && ships.first() == Some(&id);
            let was = (!driven)
                .then(|| self.floating.depth_still.get(&id).copied())
                .flatten();
            let rec = still_step(was, p.pose.y, p.pose.angle, info.submerged_pct());
            still.insert(id, rec);
            let bounds = p.bounds();
            let crowded = (self.crumble.pieces().values())
                .any(|o| o.id != id && touches_box(bounds, o.bounds(), width));
            let touched = boxes.iter().any(|&b| touches(bounds, b, width));
            let held_up = held_up_ships && ships.contains(&id);
            // WHY level bodies only: a body tilted far off level (a planks block resting on a corner at 44°, in the
            // harbour's waves) has its share under water read off one waterline across a slanted outline, and it
            // swings 40-60 % round its weight's 70 % while the block doesn't move (measured, pillar-by-sinking-ship).
            let tilted = tilt_off_level(p.pose.angle) > MAX_TILT_RAD;
            if rec.ticks < need || !info.afloat || crowded || touched || held_up || driven || tilted
            {
                continue;
            }
            // Last (the dearest tests): a body against the world's ground (a quay wall it rests on with friction, sand
            // or crumbs lying on it) is held by more than water, so its depth says nothing about its buoyancy. And a
            // body ASLEEP is out of the physics: it stays wherever it fell asleep even if the water round it later
            // drops (measured: a tilted planks block asleep 43 % under where its weight says 70 %, in harbour-soak and
            // pillar-by-sinking-ship; a finding for later). A gravity change wakes sleepers (`gravity_change.rs`), so
            // a stale gravity still shows here while the body settles again.
            if touches_world(&p.footprint, &self.world, &self.materials) {
                continue;
            }
            let Some(physics) = self.crumble.physics() else {
                continue;
            };
            if physics.piece_pose(id).is_none_or(|(_, asleep)| asleep) {
                continue;
            }
            let Some(mass) = physics.piece_motion(id).map(|m| m.mass) else {
                continue;
            };
            let load = plans.get(&id).map_or(0.0, |pl| pl.load_kg);
            let Some(mut found) = depth_of(id, info, mass + load) else {
                continue;
            };
            found.under_pct = rec.avg_under_pct; // averaged over the still spell (see `StillFor`)
            if found.off_pts() > worst.off_pts() {
                worst = found;
            }
        }
        self.floating.depth_still = still;
        worst
    }
}

/// One tick of a body's stillness record (see [`StillFor`]): still again if it moved under [`STILL_PX`] and turned
/// under [`STILL_RAD`] since last tick (its average share under water takes in `under_pct`), otherwise back to 0 with
/// the average starting again at `under_pct`. A body seen for the first time starts at 0.
fn still_step(was: Option<StillFor>, y: f64, angle: f64, under_pct: f64) -> StillFor {
    match was {
        Some(w) if (y - w.y).abs() <= STILL_PX && (angle - w.angle).abs() <= STILL_RAD => {
            let ticks = w.ticks.saturating_add(1);
            let avg_under_pct =
                w.avg_under_pct + (under_pct - w.avg_under_pct) / f64::from(ticks + 1);
            StillFor {
                y,
                angle,
                ticks,
                avg_under_pct,
            }
        }
        _ => StillFor {
            y,
            angle,
            ticks: 0,
            avg_under_pct: under_pct,
        },
    }
}

/// Body `id`'s depth against its weight `weight_kg` (its mass plus its room water): None if it sinks (its weight
/// needs [`SINKS_PCT`] or more of its outline under) or has no outline.
fn depth_of(id: u32, info: &FloatInfo, weight_kg: f64) -> Option<DepthOff> {
    if info.full_kg <= 0.0 || info.total == 0 {
        return None;
    }
    let expected_pct = 100.0 * weight_kg / info.full_kg;
    (expected_pct < SINKS_PCT).then_some(DepthOff {
        id,
        under_pct: info.submerged_pct(),
        expected_pct,
    })
}

/// Does any pixel of a body's footprint (world px) have a solid world pixel beside it (left, right, above or below):
/// rock, sand, crumbs, anything but air and liquid? The body's own pixels aren't world pixels, so only what's round
/// it counts.
fn touches_world(footprint: &[(i64, i64)], world: &World, table: &MaterialTable) -> bool {
    // M3 close-out (P1 speed): the world is read through a `CellCursor` (the last chunk remembered), the same bytes
    // as `World::get_cell`; "any pixel touches" doesn't depend on the order. `touches_world_old` (kept for the test)
    // is the pixel-by-pixel version.
    let mut cells = super::column_read::CellCursor::new(world);
    footprint.iter().any(|&(x, y)| {
        [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]
            .into_iter()
            .any(|(nx, ny)| {
                let c = cells.get(nx, ny);
                c != 0 && table.kind(c) != Behaviour::Liquid
            })
    })
}

/// The pixel-by-pixel [`touches_world`] (gravity S1), kept for the test that the cursor version agrees.
#[cfg(test)]
fn touches_world_old(footprint: &[(i64, i64)], world: &World, table: &MaterialTable) -> bool {
    footprint.iter().any(|&(x, y)| {
        [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]
            .into_iter()
            .any(|(nx, ny)| {
                let c = world.get_cell(nx, ny);
                c != 0 && table.kind(c) != Behaviour::Liquid
            })
    })
}

/// Do two bounds boxes (x0, y0, x1, y1; world px, x1/y1 one past the end) touch or overlap, within 2 px, across the
/// wrap seam too (`width` px round)? A stone resting on a deck or a crate in a hold touches its ship.
fn touches_box(a: (i64, i64, i64, i64), b: (i64, i64, i64, i64), width: i64) -> bool {
    const MARGIN: i64 = 2;
    let rows = b.1 < a.3 + MARGIN && b.3 > a.1 - MARGIN;
    let span = (a.2 - a.0) + (b.2 - b.0) + 2 * MARGIN;
    let off = (b.0 - (a.0 - (b.2 - b.0) - MARGIN)).rem_euclid(width.max(1));
    rows && off < span
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(under: f64, total: u32, full_kg: f64) -> FloatInfo {
        FloatInfo {
            under,
            total,
            waterline: 0.0,
            afloat: true,
            full_kg,
        }
    }

    /// A planks block (density 0.7: 256 px pushing 4 kg of water aside, weighing 2.8 kg) 70 % under is where it
    /// should be; 95 % under (something holds it down, or its push read a stale gravity) is 25 points off; one
    /// whose weight needs 99 % sinks and isn't compared.
    #[test]
    fn depth_is_compared_with_the_weight() {
        let right = depth_of(7, &info(0.7 * 256.0, 256, 4.0), 2.8).unwrap();
        assert!(right.off_pts() < 1e-9, "{right:?}");
        assert!((right.expected_pct - 70.0).abs() < 1e-9);
        let held_down = depth_of(7, &info(0.95 * 256.0, 256, 4.0), 2.8).unwrap();
        assert!((held_down.off_pts() - 25.0).abs() < 1e-9, "{held_down:?}");
        assert!(depth_of(7, &info(256.0, 256, 4.0), 3.96).is_none(), "sinks");
        assert!(depth_of(7, &info(0.0, 0, 0.0), 1.0).is_none(), "no outline");
        assert_eq!(DepthOff::default().off_pts(), 0.0);
    }

    /// Fail-first for the arcade model's expectation: the arcade push (× 1/g, here the Moon's 0.16) is in `full_kg`,
    /// so the same planks block should ride 11.2 % under; read with the real push it would look 58.8 points off.
    #[test]
    fn the_arcade_push_moves_the_expected_depth() {
        let moon_push = 1.0 / 0.16;
        let arcade = depth_of(1, &info(0.112 * 256.0, 256, 4.0 * moon_push), 2.8).unwrap();
        assert!((arcade.expected_pct - 11.2).abs() < 1e-9, "{arcade:?}");
        assert!(arcade.off_pts() < 1e-9);
        let real_reading = depth_of(1, &info(0.112 * 256.0, 256, 4.0), 2.8).unwrap();
        assert!((real_reading.off_pts() - 58.8).abs() < 1e-9);
    }

    /// Stillness: counts up while the body moves under 0.05 px and 0.002 rad a tick, and starts again at 0 on a
    /// bigger move (a bob, a wave). Its share under water is averaged over the still spell: a waterline swinging
    /// 47/77 % round a boat that doesn't move averages 62 %.
    #[test]
    fn stillness_counts_and_restarts() {
        let mut s = still_step(None, 100.0, 0.0, 62.0);
        assert_eq!(s.ticks, 0);
        for i in 1..=120 {
            let swing = if i % 2 == 0 { 15.0 } else { -15.0 };
            s = still_step(Some(s), 100.0 + 0.01 * i as f64, 0.0, 62.0 + swing);
        }
        assert_eq!(s.ticks, 120);
        assert!((s.avg_under_pct - 62.0).abs() < 0.2, "{s:?}");
        s = still_step(Some(s), s.y + 0.5, 0.0, 40.0);
        assert_eq!((s.ticks, s.avg_under_pct), (0, 40.0), "a bob starts again");
        s = still_step(Some(s), s.y, 0.01, 41.0);
        assert_eq!(s.ticks, 0, "a turn");
    }

    /// Tilt counts from the nearest quarter turn: 3° and a block on its side (88°) are level; the harbour's 44° block
    /// isn't.
    #[test]
    fn tilt_is_measured_from_the_nearest_quarter_turn() {
        let deg = |d: f64| d.to_radians();
        assert!(tilt_off_level(deg(3.0)) < MAX_TILT_RAD);
        assert!(tilt_off_level(deg(-5.0)) < MAX_TILT_RAD);
        assert!(
            tilt_off_level(deg(88.0)) < MAX_TILT_RAD,
            "a block on its side is level"
        );
        assert!(
            tilt_off_level(0.7677) > MAX_TILT_RAD,
            "the harbour block at 44°"
        );
        assert!((tilt_off_level(deg(45.0)) - deg(45.0)).abs() < 1e-9);
    }

    /// Boxes touching within 2 px count, 3 px apart don't, across the wrap seam too.
    #[test]
    fn boxes_touch_within_two_px() {
        let boat = (100, 50, 236, 122);
        assert!(
            touches_box(boat, (120, 40, 136, 51), 1000),
            "a stone on the deck"
        );
        assert!(
            touches_box(boat, (110, 60, 126, 76), 1000),
            "a crate in the hold"
        );
        assert!(
            !touches_box(boat, (240, 60, 256, 76), 1000),
            "4 px to its right"
        );
        assert!(
            touches_box((995, 0, 1010, 10), (8, 0, 20, 10), 1000),
            "across the seam"
        );
        assert!(!touches_box(boat, (120, 20, 136, 47), 1000), "3 px above");
    }

    /// M3 close-out (P1 speed): the cursor `touches_world` answers as the pixel-by-pixel one for blobs all over a
    /// world with sand, stone, water and gaps in it, across the wrap seam too; both answers come up often.
    #[test]
    fn the_cursor_touches_world_matches_the_pixel_read() {
        use sa_world::Material;
        let t = MaterialTable::builtin();
        let mut w = crate::tests::flat_world();
        let width = w.size().width_px();
        let mut s: u64 = 3;
        let mut next = |n: u64| {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (s >> 33) % n
        };
        for x in 0..width {
            let y = 60 + next(140) as i64;
            let m = [Material::Water, Material::Sand, Material::Stone][next(3) as usize];
            w.set(x, y, m);
        }
        let (mut yes, mut no) = (0, 0);
        for _ in 0..500 {
            let (x0, y0) = (next(width as u64 + 60) as i64 - 30, 40 + next(150) as i64);
            let (bw, bh) = (1 + next(30) as i64, 1 + next(12) as i64);
            let blob: Vec<(i64, i64)> = (0..bh)
                .flat_map(|dy| (0..bw).map(move |dx| (x0 + dx, y0 + dy)))
                .collect();
            let new = touches_world(&blob, &w, &t);
            assert_eq!(
                new,
                touches_world_old(&blob, &w, &t),
                "blob at ({x0}, {y0})"
            );
            if new { yes += 1 } else { no += 1 }
        }
        assert!(
            yes > 50 && no > 50,
            "both answers tested ({yes} yes, {no} no)"
        );
    }
}
