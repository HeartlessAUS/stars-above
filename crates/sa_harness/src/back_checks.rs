//! # Background-wall checks (plan G-0039)
//!
//! `Check(Background(x: .., y: .., w: .., h: .., min: .., max: .., built: false))`: how many back-wall pixels a
//! rectangle holds, measured in pixels from the scenario's start corner (the same corner `AimStart` uses). Read from
//! this client's copy of the world: `ClientMatchesServer` separately proves the copy equals the server's.

use crate::Check;
use sa_client::session::Session;
use sa_world::is_built;

/// Evaluate a background check: (passed, the sentence saying what was found).
pub(crate) fn check(c: &Check, s: &Session, origin: (i64, i64)) -> (bool, String) {
    let Check::Background {
        x,
        y,
        w,
        h,
        min,
        max,
        built,
    } = c
    else {
        return (false, format!("not a background check: {c:?}"));
    };
    let (x0, y0) = (origin.0 + x, origin.1 + y);
    let n = (y0..y0 + h)
        .flat_map(|py| (x0..x0 + w).map(move |px| (px, py)))
        .filter(|&(px, py)| {
            let b = s.world.back_cell(px, py);
            b != 0 && (!built || is_built(b))
        })
        .count();
    let which = if *built {
        "built back-wall"
    } else {
        "back-wall"
    };
    (
        (*min..=*max).contains(&n),
        format!("Background({x}, {y}, {w}×{h} from the start) {min}..{max}: {n} {which} pixels"),
    )
}
