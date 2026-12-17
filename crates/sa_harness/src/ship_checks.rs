//! # The harness's ship checks (M5, plan G-0019)
//!
//! **What it's for.** The script checks that look at ships and their crates: `RidingShip`, `CanBoard`,
//! `PieceInside`, `ShipMovedX`, `ShipMovedY`, `ShipTilt`, `ShipSpin`, `ShipFacesAim`, `CrateMoved`, `CrateCcd` and
//! `CratesPutBack`
//! (their meanings are on the [`Check`] variants in `lib.rs`). They look at the FIRST ship and the first crate the
//! scenario made (the ship scenarios have one of each). "Since the last `Mark`" compares with [`ShipMark`], taken at
//! the mark.
//!
//! ```text
//!   lib.rs Runner::check ──(one of the ship checks)──► check() here ──► (passed?, one line for the log)
//!   lib.rs mark_now ──► mark() here: where the ship was, and where the crate sat in it
//! ```
//!
//! WHY its own file: `lib.rs` is shared with other tracks (M7 steps C–D); keeping the new checks here keeps that
//! file's change to one match arm and one `Mark` field.

use crate::{Check, Mark};
use sa_client::session::Session;
use sa_server::{PieceAt, in_hollow, to_local};
use sa_world::shortest_dx;
use serde::Deserialize;

/// Which body a ship check looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Body {
    /// The first ship the scenario made.
    Ship,
    /// The first loose crate.
    Crate,
}

/// The ship at a `Mark`: its pose, the crate's middle in the ship's own frame (px from the centre of its
/// picture), and the crate safety net's count. None = no ship (or no crate) then.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ShipMark {
    pub ship: Option<PieceAt>,
    pub crate_in_ship: Option<(f64, f64)>,
    pub put_back: u64,
}

/// The first ship's piece id, and the first crate's.
fn ids(s: &Session) -> (Option<u32>, Option<u32>) {
    let ship = s.server_ships().first().map(|sh| sh.id);
    (ship, s.server_crates().first().copied())
}

/// The pose of `body` now (None: there's no such body).
fn pose_of(s: &Session, body: Body) -> Option<PieceAt> {
    let (ship, crate_id) = ids(s);
    let id = match body {
        Body::Ship => ship,
        Body::Crate => crate_id,
    }?;
    s.server_pieces().get(&id).map(|p| p.pose)
}

/// The crate's middle in the ship's own frame now.
fn crate_in_ship(s: &Session) -> Option<(f64, f64)> {
    let width = s.world.size().width_px() as f64;
    let (ship, c) = (pose_of(s, Body::Ship)?, pose_of(s, Body::Crate)?);
    Some(to_local(ship, (c.x, c.y), width))
}

/// What a `Mark` remembers about the ship (see [`ShipMark`]).
pub(crate) fn mark(s: &Session) -> ShipMark {
    ShipMark {
        ship: pose_of(s, Body::Ship),
        crate_in_ship: crate_in_ship(s),
        put_back: s.ship_stats().crates_put_back,
    }
}

/// A number in a range, as a check result.
fn within(min: f64, max: f64, v: f64, what: String) -> (bool, String) {
    ((min..=max).contains(&v), what)
}

/// Is `inner`'s middle inside `outer`, in a hollow of its picture? (`sa_server::in_hollow`: inside its picture's
/// rectangle, on an empty pixel, so it's in the hold rather than outside the hull or stuck in it.)
fn inside(s: &Session, inner: Body, outer: Body) -> (bool, String) {
    let width = s.world.size().width_px() as f64;
    let (ids_now, label) = (ids(s), format!("PieceInside({inner:?} in {outer:?})"));
    let id = |b| match b {
        Body::Ship => ids_now.0,
        Body::Crate => ids_now.1,
    };
    let pieces = s.server_pieces();
    let (Some(a), Some(b)) = (
        id(inner).and_then(|i| pieces.get(&i)),
        id(outer).and_then(|i| pieces.get(&i)),
    ) else {
        return (false, format!("{label}: there's no such body"));
    };
    let (u, v) = to_local(b.pose, (a.pose.x, a.pose.y), width);
    let hollow = in_hollow(b, (a.pose.x, a.pose.y), width);
    let at = format!("({u:.1}, {v:.1}) from the outer's middle");
    (
        hollow,
        format!("{label}: its middle is at {at}, in a hollow: {hollow}"),
    )
}

