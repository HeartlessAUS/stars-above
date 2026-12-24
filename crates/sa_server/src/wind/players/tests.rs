//! Tests of the wind on players: the three ways through the air, who is left alone, walking on the ground, down a slope
//! and on decks, and shelter behind a ship's own walls.

use super::*;
use crate::ShipPlan;
use crate::wind::tests::{hold, set};
use sa_net::{ClientMsg, DebugCmd, TuneValue, WindCmd};
use sa_world::{Material, World, WorldSize};

fn wind(model: WindPlayerModel, carry: (f64, f64)) -> PlayerWind {
    PlayerWind {
        model,
        always: false,
        carry,
        push: (184.0, -80.0),
        brake: 0.0,
        walk: (0.75, 1.05),
    }
}

/// Steer moves what the keys aim for, drift leaves it and carries, force takes the brakes off only while no key is
/// held.
#[test]
fn each_model_does_its_own_thing_sideways() {
    let steer = wind(WindPlayerModel::Steer, (60.0, 0.0));
    assert_eq!(steer.steer(-100.0, 900.0, true), (-40.0, 900.0));
    assert_eq!(steer.steer(0.0, 400.0, false), (60.0, 400.0));
    assert_eq!(steer.drift(), 0.0);
    let drift = wind(WindPlayerModel::Drift, (60.0, 0.0));
    assert_eq!(drift.steer(-100.0, 900.0, true), (-100.0, 900.0));
    assert_eq!(drift.drift(), 60.0);
    let force = wind(WindPlayerModel::Force, (60.0, 0.0));
    assert_eq!(force.steer(-100.0, 900.0, true), (-100.0, 900.0));
    assert_eq!(force.steer(0.0, 400.0, false), (0.0, 0.0));
}

/// An updraught beats gravity up to its own speed, never slows a faster climb, and a side wind leaves a fall alone.
#[test]
fn a_fan_carries_you_up_no_faster_than_it_blows() {
    let dt = 1.0 / 60.0;
    let up = wind(WindPlayerModel::Steer, (0.0, -150.0));
    let mut vy = 300.0;
    for _ in 0..120 {
        vy = up.lift(vy + 900.0 * dt, 900.0, 400.0, dt);
    }
    assert_eq!(vy, -150.0);
    assert_eq!(up.lift(-225.0, 900.0, 400.0, dt), -225.0);
    let side = wind(WindPlayerModel::Steer, (60.0, 0.0));
    assert_eq!(side.lift(321.0, 900.0, 400.0, dt), 321.0);
}

/// Slice 2b: nothing up to 170 px/s, all of it from 200 on, a straight line between; either way it blows. A full hold at
/// or under the threshold is a plain switch.
#[test]
fn the_wind_takes_hold_between_a_storm_and_a_heavy_one() {
    let mut w = crate::wind::WindTuning::default();
    let at = |w: &crate::wind::WindTuning, v: f64| (w.hold_on_players(v), w.hold_on_players(-v));
    assert_eq!(at(&w, 160.0), (0.0, 0.0));
    assert_eq!(at(&w, 170.0), (0.0, 0.0));
    assert_eq!(at(&w, 185.0), (0.5, 0.5));
    assert_eq!(at(&w, 200.0), (1.0, 1.0));
    assert_eq!(at(&w, 400.0), (1.0, 1.0));
    w.player_full = 100.0;
    assert_eq!((at(&w, 170.0).0, at(&w, 170.1).0), (0.0, 1.0));
}

/// A quarter slower into a heavy storm at the ground, a twentieth faster with it; half the wind does half; a tenth of
/// your speed is always left; and 0 stays 0, so nobody standing is moved.
#[test]
fn walking_follows_the_wind() {
    let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() + (a.1 - b.1).abs() < 1e-12;
    assert!(near(walk_factors(120.0, 0.25, 0.05), (0.75, 1.05)));
    assert!(near(walk_factors(-120.0, 0.25, 0.05), (1.05, 0.75)));
    assert!(near(walk_factors(60.0, 0.25, 0.05), (0.875, 1.025)));
    assert_eq!(walk_factors(900.0, 0.25, 0.05).0, WALK_LEAST);
    let w = wind(WindPlayerModel::Steer, (60.0, 0.0));
    assert_eq!(
        (w.walk(-100.0), w.walk(100.0), w.walk(0.0)),
        (-75.0, 105.0, 0.0)
    );
}

