//! "One kind of body" settings (plan G-0045; `bodies_tuning.rs`), on the F5 **Floating** tab in their own group,
//! "Rafts, chunks and other bodies" (`apps/mq_client` `debug_panel/floating_tab.rs`, slice 5; slices 1-4 left them
//! under "More"). Slice 2 made rooms by shape (and wet settling) live, slice 3 walking aboard any big body (and its
//! fall-off tilt), slice 4 digging any body (and what a dug pixel becomes).

use super::{TuningRow, choice_row};
use crate::bodies_tuning::{
    AboardRule, BodyModel, DigCrumbs, DigRule, GrainsRule, RoomsRule, WetSettle,
};

/// The rows, in the order they appear.
pub(super) fn rows() -> Vec<TuningRow> {
    let mut rows = choices();
    rows.extend(numbers());
    rows.extend(meet_loose()); // I-0161 run 2 S1: appended last (its fields are the last of `bodies`)
    rows
}

/// I-0161 run 2 slice S1 (plan G-0058): how moving bodies meet loose sand, gravel and crumbs. F5 Floating, group
/// "Bodies meet loose stuff" (inside the bodies group, `floating_tab.rs`).
fn meet_loose() -> Vec<TuningRow> {
    vec![
        choice_row!("bodies.grains", GrainsRule, bodies.grains)
            .label("loose grains: plough/today (!)")
            .help("How moving bodies meet loose sand, gravel and crumbs. Plough: a body faster than the plough speed dents them and flings them like an impact, paying for every grain with its own speed, and grains never hold a body down. Today: grains are solid ground to every body, as before (restart with F1 to clear what was ploughed).")
            .risk("today: piles pin ships, heaps stop them dead"),
        TuningRow::float("bodies.plough_speed", 0.0, 2_000.0, |t| &mut t.bodies.plough_speed)
            .label("plough speed (px/s) (!)")
            .help("Faster than this, a body dents loose grains and flings them like an impact; slower, they are ground it rests on. 300 is about a fall of 6 blocks (the splash speed).")
            .risk("low: pieces sink into every beach they land on"),
        TuningRow::switch("bodies.plough_follows_gravity", |t| &mut t.bodies.plough_follows_gravity)
            .label("plough, knock speeds follow g")
            .help("The plough speed x the square root of g, like the splash speed: a body dropped from the same height hits the ground that much faster or slower on another planet. The knock speed and the speed bodies bounce from follow the same way."),
        TuningRow::switch("bodies.grains_pin", |t| &mut t.bodies.grains_pin)
            .label("grains hold bodies down (!)")
            .help("Off: loose grains resting on a body never hold it down (a ship under a sand pile lifts off and the sand slides off it). On: they are solid ground on top of it, as before.")
            .risk("on: a pile on a roof pins a ship"),
        TuningRow::float("bodies.meet_carry", 0.0, 2.0, |t| &mut t.bodies.meet_carry)
            .label("speed a met grain takes (!)")
            .help("How much speed each grain a fast body meets takes from it: 1 = the grain is carried along at the body's speed (no bounce), 2 = a full bounce, 0 = ploughing costs nothing.")
            .risk("0: bodies plough for free (momentum is made)"),
        TuningRow::float("bodies.fling_share", 0.0, 1.0, |t| &mut t.bodies.fling_share)
            .label("share of met grains flung (!)")
            .help("The share of the grains a fast body meets that fly as particles (1 = all); the rest are pushed aside as before. Every met grain is paid for either way.")
            .risk("high with big heaps: many particles (cap 5,000)"),
        TuningRow::uint("bodies.plough_max_px", 16, 4_096, |t| &mut t.bodies.plough_max_px)
            .label("most grains flung a tick (!)")
            .help("The most grains one body flings in one tick; the rest are pushed aside (still paid for).")
            .risk("high: big particle bursts"),
        TuningRow::float("bodies.plough_keep_share", 0.0, 1.0, |t| &mut t.bodies.plough_keep_share)
            .label("keeps ploughing down to (!)")
            .help("A body already ploughing keeps going through loose grains until it is slower than this share of the plough speed (0.25 = a quarter of it). Sand doesn't turn hard as a body slows down.")
            .risk("1: a ship slowed just under the plough speed hits the rest of a heap like a wall"),
        TuningRow::uint("bodies.plough_keep_ticks", 1, 600, |t| &mut t.bodies.plough_keep_ticks)
            .label("keeps ploughing for, ticks (!)")
            .help("...but only for this many ticks after the body was last faster than the plough speed. Sand gives way to a body's momentum, not to a steady push: a body sinking slowly onto sand rests on it.")
            .risk("high: boats that drop onto a sandy seabed burrow into it"),
        TuningRow::float("bodies.plough_keep_turn_deg", 0.0, 180.0, |t| &mut t.bodies.plough_keep_turn_deg)
            .label("keeps ploughing if turn < ° (!)")
            .help("...and only while it hasn't turned by more than this angle since the last tick. A body that bounces back or is knocked aside meets the grains as ground again; a path curving under gravity keeps going.")
            .risk("180: a body bouncing off sand keeps ploughing it"),
        TuningRow::float("bodies.plough_keep_slowing", 0.0, 100.0, |t| &mut t.bodies.plough_keep_slowing)
            .label("…then while slowing, px/s (!)")
            .help("Past those ticks a body keeps ploughing only while the grains are still slowing it: it lost at least this much speed since last tick. A ram through a long heap keeps going; a body sinking at a steady speed rests on the sand.")
            .risk("0: a body at a steady speed keeps ploughing (sinks into sand)"),
        TuningRow::switch("bodies.fast_step_apart", |t| &mut t.bodies.fast_step_apart)
            .label("fast pieces step apart (!)")
            .help("On: pieces that can touch each other this tick take their own number of small physics steps, so something falling fast far away never changes how things near you move. Off: the fastest piece anywhere sets one number for the whole planet, as before.")
            .risk("off: far debris nudges near boats and piles"),
        // I-0161 run 2 S2 (plan G-0058, "knock it loose"): appended after S1's.
        TuningRow::switch("bodies.knock_loose", |t| &mut t.bodies.knock_loose)
            .label("knock settled debris loose (!)")
            .help("On: a body faster than the knock speed breaks small settled debris in its way free again, and the two share the hit by their weight: a pebble flies off, a big block can stop a ship. Only whole pieces that fell and settled are ever knocked loose, never the landscape or what you built; one that was dug, built on or packed over since is landscape for good. Not kept in saves.")
            .risk("off: a settled pebble stops a ship dead"),
        TuningRow::float("bodies.knock_speed", 0.0, 2_000.0, |t| &mut t.bodies.knock_speed)
            .label("knock speed (px/s) (!)")
            .help("Slower than this, a body meets settled debris as ground. 120 is about a fall of one block. Follows gravity like the plough speed.")
            .risk("0: anything touching settled debris shoves it loose"),
        TuningRow::uint("bodies.knock_max_blocks", 1, 64, |t| &mut t.bodies.knock_max_blocks)
            .label("knock: biggest piece (blocks) (!)")
            .help("The biggest settled piece that can be knocked loose again, in blocks; bigger ones become landscape for good (and stop a ship like any rock).")
            .risk("high: boulders get shoved about, and more is remembered"),
        TuningRow::uint("bodies.knock_memory", 0, 4_096, |t| &mut t.bodies.knock_memory)
            .label("knock: pieces remembered")
            .help("How many settled pieces are remembered as debris; when there are more, the oldest become landscape."),
        TuningRow::switch("bodies.knock_from_above", |t| &mut t.bodies.knock_from_above)
            .label("knock when landing on it (!)")
            .help("Off: a body coming down on settled debris (steeper than 45 degrees) only presses it into the floor, so it stays ground to land on. On: landings break it loose too.")
            .risk("on: ships land on loose blocks, and falling rubble keeps breaking up the pile it lands on"),
        TuningRow::float("bodies.bounce", 0.0, 1.0, |t| &mut t.bodies.bounce)
            .label("bounce of body on body (!)")
            .help("How much of the speed they met with two bodies fly apart at: 0 = they go on together (as before), 0.5 = half of it (a block twice a ship's weight stops the ship), 1 = all of it. The ground never bounces.")
            .risk("high: things thrown about in a hold keep bouncing"),
        TuningRow::float("bodies.bounce_speed", 0.0, 2_000.0, |t| &mut t.bodies.bounce_speed)
            .label("bounce only above (px/s) (!)")
            .help("Bodies closing slower than this meet without a bounce, so stacks, moored boats and crates in holds lie still. 120 is about a fall of one block. Follows gravity like the plough speed.")
            .risk("0: things at rest rattle"),
        // Spike 1 M4 slice 2b: appended last (its field is the last of `bodies`).
        TuningRow::switch("bodies.rooms_stay_body", |t| &mut t.bodies.rooms_stay_body)
            .label("a raft ashore stays a raft")
            .help("On: a body with a closed room (air inside, no hole to the outside) never turns into blocks by itself, so a raft or half a boat washed ashore stays one. A flat raft with no room inside still turns into blocks once it lies still: the game can't tell yet that someone built it. So does one whose rooms are all holed or full of water ('wet body resting'). Off: every body that isn't a ship turns into blocks."),
    ]
}

