//! The F5 **Groundwork** tab's settings: placing into water and the simulation zone (Spike 1 M0, G-0020). Ranges =
//! the old clamps exactly. All three are seeded from your settings when a world starts.

use super::{TuningRow, choice_row};
use sa_net::{FarChunks, PlaceIntoLiquid};

/// The rows, in the tab's order.
pub(super) fn rows() -> Vec<TuningRow> {
    vec![
        choice_row!("place_into_liquid", PlaceIntoLiquid, place_into_liquid)
            .label("block into water")
            .help("What placing a block into water does: push the water aside (default) or refuse. Neither deletes water.")
            .legacy("PlaceIntoLiquid")
            .yours("editing.place_into_liquid"),
        TuningRow::uint("zone.radius_tiles", 1, 16, |t| &mut t.zone.radius_tiles)
            .label("zone size, tiles (!) small = slow")
            .help("How far round each player (in 512 px tiles) the world is simulated every tick; the rest less often.")
            .risk("small = sand and water away from players move slowly")
            .legacy("ZoneRadius")
            .yours("performance.zone_radius"),
        choice_row!("zone.far", FarChunks, zone.far)
            .label("far chunks (!) asleep = hangs")
            .help("How often chunks outside every player's zone are simulated (default every 4th tick).")
            .risk("asleep = sand and water far away hang in the air until someone comes near")
            .legacy("FarChunks")
            .yours("performance.far_chunks"),
        // Fix run 18 (E-0100): a flooding body far from every player keeps its own patch of the zone.
        TuningRow::uint("zone.flooding_near_ticks", 0, 600, |t| {
            &mut t.zone.flooding_near_ticks
        })
        .label("flooding body near, ticks (!)")
        .help("A boat taking in water far from every player is simulated at full speed round it, for this many ticks after its last flow, so it floods and sinks as fast as near you. 0 = off.")
        .risk("0 = a holed boat far away floods at about half speed (its hole refills every 4th tick)"),
    ]
}
