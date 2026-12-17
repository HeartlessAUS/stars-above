//! # Ships on screen and at the keyboard (M5, plan G-0019)
//!
//! **What it's for.** Everything the window adds for ships. The ship and its crate are ordinary pieces, so the piece
//! layer already draws them turned to their angle; this file adds the rest:
//! - **Input** ([`ship_input`]): E (get in / out), W (thrust), A/D (tilt) and keys-or-mouse, from your settings
//!   (`sa_settings` `ships.rs`; Hearty's Q-0018 choice: keys by default). The server only reads them for a rider.
//! - **E's two jobs** ([`e_is_for_ship`]): E is also "next block". Next to a seat, or riding, it's for the ship.
//! - **Drawing** ([`draw_ships`], [`draw_rider`]): each ship's seat, the thruster flame (cosmetic, from
//!   `PlayerState::flame`; never particles), and you in the seat, tilted with the ship.
//! - **A hint line** ([`draw_hint`]): "E: get in" by a seat; the flying keys while riding.
//!
//! ```text
//!   keys ──ship_input──► PlayerInput {interact, thrust, tilt, ship_controls} ──► server ship.rs
//!   server ──PlayerState {riding, flame, can_board}──► draw_rider / draw_ships / draw_hint
//! ```
//!
//! The camera follows the ship by itself: a rider's position IS the seat, and the camera follows the player.
//! Ship frame: px from the centre of the ship's picture, y down, turned with the ship (clockwise +), as on the server.

use crate::input;
use crate::world_view::{SUIT, Screen}; // SUIT: our suit's colour, so a rider and a walker match
use macroquad::prelude::*;
use sa_client::session::Session;
use sa_net::{PlayerInput, PlayerState, ShipControls};
use sa_server::{PLAYER_H, PLAYER_W};
use sa_settings::Settings;

/// The ship part of this frame's input, from the settings (the rest of the fields are left at their defaults).
pub fn ship_input(s: &Settings) -> PlayerInput {
    let ship_controls = match s.choice("ships.controls") {
        "mouse" => ShipControls::Mouse,
        _ => ShipControls::Keys,
    };
    PlayerInput {
        // "Held or pressed this frame": the server acts when E goes down, so a quick tap still counts.
        interact: input::active(s, "keys.interact"),
        thrust: input::down(s, "keys.thrust"),
        tilt: input::down(s, "keys.tilt_right") as i8 - input::down(s, "keys.tilt_left") as i8,
        ship_controls,
        ..Default::default()
    }
}

/// Is the interact key (E) about a ship right now, so it must NOT also pick the next block? Only when it shares a
/// key with "next block" and you're riding or within reach of a seat (the server tells us: `can_board`).
pub fn e_is_for_ship(s: &Settings, session: &Session) -> bool {
    let me = session.me();
    let shared = s.choice("keys.interact") == s.choice("keys.next_material");
    shared && (me.riding.is_some() || me.can_board.is_some())
}

/// Turn a point in a ship's own frame by the ship's angle (clockwise +, y down) and move it to `centre`.
///
/// WHY these signs: on screen y points down, so turning clockwise by `a` maps (u, v) to
/// (u·cos a − v·sin a, u·sin a + v·cos a), the same formula the server uses (`ship.rs` `to_world`).
fn turn(centre: (f64, f64), angle: f64, (u, v): (f64, f64)) -> (f64, f64) {
    let (sin, cos) = angle.sin_cos();
    (centre.0 + u * cos - v * sin, centre.1 + u * sin + v * cos)
}

/// A rectangle `(u, v, w, h)` (top-left and size, in a frame turned by `angle` about `centre`) drawn turned.
fn turned_rect(screen: &Screen, centre: (f64, f64), angle: f64, r: (f64, f64, f64, f64), c: Color) {
    let (u, v, w, h) = r;
    let (x, y) = turn(centre, angle, (u + w / 2.0, v + h / 2.0));
    let (sx, sy) = screen.at(x, y);
    let params = DrawRectangleParams {
        offset: vec2(0.5, 0.5), // turn about the rectangle's middle
        rotation: angle as f32,
        color: c,
    };
    draw_rectangle_ex(sx, sy, screen.len(w), screen.len(h), params);
}

/// Our player in the seat, tilted with the ship. Returns false when we're not riding (the caller draws us walking).
pub fn draw_rider(screen: &Screen, session: &Session) -> bool {
    let me = session.me();
    let Some(p) = me.riding.and_then(|id| session.pieces.get(&id)) else {
        return false;
    };
    let angle = session.piece_draw_pose(p).angle;
    let (x, y) = session.player_draw_pos();
    let centre = (x + PLAYER_W as f64 / 2.0, y + PLAYER_H as f64 / 2.0);
    draw_body(screen, centre, angle, me.facing, SUIT);
    true
}

/// Another player (M7) riding ship `riding`, drawn in its seat and tilted with the ship like [`draw_rider`], in
/// their own suit colour. `top_left` is their blended box position (a rider's position IS the seat). Returns false
/// when they're walking, or when this window doesn't have the ship's piece yet (the caller draws them standing).
///
/// WHY here and not in `world_view::draw_others`: the M5 + M7 merge; the turned body lives in this file, and the
/// guest's own rider already used it, so other riders look the same as ours.
pub fn draw_other_rider(
    screen: &Screen,
    session: &Session,
    riding: Option<u32>,
    top_left: (f64, f64),
    facing: i8,
    suit: Color,
) -> bool {
    let Some(p) = riding.and_then(|id| session.pieces.get(&id)) else {
        return false;
    };
    let angle = session.piece_draw_pose(p).angle;
    let centre = (
        top_left.0 + PLAYER_W as f64 / 2.0,
        top_left.1 + PLAYER_H as f64 / 2.0,
    );
    draw_body(screen, centre, angle, facing, suit);
    true
}

