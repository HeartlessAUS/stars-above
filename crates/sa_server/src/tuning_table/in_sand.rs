//! The F5 **In sand** tab's settings: the player's body in sand (M3b, G-0013). "Depth" = rows of loose powder
//! pressing on the side you move towards, from your feet up. Ranges = the old clamps exactly.

use super::TuningRow;

/// The rows, in the tab's order.
pub(super) fn rows() -> Vec<TuningRow> {
    vec![
        TuningRow::int("sand_feet_px", 0, 21, |t| &mut t.sand_feet_px)
            .label("feet push aside (px deep)")
            .help("Sand up to this deep (px) is pushed aside by your feet at full speed; deeper, you slow down.")
            .legacy("SandFeetPx"),
        TuningRow::int("sand_wall_px", 1, 23, |t| &mut t.sand_wall_px)
            .label("wall: can't move (px deep)")
            .help("Sand this deep (px) or deeper against your side stops you moving sideways (up always works).")
            .legacy("SandWallPx"),
        TuningRow::int("feet_sink_px", 0, 21, |t| &mut t.feet_sink_px)
            .label("feet sink (px at 1 g)")
            .help("How deep (px) your feet sink into sand you stand on at 1 g, times the planet's gravity. 0 = no sinking.")
            .legacy("FeetSinkPx"),
        TuningRow::float("sink_speed", 0.0, 600.0, |t| &mut t.sink_speed)
            .label("sink speed (px/s at 1 g)")
            .help("How fast your feet sink into sand (px/s at 1 g, times the planet's gravity).")
            .legacy("SinkSpeed"),
        TuningRow::float("landing_cushion_px", 0.0, 22.0, |t| &mut t.landing_cushion_px)
            .label("landing cushion (px)")
            .help("Extra pixels you sink when landing on sand at 300 px/s at 1 g; more from higher falls and heavier planets.")
            .legacy("LandingCushionPx"),
        TuningRow::float("sand_jump_loss", 0.0, 1.0, |t| &mut t.sand_jump_loss)
            .label("jump lost in sand (0-1)")
            .help("How much of a jump's speed sand takes away (0 = none, 1 = all), the full amount at the wall depth.")
            .legacy("SandJumpLoss"),
        TuningRow::int("struggle_burst_px", 1, 22, |t| &mut t.struggle_burst_px)
            .label("struggle burst (px)")
            .help("Buried and holding jump: the most pixels one burst lifts you (each burst is 1 to this, at random).")
            .legacy("StruggleBurstPx"),
        TuningRow::float("struggle_gap_s", 0.0, 5.0, |t| &mut t.struggle_gap_s)
            .label("struggle pause (s)")
            .help("Struggling up: the average pause between bursts (s), shallow and at 1 g; longer when deeper or heavier.")
            .legacy("StruggleGapS"),
        TuningRow::float("struggle_depth_px", 1.0, 512.0, |t| &mut t.struggle_depth_px)
            .label("slower per (px of sand)")
            .help("Struggling up: each this many pixels of sand round you adds one more pause between bursts.")
            .legacy("StruggleDepthPx"),
    ]
}
