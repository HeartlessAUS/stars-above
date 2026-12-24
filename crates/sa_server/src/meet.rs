//! # Meeting water: a fast body pays for the water it hits (I-0161 run 2, slice S3; plan G-0058)
//!
//! **What it's for.** Water used to slow every body at the same rate (10 a second × the share of it under water), so
//! a stone block stopped as fast as a plank. Real water resists by its own mass: something heavy ploughs on through
//! water that stops something light. So above the MEET SPEED (`floating.meet_speed`, 120 px/s × √g) a body pays, out
//! of its own momentum, for every water pixel it newly covers, by the same rule loose grains follow
//! (`crumble/plough.rs`). This file holds what is special to water:
//!
//! ```text
//!   how fast is the body?   up to the meet speed ──► the plain water drag only (floating, bobbing, drifting: exactly
//!                                                    as before)
//!                           faster ──► 1. the plain drag stops growing: it pulls as hard as at the meet speed
//!                                         (`drag_share`, used in `physics/float.rs`)
//!                                      2. every water pixel met is billed: its mass × the body's speed
//!                                         (`crumble/plough.rs` `Meeting::meet_water`)
//!                                      3. what the drag already took this tick comes off that bill
//!                                         (`left_to_pay`): the water is paid for ONCE, by the bigger of the two
//!   where does hit water go?   in the air (falling, a stream) ──► carried along and off sideways, then held back by
//!                                                                 the air, so it streams back past the hull
//!                              in a pool ──► a crown: out at the waterline beside the hull, up and outwards both sides
//! ```
//!
//! WHY "the bigger of the two" and not both: they are two pictures of the same push. The drag is right for slow things
//! (a bob dies away in 3 s), the mass met for fast ones. Added up, the water would take its share twice.
//!
//! WHY water in the air always flies when a body meets it, whatever the splash settings say: pushed aside it would land
//! just ahead of the hull, be met again next tick and be paid for again and again.
//!
//! **Falling water moves too** ([`against_water`]): a stone falling inside a waterfall as fast as the water does isn't
//! slowed by it. The water never pushes a body faster, it only counts for less.
//!
//! Settings: `floating.water_meet` (mass met · ⚠ today), `floating.meet_speed`, `particles.splash_way` (free side ·
//! ⚠ back fan), `particles.spray_air_drag`. Players keep the splash they had (`splash.rs` `from_player_box`).

use crate::floating::FloatingTuning;
use crate::gravity_here::MEET_SPEED;
use crate::particles::dice;
use crate::splash::SplashRule;
use crate::tuning::Tuning;
use sa_net::{Choices, FloatGravityModel};
use sa_world::{BLOCK_PX, Behaviour, MaterialTable, World};
use serde::{Deserialize, Serialize};

/// How water slows a body faster than the meet speed (setting `floating.water_meet`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaterMeet {
    /// By the mass of the water it hits: heavy bodies plough on, light ones stop.
    #[default]
    MassMet,
    /// ⚠ As before S3: by the share of it under water alone, the same for stone as for planks.
    Today,
}

impl Choices for WaterMeet {
    const CHOICES: &'static [Self] = &[WaterMeet::MassMet, WaterMeet::Today];
    fn label(self) -> &'static str {
        match self {
            WaterMeet::MassMet => "mass met",
            WaterMeet::Today => "today (share under)",
        }
    }
}

/// Which way the water a piece hits is thrown (setting `particles.splash_way`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SplashWay {
    /// Water hit in the air is carried along and slides off past the hull; a pool throws a crown, always upwards.
    #[default]
    FreeSide,
    /// ⚠ As before S3: straight back against the motion, in the world, wherever the water was.
    BackFan,
}

impl Choices for SplashWay {
    const CHOICES: &'static [Self] = &[SplashWay::FreeSide, SplashWay::BackFan];
    fn label(self) -> &'static str {
        match self {
            SplashWay::FreeSide => "free side",
            SplashWay::BackFan => "back fan (today)",
        }
    }
}

impl FloatingTuning {
    /// Does a fast body pay for the water it meets? Only while water acts on bodies at all (Spike 1's floating, with
    /// buoyancy on) and `floating.water_meet` says so.
    pub fn meets_water(&self) -> bool {
        self.buoyancy_on() && self.water_meet == WaterMeet::MassMet
    }
}

