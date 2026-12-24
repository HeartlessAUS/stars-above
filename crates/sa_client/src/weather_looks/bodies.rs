//! # What rain falls on: ships, boats and loose pieces as they are drawn (Spike 1 M4, slice 4c)
//!
//! **What it's for.** Bodies aren't pixels of the world, so rain that only asked the world fell straight through them.
//! This file answers, for every body in view: which pixel of it does a falling drop meet first?
//!
//! ```text
//!   Session::pieces ──► Pictures   which pixels of a body stop rain: hull, room water, cargo. Kept until they change
//!        │                 │
//!   piece_draw_pose        ▼
//!   Look::place_piece ─► Drawn     that picture where THIS frame draws it: between two ticks, tilted, snapped
//!                          ├─ first_hit   follow a lane down through it, pixel by pixel      (rain.rs asks)
//!                          ├─ point_at    where a spot of the hull is now                    (splashes ride along)
//!                          └─ covered     are drops in it, or under something of it?       (detector #37 asks)
//! ```
//!
//! **Where a body is comes from the same two calls the window draws it with** (`world_view.rs` `PieceLayer::draw`), so
//! the rain ends on the roof you see and not on where the roof was a tick ago. An open hold needs no rule of its own: a
//! lane that goes in through the top meets the floor first.
//!
//! With the RotSprite look the drawn edge of a turned hull can differ from this by a pixel here and there: that turn
//! picks its edge pixels by a vote, this one takes the pixel under each pixel's middle.

use crate::grass::ViewRect;
use crate::look::{Look, pixel_turn::source_point};
use crate::session::{ClientPiece, Session};
use std::collections::BTreeMap;
use std::sync::Arc;

/// One body's pixels that stop rain.
#[derive(Debug)]
struct Picture {
    /// What it was made from: the piece's version, and the key of the water and cargo in its rooms.
    key: (u32, u64),
    w: i64,
    h: i64,
    stops: Vec<bool>,
    /// Which pixels are in a room (None: it has no rooms).
    rooms: Option<Vec<bool>>,
}

impl Picture {
    /// The body's pixels, and the water and cargo lying in its rooms.
    fn of(s: &Session, p: &ClientPiece, key: (u32, u64)) -> Picture {
        let mut stops: Vec<bool> = p.cells.iter().map(|&c| c != 0).collect();
        if let Some((w, h, wet)) = s.room_water_pixels(p.id)
            && (w, h) == (p.w, p.h)
        {
            stops.iter_mut().zip(wet).for_each(|(s, wet)| *s |= wet);
        }
        if let Some(c) = s.body_cargo(p.id)
            && (c.w, c.h) == (p.w, p.h)
        {
            (stops.iter_mut().zip(&c.cells)).for_each(|(s, &grain)| *s |= grain != 0);
        }
        Picture {
            key,
            w: p.w,
            h: p.h,
            stops,
            rooms: (s.ship_room_pixels(p.id))
                .filter(|r| (r.0, r.1) == (p.w, p.h))
                .map(|r| r.2),
        }
    }

    /// Does pixel (u, v) of the picture stop rain?
    fn stops(&self, u: i64, v: i64) -> bool {
        (0..self.w).contains(&u)
            && (0..self.h).contains(&v)
            && self.stops[(v * self.w + u) as usize]
    }
}

/// The pictures of the bodies seen lately.
#[derive(Clone, Debug, Default)]
pub struct Pictures {
    kept: BTreeMap<u32, Arc<Picture>>,
}

/// Where a lane first met a body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// The body's id.
    pub body: u32,
    /// The world row of the pixel it met.
    pub row: i64,
    /// The free spot just above that pixel, and the pixel itself, in the body's own picture (px from its corner).
    pub above: (f64, f64),
    pub pixel: (i64, i64),
}

/// One body where this frame draws it.
#[derive(Clone, Debug)]
pub struct Drawn {
    pub id: u32,
    picture: Arc<Picture>,
    /// The middle of the drawn picture (world px), and its turn's sine and cosine.
    middle: (f64, f64),
    turn: (f64, f64),
    /// Half the upright box round it (px).
    half: (f64, f64),
    /// The planet's width (px): a body may be seen across the seam.
    width: f64,
}

impl Pictures {
    /// Every body that could keep rain off something in `area`: those in it, and up to `above` px over it.
    pub fn drawn(&mut self, s: &Session, look: &Look, area: ViewRect, above: f64) -> Vec<Drawn> {
        self.kept.retain(|id, _| s.pieces.contains_key(id));
        let width = s.world.size().width_px() as f64;
        let mid = (area.x0 + area.x1) / 2.0;
        // Lanes lean, so a roof beside the view can keep rain off it too.
        let aside =
            (area.x1 - area.x0) / 2.0 + super::rain::MOST_LEAN * (area.y1 - area.y0 + above);
        let mut out = Vec::new();
        for p in s.pieces.values() {
            let pose = s.piece_draw_pose(p);
            let at = look.place_piece((pose.x, pose.y), (p.w, p.h), pose.angle);
            let turn = at.angle.sin_cos();
            let (w, h) = (p.w as f64 / 2.0, p.h as f64 / 2.0);
            let half = (
                w * turn.1.abs() + h * turn.0.abs(),
                w * turn.0.abs() + h * turn.1.abs(),
            );
            let (x, y) = at.centre();
            let middle = (mid + sa_world::shortest_dx(mid, x, width), y); // on the view's side of the seam
            let near = y + half.1 >= area.y0 - above
                && y - half.1 <= area.y1
                && (middle.0 - mid).abs() <= aside + half.0;
            if near {
                out.push(Drawn {
                    id: p.id,
                    picture: self.picture(s, p),
                    middle,
                    turn,
                    half,
                    width,
                });
            }
        }
        out
    }