/// The player's body: the same parts and colours as `world_view::draw_figure`, but turned about the box's middle.
fn draw_body(screen: &Screen, centre: (f64, f64), angle: f64, facing: i8, suit: Color) {
    let (w, h) = (PLAYER_W as f64, PLAYER_H as f64);
    // Each part's top-left measured from the box's top-left, as in draw_player; moved to the box's middle here.
    let part = |dx: f64, dy: f64, pw: f64, ph: f64, c: Color| {
        turned_rect(
            screen,
            centre,
            angle,
            (dx - w / 2.0, dy - h / 2.0, pw, ph),
            c,
        );
    };
    part(0.0, 0.0, w, h, Color::from_rgba(28, 30, 40, 255)); // outline
    part(1.0, 7.0, w - 2.0, 9.0, suit); // suit
    part(
        1.0,
        16.0,
        w - 2.0,
        h - 17.0,
        Color::from_rgba(60, 62, 78, 255),
    ); // legs and boots
    part(2.0, 1.0, w - 4.0, 6.0, Color::from_rgba(210, 214, 224, 255)); // helmet
    let visor_x = if facing >= 0 { w - 5.0 } else { 2.0 };
    part(visor_x, 2.0, 3.0, 3.0, Color::from_rgba(70, 190, 220, 255)); // visor
}

/// Every ship's seat (the built-in server's ships; a guest gets them from the host, `Session::seats`) and every
/// firing thruster's flame. Drawn after the pieces, before the players.
pub fn draw_ships(screen: &Screen, session: &Session) {
    for (id, u, v) in session.seats() {
        if let Some(p) = session.pieces.get(&id) {
            let pose = session.piece_draw_pose(p);
            draw_seat(screen, (pose.x, pose.y), pose.angle, (u, v));
        }
    }
    for player in session.all_players() {
        draw_flame(screen, session, &player);
    }
}

/// A seat: a cushion at the rider's hips and a back rest behind them (`seat` = where the rider's middle goes).
fn draw_seat(screen: &Screen, centre: (f64, f64), angle: f64, (u, v): (f64, f64)) {
    let c = Color::from_rgba(92, 70, 52, 255);
    turned_rect(screen, centre, angle, (u - 6.0, v + 4.0, 12.0, 3.0), c); // cushion
    turned_rect(screen, centre, angle, (u - 7.0, v - 4.0, 2.0, 11.0), c); // back rest
}

/// The flame under a firing thruster: two flickering triangles pointing along the ship's "down".
///
/// WHY only a picture: the exhaust is cosmetic in Spike 0 (G-0019). It pushes nothing, so it never stirs sand or
/// water, and it never disturbs held sand (Hearty's Q-0019): nothing in the world knows it's there.
fn draw_flame(screen: &Screen, session: &Session, player: &PlayerState) {
    let (Some(ship), Some(at)) = (player.riding, player.flame) else {
        return;
    };
    let Some(p) = session.pieces.get(&ship) else {
        return;
    };
    let pose = session.piece_draw_pose(p);
    let (u, v) = (at.0 as f64, at.1 as f64);
    // A flicker: the flame's length wobbles a few times a second (time-based, so it's the same at any frame rate).
    let flicker = 1.0 + 0.25 * (get_time() * 31.0).sin() * (get_time() * 17.0).cos();
    let flame = |half: f64, len: f64, c: Color| {
        let pts = [(u - half, v), (u + half, v), (u, v + len * flicker)];
        let [a, b, tip] = pts.map(|q| {
            let (x, y) = turn((pose.x, pose.y), pose.angle, q);
            let (sx, sy) = screen.at(x, y);
            vec2(sx, sy)
        });
        draw_triangle(a, b, tip, c);
    };
    flame(5.0, 16.0, Color::from_rgba(255, 120, 40, 220)); // outer, orange
    flame(2.5, 9.0, Color::from_rgba(255, 230, 120, 240)); // inner, yellow
}

/// One line at the bottom of the screen: how to get in by a seat, or the flying keys while riding. Spike 1 M1 run 2
/// (C6): above the edge of space the "get out" part says why E does nothing there; the client asks the same
/// `Tuning::can_leave_at` the server does, so nothing is sent for it (P-05 rule 1).
pub fn draw_hint(session: &Session, s: &Settings) {
    let me = session.me();
    let e = input::label(s, "keys.interact");
    let text = if me.riding.is_some() {
        let thrust = input::label(s, "keys.thrust");
        let steer = match s.choice("ships.controls") {
            "mouse" => "mouse steers".to_string(),
            _ => format!(
                "{}/{} tilt",
                input::label(s, "keys.tilt_left"),
                input::label(s, "keys.tilt_right")
            ),
        };
        let out = if session.tuning().can_leave_at(session.player_draw_pos().1) {
            format!("{e} get out")
        } else {
            "Can't get out: above the edge of space".to_string()
        };
        format!("{thrust} thrust   {steer}   {out}")
    } else if me.can_board.is_some() {
        format!("{e}: get in")
    } else {
        return;
    };
    let size = 22.0;
    let dims = measure_text(&text, None, size as u16, 1.0);
    let (x, y) = ((screen_width() - dims.width) / 2.0, screen_height() - 40.0);
    draw_rectangle(
        x - 8.0,
        y - dims.offset_y - 6.0,
        dims.width + 16.0,
        dims.height + 12.0,
        Color::new(0.0, 0.0, 0.0, 0.55),
    );
    draw_text(&text, x, y, size, WHITE);
}
