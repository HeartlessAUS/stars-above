//! # The underlay: what the world sees of a piece, drawn under its picture (fix run 4, plan G-0034, issue E-0011)
//!
//! **What it's for.** Hearty's report E-0011 (float-boat, pixel-perfect look): "gaps with water". Water is pushed out
//! of every world pixel a piece covers (its footprint) and out of a ship's rooms (its holds and cabin), so those world
//! pixels are air. The window then draws the piece's picture over them, but the picture never covers exactly those
//! pixels: a turned texture covers parts of its edge pixels, RotSprite reshapes edges, and a ship's rooms are
//! see-through. So the air showed as sky (or as cave dark below the backdrop line, a level line across a tilted hold):
//!
//! ```text
//!   world:    water water [air air air air] water      ← the footprint + rooms (the server's rule)
//!   picture:        ░░░[hull ....rooms.... hull]░░░    ← a pixel short here, see-through in the rooms
//!   gap:            ^ sky-coloured sliver   ^ sky/cave inside the hold
//! ```
//!
//! The fix draws, under the picture, every world pixel the server counts as the piece: its own pixel colour for hull
//! pixels and a dark backdrop for room pixels, with the server's exact rule (`sa_server` `piece.rs` `pixel_under`:
//! a world pixel's centre turned back into the bitmap, nearest pixel). Water then always meets a hull pixel, and a
//! hold looks like the inside of a ship. The picture on top keeps the chosen look. Drawing only; setting
//! `look.ship_gaps` (filled / see_through).
//!
//! WHY a copy of the server's rule instead of calling it: `sa_server`'s footprint maths is private to it, and fix
//! run 4 may not change `sa_server`. The test below pins the copy to the rule's own definition; if the server's rule
//! changes, this must follow (noted for the merge).

use super::pixel_turn::{CLEAR, Rgba, Sprite};

/// A ship room's backdrop colour: the cave backdrop's dark brown (`apps/mq_client/src/water_view.rs` `CAVE_RGB`), so a
/// hold reads as an enclosed dark space, the same as the lower half of the hold already looked.
pub const ROOM_RGBA: Rgba = [30, 24, 22, 255];

/// Run 4 (D6): how much of water's own colour shows in a room's water, out of 255; the rest is the dark room behind
/// it. WHY not full water colour: a hold is a dark enclosed space, so its water reads as water in the dark (as the
/// sea does below the cave backdrop line), not as a bright patch of open sea on the side of the boat.
const ROOM_WATER_SHOW: u16 = 170;

/// Run 4 (D6): the colour a room's water pixel is drawn in: water's colour (`water`, from the materials table) laid
/// over the dark room backdrop ([`ROOM_RGBA`]).
pub fn room_water_rgba(water: [u8; 3]) -> Rgba {
    let mix = |w: u8, room: u8| -> u8 {
        ((w as u16 * ROOM_WATER_SHOW + room as u16 * (255 - ROOM_WATER_SHOW)) / 255) as u8
    };
    [
        mix(water[0], ROOM_RGBA[0]),
        mix(water[1], ROOM_RGBA[1]),
        mix(water[2], ROOM_RGBA[2]),
        255,
    ]
}

/// A piece's underlay: a picture whose pixel (i, j) is world pixel (left + i, top + j).
#[derive(Clone, Debug, PartialEq)]
pub struct Underlay {
    pub left: i64,
    pub top: i64,
    pub sprite: Sprite,
}

/// The bitmap pixel under world pixel (wx, wy) for a `w` × `h` bitmap whose centre is at `centre`, turned `angle`
/// (clockwise, y down). The server's rule exactly (`sa_server` `piece.rs` `pixel_under`).
pub fn pixel_under(
    w: i64,
    h: i64,
    centre: (f64, f64),
    angle: f64,
    wx: i64,
    wy: i64,
) -> Option<(i64, i64)> {
    let (s, c) = angle.sin_cos();
    let (hw, hh) = (w as f64 / 2.0, h as f64 / 2.0);
    let (dx, dy) = (wx as f64 + 0.5 - centre.0, wy as f64 + 0.5 - centre.1);
    let (lx, ly) = (dx * c + dy * s + hw, -dx * s + dy * c + hh);
    let (bx, by) = (lx.floor() as i64, ly.floor() as i64);
    (lx >= 0.0 && ly >= 0.0 && bx < w && by < h).then_some((bx, by))
}