/// Evaluate one ship check. `since` is the "since mark '…'" phrase; `aim` the world point the driven client aims at.
pub(crate) fn check(
    c: &Check,
    s: &Session,
    mark: &Mark,
    since: &str,
    aim: (f64, f64),
) -> (bool, String) {
    let width = s.world.size().width_px() as f64;
    let ship = pose_of(s, Body::Ship);
    let me = s.me();
    match (c, ship, mark.ship.ship) {
        (Check::RidingShip(want), ..) => {
            let riding = s.riding(me.id);
            (
                riding.is_some() == *want,
                format!("RidingShip({want}): riding {riding:?}"),
            )
        }
        (Check::CanBoard(want), ..) => (
            me.can_board.is_some() == *want,
            format!("CanBoard({want}): a seat within reach: {:?}", me.can_board),
        ),
        (Check::PieceInside { inner, outer }, ..) => inside(s, *inner, *outer),
        (Check::CrateCcd(want), ..) => {
            let on = ids(s).1.is_some_and(|id| s.piece_ccd(id));
            (
                on == *want,
                format!("CrateCcd({want}): continuous collision {on}"),
            )
        }
        (Check::CratesPutBack { min, max }, ..) => {
            let n = s.ship_stats().crates_put_back - mark.ship.put_back;
            let what = format!("CratesPutBack {min}..{max}: the crate safety net fired {n} times");
            ((*min..=*max).contains(&n), format!("{what} {since}"))
        }
        (_, None, _) => (false, format!("{c:?}: there's no ship")),
        (Check::ShipTilt { min, max }, Some(now), _) => {
            let deg = wrap_deg(now.angle.to_degrees());
            within(
                *min,
                *max,
                deg,
                format!("ShipTilt {min}..{max}: {deg:.1}° (clockwise +)"),
            )
        }
        (Check::ShipSpin { max }, ..) => {
            let id = ids(s).0.unwrap_or_default();
            let spin = s.server_pieces().get(&id).map_or(0.0, |p| p.velocity().2);
            let deg = spin.to_degrees().abs();
            (deg <= *max, format!("ShipSpin ≤ {max}: {deg:.1}°/s"))
        }
        (Check::ShipFacesAim { max_deg }, Some(now), _) => {
            let want = shortest_dx(now.x, aim.0, width).atan2(-(aim.1 - now.y));
            let off = wrap_deg((want - now.angle).to_degrees()).abs();
            (
                off <= *max_deg,
                format!("ShipFacesAim ≤ {max_deg}°: its up is {off:.1}° off the aim"),
            )
        }
        (_, _, None) => (false, format!("{c:?}: there was no ship at the mark")),
        (Check::ShipMovedX { min, max }, Some(now), Some(then)) => {
            let dx = shortest_dx(then.x, now.x, width);
            within(
                *min,
                *max,
                dx,
                format!("ShipMovedX {min}..{max}: {dx:.1} px {since}"),
            )
        }
        (Check::ShipMovedY { min, max }, Some(now), Some(then)) => {
            let dy = now.y - then.y;
            within(
                *min,
                *max,
                dy,
                format!("ShipMovedY {min}..{max}: {dy:.1} px (down +) {since}"),
            )
        }
        (Check::CrateMoved { min }, ..) => {
            let (Some(a), Some(b)) = (mark.ship.crate_in_ship, crate_in_ship(s)) else {
                return (false, "CrateMoved: no crate now or at the mark".into());
            };
            let d = (b.0 - a.0).hypot(b.1 - a.1);
            (
                d >= *min,
                format!("CrateMoved ≥ {min}: {d:.1} px inside the ship {since}"),
            )
        }
        _ => (false, format!("{c:?} isn't a ship check")),
    }
}

/// An angle in degrees, wrapped into −180..180.
fn wrap_deg(d: f64) -> f64 {
    (d + 180.0).rem_euclid(360.0) - 180.0
}
