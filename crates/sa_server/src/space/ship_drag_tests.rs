//! Tests for air drag on a ship and its crate (Spike 1 M1 run 3, Q-0025's "topple"): the air must slow a ship
//! without turning it. A level ship falling through thick air, with or without its loose crate, stays level.
//!
//! The world is the Spike 0 size, all air (no ground to hit): the ship is put high up and falls into ever thicker
//! air, reaching its terminal speed. Nothing steers it (no rider).

use crate::{Server, ShipPlan};
use sa_net::{ClientMsg, DebugCmd, SpaceCmd};
use sa_world::{Material, World, WorldSize};

/// A ship (with or without its crate) put level and still 1,400 px above the average ground at air drag `drag`,
/// then left to fall for `ticks` ticks. Returns the largest tilt seen (degrees, either way) and its final speed.
fn fall_through_air(drag: f64, with_crate: bool, ticks: u32) -> (f64, f64) {
    let mut s = Server::new(World::new_filled(WorldSize::SPIKE0, 0, Material::Air));
    s.handle(ClientMsg::Debug(DebugCmd::Space(SpaceCmd::AirDrag(drag))));
    let plan = ShipPlan {
        top_left: (4000, 100),
        with_crate,
        layout: Vec::new(),
    };
    let (ship, _) = s.add_ship(&plan).unwrap();
    s.tick();
    s.handle(ClientMsg::Debug(DebugCmd::Space(SpaceCmd::PlaceShip(
        1400.0, 0.0, 0.0,
    ))));
    let mut worst: f64 = 0.0;
    for _ in 0..ticks {
        s.tick();
        worst = worst.max(s.pieces()[&ship].pose.angle.to_degrees().abs());
    }
    let (vx, vy, _) = s.pieces()[&ship].velocity();
    (worst, vx.hypot(vy))
}

/// Run 3 (Q-0025's topple): the air slows a level ship without turning it, at full air and at half, with its crate
/// in the hold and without. WHY with the crate: it sits right of the ship's middle. Before the fix only the hull
/// felt the drag, so the hull was braked and the crate wasn't: the crate pressed on the hold's floor off-centre
/// and turned the ship.
#[test]
fn a_level_ship_falling_through_thick_air_stays_level() {
    for drag in [1.0, 0.5] {
        for with_crate in [false, true] {
            let (worst, speed) = fall_through_air(drag, with_crate, 200);
            println!(
                "PROBE fall: drag {drag}, crate {with_crate}: worst tilt {worst:.3}°, speed {speed:.0} px/s"
            );
            assert!(
                worst <= 1.0,
                "drag {drag}, crate {with_crate}: tilted {worst:.2}° while falling"
            );
            assert!(speed < 900.0, "the air slowed it: {speed:.0} px/s");
        }
    }
}
