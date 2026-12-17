//! The F5 **Crumble** tab's settings: what holds blocks up, and pieces breaking off (M4, G-0015). Ranges = the old
//! clamps exactly.

use super::{After, TuningRow};
use crate::tuning::SUPPORT_BUDGET_MAX;

/// The rows, in the tab's order.
pub(super) fn rows() -> Vec<TuningRow> {
    let mut rows = support();
    rows.extend(pieces());
    rows
}

/// The support rule (slice 1).
fn support() -> Vec<TuningRow> {
    vec![
        TuningRow::switch("support.on", |t| &mut t.support.on)
            .label("crumble (track what holds blocks)")
            .help("Support tracking on (default) or off (the M3 world: nothing is checked at all).")
            .legacy("Crumble"),
        TuningRow::uint("support.hold_px", 1, 64, |t| &mut t.support.hold_px)
            .label("hold: rock px a block needs (!) low = many pieces")
            .help("Rock pixels (of 64) a block needs to hold anything up (B1: 32).")
            .risk("1 makes a block with one rock pixel hold things, so every chipped fringe pixel falls as its own piece")
            .legacy("SupportHoldPx")
            .after(After::RebuildTerrain),
        TuningRow::uint("support.touch_px", 1, 8, |t| &mut t.support.touch_px)
            .label("touch: px facing to pass support")
            .help("Pixels that must face each other across a shared edge to pass support that way (B1: 2).")
            .legacy("SupportTouchPx"),
        TuningRow::switch("support.heap_holds", |t| &mut t.support.heap_holds)
            .label("sand holds what rests on it")
            .help("On (A-0015): sand and gravel hold up what rests on them, from below only. Off: things on sand fall.")
            .legacy("HeapHolds"),
        TuningRow::uint("support.warn_px", 1, 64, |t| &mut t.support.warn_px)
            .label("yellow line: hold px (F6 view)")
            .help("The F6 view only: blocks held up only through blocks with fewer rock pixels than this show yellow.")
            .legacy("SupportWarnPx"),
        TuningRow::uint("support.search_budget", 0, SUPPORT_BUDGET_MAX as i64, |t| &mut t.support.search_budget)
            .label("search budget (!) low = more sweeps")
            .help("Most blocks the support search may look at in one tick before it runs a full sweep instead.")
            .risk("low makes ordinary ticks run full sweeps (a few ms each on the whole planet)")
            .legacy("SupportBudget"),
    ]
}

/// Pieces breaking off and falling (slice 2) and the M4 scale review's limits.
fn pieces() -> Vec<TuningRow> {
    vec![
        TuningRow::switch("break_off", |t| &mut t.break_off)
            .label("break off (unsupported blocks fall)")
            .help("On: islands nothing holds up break off and fall as pieces. Off: found and red in F6, but nothing falls.")
            .legacy("BreakOff"),
        TuningRow::uint("grace_ticks", 0, 60, |t| &mut t.grace_ticks)
            .label("grace ticks before falling (6 = 0.1 s)")
            .help("Ticks a strong block must stay unsupported before it breaks off, so sand shuffling under a slab can't drop it.")
            .legacy("GraceTicks"),
        TuningRow::uint("max_pieces", 0, 2000, |t| &mut t.max_pieces)
            .label("max pieces (!) low = blocks wait")
            .help("Most falling pieces at once.")
            .risk("low = unsupported blocks wait in place (shown red) until a piece is gone")
            .legacy("MaxPieces"),
        TuningRow::int("seam_margin_px", 32, 1024, |t| &mut t.seam_margin_px)
            .label("seam margin (px) for the physics")
            .help(
                "How close (px) a piece or player may come to the physics seam before the seam moves into empty \
                 ground. At least 32 = twice a piece's top speed per tick.",
            )
            .legacy("SeamMargin"),
        TuningRow::switch("break_off_at_load", |t| &mut t.break_off_at_load)
            .label("loaded unsupported blocks break off")
            .help(
                "On: blocks the world was loaded with unsupported (in caves) break off in the first ticks. Off: they \
                 wait until something changes next to them. Only the first look counts.",
            )
            .legacy("BreakOffAtLoad"),
        TuningRow::uint("piece_substeps", 1, 16, |t| &mut t.piece_substeps)
            .label("most physics substeps a tick (!) 1 = off")
            .help("The most physics substeps one tick may be split into while pieces fall fast, so they can't pass through each other.")
            .risk("1 never splits (stacked pieces swap places at high gravity); high values cost a whole physics step each")
            .legacy("PieceSubsteps"),
        TuningRow::uint("push_search_cells", 0, 1_000_000, |t| &mut t.push_search_cells)
            .label("push-aside search cells (!) low = hides")
            .help("Most cells a tick the far push-aside search looks at for sand and water a piece covers.")
            .risk("low = what it can't place stays hidden inside the piece (nothing is lost)")
            .legacy("PushSearchCells"),
    ]
}
