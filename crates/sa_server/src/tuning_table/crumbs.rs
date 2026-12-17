//! The F5 **Crumbs** tab's settings: stray pixels left by mining (M3, I-0059). Ranges = the old clamps exactly.

use super::TuningRow;

/// The rows, in the tab's order.
pub(super) fn rows() -> Vec<TuningRow> {
    vec![
        TuningRow::switch("sim.crumbs", |t| &mut t.sim.crumbs)
            .label("crumbs (stray pixels fall)")
            .help("On: small islands of pixels left by mining fall as crumbs. Off: they stay where they are.")
            .legacy("Crumbs"),
        TuningRow::usize("sim.crumb_max_px", 0, 32, |t| &mut t.sim.crumb_max_px)
            .label("largest crumb island (px)")
            .help("The largest island of pixels (px) that becomes crumbs; bigger ones stay put.")
            .legacy("CrumbMaxPx"),
        TuningRow::switch("sim.crumb_diagonal_holds", |t| &mut t.sim.crumb_diagonal_holds)
            .label("corner contact holds")
            .help("On: pixels touching only at a corner (diagonally) still hold each other up.")
            .legacy("CrumbDiagonalHolds"),
        TuningRow::usize("sim.pack_px", 1, 64, |t| &mut t.sim.pack_px)
            .label("pack at (of 64)")
            .help("Landed crumbs (of the 64 pixels in a block cell) needed to pack into a solid block.")
            .legacy("PackPx"),
        TuningRow::switch("sim.pack_fills_cell", |t| &mut t.sim.pack_fills_cell)
            .label("packing fills the cell (!) makes pixels")
            .help("Off (default): packing only firms the crumbs where they lie. On: the old M3 rule fills the cell.")
            .risk("on fills the cell's air and water with the material, so it makes pixels")
            .legacy("PackFillsCell"),
        TuningRow::float("sim.crumb_fade_s", 0.0, 3600.0, |t| &mut t.sim.crumb_fade_s)
            .label("fade after (s, 0 = never)")
            .help("Average seconds a landed crumb lasts before fading. 0 = never (the world slowly fills with dust).")
            .legacy("CrumbFadeS"),
        TuningRow::u64("sim.crumb_check_ticks", 1, 600, |t| &mut t.sim.crumb_check_ticks)
            .label("check every (ticks)")
            .help("Ticks between crumb checks (packing and fading).")
            .legacy("CrumbCheckTicks"),
        TuningRow::switch("sim.only_mining_crumbs_fade", |t| &mut t.sim.only_mining_crumbs_fade)
            .label("only mining crumbs fade (!)")
            .help("On (default): only crumbs that mining cut loose fade; settling rubble and other crumbs never do.")
            .risk("off = the M3 rule: settling rubble can fade away, so pixels are lost")
            .legacy("Particles(OnlyMiningCrumbsFade)"),
    ]
}
