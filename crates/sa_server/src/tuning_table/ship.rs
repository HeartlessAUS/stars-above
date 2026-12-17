//! The F5 **Ship** tab's settings: flying a ship (M5, G-0019; `ship/tuning.rs`). Ranges = the old clamps exactly.

use super::TuningRow;

/// The rows, in the tab's order.
pub(super) fn rows() -> Vec<TuningRow> {
    vec![
        TuningRow::float("ship.thrust", 0.0, 5.0, |t| &mut t.ship.thrust)
            .label("thrust (x its weight) (!) under 1 can't lift")
            .help("The thruster's push as a multiple of the ship's weight on this planet's ground (1.3 = 30% to spare).")
            .risk("under 1 a ship can't lift off")
            .legacy("Ship(Thrust)"),
        TuningRow::float("ship.tilt", 0.0, 40.0, |t| &mut t.ship.tilt)
            .label("tilt keys turn (radians/s per s)")
            .help("How hard the tilt keys turn the ship: radians per second, per second (6 is about 90 degrees in a second).")
            .legacy("Ship(Tilt)"),
        TuningRow::float("ship.spin_damping", 0.0, 20.0, |t| &mut t.ship.spin_damping)
            .label("spin damping (/s) (!) 0 = spins for ever")
            .help("How quickly a spinning ship's spin dies down on its own, per second (3 = to a twentieth in a second).")
            .risk("0 = a ship you set spinning spins for ever")
            .legacy("Ship(SpinDamping)"),
        TuningRow::float("ship.aim_strength", 0.0, 200.0, |t| &mut t.ship.aim_strength)
            .label("mouse steering strength (/s per s)")
            .help("Mouse steering: how strongly the ship turns its up towards the pointer; never harder than the tilt.")
            .legacy("Ship(AimStrength)"),
        TuningRow::float("ship.board_reach", 0.0, 256.0, |t| &mut t.ship.board_reach)
            .label("get-in reach from the seat (px)")
            .help("How close (px) your middle must be to a ship's seat for E to get you in (32 = 4 blocks).")
            .legacy("Ship(BoardReach)"),
        TuningRow::switch("ship.crate_ccd", |t| &mut t.ship.crate_ccd)
            .label("crate continuous collision (!) off: may leak")
            .help("On (default): however fast the crate goes, it never passes through the hull's 1-block walls.")
            .risk("off = a hard landing can throw the crate out through a wall")
            .legacy("Ship(CrateCcd)"),
        TuningRow::float("ship.net_weight", 1.0, 20.0, |t| &mut t.ship.net_weight)
            .label("network priority (x an ordinary piece)")
            .help("How much faster a ship's or crate's news climbs a guest's send queue than an ordinary piece's.")
            .legacy("Ship(NetWeight)"),
    ]
}