    /// `p`'s picture: the kept one while nothing in it has changed.
    fn picture(&mut self, s: &Session, p: &ClientPiece) -> Arc<Picture> {
        let key = (p.version, s.room_water_key(p.id));
        match self.kept.get(&p.id) {
            Some(k) if k.key == key && (k.w, k.h) == (p.w, p.h) => k.clone(),
            _ => {
                let made = Arc::new(Picture::of(s, p, key));
                self.kept.insert(p.id, made.clone());
                made
            }
        }
    }
}

impl Drawn {
    /// What to add to a world column near `x` to get its distance from the body's middle, the short way round the
    /// planet. (The middle is given on the view's side of the seam, so nearly always this is plain subtraction. Every
    /// lane asks it of every body, and a remainder each time cost more than all the rest.)
    fn shift(&self, x: f64) -> f64 {
        let away = x - self.middle.0;
        if away.abs() <= self.width / 2.0 {
            -self.middle.0
        } else {
            -self.middle.0 - (away / self.width).round() * self.width
        }
    }

    /// Could a lane that is at `x` on the row of the body's middle, leaning by `lean`, pass within `margin` px of it?
    pub fn near(&self, x: f64, lean: f64, margin: f64) -> bool {
        (x + self.shift(x)).abs() <= self.half.0 + lean.abs() * self.half.1 + margin
    }

    /// The row of the body's middle.
    pub fn middle_row(&self) -> f64 {
        self.middle.1
    }

    /// The spot of the picture that shows at world pixel (x, y)'s middle.
    fn spot(&self, shift: f64, x: i64, y: i64) -> (f64, f64) {
        let from_middle = (x as f64 + 0.5 + shift, y as f64 + 0.5 - self.middle.1);
        let size = (self.picture.w as f64, self.picture.h as f64);
        source_point(from_middle, self.turn, size)
    }

    /// The first pixel of it a lane meets from row `from` down. `x_of(row)` is where the lane is on that row.
    pub fn first_hit(&self, x_of: impl Fn(f64) -> f64, from: i64) -> Option<Hit> {
        let top = (self.middle.1 - self.half.1).floor() as i64;
        let bottom = (self.middle.1 + self.half.1).ceil() as i64;
        let shift = self.shift(x_of(self.middle.1));
        (top.max(from)..bottom).find_map(|row| {
            let x = x_of(row as f64).floor() as i64;
            let (u, v) = self.spot(shift, x, row);
            let pixel = (u.floor() as i64, v.floor() as i64);
            self.picture.stops(pixel.0, pixel.1).then(|| Hit {
                body: self.id,
                row,
                above: self.spot(shift, x, row - 1),
                pixel,
            })
        })
    }

    /// Is world pixel (x, y) in one of its rooms? (An open hold is one too.)
    pub fn in_room(&self, x: i64, y: i64) -> bool {
        let Some(rooms) = &self.picture.rooms else {
            return false;
        };
        let (u, v) = self.spot(self.shift(x as f64), x, y);
        let (u, v) = (u.floor() as i64, v.floor() as i64);
        let (w, h) = (self.picture.w, self.picture.h);
        (0..w).contains(&u) && (0..h).contains(&v) && rooms[(v * w + u) as usize]
    }

    /// Fix run 22: is world pixel (x, y) part of it, hull or room? (Wind streaks end there and never start there.)
    pub fn holds(&self, x: i64, y: i64) -> bool {
        let away = (
            x as f64 + 0.5 + self.shift(x as f64),
            y as f64 + 0.5 - self.middle.1,
        );
        if away.0.abs() > self.half.0 + 1.0 || away.1.abs() > self.half.1 + 1.0 {
            return false;
        }
        let (u, v) = self.spot(self.shift(x as f64), x, y);
        self.picture.stops(u.floor() as i64, v.floor() as i64) || self.in_room(x, y)
    }

    /// The world pixel where `spot` of the picture is now. None: `pixel`, what is under the spot, isn't there any more.
    pub fn point_at(&self, spot: (f64, f64), pixel: (i64, i64)) -> Option<(i64, i64)> {
        if !self.picture.stops(pixel.0, pixel.1) {
            return None;
        }
        let (u, v) = (
            spot.0 - self.picture.w as f64 / 2.0,
            spot.1 - self.picture.h as f64 / 2.0,
        );
        let (sin, cos) = self.turn;
        let x = self.middle.0 + u * cos - v * sin;
        let y = self.middle.1 + u * sin + v * cos;
        Some((x.floor() as i64, y.floor() as i64))
    }

    /// How many of these drops (x and y of the head, lean) are on one of its solid pixels or under one? Asked the other
    /// way round from [`Drawn::first_hit`] (up from the drop), so that it can catch a mistake there.
    pub fn covered(&self, drops: impl Iterator<Item = (f64, f64, f64)>) -> usize {
        let (top, bottom) = (self.middle.1 - self.half.1, self.middle.1 + self.half.1);
        let covers = |&(x, y, lean): &(f64, f64, f64)| {
            let shift = self.shift(x);
            (0..=(y - top.floor()) as i64).any(|up| {
                let column = (x - lean * up as f64).floor() as i64;
                let (u, v) = self.spot(shift, column, y.floor() as i64 - up);
                self.picture.stops(u.floor() as i64, v.floor() as i64)
            })
        };
        // (Most drops are nowhere near: the rows first, that is two comparisons.)
        drops
            .filter(|&(x, y, lean)| {
                y >= top - 1.0
                    && y <= bottom + 1.0
                    && self.near(x, lean, 2.0 * self.half.1 * lean.abs())
            })
            .filter(covers)
            .count()
    }
}