/// Flat bedrock from x 800 to 2,400 in `weather`, with no gusts (so the numbers are the settings' own).
fn yard(weather: &str) -> Server {
    let mut t = crate::Tuning::default();
    t.set_planet(WorldSize::SPIKE0);
    let mut w = World::new_filled(WorldSize::SPIKE0, 4, Material::Air);
    let ground = t.planet.ground_y_px as i64;
    for y in ground..ground + 32 {
        for x in 800..2_400 {
            w.set(x, y, Material::Bedrock);
        }
    }
    let mut s = Server::new(w);
    set(&mut s, "weather.change_s", TuneValue::Float(0.0));
    for key in ["weather.storm_gusts", "weather.heavy_gusts"] {
        set(&mut s, key, TuneValue::Float(0.0));
    }
    hold(&mut s, weather);
    s
}

/// The yard's ground line.
fn ground(s: &Server) -> f64 {
    s.tuning.planet.ground_y_px.floor()
}

/// How far (px) player 0 gets in `ticks` ticks holding `move_x`.
fn goes(s: &mut Server, move_x: i8, ticks: u32) -> f64 {
    let x = s.players()[0].x;
    for _ in 0..ticks {
        let input = PlayerInput {
            move_x,
            ..Default::default()
        };
        s.handle(ClientMsg::Input(0, input));
        s.tick();
    }
    s.players()[0].x - x
}

/// Which way this seed's wind blows (its sign).
fn way(s: &Server) -> i8 {
    if s.wind.weather.base_px_s > 0.0 {
        1
    } else {
        -1
    }
}

/// The table's row by row, on the ground: a storm leaves a walk alone to the last bit and isn't even looked at; a heavy
/// one makes it a quarter slower into the wind and a twentieth faster with it; standing for 5 s moves nobody 1 bit.
#[test]
fn a_heavy_storm_slows_a_walk_and_a_storm_does_not() {
    let walk = |weather: &str| {
        let mut s = yard(weather);
        let y = ground(&s) - PLAYER_H as f64;
        s.add_player(0, 1_000.0, y);
        goes(&mut s, 0, 10);
        let still = goes(&mut s, 0, 300);
        let way = way(&s);
        goes(&mut s, way, 20); // up to speed
        let with = goes(&mut s, way, 60).abs();
        goes(&mut s, -way, 40);
        let into = goes(&mut s, -way, 60).abs();
        (still, with, into, s.wind.stats.samples_max)
    };
    assert_eq!(walk("Calm").0, 0.0);
    let (still, with, into, looks) = walk("Storm");
    assert_eq!((still, looks), (0.0, 0));
    assert!((with - 100.0).abs() < 1e-6 && (into - 100.0).abs() < 1e-6);
    let (still, with, into, looks) = walk("HeavyStorm");
    assert_eq!((still, looks), (0.0, 1));
    assert!((with - 105.0).abs() < 1.0, "with it: {with}");
    assert!((into - 75.0).abs() < 1.0, "into it: {into}");
}

/// Down a slope of 1 px in 1 the feet leave the ground at every step. That is still walking: into a heavy storm the walk
/// down is a quarter slower like the walk on the flat, not the half slower a jump is. A drop deeper than a block is a
/// fall, and the wind carries it.
#[test]
fn walking_down_a_slope_is_still_walking() {
    let down = |weather: &str| {
        let mut s = yard(weather);
        s.tick();
        let (way, g) = (way(&s) as i64, ground(&s) as i64);
        // A hill whose side falls away into the wind: 150 px high, its top round x 2000.
        for h in 0..150i64 {
            for d in -40..150 - h {
                s.world.set(2_000 - way * d, g - 1 - h, Material::Bedrock);
            }
        }
        let top = (g - 150) as f64 - PLAYER_H as f64;
        s.add_player(0, 2_000.0 + way as f64 * 15.0, top);
        goes(&mut s, -way as i8, 50); // over the edge and down
        let (x, ticks) = (s.players()[0].x, 60);
        let went = goes(&mut s, -way as i8, ticks).abs();
        assert!(s.players()[0].y > top + 30.0, "down the slope from {x}");
        went
    };
    let (calm, heavy) = (down("Calm"), down("HeavyStorm"));
    let share = heavy / calm;
    assert!((0.68..0.80).contains(&share), "{heavy} of {calm}: {share}");
}

