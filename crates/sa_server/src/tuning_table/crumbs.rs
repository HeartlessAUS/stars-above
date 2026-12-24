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
            .label("packing fills cell (!) makes px")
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
        // ---- Mining crumbs (background walls part B, G-0039; `collect.rs`). Appended; set-only (no legacy command).
        TuningRow::switch("mining.drops_crumbs", |t| &mut t.mining.drops_crumbs)
            .label("mining drops crumbs (!)")
            .help("On (Hearty): every pixel you mine, front or back wall, drops a crumb of its material where it was cut; a block's worth near you is collected. Off: mined pixels are simply gone (the old mining).")
            .risk("on: a block mined out of reach stays full of crumbs until you walk over and collect them (or they pack again)"),
        TuningRow::uint("crumbs.collect_px", 0, 4096, |t| &mut t.crumbs.collect_px)
            .label("collect at (crumbs, 0 = never)")
            .help("How many crumbs within reach of you are collected at once: 64 = one block's worth (a block is 8 x 8 pixels). 0 = never collect; then mining crumbs fade again."),
        TuningRow::float("crumbs.collect_radius_px", 0.0, 64.0, |t| &mut t.crumbs.collect_radius_px)
            .label("collect within (px of you)")
            .help("How close to your body (px) a crumb must be to count towards a block's worth. 24 since the crumbs rumble (Hearty: it lets the pickup range go back down): measured, it keeps a 2-block tunnel and a 2-block pit beside you open. 48 = the old range, about your mining reach (crumbs fly to you as you mine); 12 = the first one (a pit beside you stays full of crumbs)."),
        TuningRow::float("crumbs.collect_s", 0.0, 5.0, |t| &mut t.crumbs.collect_s)
            .label("pull-in time (s)")
            .help("How long collected crumbs take to fly into you, in seconds. 0 = they vanish at once."),
        TuningRow::float("crumbs.pack_after_s", 0.0, 600.0, |t| &mut t.crumbs.pack_after_s)
            .label("mining crumbs pack after (s) (!)")
            .help("How long a cell of landed mining crumbs stays loose before it packs into firm ground (Hearty: they settle after a while). Rubble from collapses packs at once, as before.")
            .risk("0: a block being mined packs again under your cursor, and one mined out of reach sets before you can collect it"),
        TuningRow::switch("crumbs.collect_any", |t| &mut t.crumbs.collect_any)
            .label("collect every crumb (!)")
            .help("Off (default): only crumbs that mining dropped are collected. On: every loose crumb near you is, rubble from collapses and poured crumbs too.")
            .risk("on: a test bench's poured heap or a collapse's rubble disappears into your tally"),
        // ---- Crumbs rumble (idea I-0162; `rumble.rs`). Appended; set-only (no legacy command).
        TuningRow::switch("crumbs.rumble", |t| &mut t.crumbs.rumble)
            .label("crumbs rumble while mining (!)")
            .help("On (Hearty): while you mine, loose crumbs near the mining point shuffle a few px left and right every few ticks, so they slide off ledges and out of the cut and the hole opens. Only with 'mining drops crumbs' on (the old mining has no rumble). Off: crumbs stay where they were cut until collected or packed.")
            .risk("on: crumbs near where you mine move by themselves, also heaps you left there earlier (they spread and slide off edges)"),
        TuningRow::uint("crumbs.rumble_px", 0, 8, |t| &mut t.crumbs.rumble_px)
            .label("rumble step (px, 0 = off)")
            .help("The furthest one crumb moves sideways in one shake, px (2). It only ever moves into air, a pixel at a time. 0 = no rumble."),
        TuningRow::float("crumbs.rumble_radius_px", 0.0, 128.0, |t| &mut t.crumbs.rumble_radius_px)
            .label("rumble within (px of mining)")
            .help("How far from the mining point loose crumbs are shaken, px (16: two blocks, the block you mine and the ones touching it). Bigger shakes crumbs further from where you mine (48, before fix run 15, reached 6 blocks: crumbs on the grass round you shuffled), and keeps more chunks busy while you mine."),
        TuningRow::uint("crumbs.rumble_every_ticks", 1, 60, |t| &mut t.crumbs.rumble_every_ticks)
            .label("rumble every (ticks)")
            .help("Ticks between shakes (4 = 15 a second; 60 ticks are a second). Fewer ticks = crumbs clear out faster and jiggle more."),
    ]
}
