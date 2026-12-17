//! The F5 **Tools** tab's settings: the test bench's pour and vacuum (M3b). Ranges = the old clamps exactly. (Which
//! tool your buttons use is your own choice, sent with your input, not a world setting.)

use super::TuningRow;

/// The rows, in the tab's order.
pub(super) fn rows() -> Vec<TuningRow> {
    vec![
        TuningRow::float("pour_radius_px", 0.0, 24.0, |t| &mut t.pour_radius_px)
            .label("pour radius (px)")
            .help("Pour: pixels appear at random spots within this radius (px) of the cursor.")
            .legacy("PourRadius"),
        TuningRow::float("pour_rate", 1.0, 5000.0, |t| &mut t.pour_rate)
            .label("pour rate (px/s)")
            .help("Pour: pixels per second while place is held.")
            .legacy("PourRate"),
        TuningRow::float("vacuum_radius_px", 0.0, 32.0, |t| &mut t.vacuum_radius_px)
            .label("vacuum radius (px)")
            .help("Vacuum: sucks up sand, gravel, water and crumbs within this radius (px) of the cursor, nearest first.")
            .legacy("VacuumRadius"),
        TuningRow::float("vacuum_rate", 1.0, 10000.0, |t| &mut t.vacuum_rate)
            .label("vacuum rate (px/s)")
            .help("Vacuum: pixels per second while dig is held.")
            .legacy("VacuumRate"),
    ]
}