/// Under a roof there is no wind, so no slowing, in the same storm.
#[test]
fn walking_under_a_roof_is_as_fast_as_ever() {
    let mut s = yard("HeavyStorm");
    let g = ground(&s) as i64;
    for x in 900..1_200 {
        s.world.set(x, g - 40, Material::Bedrock);
    }
    s.add_player(0, 1_050.0, (g - PLAYER_H) as f64);
    s.tick();
    let way = way(&s);
    goes(&mut s, -way, 20);
    let into = goes(&mut s, -way, 40).abs();
    assert!((into - 100.0 * 40.0 / 60.0).abs() < 1e-6, "{into}");
}

/// A sideways fan counts in calm and in a storm too weak to move anyone, and walking into it is slower; the storm adds
/// nothing to it.
#[test]
fn a_fan_counts_whatever_the_weather() {
    let into = |weather: &str| {
        let mut s = yard(weather);
        let g = ground(&s);
        s.handle(ClientMsg::Debug(DebugCmd::Wind(WindCmd::AddSource {
            x0: 500.0,
            y0: 0.0,
            x1: 1_500.0,
            y1: 1_000.0,
            vx: 120.0,
            vy: 0.0,
            edge_px: 0.0,
            strength: 1.0,
        })));
        s.add_player(0, 1_000.0, g - PLAYER_H as f64);
        goes(&mut s, -1, 20);
        goes(&mut s, -1, 60)
    };
    let (calm, storm) = (into("Calm"), into("Storm"));
    assert!((calm + 75.0).abs() < 1.0, "{calm}");
    assert!((storm - calm).abs() < 1e-6, "{storm}, in calm {calm}");
}

/// On a ship's deck lying on the ground the same rule holds: a quarter slower into the wind, a twentieth faster with it,
/// nothing standing still. (The deck is long and bare: 24 blocks.)
#[test]
fn a_deck_feels_the_same_wind() {
    let mut s = yard("HeavyStorm");
    let g = ground(&s) as i64;
    let plan = ShipPlan {
        top_left: (1_000, g - 16),
        with_crate: false,
        layout: vec!["H".repeat(24), "H".repeat(24)],
    };
    let (ship, _) = s.add_ship(&plan).unwrap();
    for _ in 0..60 {
        s.tick();
    }
    let way = way(&s);
    let deck = s.pieces()[&ship].bounds().1;
    s.add_player(0, 1_091.0, (deck - PLAYER_H) as f64);
    goes(&mut s, 0, 20);
    assert_eq!(s.player_place(0), Some(Place::Ship(ship)));
    let still = goes(&mut s, 0, 60);
    assert!(still.abs() < 0.01, "standing: {still}");
    goes(&mut s, -way, 15);
    let into = goes(&mut s, -way, 30).abs();
    goes(&mut s, way, 15);
    let with = goes(&mut s, way, 30).abs();
    assert_eq!(s.player_place(0), Some(Place::Ship(ship)));
    // (On the deck they stand 16 px higher than on the ground, where it blows about 2.5% harder.)
    assert!((into - 37.5).abs() < 1.0, "into it: {into}");
    assert!((with - 52.5).abs() < 1.0, "with it: {with}");
}

/// On a loose slab of stone (a plain piece, one block thick, so nobody is "aboard" it) the walk is the ground's too.
#[test]
fn a_loose_piece_feels_the_same_wind() {
    let mut s = yard("HeavyStorm");
    s.tuning.particles.settle = false; // it stays a loose piece for the whole test
    let g = ground(&s) as i64;
    let slab = s.add_rock((1_000, g - 8), 256, 8, Material::Stone as u8);
    s.add_player(0, 1_120.0, (g - 8 - PLAYER_H) as f64);
    goes(&mut s, 0, 5);
    let way = way(&s);
    goes(&mut s, way, 15);
    let with = goes(&mut s, way, 30).abs();
    goes(&mut s, -way, 20);
    let into = goes(&mut s, -way, 30).abs();
    assert!(s.pieces().contains_key(&slab), "still a loose piece");
    assert_eq!(s.player_place(0), Some(Place::Planet));
    let (y, top) = (s.players()[0].y, s.pieces()[&slab].bounds().1);
    let above = top as f64 - (y + PLAYER_H as f64);
    assert!(above.abs() <= 2.0, "still on it: {above} px above its top");
    assert!((into - 37.5).abs() < 1.0, "into it: {into}");
    assert!((with - 52.5).abs() < 1.0, "with it: {with}");
}

