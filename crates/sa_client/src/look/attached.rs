//! # Things fixed to a ship, drawn the way its hull is (fix run 4, plan G-0034, issue E-0015)
//!
//! **What it's for.** Hearty's report E-0011/E-0015 (pixel-perfect look): "objects on rotated ships". A ship's
//! seat and its rider are drawn by the window as small rectangles turned with the ship (`apps/mq_client/src/
//! ship_view.rs`), while in the pixel styles (pixel_locked, rotsprite) the hull is a picture of whole pixels on the
//! grid. So on a tilted boat the seat was a smooth, sub-pixel shape on a pixel hull; and the seat was only a cushion
//! at the rider's hips with a back rest, so with nobody in it it hung 5 px above the deck in EVERY look.
//!
//! ```text
//!   seat (ship frame, u, v = where the rider's middle goes):   back rest  ▌
//!                                                               cushion    ▙▄▄▄▄   v+4 .. v+7
//!   new: a post from the cushion down to the deck                post        ▐     v+7 .. v+12 (the seat cell's floor)
//!   pixel styles: each rectangle → the pixels of the hull's own grid whose middles, turned back, land inside it
//! ```
//!
//! [`turned_pixels`] is the pixel styles' rule (the same nearest-pixel rule `pixel_turn::rotate_nearest` uses for the
//! hull's picture), on the hull picture's own grid, so seat and rider pixels line up with hull pixels and snap with
//! them. [`seat_rects`] is the seat's shape, post included. Drawing only.

use sa_server::PLAYER_H;

/// A rectangle in a ship's own frame: top-left (u, v) and size (w, h), px from the middle of the ship's picture,
/// y down, turned with the ship.
pub type FrameRect = (f64, f64, f64, f64);

/// The seat's rectangles for a seat at (u, v) (the rider's middle): the cushion, the back rest and (fix run 4) a
/// post from the cushion down to the seat cell's floor, which is `PLAYER_H / 2 + 1` px below the rider's middle
/// (`sa_server` `ship/layout.rs`: the rider's feet stand 1 px above it).
pub fn seat_rects((u, v): (f64, f64)) -> [FrameRect; 3] {
    let floor = v + PLAYER_H as f64 / 2.0 + 1.0;
    [
        (u - 6.0, v + 4.0, 12.0, 3.0),            // cushion
        (u - 7.0, v - 4.0, 2.0, 11.0),            // back rest
        (u - 1.0, v + 7.0, 2.0, floor - v - 7.0), // post, down to the floor
    ]
}

/// The pixels of a grid (pixel (i, j) covers world x `origin.0 + i` .. `+ 1`, y likewise) whose middles, turned back
/// by `angle` (clockwise, y down) about `centre`, land inside one of `rects` (given about `centre`): each pixel's
/// world top-left and the index of the first rectangle it is in. The pixel styles draw a ship's seat and rider with
/// it on the hull picture's own grid (its top-left `PiecePlace::left`, `top`), so they sit on the hull's pixels.
pub fn turned_pixels(
    rects: &[FrameRect],
    centre: (f64, f64),
    angle: f64,
    origin: (f64, f64),
) -> Vec<((f64, f64), usize)> {
    let (s, c) = angle.sin_cos();
    // Where the rectangles' corners go, to bound the search.
    let corners = rects.iter().flat_map(|&(u, v, w, h)| {
        [(u, v), (u + w, v), (u, v + h), (u + w, v + h)]
            .map(|(x, y)| (centre.0 + x * c - y * s, centre.1 + x * s + y * c))
    });
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (x, y) in corners {
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    if rects.is_empty() {
        return Vec::new();
    }
    let (i0, i1) = (
        (x0 - origin.0).floor() as i64 - 1,
        (x1 - origin.0).ceil() as i64 + 1,
    );
    let (j0, j1) = (
        (y0 - origin.1).floor() as i64 - 1,
        (y1 - origin.1).ceil() as i64 + 1,
    );
    let mut out = Vec::new();
    for j in j0..=j1 {
        for i in i0..=i1 {
            let (wx, wy) = (origin.0 + i as f64, origin.1 + j as f64);
            let (dx, dy) = (wx + 0.5 - centre.0, wy + 0.5 - centre.1);
            let (lu, lv) = (dx * c + dy * s, -dx * s + dy * c); // the turn undone
            let inside = |&(u, v, w, h): &FrameRect| lu >= u && lu < u + w && lv >= v && lv < v + h;
            if let Some(k) = rects.iter().position(inside) {
                out.push(((wx, wy), k));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Level, the seat's pixels are exactly its rectangles, and the post's lowest row is the one just above the
    /// seat cell's floor: the seat stands on the deck.
    #[test]
    fn a_level_seat_is_its_rectangles_and_stands_on_the_floor() {
        let centre = (100.0, 50.0);
        let seat = (-20.0, 3.0); // whole pixels from the middle, as `ship/layout.rs` makes them with even sizes
        let rects = seat_rects(seat);
        let px = turned_pixels(&rects, centre, 0.0, (0.0, 0.0));
        // 12 × 3 cushion + 2 × 11 back rest + 2 × 5 post, less the 1 × 3 where the back rest and cushion overlap.
        assert_eq!(px.len(), 36 + 22 + 10 - 3);
        let floor = centre.1 + seat.1 + PLAYER_H as f64 / 2.0 + 1.0;
        let lowest = px.iter().map(|((_, y), _)| *y).fold(f64::MIN, f64::max);
        assert_eq!(lowest + 1.0, floor, "the post reaches the floor");
        assert!(
            px.iter()
                .all(|((x, y), _)| x.fract() == 0.0 && y.fract() == 0.0)
        );
    }

    /// Turned 10°, every pixel is on the given grid (here a picture whose top-left is half a pixel off) and its
    /// middle, turned back, is inside the seat; about as many pixels as the seat's area.
    #[test]
    fn a_turned_seat_lands_on_the_hulls_grid() {
        let centre = (40.25, 30.5);
        let origin = (10.5, 7.0);
        let angle = 10f64.to_radians();
        let rects = seat_rects((5.0, -2.0));
        let px = turned_pixels(&rects, centre, angle, origin);
        let area: f64 = rects.iter().map(|r| r.2 * r.3).sum();
        assert!(
            (px.len() as f64 - area).abs() <= area * 0.2,
            "{} vs {area}",
            px.len()
        );
        for ((x, y), k) in &px {
            assert_eq!((x - origin.0).fract(), 0.0);
            assert_eq!((y - origin.1).fract(), 0.0);
            assert!(*k < 3);
        }
        // The post is still under the cushion: the turned post's pixels are below (y down, in the seat's frame).
        assert!(px.iter().any(|(_, k)| *k == 2));
    }

    /// A quarter turn of one rectangle is exact: a 4 × 2 bar becomes a 2 × 4 bar.
    #[test]
    fn a_quarter_turn_is_exact() {
        let px = turned_pixels(
            &[(-2.0, -1.0, 4.0, 2.0)],
            (0.0, 0.0),
            std::f64::consts::FRAC_PI_2,
            (0.0, 0.0),
        );
        let mut xs: Vec<i64> = px.iter().map(|((x, _), _)| *x as i64).collect();
        let mut ys: Vec<i64> = px.iter().map(|((_, y), _)| *y as i64).collect();
        xs.sort();
        xs.dedup();
        ys.sort();
        ys.dedup();
        assert_eq!(px.len(), 8);
        assert_eq!(xs, [-1, 0]);
        assert_eq!(ys, [-2, -1, 0, 1]);
    }
}