impl Tuning {
    /// Does the water a piece hits fly the free side way (`particles.splash_way`)? Not with Spike 0's floating model,
    /// which is kept whole.
    pub(crate) fn water_flies_free(&self) -> bool {
        self.floating.rooms_on() && self.particles.splash_way == SplashWay::FreeSide
    }

    /// The meet speed at world position (x, y), px/s: `floating.meet_speed`, × √g on the same terms as the water drag
    /// ([`MEET_SPEED`]: `floating.drag_follows_gravity`, real model only), so the two always hand over at the same
    /// place. Exactly the setting at 1 g.
    pub fn water_meet_speed_at(&self, x: f64, y: f64) -> f64 {
        let f = &self.floating;
        let on = f.drag_follows_gravity && f.gravity_model == FloatGravityModel::Real;
        f.meet_speed * self.gravity_here(x, y).scale_when(&MEET_SPEED, on)
    }

    /// How fast (px/s) a water pixel falls after `ticks` ticks of falling: the simulation's own rule without its dice
    /// (`sa_sim` `water/falling.rs`): the base fall plus the speed-up, up to the top speed. 0 ticks = not falling.
    pub(crate) fn water_fall_speed(&self, ticks: u8) -> f64 {
        if ticks == 0 {
            return 0.0;
        }
        let g = self.gravity_planet().g;
        let base = (self.sim.fall_px as f64 - 0.5) * g * 60.0;
        let sped_up = base + self.water.fall_accel as f64 * g * ticks as f64 * crate::TICK_DT;
        sped_up.min(self.water.fall_top_speed as f64).max(base)
    }
}

/// The share of the plain water drag a body moving at `speed` feels: all of it up to `top` (the meet speed), then less,
/// so the pull stays what it was AT the meet speed. `top` 0 = no cap (the drag before S3).
pub(crate) fn drag_share(speed: f64, top: f64) -> f64 {
    if top > 0.0 && speed > top {
        top / speed
    } else {
        1.0
    }
}

/// The body's velocity `v` as the water it meets feels it, when that water falls at `fall` px/s (y DOWN): only the part
/// of a downward speed beyond the water's own counts. Never the other way: falling water doesn't push a body here.
pub(crate) fn against_water(v: (f64, f64), fall: f64) -> (f64, f64) {
    if v.1 > 0.0 {
        (v.0, (v.1 - fall).max(0.0))
    } else {
        v
    }
}

/// What a body still owes for the water it met this tick (`bill`, an impulse against its motion) once the drag's own
/// pull this tick (`drag`, an impulse too) is counted: the bill less the drag's part along it, never below nothing.
/// Returns (still to pay, covered by the drag); the two add up to `bill`.
pub(crate) fn left_to_pay(bill: (f64, f64), drag: (f64, f64)) -> ((f64, f64), (f64, f64)) {
    let size2 = bill.0 * bill.0 + bill.1 * bill.1;
    if size2 <= 0.0 {
        return (bill, (0.0, 0.0));
    }
    let share = ((bill.0 * drag.0 + bill.1 * drag.1) / size2).clamp(0.0, 1.0);
    let covered = (bill.0 * share, bill.1 * share);
    ((bill.0 - covered.0, bill.1 - covered.1), covered)
}

/// Is the water pixel at (x, y) in the air: falling (`falling_ticks` above 0, the simulation's own word), or with air
/// under it within a block (a stream's first moment, a drip)? The body's own pixels (`in_body`) are looked through.
/// Otherwise it is held up by water or ground: a pool.
pub(crate) fn in_the_air(
    world: &World,
    table: &MaterialTable,
    (x, y): (i64, i64),
    falling_ticks: u8,
    in_body: impl Fn(i64, i64) -> bool,
) -> bool {
    if falling_ticks > 0 {
        return true;
    }
    let mut water = 0;
    // WHY 64: a body's own pixels don't count towards the block of water looked through, so a tall hull needs a stop.
    for k in 1..=64 {
        let below = world.get_cell(x, y + k);
        if in_body(x, y + k) {
            continue;
        }
        if below == 0 {
            return true;
        }
        water += 1;
        if table.kind(below) != Behaviour::Liquid || water >= BLOCK_PX {
            return false;
        }
    }
    false
}

