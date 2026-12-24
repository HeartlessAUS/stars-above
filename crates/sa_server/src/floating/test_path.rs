//! # The M3 test bench: a scripted path for a ship, and a player put on its deck (Spike 1 M3 A1, plan G-0024)
//!
//! **What it's for.** P8 asks that you can stand and walk on a ship sliding at 300 px/s and rolling ±20° without
//! slipping. Flying a ship along an exact path by hand can't be repeated, so (as spike 004 did) the scenario's first
//! ship is SET onto a scripted path every tick: its pose and its speed, just before the physics step. The ship then
//! moves exactly along the path whatever stands on it, and a script (`walk-on-moving-ship`) can measure how the
//! player on its roof copes. This is spike 004's temporary code (`spikes/004-walk-aboard/temporary-game-code/
//! aboard_spike.rs.txt`) kept as a real test-bench action: its `path()` is [`pose_at`] here, with the same numbers,
//! so the script's "today" result can be compared with the spike's.
//!
//! ```text
//!  Debug(Floating(TestPath(shape)))  ──► PathRun::start (the start pose and tick are taken at the next tick)
//!  each tick, before the physics step: rel = ticks since the start ──► pose_at(shape, start, rel) ──► crumble.place
//!  Debug(Floating(PutOnDeck(ship, u)))  ──► the next tick, after the path: player 0's feet onto the roof at u
//! ```
//!
//! The path (rel = ticks since it started, 60 a second; the ship's angle is clockwise +):
//! ```text
//!  every shape   rel 0–59   lifted `lift_px` straight up from where it started, level, still (hover 1 s)
//!  Hover         then       the same, for ever
//!  Tilt          rel 60–89  turning steadily to `roll_deg` (in 0.5 s); then held there, still
//!  SlideRoll     rel 60–299 sliding right at `speed`, level
//!                rel 300 on sliding and rolling: angle = roll × sin(2π t ÷ period), t = seconds since rel 300
//! ```
//! Only the ship is moved: its loose crate is left to the physics (and to the crate safety net, `ship/crates.rs`),
//! exactly as in spike 004.

use crate::piece::Pose;
use crate::player::{PLAYER_H, PLAYER_W};
use crate::ship::to_world;
use crate::{LOCAL_PLAYER, Server};
use sa_net::TestPath;
use std::f64::consts::TAU;

/// Ticks of hovering before a path starts to move (1 s), as in spike 004.
const HOVER_TICKS: u64 = 60;
/// `Tilt`: ticks taken to turn to the tilt (0.5 s).
const TURN_TICKS: u64 = 30;
/// `SlideRoll`: the tick the rolling starts (after 1 s of hovering and 4 s of sliding).
const ROLL_FROM: u64 = 300;
/// Ticks per second.
const PER_S: f64 = 60.0;

/// One running path: its shape, and (once its first tick has run) where the ship was then and which tick that was.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PathRun {
    shape: TestPath,
    started: Option<(Pose, u64)>,
}

impl PathRun {
    /// A path that starts at the next tick, or None for `Off` (the ship is left to the physics again).
    pub(crate) fn start(shape: TestPath) -> Option<PathRun> {
        (shape != TestPath::Off).then_some(PathRun {
            shape,
            started: None,
        })
    }
}

/// Where the path puts the ship `rel` ticks after it started from `start`: its pose and its speed (px/s, px/s,
/// radians/s; y down +). Spike 004's `path()`, shape by shape (see the file header).
pub(crate) fn pose_at(shape: TestPath, start: Pose, rel: u64) -> (Pose, (f64, f64, f64)) {
    let still = (0.0, 0.0, 0.0);
    let lifted = |lift_px: f64| Pose {
        x: start.x,
        y: start.y - lift_px,
        angle: 0.0,
    };
    match shape {
        TestPath::Off => (start, still),
        TestPath::Hover { lift_px } => (lifted(lift_px), still),
        TestPath::Tilt { lift_px, .. } | TestPath::SlideRoll { lift_px, .. }
            if rel < HOVER_TICKS =>
        {
            (lifted(lift_px), still)
        }
        TestPath::Tilt { lift_px, roll_deg } => {
            let turned = (rel - HOVER_TICKS) as f64 / TURN_TICKS as f64;
            let turning = rel - HOVER_TICKS < TURN_TICKS;
            let roll = roll_deg.to_radians();
            let spin = if turning {
                roll * PER_S / TURN_TICKS as f64
            } else {
                0.0
            };
            let pose = Pose {
                angle: roll * turned.min(1.0),
                ..lifted(lift_px)
            };
            (pose, (0.0, 0.0, spin))
        }
        TestPath::SlideRoll {
            lift_px,
            speed,
            roll_deg,
            period_s,
        } => {
            let sliding_s = (rel - HOVER_TICKS) as f64 / PER_S;
            let (angle, spin) = roll_at(rel, roll_deg.to_radians(), period_s);
            let pose = Pose {
                x: start.x + speed * sliding_s,
                angle,
                ..lifted(lift_px)
            };
            (pose, (speed, 0.0, spin))
        }
    }
}

