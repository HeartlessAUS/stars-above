//! The F5 **Mining** tab's settings (see `tuning_table.rs` for what a row is). Ranges = the old clamps exactly.

use super::{TuningRow, choice_row};
use sa_net::{MiningMode, MiningOrder};

/// The rows, in the tab's order.
pub(super) fn rows() -> Vec<TuningRow> {
    vec![
        choice_row!("mining_mode", MiningMode, mining_mode)
            .label("mining")
            .help("How digging works: block by block, taking time (default), or the original instant round bite.")
            .legacy("MiningMode"),
        choice_row!("mining_order", MiningOrder, mining_order)
            .label("order")
            .help("Block mining: which pixels of the block go first (nearest open air, from the middle, or from the cursor).")
            .legacy("MiningOrder"),
        TuningRow::float("mining_speed", 1.0, 2000.0, |t| &mut t.mining_speed)
            .label("mine (px/s)")
            .help(
                "Block mining: pixels removed per second while holding dig (a block is 64 px; 80 is about 0.8 s a \
                 block). Each material multiplies it by its own mining speed.",
            )
            .legacy("MiningSpeed"),
        TuningRow::float("mining_edge_px", 0.0, 4.0, |t| &mut t.mining_edge_px)
            .label("multi-block edge (px)")
            .help(
                "How close (px) to a block's edge the cursor must be for the neighbour to be mined too; near a corner \
                 that makes 4 blocks. 0 = always one block, 4 = always four.",
            )
            .legacy("MiningEdge"),
        TuningRow::switch("mining_split_speed", |t| &mut t.mining_split_speed)
            .label("share speed between blocks")
            .help(
                "With several blocks targeted: on = the speed is shared between them; off = every block is mined at \
                 full speed (4 blocks = 4 times faster).",
            )
            .legacy("MiningSplitSpeed"),
    ]
}