/// How far along the face that hit it a drop can get at once (px): it leaves at the edge of any face up to twice this
/// high; from a bigger one it slides the rest ([`SLIDE_TICKS`]). About what it slides in 4 ticks at 500 px/s.
const EXIT_PX: f64 = 32.0;

/// How many ticks a drop hit out of the air should take to slide off the hull that hit it, at the hull's own speed. It
/// may take longer (its way off is never faster than the hull); the air starts to hold it back only once it is clear
/// ([`Flight::glide`]). WHY: slowed sooner, the hull would catch it and pay for it again (S1's finding for grains).
const SLIDE_TICKS: f64 = 3.0;

/// How far past the hull's edge a drop slides before the air holds it back (px).
const CLEAR_PX: f64 = 4.0;

/// Salt for the spray's dice (how much faster than needed a drop slides off).
const SPRAY_SALT: u64 = 0x5b7a_9c13_e2d4_0f61;

/// A water pixel a piece has hit that flies (`crumble.rs` `push_aside`): its byte, where it was, how fast it was falling
/// (px/s), whether the piece was billed for it, and whether it was in the air ([`in_the_air`]). Its speed is worked
/// out once the whole piece is done.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Thrown {
    pub cell: u8,
    pub at: (i64, i64),
    pub fall: f64,
    pub paid: bool,
    pub air: bool,
}

/// The body that hit the water, for [`free_side`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hull {
    /// Its speed as it hit (px/s, y DOWN), and once everything it met this tick is paid for.
    pub v: (f64, f64),
    pub after: (f64, f64),
    /// Its middle (world pixels), and half its bounds' width and height.
    pub centre: (f64, f64),
    pub half: (f64, f64),
    /// `bodies.meet_carry`: how much of its speed the water it meets is carried along at.
    pub carry: f64,
    /// The water's surface left and right of it ([`surface_beside`]).
    pub beside: [Option<i64>; 2],
}

/// How a thrown drop flies: its speed (px/s, y DOWN), where it starts (None = where it was), and how many ticks it
/// glides before the air holds it back (None = the air never does, as for any other particle).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Flight {
    pub u: (f64, f64),
    pub from: Option<(f64, f64)>,
    pub glide: Option<u8>,
}

/// How a thrown water pixel flies ([`Flight`]), the free side way
/// ([`SplashWay::FreeSide`]). `at` and `i` as in [`SplashRule::velocity`]; `open(a, b)` = nothing solid from cell a to
/// cell b, and b is free.
///
/// ```text
///   in the air:   off the edge of the face that hit it at the body's speed, then held back by the air
///                 ──► seen from the ship it streams back past the hull
///   in a pool:         \  |        |  /       out at the waterline beside the hull, on the side it was hit: up and
///                     ~~\~|~[hull]~|~/~~      outwards (15-50° from straight up): the crown
/// ```
/// WHY the crown starts beside the hull: the water hit is UNDER it, and thrown straight back up it flew into the hull
/// and died there (24 Dec: 585 drops thrown by the tiny ship, about 40 ever seen, over its roof).
pub(crate) fn free_side(
    fan: &SplashRule,
    hull: &Hull,
    at: (i64, i64),
    i: usize,
    air: bool,
    open: &dyn Fn((i64, i64), (i64, i64)) -> bool,
) -> Flight {
    if air {
        return slide_off(fan.seed, hull, at, i, open);
    }
    let roll = |salt: u64| dice(fan.seed, SPRAY_SALT ^ salt, at.0, at.1, i);
    let off = at.0 as f64 + 0.5 - hull.centre.0;
    // Its own side; water from under the middle third goes either way.
    let right = off + (roll(1) - 0.5) * hull.half.0 * 0.67 >= 0.0;
    let Some(y) = hull.beside[right as usize] else {
        let (ux, uy) = fan.velocity(hull.v, hull.centre, at, i); // a wall there: back and up, as good as it gets
        return Flight {
            u: (ux, -uy.abs()),
            from: None,
            glide: None,
        };
    };
    let out = if right { 1.0 } else { -1.0 };
    let speed = hull.v.0.hypot(hull.v.1) * fan.throw_share * (0.6 + 0.8 * roll(2));
    let (s, c) = (15.0 + 35.0 * roll(3)).to_radians().sin_cos();
    // At the bow of a body also going sideways the drop keeps ahead of it (it can't fly INTO the face behind it).
    let with_it = if hull.after.0 * out > 0.0 {
        hull.after.0
    } else {
        0.0
    };
    let x = hull.centre.0 + out * (hull.half.0 + 1.0 + 4.0 * roll(4));
    // Thrown ahead of a bow it was carried along too, so the air holds it back; a dive's crown just falls.
    let ahead = with_it != 0.0 && hull.after.0.abs() > hull.after.1.abs();
    Flight {
        u: (with_it + out * speed * s, -speed * c),
        from: Some((x, y as f64 + 0.5)),
        glide: ahead.then_some(SLIDE_TICKS as u8),
    }
}

