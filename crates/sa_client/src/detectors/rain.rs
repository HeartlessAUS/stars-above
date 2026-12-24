//! # Detector #37: rain inside a ship (Spike 1 M4, slice 4c)
//!
//! **What it's for.** Before this slice rain fell straight through boats and loose pieces, and nothing in the game
//! noticed. Now it ends at the first pixel of a body in its way, and every tick the drops are looked at a second time,
//! from the other end: is anything solid of a body above this drop, up its own slant (`weather_looks/bodies.rs`
//! `Drawn::covered`)? There should never be one, so the first is a suspicious event and makes an auto-report.
//!
//! Rain lives in a window only, like grass (#26): the window hands its count over, and the harness does in scripts that
//! ask about the window's looks.

use super::{Detectors, Suspicion, SuspicionKind};

impl Detectors {
    /// `drops`: how many drops this window has drawn in or under a body so far. Fires once per window.
    pub fn rain_inside(&mut self, tick: u64, drops: u64) -> Option<Suspicion> {
        if drops == 0 || self.rain_fired {
            return None;
        }
        self.rain_fired = true;
        let s = if drops == 1 { "" } else { "s" };
        let e = Suspicion {
            tick,
            kind: SuspicionKind::RainInside { drops },
            text: format!("{drops} raindrop{s} drawn inside a ship or a loose piece, or under it"),
        };
        self.events.push(e.clone());
        Some(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dry inside: nothing. The first wet tick fires once, not every tick after.
    #[test]
    fn rain_inside_a_body_fires_once() {
        let mut d = Detectors::default();
        assert_eq!(d.rain_inside(1, 0), None);
        let e = d.rain_inside(2, 4).expect("fires");
        assert_eq!(e.kind, SuspicionKind::RainInside { drops: 4 });
        assert_eq!(d.rain_inside(3, 9), None);
        assert_eq!(d.events.len(), 1);
    }
}