/// Build the underlay of a piece: `colours` is its picture (`w` × `h`, see-through where it has no pixel), `room`
/// says which of its empty pixels are a room (ships; always false for other pieces), `centre` and `angle` its pose
/// at the last tick (where the world's water was pushed out).
pub fn build(
    colours: &Sprite,
    room: impl Fn(i64, i64) -> bool,
    centre: (f64, f64),
    angle: f64,
) -> Underlay {
    let (w, h) = (colours.w as i64, colours.h as i64);
    // The turned bitmap fits in this circle round the centre (the server's scan uses the same outer limit).
    let r = ((w * w + h * h) as f64).sqrt() / 2.0 + 1.0;
    let (left, top) = ((centre.0 - r).floor() as i64, (centre.1 - r).floor() as i64);
    let (right, bottom) = ((centre.0 + r).ceil() as i64, (centre.1 + r).ceil() as i64);
    let mut sprite = Sprite::new((right - left) as usize, (bottom - top) as usize);
    for wy in top..bottom {
        for wx in left..right {
            let Some((bx, by)) = pixel_under(w, h, centre, angle, wx, wy) else {
                continue;
            };
            let own = colours.get(bx, by);
            let px = if own != CLEAR {
                own
            } else if room(bx, by) {
                ROOM_RGBA
            } else {
                continue;
            };
            sprite.px[((wy - top) * sprite.w as i64 + (wx - left)) as usize] = px;
        }
    }
    Underlay { left, top, sprite }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HULL: Rgba = [150, 100, 60, 255];

    /// A 6 × 4 box: a 1 px hull wall round a 4 × 2 room.
    fn boat() -> (Sprite, impl Fn(i64, i64) -> bool) {
        let mut s = Sprite::new(6, 4);
        for y in 0..4 {
            for x in 0..6 {
                if x == 0 || y == 0 || x == 5 || y == 3 {
                    s.px[y * 6 + x] = HULL;
                }
            }
        }
        (s, |x: i64, y: i64| {
            (1..5).contains(&x) && (1..3).contains(&y)
        })
    }

    /// Unturned and on whole pixels, the underlay is the picture with its room filled, exactly where the piece is.
    #[test]
    fn level_underlay_is_the_picture_with_the_room_filled() {
        let (s, room) = boat();
        let u = build(&s, room, (13.0, 22.0), 0.0); // top-left (10, 20)
        for (wx, wy, want) in [
            (10, 20, HULL),
            (12, 21, ROOM_RGBA),
            (15, 23, HULL),
            (9, 20, CLEAR),
            (16, 22, CLEAR),
        ] {
            let i = ((wy - u.top) * u.sprite.w as i64 + (wx - u.left)) as usize;
            assert_eq!(u.sprite.px[i], want, "({wx}, {wy})");
        }
        let filled = u.sprite.px.iter().filter(|p| **p != CLEAR).count();
        assert_eq!(filled, 24); // every pixel of the 6 × 4 box, hull and room
    }

    /// The real thing: float-boat's boat tipped 12°, a few ticks on. The underlay's hull pixels are exactly the
    /// server's own footprint of the boat, and none of its room pixels holds world water (the server keeps it out),
    /// so the underlay covers every air pixel the boat made in the water, and nothing else.
    #[test]
    fn the_float_boat_underlay_is_the_servers_footprint_and_dry_rooms() {
        use crate::session::Session;
        use sa_net::{DebugCmd, FloatingCmd, PlayerInput};
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
        let (mut s, problem) = Session::start(dir, "float-boat");
        assert!(problem.is_none(), "{problem:?}");
        s.debug(DebugCmd::Floating(FloatingCmd::Tip { ship: 0, deg: 12.0 }));
        for _ in 0..4 {
            s.step(PlayerInput::default());
        }
        let (id, server) = s.server_pieces().iter().next().expect("the boat");
        let p = &s.pieces[id];
        assert!((p.pose.angle - server.pose.angle).abs() < 1e-12);
        assert!(
            server.pose.angle.abs() > 0.1,
            "tipped: {}",
            server.pose.angle
        );
        let picture = Sprite {
            w: p.w as usize,
            h: p.h as usize,
            px: p
                .cells
                .iter()
                .map(|&c| if c != 0 { HULL } else { CLEAR })
                .collect(),
        };
        let (rw, _, rooms) = s.ship_room_pixels(*id).expect("the boat has rooms");
        assert!(rooms.iter().any(|r| *r));
        let room = |x: i64, y: i64| rooms[(y * rw + x) as usize];
        let u = build(
            &picture,
            room,
            (server.pose.x, server.pose.y),
            server.pose.angle,
        );
        let mut hull = vec![];
        for j in 0..u.sprite.h as i64 {
            for i in 0..u.sprite.w as i64 {
                let (wx, wy) = (u.left + i, u.top + j);
                match u.sprite.px[(j * u.sprite.w as i64 + i) as usize] {
                    HULL => hull.push((wx, wy)),
                    ROOM_RGBA => {
                        let m = s.world.get(wx, wy);
                        assert_ne!(
                            m,
                            sa_world::Material::Water,
                            "water in a room at ({wx}, {wy})"
                        );
                    }
                    _ => {}
                }
            }
        }
        let mut want = server.footprint.clone();
        want.sort();
        hull.sort();
        assert_eq!(hull, want);
    }

    /// Turned and off the grid, every world pixel the underlay fills is one the server's rule counts as the piece
    /// (hull or room), and none is missing: the rule's own definition (pixel_under) checked over a wide area.
    #[test]
    fn a_turned_underlay_covers_exactly_the_servers_pixels() {
        let (s, room) = boat();
        for (centre, angle) in [
            ((40.3, 17.8), 0.37),
            ((5.5, 5.5), -1.2),
            ((100.49, 3.0), 2.9),
        ] {
            let u = build(&s, &room, centre, angle);
            for wy in u.top - 3..u.top + u.sprite.h as i64 + 3 {
                for wx in u.left - 3..u.left + u.sprite.w as i64 + 3 {
                    let server = pixel_under(6, 4, centre, angle, wx, wy)
                        .is_some_and(|(bx, by)| s.get(bx, by) != CLEAR || room(bx, by));
                    let (i, j) = (wx - u.left, wy - u.top);
                    let inside =
                        (0..u.sprite.w as i64).contains(&i) && (0..u.sprite.h as i64).contains(&j);
                    let drawn =
                        inside && u.sprite.px[(j * u.sprite.w as i64 + i) as usize] != CLEAR;
                    assert_eq!(drawn, server, "({wx}, {wy}) at {centre:?} {angle}");
                }
            }
        }
    }
}
