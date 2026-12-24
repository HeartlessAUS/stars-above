//! Room cargo settings (plan G-0056; `cargo_tuning.rs`), on the F5 **Floating** tab in their own group, "Sand and
//! crumbs in rooms" (`apps/mq_client` `debug_panel/floating_tab.rs`). Slice 1: the model, how fast grains get in,
//! the tip angle, sliding, what a pixel dug inside a room drops, and sleep. Later slices append their rows here.
//! Labels stay ≤ 33 characters, counting the ` (!)` of a risky row.

use super::{TuningRow, choice_row};
use crate::cargo_tuning::{CargoModel, CargoStand, DigInside, PoursOut};

/// The rows, in the order they appear (after the `bodies.*` rows: the table's last).
pub(super) fn rows() -> Vec<TuningRow> {
    vec![
        choice_row!("cargo.model", CargoModel, cargo.model)
            .label("grains into rooms (!)")
            .help("Rooms take grains: loose grains (mining crumbs, sand, gravel) that reach a room's opening from above fall in and lie on the room's floor as its cargo, moving with the ship. Today: grains bounce off rooms' openings, exactly as before (crumbs pile on roofs and in holes and never enter). Cargo already inside stays when you switch: restart the scenario (F1) to compare.")
            .risk("today: crumbs pile on roofs and holes and never enter"),
        TuningRow::uint("cargo.enter_cap_px", 1, 256, |t| &mut t.cargo.enter_cap_px)
            .label("grains in a tick (px) (!)")
            .help("The most grains one body takes in through its openings each tick (32 = a second of a fast sand pour through a 2-block hole).")
            .risk("low: grains queue at an opening (and detector #19 may fire)"),
        TuningRow::float("cargo.tip_deg", 20.0, 80.0, |t| &mut t.cargo.tip_deg)
            .label("sand runs past tilt (deg) (!)")
            .help("How far a ship tilts before the sand in it runs to the low side. Below this a bobbing boat keeps its cargo still (and asleep: no work). 45 = real sand's slide angle.")
            .risk("under 30: a rolling boat keeps its sand moving (more work)"),
        TuningRow::switch("cargo.slide", |t| &mut t.cargo.slide)
            .label("grains slide off piles (!)")
            .help("On: grains in a room slide one pixel diagonally off a pile, like the world's sand, so they make heaps. Off: they stack in straight columns.")
            .risk("off: grains stack in straight columns"),
        choice_row!("cargo.dig_inside", DigInside, cargo.dig_inside)
            .label("dug inside a room drops (!)")
            .help("What a pixel dug from inside a room (a cabin's floor or wall dug from inside it) drops: a grain of cargo right where it was cut, or the old way (a crumb in the nearest free world cell within 2 px, else it's gone, and a room pixel is never free).")
            .risk("as before: digging inside a room loses pixels"),
        TuningRow::uint("cargo.sleep_ticks", 5, 600, |t| &mut t.cargo.sleep_ticks)
            .label("cargo sleeps after (ticks) (!)")
            .help("Ticks in a row in which no grain in a body's rooms could move before its cargo stops being worked out (it wakes when a grain gets in or out, a dig touches it, or the ship tips past the tilt above). Grains held at an opening whose outside is full get one look every this many ticks, in case the world made room.")
            .risk("high: more work every tick"),
        // ---- Slice 2 (appended): weight, standing on it, collecting it. ----
        TuningRow::switch("cargo.weight", |t| &mut t.cargo.weight)
            .label("cargo weighs the ship (!)")
            .help("On: every grain in a ship's rooms weighs it down like room water does (its material's density: 576 px of dirt sits cargo-lab's boat about 6 px deeper in the water, and 2,000 px of sand sinks it). Off: cargo weighs nothing.")
            .risk("off: a ship full of sand floats like an empty one"),
        choice_row!("cargo.stand", CargoStand, cargo.stand)
            .label("players and cargo (!)")
            .help("Stand on it: aboard a ship, piles of cargo are ground under your feet (you are lifted out of one gently, never all at once), and your box is solid to grains, so sand rests on your head. Walk through: you walk through piles and sink into them.")
            .risk("walk through: you sink into piles"),
        TuningRow::switch("cargo.collect", |t| &mut t.cargo.collect)
            .label("collect cargo crumbs")
            .help("On: a player aboard collects cargo crumbs like ground crumbs (a block's worth near you is pulled in), digging aimed at a pile scoops a block's worth of its grains into your tally, and the vacuum takes cargo grains too. Off: cargo can only pour out."),
        // ---- Slice 3 (appended): pouring out. ----
        choice_row!("cargo.pours_out", PoursOut, cargo.pours_out)
            .label("cargo pours out (!)")
            .help("Holes, and doors when tipped: a grain that would fall straight onto an opening (a hole under it) leaves into the world there, so a hole in the floor drains the sand above it; doorways hold a pile like a sill while the ship is upright, and tipped past the tilt above or capsized the sand runs out of them too (into the sea below the waterline, swapping places with the water). Only when tipped: upright, even a hole in the floor holds. Never: cargo stays for ever.")
            .risk("never: a capsized ship keeps its sand for ever"),
    ]
}
