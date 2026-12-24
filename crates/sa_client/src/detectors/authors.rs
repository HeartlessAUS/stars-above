//! # Detector #40: a body forgot who made it (server groundwork HS-0, row 2)
//!
//! **What it's for.** Every body carries the player who made it and the one who touched it last. On a public server that
//! is how "whose machine is this" gets answered, so it must never get lost on the way: a body keeps its maker as long as
//! it exists, and its last touch only ever moves on. Every tick each body is compared with what it said a tick ago; one
//! that lost something is a suspicious event. Exact: no threshold, every one fires.

use super::{Detectors, Suspicion, SuspicionKind, TickFacts, event};
use serde::Serialize;

/// One body's names, as the detector needs them (`flight_log/authors.rs` lists them while any body has one).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct AuthorFact {
    pub body: u32,
    pub made_by: Option<u32>,
    /// The tick it was touched last.
    pub touched: Option<u64>,
}

impl AuthorFact {
    /// Is something `was` knew missing here?
    fn forgot(&self, was: &AuthorFact) -> bool {
        self.made_by != was.made_by || self.touched < was.touched
    }
}

impl Detectors {
    /// #40 (see the file header). Both lists are in body order.
    pub(super) fn author_lost(&mut self, f: &TickFacts, out: &mut Vec<Suspicion>) {
        let Some(last) = self.last.as_ref() else {
            return;
        };
        for was in &last.authors {
            let now = f.authors.binary_search_by_key(&was.body, |a| a.body);
            let Ok(i) = now else {
                continue; // it settled, or left
            };
            if f.authors[i].forgot(was) {
                let body = was.body;
                let text = format!("body {body} forgot which player made it or touched it last");
                out.push(event(f, SuspicionKind::AuthorLost { body }, text));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tick(n: u64, made_by: Option<u32>, touched: Option<u64>) -> TickFacts {
        TickFacts {
            tick: n,
            authors: vec![AuthorFact {
                body: 4,
                made_by,
                touched,
            }],
            ..TickFacts::default()
        }
    }

    /// A newer touch is news, and a body that goes is gone; a maker that vanishes, or a touch that goes back, is a loss.
    #[test]
    fn a_body_that_forgets_fires_and_a_newer_touch_does_not() {
        let mut d = Detectors::default();
        assert!(d.observe(&tick(1, Some(1), None)).is_empty());
        assert!(d.observe(&tick(2, Some(1), Some(2))).is_empty());
        assert!(d.observe(&tick(3, Some(1), Some(3))).is_empty());
        let got = d.observe(&tick(4, Some(1), Some(2)));
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].kind, SuspicionKind::AuthorLost { body: 4 });
        assert_eq!(d.observe(&tick(5, None, Some(2))).len(), 1);
        assert!(d.observe(&TickFacts::default()).is_empty(), "gone");
    }
}
