//! # Local winds: a box of air that blows on top of the weather
//!
//! **What it's for.** A fan, a wind tunnel or a vent will be a [`WindSource`]: a box, the wind inside it, a soft edge,
//! and how hard it is running (where power plugs in later). The field adds every source's wind to the weather's, in
//! the order of their numbers, so the sum is the same on every PC. In the game the list is empty for now: only test
//! scripts add sources, which keeps this door open and tested. A source ignores shelter on purpose: a fan inside a
//! tunnel still blows.

/// One local wind. The box is in world pixels, y down; x wraps round the planet, so a box may cross the seam.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindSource {
    /// Its number (the order they're added up in).
    pub id: u32,
    /// The box: left, top, right, bottom.
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    /// The wind inside it (px/s; vy negative = up).
    pub vx: f64,
    pub vy: f64,
    /// The wind grows from nothing at the box's edge to its full speed this far in (px; 0 = full right up to the edge).
    pub edge_px: f64,
    /// How hard it runs, 0 to 1.
    pub strength: f64,
}

impl WindSource {
    /// This source with any number that isn't one made 0, its strength held to 0 to 1, and its box no wider than the
    /// planet.
    pub fn tidied(self, width: f64) -> WindSource {
        let ok = |v: f64| if v.is_finite() { v } else { 0.0 };
        let (x0, x1) = (ok(self.x0), ok(self.x1));
        WindSource {
            id: self.id,
            x0,
            y0: ok(self.y0),
            x1: x0 + (x1 - x0).clamp(0.0, width),
            y1: ok(self.y1),
            vx: ok(self.vx),
            vy: ok(self.vy),
            edge_px: ok(self.edge_px).max(0.0),
            strength: ok(self.strength).clamp(0.0, 1.0),
        }
    }

    /// The wind this source adds at (x, y) (px/s); (0, 0) outside its box. `width` = once round the planet.
    pub fn at(&self, x: f64, y: f64, width: f64) -> (f64, f64) {
        let wide = self.x1 - self.x0;
        let in_x = (x - self.x0).rem_euclid(width); // how far right of the box's left edge, going round the planet
        if in_x >= wide || y < self.y0 || y >= self.y1 {
            return (0.0, 0.0);
        }
        let to_edge = in_x
            .min(wide - in_x)
            .min(y - self.y0)
            .min(self.y1 - y)
            .max(0.0);
        let share = if self.edge_px > 0.0 {
            (to_edge / self.edge_px).min(1.0)
        } else {
            1.0
        };
        let k = share * self.strength;
        (self.vx * k, self.vy * k)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fan() -> WindSource {
        WindSource {
            id: 1,
            x0: 100.0,
            y0: 50.0,
            x1: 140.0,
            y1: 90.0,
            vx: 0.0,
            vy: -300.0,
            edge_px: 0.0,
            strength: 1.0,
        }
    }

    /// Full wind inside, none outside, half with half the strength; a soft edge fades in.
    #[test]
    fn a_box_blows_inside_only() {
        let f = fan();
        assert_eq!(f.at(120.0, 70.0, 8192.0), (0.0, -300.0));
        assert_eq!(f.at(100.0, 50.0, 8192.0), (0.0, -300.0), "its corner");
        for (x, y) in [(99.9, 70.0), (140.0, 70.0), (120.0, 49.9), (120.0, 90.0)] {
            assert_eq!(f.at(x, y, 8192.0), (0.0, 0.0), "({x}, {y})");
        }
        let half = WindSource { strength: 0.5, ..f };
        assert_eq!(half.at(120.0, 70.0, 8192.0).1, -150.0);
        let soft = WindSource { edge_px: 10.0, ..f };
        assert_eq!(soft.at(105.0, 70.0, 8192.0).1, -150.0, "5 of 10 px in");
        assert_eq!(soft.at(120.0, 70.0, 8192.0).1, -300.0);
    }

    /// A box across the seam blows on both sides of it.
    #[test]
    fn a_box_across_the_seam_is_one_box() {
        let f = WindSource {
            x0: 8180.0,
            x1: 8200.0,
            ..fan()
        };
        for x in [8180.0, 8191.0, 0.0, 7.0, 8199.0] {
            assert_eq!(f.at(x, 70.0, 8192.0).1, -300.0, "x {x}");
        }
        for x in [8.0, 8179.0, 4000.0] {
            assert_eq!(f.at(x, 70.0, 8192.0).1, 0.0, "x {x}");
        }
    }

    /// Broken numbers are made harmless, and a box wider than the planet is the whole planet, once.
    #[test]
    fn odd_boxes_are_tidied() {
        let f = WindSource {
            x1: 1e9,
            vx: f64::NAN,
            strength: 7.0,
            ..fan()
        };
        let t = f.tidied(8192.0);
        assert_eq!((t.x1 - t.x0, t.vx, t.strength), (8192.0, 0.0, 1.0));
        assert_eq!(t.at(5000.0, 70.0, 8192.0).1, -300.0);
        let backwards = WindSource { x1: 0.0, ..fan() }.tidied(8192.0);
        assert_eq!(backwards.at(100.0, 70.0, 8192.0), (0.0, 0.0));
    }
}