/// A body's own walls and roofs, by the world's rule: none under its roof or right behind its wall, more the further
/// away, all of it on the open deck and upwind of the wall.
#[test]
fn a_ships_own_walls_shelter() {
    let reach = ShelterReach {
        wall_px: 96.0,
        roof_px: 256.0,
    };
    // 160 × 64 px: a deck along the bottom, a cabin (a roof on two walls) from 40 to 80.
    let mut b = Bitmap::new(160, 64);
    for y in 0..64 {
        for x in 0..160 {
            let deck = y >= 56;
            let cabin = (40..80).contains(&x) && y >= 16 && (y < 24 || !(48..72).contains(&x));
            if deck || cabin {
                b.set(x, y, 7);
            }
        }
    }
    let feet = |x: f64, blows: f64| past_own_walls(&b, (x - 80.0, 45.0 - 32.0), blows, reach);
    assert_eq!(feet(60.0, 1.0), 0.0, "in the cabin");
    assert_eq!(feet(80.0, 1.0), 0.0, "right behind it");
    assert!((feet(128.0, 1.0) - 0.5).abs() < 0.06, "48 px behind it");
    assert_eq!(feet(20.0, 1.0), 1.0, "in front of it");
    assert_eq!(feet(39.0, -1.0), 0.0, "the wind from the other side");
    assert_eq!(feet(120.0, -1.0), 1.0);
}

/// What the slice costs a tick (a measurement, run by hand in release): one look for a player on the ground in a storm
/// and in a heavy one, for one on the deck of a ship with a tall cabin (its walls are looked at), and the question which
/// of 20 rafts have a closed room.
#[test]
#[ignore = "a measurement: run by hand in release"]
fn what_wind_on_foot_costs() {
    let time = |what: &str, s: &mut Server, f: &dyn Fn(&mut Server)| {
        let started = std::time::Instant::now();
        for _ in 0..100_000 {
            f(s);
        }
        let ns = started.elapsed().as_nanos() as f64 / 100_000.0;
        println!("{what}: {:.2} µs", ns / 1_000.0);
    };
    for weather in ["Calm", "Storm", "HeavyStorm"] {
        let mut s = yard(weather);
        let y = ground(&s) - PLAYER_H as f64;
        s.add_player(0, 1_500.0, y);
        s.tick();
        time(
            &format!("a player on the ground, {weather}"),
            &mut s,
            &|s| {
                std::hint::black_box(s.wind_on_player(0));
            },
        );
    }
    let mut s = yard("HeavyStorm");
    let mut layout = vec!["HHHH....................".to_string(); 12];
    layout.extend(vec!["H".repeat(24); 2]);
    let plan = ShipPlan {
        top_left: (1_000, ground(&s) as i64 - 14 * 8),
        with_crate: false,
        layout,
    };
    let (ship, _) = s.add_ship(&plan).unwrap();
    s.tick();
    s.add_player(0, 1_091.0, ground(&s) - 16.0 - PLAYER_H as f64);
    s.players[0].place = Place::Ship(ship);
    (s.players[0].x, s.players[0].y) = (-40.0, 40.0 - PLAYER_H as f64);
    time("a player behind a 12 block high cabin", &mut s, &|s| {
        std::hint::black_box(s.wind_on_player(0));
    });
    let mut s = yard("HeavyStorm");
    for i in 0..20 {
        (s.add_loose_layout(&["RAFT".to_string()], (8 + i * 200, 200))).unwrap();
    }
    s.tuning.bodies.room_builds_per_tick = 8;
    for _ in 0..5 {
        s.tick();
    }
    println!("{} rafts kept", s.kept_by_rooms().len());
    time("which of them stay bodies", &mut s, &|s| {
        std::hint::black_box(s.kept_by_rooms());
    });
}

/// A leaning deck: a side wind blows along it, never up off it; what blows straight up lifts less.
#[test]
fn a_side_wind_never_lifts_you_off_a_leaning_deck() {
    let mut s = yard("HeavyStorm");
    let plan = ShipPlan {
        top_left: (1_000, 200),
        with_crate: false,
        layout: vec!["H".repeat(24), "H".repeat(24)],
    };
    let (ship, _) = s.add_ship(&plan).unwrap();
    s.tick();
    let at = s.pieces()[&ship].pose;
    let tilt = sa_net::SpaceCmd::PlaceShip(at.x, at.y, 30.0);
    s.handle(ClientMsg::Debug(DebugCmd::Space(tilt)));
    s.add_player(0, at.x - 5.0, at.y - 60.0);
    s.tick();
    s.players[0].place = Place::Ship(ship);
    (s.players[0].x, s.players[0].y) = (-5.0, -8.0 - PLAYER_H as f64);
    let w = s.wind_on_player(0).unwrap();
    assert_eq!(w.carry.1, 0.0);
    assert!(w.carry.0.abs() > 20.0, "{w:?}");
}
