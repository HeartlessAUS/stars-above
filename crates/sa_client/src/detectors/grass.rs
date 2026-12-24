//! # Detector #26: grass that broke (Spike 1 M4, slice 4)
//!
//! **What it's for.** A grass shoot is a chain of points moved by the wind and by whoever runs past. If its sums ever go
//! wrong (a point that isn't a number, or further from the ground than the shoot is long), the shoot is stood up
//! again and counted (`sa_client` `grass.rs` `GrassStats::resets`). That should never happen, so the first one is a
//! suspicious event, and the game makes an auto-report of it like any other.
//!
//! Grass lives in a window only: the window hands its count over once a frame, and the harness only does in scripts
//! that ask about grass. So no other script's suspicious count can change.

use super::{Detectors, Suspicion, SuspicionKind};

impl Detectors {
    /// `resets`: how many shoots this window has had to stand up again so far. Fires once per window.
    pub fn grass(&mut self, tick: u64, resets: u64) -> Option<Suspicion> {
        if resets == 0 || self.grass_fired {
            return None;
        }
        self.grass_fired = true;
        let s = if resets == 1 { "" } else { "s" };
        let e = Suspicion {
            tick,
            kind: SuspicionKind::GrassBroke { resets },
            text: format!(
                "{resets} grass shoot{s} broke (a point that isn't a number, or too far out) and had to be stood up again"
            ),
        };
        self.events.push(e.clone());
        Some(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Healthy grass says nothing; the first broken shoot fires once, not every frame after.
    #[test]
    fn broken_grass_fires_once() {
        let mut d = Detectors::default();
        assert_eq!(d.grass(1, 0), None);
        let e = d.grass(2, 3).expect("fires");
        assert_eq!(e.kind, SuspicionKind::GrassBroke { resets: 3 });
        assert_eq!(d.grass(3, 3), None);
        assert_eq!(d.grass(4, 9), None);
        assert_eq!(d.events.len(), 1);
    }
}
