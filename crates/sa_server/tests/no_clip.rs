//! # No-clip through rock (outside review GP-03): placing a block into a player never lifts them through a ceiling
//!
//! **The bug.** Each tick the server took every player's box BEFORE anyone moved, then moved each player and let them
//! edit, checking placed blocks against those old boxes. So a player who jumped this tick could place a block into
//! the space they had just moved into (or a second player could place one onto them). The next tick's "unstick" then
//! pushed the player straight up, through up to 256 px of rock: a way out of any sealed room.
//!
//! **What these tests hold the server to.** In a 32 px tunnel under a 48 px stone ceiling: jumping while placing a
//! block over your own head, or having someone else place one there as you jump, never puts a block inside you and
//! never takes you above the tunnel.
//!
//! Run: `cargo test -p sa_server --test no_clip`.

use sa_net::{ClientMsg, DebugCmd, PlayerInput};
use sa_server::{PLAYER_H, PLAYER_W, Server};
use sa_world::{Material, World, WorldSize};

/// The tunnel's ceiling: stone from y 120 down to here (y 168); the floor is at y 200.
const CEILING_BOTTOM: f64 = 168.0;

/// A flat world (dirt from y 200 down, bedrock at the bottom) with a stone ceiling over x 0..320, y 120..168, and
/// break-off off so the ceiling stays up.
fn tunnel() -> Server {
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
    for by in 15..21 {
        for bx in 0..40 {
            w.fill_block(bx, by, Material::Stone);
        }
    }
    let mut s = Server::new(w);
    s.handle(ClientMsg::Debug(DebugCmd::Crumble(false)));
    s
}

/// Jump, and place dirt just over the head of a player standing at x 100 (the block at x 96..104, y 168..176).
fn jump() -> PlayerInput {
    PlayerInput {
        jump: true,
        ..Default::default()
    }
}

fn place_over_head(mut input: PlayerInput) -> PlayerInput {
    input.place = true;
    input.place_material = Material::Dirt as u8;
    (input.aim_x, input.aim_y) = (100.0, 172.0);
    input
}

/// Player `id` is inside the tunnel and no world pixel is inside their box.
fn assert_in_the_tunnel_and_clear(s: &Server, id: u32, tick: u32) {
    let p = s.players().into_iter().find(|p| p.id == id).unwrap();
    assert!(
        p.y >= CEILING_BOTTOM - 0.5,
        "tick {tick}: player {id} went up through the rock ceiling (top of box y {:.2}, ceiling bottom {CEILING_BOTTOM})",
        p.y
    );
    let (x0, y0) = (p.x.floor() as i64, p.y.floor() as i64);
    let inside = s
        .world()
        .any_solid(x0 + 1, y0 + 1, x0 + PLAYER_W - 1, y0 + PLAYER_H - 1);
    assert!(
        !inside,
        "tick {tick}: a solid pixel is inside player {id}'s box at ({:.2}, {:.2})",
        p.x, p.y
    );
}

#[test]
fn placing_over_your_head_while_jumping_never_lifts_you_through_rock() {
    let mut s = tunnel();
    s.add_player(0, 100.0, 178.0);
    for _ in 0..20 {
        s.tick(); // land on the floor
    }
    for tick in 0..30 {
        s.handle(ClientMsg::Input(0, place_over_head(jump())));
        s.tick();
        assert_in_the_tunnel_and_clear(&s, 0, tick);
    }
}

#[test]
fn nobody_can_place_a_block_into_a_player_who_just_moved_there() {
    // Player 1 stands beside player 0 and places a block over player 0's head on the very tick player 0 jumps into
    // that space. Player 0 moves first (earlier in the list), so the placement must see where they are NOW.
    let mut s = tunnel();
    s.add_player(0, 100.0, 178.0);
    s.add_player(1, 130.0, 178.0);
    for _ in 0..20 {
        s.tick();
    }
    for tick in 0..30 {
        s.handle(ClientMsg::Input(0, jump()));
        s.handle(ClientMsg::Input(1, place_over_head(PlayerInput::default())));
        s.tick();
        assert_in_the_tunnel_and_clear(&s, 0, tick);
    }
}