/// The lowest air cell over the water just left and just right of a hull (world y), looked for from its top to its
/// bottom: where a crown leaves. None = a wall, another body, or no water there.
pub(crate) fn surface_beside(
    world: &World,
    table: &MaterialTable,
    centre: (f64, f64),
    half: (f64, f64),
) -> [Option<i64>; 2] {
    let (top, bottom) = (
        (centre.1 - half.1).floor() as i64 - 2,
        (centre.1 + half.1).ceil() as i64 + 2,
    );
    [-1.0, 1.0].map(|side| {
        let x = (centre.0 + side * (half.0 + 3.0)).floor() as i64;
        let hit = (top..=bottom).find(|&y| world.get_cell(x, y) != 0)?;
        (hit > top && table.kind(world.get_cell(x, hit)) == Behaviour::Liquid).then_some(hit - 1)
    })
}

/// Water hit in the air: carried along at `carry` × the body's speed after paying (WHY after: as fast as the body WAS,
/// it would fly ahead of the body it just slowed), leaving at the edge of the face that hit it, a little outwards.
///
/// ```text
///        \ \
///     ┌─────┐ :      up or down for a body going mostly sideways, left or right for one mostly falling
///     │ hull│ : ──►  (WHY not square to its motion: for a ship coming down at a slant that also points forwards, and
///     └─────┘ :      its spray flew off ahead of the bow: 457 px/s on average, the ship 391)
///        / /
/// ```
/// WHY it starts at the edge: the pixel hit is already INSIDE the hull; left there, most drops died in it, were put back
/// in front and were hit again (24 Dec: 1,075 px paid for in a column of about 300). From a face wider than
/// [`EXIT_PX`], or with something in the way (`open`), it slides the rest at the hull's own speed first (its glide).
/// WHY not S1's `impact_fling` (V-0022 asked for it): its sideways speed is a dice roll whatever the distance, so 179 of
/// 193 drops were still ahead of the ship 18 ticks later, which is what Hearty asked not to see.
fn slide_off(
    seed: u64,
    hull: &Hull,
    at: (i64, i64),
    i: usize,
    open: &dyn Fn((i64, i64), (i64, i64)) -> bool,
) -> Flight {
    let (v, carry) = (hull.after, hull.carry);
    let speed = v.0.hypot(v.1);
    let flat = v.0.abs() >= v.1.abs();
    let (x, y) = (at.0 as f64 + 0.5, at.1 as f64 + 0.5);
    let (across, edge) = if flat {
        (y - hull.centre.1, hull.half.1)
    } else {
        (x - hull.centre.0, hull.half.0)
    };
    let sign = if across < 0.0 { -1.0 } else { 1.0 };
    let to_go = (edge - across.abs()).max(0.0) + CLEAR_PX;
    let moved = |d: f64| {
        if flat {
            (x, y + sign * d)
        } else {
            (x + sign * d, y)
        }
    };
    let exit = moved(to_go.min(EXIT_PX));
    let exits = open(at, (exit.0.floor() as i64, exit.1.floor() as i64));
    let left = if exits {
        (to_go - EXIT_PX).max(0.0)
    } else {
        to_go
    };
    let spread = speed * (0.1 + 0.3 * dice(seed, SPRAY_SALT, at.0, at.1, i));
    let off = (left / (SLIDE_TICKS * crate::TICK_DT))
        .max(spread)
        .min(speed);
    let glide = if off > 0.0 {
        (left / (off * crate::TICK_DT)).ceil().min(30.0) as u8 // half a second at most
    } else {
        0
    };
    let u = if flat {
        (carry * v.0, carry * v.1 + sign * off)
    } else {
        (carry * v.0 + sign * off, carry * v.1)
    };
    Flight {
        u,
        from: exits.then_some(exit),
        glide: Some(glide),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::particle_tuning::ParticleTuning;
    use sa_world::{Material, WorldSize};

    /// Up to the meet speed the drag is whole (exactly 1, so slow things keep their very bits); above it the pull (share
    /// × speed) stays what it was at the meet speed; no cap = whole at any speed.
    #[test]
    fn the_plain_drag_stops_growing_at_the_meet_speed() {
        for v in [0.0, 60.0, 119.9, 120.0] {
            assert_eq!(drag_share(v, 120.0).to_bits(), 1.0f64.to_bits(), "{v}");
        }
        for v in [120.1, 300.0, 900.0] {
            assert!((drag_share(v, 120.0) * v - 120.0).abs() < 1e-9, "{v}");
        }
        assert_eq!(drag_share(900.0, 0.0), 1.0);
    }

    /// The water is paid for once: a bill bigger than the drag leaves the difference, a smaller one leaves nothing (never
    /// a push forwards), and what is left plus what the drag covered is always the whole bill.
    #[test]
    fn the_drag_comes_off_the_bill_once() {
        let (left, by_drag) = left_to_pay((-300.0, 0.0), (-100.0, 0.0));
        assert_eq!((left, by_drag), ((-200.0, 0.0), (-100.0, 0.0)));
        let (left, by_drag) = left_to_pay((-50.0, 0.0), (-100.0, 0.0));
        assert_eq!((left, by_drag), ((0.0, 0.0), (-50.0, 0.0)));
        assert_eq!(left_to_pay((-50.0, 0.0), (0.0, 0.0)).0, (-50.0, 0.0));
        assert_eq!(left_to_pay((0.0, 0.0), (-9.0, 0.0)).0, (0.0, 0.0));
        let bill = (-120.0, 45.0);
        let (l, d) = left_to_pay(bill, (-30.0, 80.0));
        assert!((l.0 + d.0 - bill.0).abs() < 1e-9 && (l.1 + d.1 - bill.1).abs() < 1e-9);
    }

    /// Falling with a waterfall costs nothing; faster than it, only the difference; sideways and upwards count whole.
    #[test]
    fn water_falling_alongside_counts_for_less() {
        assert_eq!(against_water((0.0, 400.0), 500.0), (0.0, 0.0));
        assert_eq!(against_water((90.0, 400.0), 300.0), (90.0, 100.0));
        assert_eq!(against_water((90.0, -400.0), 300.0), (90.0, -400.0));
        let t = Tuning::default();
        assert_eq!(t.water_fall_speed(0), 0.0, "still water");
        assert!((t.water_fall_speed(10) - (210.0 + 150.0)).abs() < 1e-9);
        assert_eq!(t.water_fall_speed(200), 600.0, "the top speed");
    }

    /// The meet speed follows √g with the water drag's own switch and is exactly the setting at 1 g or with it off.
    #[test]
    fn the_meet_speed_follows_gravity_with_the_drag() {
        let at = |g: f64, on: bool| {
            let mut t = Tuning {
                planet_g: g,
                ..Tuning::default()
            };
            t.floating.drag_follows_gravity = on;
            t.water_meet_speed_at(0.0, t.planet.ground_y_px)
        };
        assert_eq!(at(1.0, true), 120.0);
        assert!((at(0.16, true) - 48.0).abs() < 1e-9);
        assert!((at(4.0, true) - 240.0).abs() < 1e-9);
        assert_eq!(at(4.0, false), 120.0);
    }

    /// Water hit in the air keeps the ship's way, never faster than the ship is afterwards, and every drop is clear of
    /// the hull's edge when the air takes hold. A pool's drops start beside the hull at the waterline and fly up and
    /// outwards, to both sides, those at the bow no slower than the hull; with a wall on one side they still fly up.
    #[test]
    fn air_water_slides_past_and_a_pool_throws_a_crown() {
        let fan = SplashRule::new(&ParticleTuning::default(), 7);
        let hull = |v: (f64, f64), after: (f64, f64), beside| Hull {
            v,
            after,
            centre: (0.0, 0.0),
            half: (28.0, 20.0),
            carry: 1.0,
            beside,
        };
        let (free, blocked) = (|_, _| true, |_, _| false);
        for after in [(460.0, 0.0), (400.0, 220.0)] {
            // Level, and coming down at a slant: never faster sideways than the ship.
            let ship = hull((500.0, after.1), after, [None; 2]);
            for y in -20..20 {
                let f = free_side(&fan, &ship, (28, y), y as usize, true, &free);
                assert!(f.u.0 > 0.0 && f.u.0 <= after.0 + 1e-9, "{f:?}");
                let from = f.from.expect("off the edge at once");
                assert!(from.1.abs() >= 20.0 && f.glide == Some(0), "{f:?}");
                assert!((f.u.1 - after.1) * from.1 > 0.0, "outwards: {f:?}");
                // Something in the way: it slides there first, and is clear of the hull when the air takes hold.
                let f = free_side(&fan, &ship, (28, y), y as usize, true, &blocked);
                let glide = f.glide.expect("the air holds it back") as f64;
                let then = y as f64 + 0.5 + (f.u.1 - after.1) * glide * crate::TICK_DT;
                assert!(f.from.is_none() && then.abs() >= 20.0, "{f:?} to {then}");
            }
        }
        for v in [(0.0, 500.0), (500.0, 200.0), (-400.0, 300.0)] {
            let mut sides = [0, 0];
            for i in 0..60 {
                let at = (-30 + i as i64, 18);
                let f = free_side(&fan, &hull(v, v, [Some(5); 2]), at, i, false, &free);
                let (u, (x, y)) = (f.u, f.from.expect("it starts beside the hull"));
                assert!(x.abs() > 28.0 && y == 5.5, "{x} {y}");
                assert!(u.1 < 0.0 && u.0 * x > 0.0, "up and out: {u:?} from {x}");
                assert!(
                    v.0 * x <= 0.0 || u.0.abs() > v.0.abs(),
                    "into the bow: {u:?}"
                );
                sides[(x > 0.0) as usize] += 1;
                let f = free_side(&fan, &hull(v, v, [None; 2]), at, i, false, &free);
                assert!(f.u.1 <= 0.0 && f.from.is_none(), "walls: {f:?}");
            }
            assert!(sides[0] > 15 && sides[1] > 15, "both sides: {sides:?}");
        }
    }

    /// The surface beside a hull: the air cell on top of the water; None at a wall or with no water there.
    #[test]
    fn the_crown_leaves_at_the_waterline_beside_the_hull() {
        let size = WorldSize {
            chunks_x: 2,
            chunks_y: 2,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for x in 40..100 {
            for y in 50..80 {
                w.set(x, y, Material::Water);
            }
        }
        for y in 20..80 {
            w.set(100, y, Material::Stone);
        }
        let t = MaterialTable::builtin();
        let at = |x: f64| surface_beside(&w, &t, (x, 50.0), (10.0, 10.0));
        assert_eq!(at(70.0), [Some(49), Some(49)]);
        assert_eq!(at(87.5), [Some(49), None], "a wall on the right");
        assert_eq!(at(45.0), [None, Some(49)], "the pool ends on the left");
    }

    /// Falling water, or water with air just under it, is in the air; a pool and a puddle on the ground aren't.
    #[test]
    fn a_pool_is_not_in_the_air_but_a_stream_is() {
        let size = WorldSize {
            chunks_x: 2,
            chunks_y: 2,
        };
        let mut w = World::new_filled(size, 0, Material::Air);
        for y in 40..60 {
            w.set(10, y, Material::Water); // a pool ...
        }
        for y in 60..128 {
            w.set(10, y, Material::Stone);
        }
        for y in 20..24 {
            w.set(20, y, Material::Water); // a blob in the air
        }
        let table = MaterialTable::builtin();
        let nobody = |_: i64, _: i64| false;
        assert!(!in_the_air(&w, &table, (10, 40), 0, nobody), "a pool's top");
        assert!(!in_the_air(&w, &table, (10, 59), 0, nobody), "its bottom");
        assert!(in_the_air(&w, &table, (10, 40), 3, nobody), "falling");
        assert!(in_the_air(&w, &table, (20, 21), 0, nobody), "a blob");
    }
}
