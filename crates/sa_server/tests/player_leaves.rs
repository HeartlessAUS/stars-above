//! # A player leaving lets go of what rested on them (outside review WS-04)
//!
//! **The bug.** Sand that settles on a player's head rests on their box; the simulation then sleeps. When the player
//! left (a guest disconnecting, `Server::remove_player`), nothing told the simulation, so the sand hovered in mid-air
//! where their head had been, for good (and a dry, player-shaped hole stayed in a lake). Boarding a ship already
//! woke the sand; leaving the game didn't.
//!
//! **What this test holds the server to:** after a player with sand on their head leaves, no sand is left hanging
//! over empty air.
//!
//! Run: `cargo test -p sa_server --test player_leaves`.

use sa_server::Server;
use sa_world::{Material, World, WorldSize};

/// A flat world: dirt from y 200 down, bedrock at the bottom, air above.
fn flat() -> World {
    let size = WorldSize {
        chunks_x: 16,
        chunks_y: 8,
    };
    let mut w = World::new_filled(size, 0, Material::Air);
    for by in 25..64 {
        for bx in 0..size.width_blocks() {
            let m = if by >= 62 {
                Material::Bedrock
            } else {
                Material::Dirt
            };
            w.fill_block(bx, by, m);
        }
    }
    w
}

/// Sand pixels in x0..x1, y0..y1 with air straight below them: sand hanging in mid-air.
fn hovering_sand(w: &World, (x0, x1): (i64, i64), (y0, y1): (i64, i64)) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            if w.get(x, y) == Material::Sand && w.get(x, y + 1) == Material::Air {
                out.push((x, y));
            }
        }
    }
    out
}

#[test]
fn sand_on_a_leaving_players_head_falls() {
    let mut w = flat();
    // A little sand straight over where the player will stand (box x 100..110, y 178..200).
    for y in 150..156 {
        for x in 102..108 {
            w.set(x, y, Material::Sand);
        }
    }
    let mut s = Server::new(w);
    s.wake_rect(100, 140, 110, 160); // the sand was put there by hand: tell the simulation to look at it
    s.add_player(1, 100.0, 178.0);
    for _ in 0..300 {
        s.tick(); // the sand falls onto the head and settles there; the simulation goes to sleep
    }
    let on_head = (100..110)
        .flat_map(|x| (160..178).map(move |y| (x, y)))
        .filter(|&(x, y)| s.world().get(x, y) == Material::Sand)
        .count();
    assert!(on_head > 0, "the test needs sand resting on the head");
    assert!(s.remove_player(1));
    for _ in 0..300 {
        s.tick();
    }
    let hovering = hovering_sand(s.world(), (90, 120), (140, 200));
    assert!(
        hovering.is_empty(),
        "{} sand pixels still hang where the player's head was (first {:?}); {on_head} rested on the head",
        hovering.len(),
        hovering.first()
    );
}
