//! "One kind of body" settings (plan G-0045; `bodies_tuning.rs`), at the end of the F5 **Floating** tab (no
//! hand-placed widgets: they appear under "More"). Slice 2 made rooms by shape (and wet settling) live; the help texts
//! say which later step brings walking aboard and digging any body, so nobody hunts for a change that isn't there.

use super::{TuningRow, choice_row};
use crate::bodies_tuning::{AboardRule, BodyModel, DigRule, RoomsRule, WetSettle};

/// The rows, in the order they appear.
pub(super) fn rows() -> Vec<TuningRow> {
    let mut rows = choices();
    rows.extend(numbers());
    rows
}

/// The model and the four "which bodies" choices.
fn choices() -> Vec<TuningRow> {
    vec![
        choice_row!("bodies.model", BodyModel, bodies.model)
            .label("bodies: which rules (!)")
            .help("By shape: what a body is (does it enclose space? is it big enough?) decides whether it has rooms, can be walked aboard and dug. Today: only things made as ships can, exactly as before. Rooms by shape are live; walking aboard and digging any body arrive in later build steps.")
            .risk("today: rafts and broken halves can't flood, be walked on or dug"),
        choice_row!("bodies.rooms", RoomsRule, bodies.rooms)
            .label("bodies with rooms")
            .help("Which bodies have rooms that hold air and can flood (and list, sink, and have back walls to mine). Any enclosed body: a hollow raft or a broken boat's half gets rooms by its shape when it is made; a pocket holding sand or rock isn't a room, a pocket of water becomes room water. Rooms already found stay if you switch to ships only."),
        choice_row!("bodies.aboard", AboardRule, bodies.aboard)
            .label("bodies you walk aboard")
            .help("Which bodies you walk on in their own frame, so you don't slip as they move. Big bodies: any body at least the smallest size each way (arrives with walking aboard any big body; until then ships only)."),
        choice_row!("bodies.dig", DigRule, bodies.dig)
            .label("bodies you can dig")
            .help("Which bodies you can dig into ('dig holes in ships' stays the master switch). Every body: for now ships and bodies with rooms by shape (so you can hole a raft); falling chunks and crates arrive with digging any body."),
        choice_row!("bodies.wet_settle", WetSettle, bodies.wet_settle)
            .label("wet body resting (!)")
            .help("What a resting body holding room water does (a raft sunk to the bottom): settle into blocks with its water written into the world where it was (nothing lost), or stay a body while it holds water. Floating bodies never settle either way.")
            .risk("stay a body: sunk wrecks never settle and fill the piece limit"),
    ]
}

/// The sizes and budgets the shape tests use (rooms by shape now; walking aboard later).
fn numbers() -> Vec<TuningRow> {
    vec![
        TuningRow::uint("bodies.min_size_blocks", 1, 8, |t| &mut t.bodies.min_size_blocks)
            .label("body: smallest size (blocks) (!)")
            .help("The smallest body, in blocks each way, that can have rooms (and, later, be walked aboard).")
            .risk("1: a loose crate becomes a place you're aboard"),
        TuningRow::uint("bodies.room_min_px", 16, 512, |t| &mut t.bodies.room_min_px)
            .label("room: smallest pocket (px) (!)")
            .help("A pocket inside a body smaller than this many pixels isn't a room (64 = one block): it counts as solid.")
            .risk("low: rubble's air bubbles become rooms (more work, odd floating)"),
        TuningRow::uint("bodies.rooms_max_area_px", 2_000, 65_536, |t| &mut t.bodies.rooms_max_area_px)
            .label("rooms: biggest body (px) (!)")
            .help("Bodies whose picture (width x height) is bigger than this don't get rooms found; ships made from layouts always do.")
            .risk("high: finding rooms in a big body can take 13 ms (a stutter)"),
        TuningRow::uint("bodies.room_builds_per_tick", 1, 8, |t| &mut t.bodies.room_builds_per_tick)
            .label("rooms: found per tick (!)")
            .help("How many new bodies get their rooms found each tick; the rest wait their turn in a queue (F5 Floating shows it).")
            .risk("high: a collapse can stall a tick"),
    ]
}
