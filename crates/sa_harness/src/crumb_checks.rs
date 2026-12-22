//! # Mining-crumb checks (background walls part B, plan G-0039)
//!
//! - `Check(Collected(material: "dirt", min: 1, max: 1))`: blocks' worth in a player's collected tally (`client: 1` =
//!   that guest's own copy, as the host sent it; `material: ""` = all materials; `px: true` counts pixels instead).
//! - `Check(CrumbsDropped(material: "stone", min: 64, max: 64, back: false))`: crumbs mining has dropped since the
//!   start (`back: true` = only those from back walls; `material` is ignored then).
//! - `Check(CrumbsFlying(min: 1, max: 9999))`: crumbs being pulled into a player right now.
//! - `Check(CrumbsRumbled(min: 1, max: 99999))` (I-0162): crumb moves the crumbs rumble made since the start;
//!   `strays: true` counts mining points it was handed for players who weren't mining instead (always 0).
//!
//! The dropped and flying numbers are the server's (the host's session).

use crate::Check;
use sa_client::session::Session;
use sa_world::Material;

/// The material id named `name` ("" = None: every material).
fn material_id(name: &str) -> Result<Option<u8>, String> {
    if name.is_empty() {
        return Ok(None);
    }
    (0..64u8)
        .find(|&m| Material::from_u8(m).name() == name)
        .map(Some)
        .ok_or_else(|| format!("no material '{name}'"))
}

/// Evaluate a crumb check: (passed, the sentence saying what was found). `who` is the player whose tally `Collected`
/// reads (None: that client isn't in).
pub(crate) fn check(c: &Check, host: &Session, who: Option<&Session>) -> (bool, String) {
    match c {
        Check::Collected {
            client,
            material,
            min,
            max,
            px,
        } => {
            let (m, who) = match (material_id(material), who) {
                (Err(e), _) => return (false, format!("Collected: {e}")),
                (_, None) => return (false, format!("Collected: client {client} isn't in")),
                (Ok(m), Some(w)) => (m, w),
            };
            let t = who.collected();
            let n = match (m, px) {
                (Some(m), false) => t.blocks_of(m) as u64,
                (Some(m), true) => t.px_of(m),
                (None, false) => t.total_blocks() as u64,
                (None, true) => t.rows.iter().map(|r| r.px).sum(),
            };
            let unit = if *px { "px" } else { "blocks" };
            let name = |m: u8| Material::from_u8(m).name().to_string();
            (
                (*min..=*max).contains(&n),
                format!(
                    "Collected(client {client}, {}) {min}..{max}: {n} {unit}; tally: {}",
                    if material.is_empty() { "all" } else { material },
                    t.words(name)
                ),
            )
        }
        Check::CrumbsDropped {
            material,
            min,
            max,
            back,
        } => {
            let s = host.crumb_stats();
            let n = match (back, material_id(material)) {
                (true, _) => s.dropped_back,
                (false, Err(e)) => return (false, format!("CrumbsDropped: {e}")),
                (false, Ok(Some(m))) => s.dropped[m as usize],
                (false, Ok(None)) => s.dropped_total(),
            };
            let which = if *back {
                "from back walls"
            } else if material.is_empty() {
                "all"
            } else {
                material
            };
            (
                (*min..=*max).contains(&n),
                format!("CrumbsDropped({which}) {min}..{max}: {n} crumbs since the start"),
            )
        }
        Check::CrumbsFlying { min, max } => {
            let n = host.crumb_stats().pulling;
            (
                (*min..=*max).contains(&n),
                format!("CrumbsFlying {min}..{max}: {n} crumbs being pulled into a player"),
            )
        }
        Check::CrumbsRumbled { min, max, strays } => {
            let s = host.crumb_stats();
            let (n, what) = if *strays {
                (
                    s.rumble_strays,
                    "mining points of players who weren't mining",
                )
            } else {
                (s.rumbled, "crumb moves")
            };
            (
                (*min..=*max).contains(&n),
                format!(
                    "CrumbsRumbled {min}..{max}: {n} {what} since the start ({} shakes, {} px moved)",
                    s.rumble_shakes, s.rumbled_px
                ),
            )
        }
        _ => (false, format!("not a crumb check: {c:?}")),
    }
}
