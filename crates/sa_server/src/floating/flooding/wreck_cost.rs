//! What a sunken wreck far from every player costs (fix run 21): a measurement, run by hand:
//! `cargo test --profile play -p sa_server --lib wreck_cost -- --ignored --nocapture`.
//!
//! **What it's for.** Before fix run 21 a wreck lying full of water counted as "still flooding" for ever, so the sea
//! round it (the players' zone radius) stepped every tick instead of every 4th. This measures both rules on the same
//! wreck, in alternating stretches: the old rule is put back by renewing the wreck's stamp before every tick, which is
//! exactly what it did. Two seas: one at rest (its chunks sleep, so neither rule costs anything) and one that keeps
//! moving (a little water is lifted and dropped all along it).

use crate::Server;
use sa_world::{Material, World, WorldSize};

/// The sea's columns, its top row and its floor.
const SEA: std::ops::Range<i64> = 3200..7040;
const TOP: i64 = 110;
const FLOOR: i64 = 200;

/// A world 160 chunks round with a sea 60 chunks wide and 90 px deep, a holed tiny ship lying full on its bottom in the
/// middle, and a player on land ~2,000 px outside it. Returns (server, ship id).
fn far_wreck() -> (Server, u32) {
    let size = WorldSize {
        chunks_x: 160,
        chunks_y: 8,
    };
    let mut w = World::new_filled(size, 0, Material::Air);
    for bx in 0..size.width_blocks() {
        for by in TOP / 8..64 {
            let sea = SEA.contains(&(bx * 8)) && by < FLOOR / 8;
            let m = if by >= 62 {
                Material::Bedrock
            } else {
                Material::Dirt
            };
            if !sea {
                w.fill_block(bx, by, m);
            }
        }
    }
    let hull = |x: i64, y: i64| (5120..5176).contains(&x) && y >= 160;
    for x in SEA {
        for y in TOP..FLOOR {
            if !hull(x, y) {
                w.set(x, y, Material::Water);
            }
        }
    }
    let mut s = Server::new(w);
    s.tuning.floating.model = sa_net::FloatingModel::Spike1;
    let plan = crate::ship::ShipPlan {
        top_left: (5120, 160),
        with_crate: false,
        layout: Vec::new(),
    };
    let (ship, _) = s.add_ship(&plan).unwrap();
    s.add_player(0, 1200.0, 90.0);
    s.tick();
    s.open_hole(0, 6, 2); // the hold's outer wall
    for _ in 0..1800 {
        s.tick();
    }
    assert_eq!(s.room_water(ship)[1], s.room_sizes(ship)[1], "full");
    (s, ship)
}

/// Lift one surface pixel and drop it 40 px along, every 128 px of the sea.
fn stir(s: &mut Server) {
    for x in SEA.step_by(128).skip(1) {
        let top = (90..FLOOR).find(|&y| s.world.get(x, y) == Material::Water);
        if let Some(y) = top
            && s.world.get(x + 40, 95) == Material::Air
        {
            s.write_pixel(x, y, Material::Air);
            s.write_pixel(x + 40, 95, Material::Water);
        }
    }
}

/// `ticks` ticks; returns (chunk steps, simulation µs a tick, whole tick µs).
fn stretch(s: &mut Server, ship: u32, old_rule: bool, moving: bool, ticks: u64) -> (u64, f64, f64) {
    let (mut steps, mut sim, mut whole) = (0u64, 0u64, 0u128);
    for _ in 0..ticks {
        if moving {
            stir(s);
        }
        if old_rule {
            s.floating.flood.flowed_at.insert(ship, s.tick);
        }
        let t = std::time::Instant::now();
        s.tick();
        whole += t.elapsed().as_micros();
        let st = s.sim_stats();
        steps += st.active_chunks as u64;
        sim += st.step_us;
    }
    let n = ticks as f64;
    (steps, sim as f64 / n, whole as f64 / n)
}

#[test]
#[ignore = "a measurement: run by hand (see the file header)"]
fn wreck_cost_far_from_every_player() {
    for moving in [false, true] {
        let (mut s, ship) = far_wreck();
        stretch(&mut s, ship, false, moving, 300); // let the stirring (or the rest) settle in
        println!("sea {}:", if moving { "moving" } else { "at rest" });
        for round in 1..=4 {
            for old in [true, false] {
                let (steps, sim, tick) = stretch(&mut s, ship, old, moving, 600);
                println!(
                    "  round {round} {}: {steps} chunk steps in 600 ticks, sim {sim:.0} µs, tick {tick:.0} µs",
                    if old { "old rule" } else { "new rule" }
                );
            }
        }
    }
}