/// The model and the four "which bodies" choices.
fn choices() -> Vec<TuningRow> {
    vec![
        choice_row!("bodies.model", BodyModel, bodies.model)
            .label("rules: by shape or today (!)")
            .help("By shape: what a body is (does it enclose space? is it big enough?) decides whether it has rooms, can be walked aboard and dug. Today: only things made as ships can, exactly as before. Rooms already found stay when you switch (rooms only grow): restart the scenario (F1) to see a raft as before.")
            .risk("today: rafts and broken halves can't flood, be walked on or dug"),
        choice_row!("bodies.rooms", RoomsRule, bodies.rooms)
            .label("bodies with rooms")
            .help("Which bodies have rooms that hold air and can flood (and list, sink, and have back walls to mine). Any enclosed body: a hollow raft or a broken boat's half gets rooms by its shape when it is made; a pocket holding sand or rock isn't a room, a pocket of water becomes room water. Rooms already found stay if you switch to ships only."),
        choice_row!("bodies.aboard", AboardRule, bodies.aboard)
            .label("bodies you walk aboard")
            .help("Which bodies you walk on in their own frame, so you don't slip as they move. Big bodies: a ship, or any body at least the smallest size each way, moving or not (a raft, a broken boat's half, a chunk sliding off a cliff); when such a body settles back into blocks you are handed back to the ground where you stand. Ships only: as before (you slide on a raft or chunk)."),
        choice_row!("bodies.dig", DigRule, bodies.dig)
            .label("bodies you can dig")
            .help("Which bodies you can dig into ('dig holes in ships' stays the master switch). Every body: ships, rafts, crates and any falling or floating chunk (a body dug down to nothing is gone, its room water poured out where it was); ships only: as before."),
        choice_row!("bodies.wet_settle", WetSettle, bodies.wet_settle)
            .label("wet body resting (!)")
            .help("What a resting body holding room water does (a raft sunk to the bottom): settle into blocks with its water written into the world where it was (nothing lost), or stay a body while it holds water. Floating bodies never settle either way.")
            .risk("stay a body: sunk wrecks never settle and fill the piece limit"),
    ]
}