/// `SlideRoll`'s roll at tick `rel`: (angle, spin) = (roll × sin(2π t ÷ period), its rate of change), t = seconds
/// since [`ROLL_FROM`]; level and not turning before then.
fn roll_at(rel: u64, roll: f64, period_s: f64) -> (f64, f64) {
    if rel < ROLL_FROM {
        return (0.0, 0.0);
    }
    let w = TAU / period_s.max(1e-6); // radians of the roll's cycle per second
    let t = (rel - ROLL_FROM) as f64 / PER_S;
    (roll * (w * t).sin(), roll * w * (w * t).cos())
}

impl Server {
    /// Set the first ship onto its scripted path for this tick (pose and speed; the physics step starts from there).
    /// Returns the ship's piece id and the pose it was put at, or None when no path runs (or there's no ship).
    pub(super) fn drive_test_path(&mut self) -> Option<(u32, Pose)> {
        let id = self.ships().first()?.id; // the scenario's first ship (ships are listed in id order)
        let pose_now = self.crumble.pieces().get(&id)?.pose;
        let tick = self.tick;
        let run = self.floating.path.as_mut()?;
        let (start, from) = *run.started.get_or_insert((pose_now, tick));
        let (mut pose, vel) = pose_at(run.shape, start, tick - from);
        pose.x = pose.x.rem_euclid(self.world.size().width_px() as f64);
        self.crumble.place(id, pose, vel);
        Some((id, pose))
    }

    /// Put player 0 on the roof of ship number `ship` (0 = the scenario's first; plan G-0045 slice 3: 100 on = the
    /// scenario's loose pieces, as `OpenHole` counts them), `u` px along the deck from its
    /// middle, standing still: feet a hair above the roof's top in the ship's own frame. `placed` is where this
    /// tick's path put a ship (its piece's own pose only catches up after the physics step).
    pub(super) fn put_on_deck(&mut self, ship: u32, u: f64, placed: Option<(u32, Pose)>) {
        let Some(id) = self.nth_ship(ship) else {
            return;
        };
        let Some(piece) = self.crumble.pieces().get(&id) else {
            return;
        };
        let pose = match placed {
            Some((p, pose)) if p == id => pose,
            _ => piece.pose,
        };
        let roof = -(piece.bitmap.h as f64) / 2.0 - 0.01; // the roof's top, in the ship's frame (v down +)
        let spot = if self.tuning.floating.aboard.deck_world_up {
            deck_spot(pose.angle, piece.bitmap.w as f64, piece.bitmap.h as f64, u)
        } else {
            (u, roof) // before fix run 11: always the ship's own top, even upside down (under the hull)
        };
        let feet = to_world(pose, spot);
        let width = self.world.size().width_px() as f64;
        if let Some(p) = self.players.iter_mut().find(|p| p.id == LOCAL_PLAYER) {
            // Slice B: put on the deck from the planet's side (the next handover takes them aboard as they land).
            p.place = crate::place::Place::Planet;
            p.extra_accel = (0.0, 0.0);
            p.x = (feet.0 - PLAYER_W as f64 / 2.0).rem_euclid(width);
            p.y = feet.1 - PLAYER_H as f64;
            (p.vx, p.vy) = (0.0, 0.0);
            self.floating.stats.put_on_deck += 1; // fix run 1: the detectors excuse this teleport
        }
    }
}

// (The state's fields are private to `floating.rs`; this file is its child, so it can read them.)

/// Fix run 11 (F): where in a ship's own frame (u, v; v down +) to put a player's feet for `PutOnDeck` on a ship
/// turned `angle` (radians), `w` × `h` px: a hair outside whichever side of its picture faces up in the WORLD (the
/// roof when upright, the keel when capsized, a side when lying on it), `u` px along that side from its middle,
/// measured left to right as the world sees it.
///
/// WHY: the old spot was always the ship's own top. On a capsized boat that is under the hull, so the bench put the
/// player beneath it ("lost aboard: 66 px outside its picture" from detector #8 in M3 run 6b's tests). An upright ship
/// (the roof faces most up) gets exactly the old spot.
fn deck_spot(angle: f64, w: f64, h: f64, u: f64) -> (f64, f64) {
    let (s, c) = angle.sin_cos();
    // Each side: its outward normal and the axis along it, in the ship's frame, and how far out it is.
    let sides = [
        ((0.0, -1.0), (1.0, 0.0), h / 2.0), // roof
        ((0.0, 1.0), (1.0, 0.0), h / 2.0),  // keel
        ((-1.0, 0.0), (0.0, 1.0), w / 2.0), // left end
        ((1.0, 0.0), (0.0, 1.0), w / 2.0),  // right end
    ];
    let world_dy = |(nu, nv): (f64, f64)| nu * s + nv * c; // `to_world`'s y part of a frame direction
    let world_dx = |(tu, tv): (f64, f64)| tu * c - tv * s; // and its x part
    let mut best = sides[0];
    for side in sides {
        if world_dy(side.0) < world_dy(best.0) - 1e-9 {
            best = side;
        }
    }
    let ((nu, nv), (tu, tv), out) = best;
    let along = if world_dx((tu, tv)) < 0.0 { -u } else { u }; // left to right in the world
    if nv < 0.0 {
        return (along, -h / 2.0 - 0.01); // the roof: exactly the spot before fix run 11
    }
    (
        nu * (out + 0.01) + tu * along,
        nv * (out + 0.01) + tv * along,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ship::{ShipPlan, to_local};
    use crate::tests::flat_world;
    use sa_net::{ClientMsg, DebugCmd, FloatingCmd, PlayerInput};

    const START: Pose = Pose {
        x: 1000.0,
        y: 500.0,
        angle: 0.0,
    };
    const SLIDE_ROLL: TestPath = TestPath::SlideRoll {
        lift_px: 80.0,
        speed: 300.0,
        roll_deg: 20.0,
        period_s: 2.0,
    };

    /// Scripts write the commands in RON, spelled as in the plan and `walk-on-moving-ship`.
    #[test]
    fn scripts_can_write_the_test_bench_commands() {
        let c: FloatingCmd = ron::from_str(
            "TestPath(SlideRoll(lift_px: 80.0, speed: 300.0, roll_deg: 20.0, period_s: 2.0))",
        )
        .unwrap();
        assert_eq!(c, FloatingCmd::TestPath(SLIDE_ROLL));
        let p: FloatingCmd = ron::from_str("PutOnDeck(ship: 0, u: -4.0)").unwrap();
        assert_eq!(p, FloatingCmd::PutOnDeck { ship: 0, u: -4.0 });
        let d: DebugCmd = ron::from_str("Floating(TestPath(Hover(lift_px: 80.0)))").unwrap();
        assert_eq!(
            d,
            DebugCmd::Floating(FloatingCmd::TestPath(TestPath::Hover { lift_px: 80.0 }))
        );
    }

    /// Fix run 11 (F): `PutOnDeck`'s spot is on the side facing up in the world, just outside the picture, `u` along
    /// it left to right: the roof upright (exactly the old spot) and tilted 30°; the keel capsized; an end on its side.
    /// Every spot, put in the world, is well above the ship's middle (before fix run 11, capsized: 20 px below it).
    #[test]
    fn put_on_deck_uses_the_side_facing_up() {
        use std::f64::consts::{FRAC_PI_2, PI};
        let (w, h) = (56.0, 40.0);
        assert_eq!(
            deck_spot(0.0, w, h, 6.0),
            (6.0, -h / 2.0 - 0.01),
            "upright: as before"
        );
        assert_eq!(
            deck_spot(0.5, w, h, 6.0),
            (6.0, -h / 2.0 - 0.01),
            "tilted 29°: the roof"
        );
        assert_eq!(
            deck_spot(PI, w, h, 6.0),
            (-6.0, h / 2.0 + 0.01),
            "capsized: the keel"
        );
        let side = deck_spot(FRAC_PI_2, w, h, 6.0);
        assert!((side.0 + w / 2.0 + 0.01).abs() < 1e-9, "{side:?}");
        for a in [0.0, 0.5, 1.2, FRAC_PI_2, 2.0, PI, -PI, -1.0, -2.5] {
            let pose = Pose {
                x: 0.0,
                y: 0.0,
                angle: a,
            };
            let (fx, fy) = to_world(pose, deck_spot(a, w, h, 6.0));
            assert!(
                fy < -10.0,
                "angle {a}: feet at ({fx:.2}, {fy:.2}), not above the middle"
            );
        }
    }

    /// Spike 004's path, number for number: hover lifted 80 px for 1 s, slide at 300 px/s, then roll ±20° every 2 s.
    #[test]
    fn slide_roll_is_spike_004s_path() {
        let (p, v) = pose_at(SLIDE_ROLL, START, 30);
        assert_eq!(
            (p.x, p.y, p.angle, v),
            (1000.0, 420.0, 0.0, (0.0, 0.0, 0.0))
        );
        let (p, v) = pose_at(SLIDE_ROLL, START, 120);
        assert_eq!((p.x, p.y, p.angle), (1300.0, 420.0, 0.0), "1 s of sliding");
        assert_eq!(v, (300.0, 0.0, 0.0));
        let (p, _) = pose_at(SLIDE_ROLL, START, 330); // a quarter of a 2 s roll after it starts
        assert!((p.angle - 20f64.to_radians()).abs() < 1e-12, "{}", p.angle);
        let (p, _) = pose_at(SLIDE_ROLL, START, 390); // three quarters
        assert!((p.angle + 20f64.to_radians()).abs() < 1e-12, "{}", p.angle);
        // The spin given is the angle's real rate of change (so Rapier moves the hull as the path does).
        for rel in [300, 317, 345, 402] {
            let (a, v) = pose_at(SLIDE_ROLL, START, rel);
            let (b, _) = pose_at(SLIDE_ROLL, START, rel + 1);
            let rate = (b.angle - a.angle) * PER_S;
            assert!((rate - v.2).abs() < 0.03, "rel {rel}: {rate} vs {}", v.2);
        }
    }

    #[test]
    fn tilt_turns_to_its_angle_in_half_a_second_and_holds_it() {
        let tilt = TestPath::Tilt {
            lift_px: 80.0,
            roll_deg: 20.0,
        };
        assert_eq!(pose_at(tilt, START, 59).0.angle, 0.0);
        let (p, v) = pose_at(tilt, START, 75);
        assert!((p.angle - 10f64.to_radians()).abs() < 1e-12);
        assert!((v.2 - 40f64.to_radians()).abs() < 1e-12, "20° in 0.5 s");
        let (p, v) = pose_at(tilt, START, 500);
        assert!((p.angle - 20f64.to_radians()).abs() < 1e-12);
        assert_eq!(v, (0.0, 0.0, 0.0));
    }

    /// On the server: a hover path lifts the first ship 80 px, `PutOnDeck` stands player 0 on its roof, and they
    /// stay there; `TestPath(Off)` hands the ship back to the physics (it falls).
    #[test]
    fn put_on_deck_stands_you_on_the_lifted_roof() {
        let mut s = Server::new(flat_world());
        let plan = ShipPlan {
            top_left: (200, 160),
            with_crate: false,
            layout: Vec::new(),
        };
        let (ship, _) = s.add_ship(&plan).unwrap();
        s.add_player(0, 100.0, 178.0);
        let tick = |s: &mut Server, n: u32| {
            for _ in 0..n {
                s.handle(ClientMsg::Input(0, PlayerInput::default()));
                s.tick();
            }
        };
        tick(&mut s, 10);
        let parked = s.pieces()[&ship].pose;
        let floating = |c| ClientMsg::Debug(DebugCmd::Floating(c));
        s.handle(floating(FloatingCmd::TestPath(TestPath::Hover {
            lift_px: 80.0,
        })));
        s.handle(floating(FloatingCmd::PutOnDeck { ship: 0, u: 6.0 }));
        tick(&mut s, 30);
        let pose = s.pieces()[&ship].pose;
        assert!((pose.y - (parked.y - 80.0)).abs() < 0.5, "lifted: {pose:?}");
        let me = s.players()[0];
        let width = s.world().size().width_px() as f64;
        let feet = (me.x + PLAYER_W as f64 / 2.0, me.y + PLAYER_H as f64);
        let (u, v) = to_local(pose, feet, width);
        assert!(me.on_ground, "standing on the roof");
        assert!(
            (u - 6.0).abs() < 0.5 && (v + 20.0).abs() < 1.0,
            "({u}, {v})"
        );
        s.handle(floating(FloatingCmd::TestPath(TestPath::Off)));
        tick(&mut s, 30);
        assert!(s.pieces()[&ship].pose.y > pose.y + 5.0, "let go, it falls");
    }
}