/// The sizes and budgets the shape tests use (rooms by shape; walking aboard by size, slice 3).
fn numbers() -> Vec<TuningRow> {
    vec![
        TuningRow::uint("bodies.min_size_blocks", 1, 8, |t| &mut t.bodies.min_size_blocks)
            .label("body: smallest size (blocks) (!)")
            .help("The smallest body, in blocks each way, that can have rooms or be walked aboard in its own frame (2 = a 2 x 2 block chunk; a single loose block never is).")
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
        // Slice 3: appended last (its `Tuning` field is the last of `bodies`).
        TuningRow::float("bodies.aboard_max_tilt_deg", 10.0, 180.0, |t| &mut t.bodies.aboard_max_tilt_deg)
            .label("thrown off past tilt (deg) (!)")
            .help("You fall off a body that isn't a ship (you're handed back to the ground) once it turns more than this many degrees from level, and can't walk aboard it again until it turns back: a rock rolling end over end throws you off. Ships keep you aboard at any angle. 90 = once the deck is steeper than a wall.")
            .risk("180: you stay stuck to a rock tumbling end over end"),
        // Slice 4: appended last (its `Tuning` field is the last of `bodies`).
        choice_row!("bodies.dig_crumbs", DigCrumbs, bodies.dig_crumbs)
            .label("dug body pixels become (!)")
            .help("What a pixel dug out of a body (a ship's hull, a raft, a chunk) becomes. Crumbs, as the ground: a loose crumb where it was cut, which falls, packs and is collected like the ground's, and the crumbs near you rumble while you dig (only while 'mining drops crumbs' is on). Gone: the pixel simply disappears, as before.")
            .risk("gone: digging a body gives you nothing back"),
    ]
}
