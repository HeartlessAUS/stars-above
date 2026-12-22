//! M3's floating settings (Spike 1 M3, G-0024; `floating/tuning.rs`), on their own F5 **Floating** tab since run 6a
//! (F1; the panel lays them out in `apps/mq_client/src/debug_panel/floating_tab.rs`). Slice A: the model; slice B:
//! walking aboard a ship; slice C: density and buoyancy; run 4: flooding; run 5a: digging and sinking.

use super::{TuningRow, choice_row};
use sa_net::{AboardFrame, DensityModel, FloatingModel, JumpOff, SeatExit};

/// The rows, in the order they appear.
pub(super) fn rows() -> Vec<TuningRow> {
    let mut rows = vec![model()];
    rows.extend(aboard());
    rows.extend(buoyancy());
    rows.extend(flooding()); // run 4 (D4)
    rows.extend(digging_and_sinking()); // run 5a (E0, E2, design gap 8(3))
    rows.extend(own_splash()); // run 6a (E-0026)
    rows.extend(back_walls()); // background walls part B (G-0039 step 12)
    rows
}

/// Ships' back walls (background walls part B, G-0039 step 12; `floating/flooding.rs` `back_hole_flows`).
fn back_walls() -> Vec<TuningRow> {
    vec![
        TuningRow::float("floating.back_hole_rate", 0.0, 4.0, |t| &mut t.floating.back_hole_rate)
            .label("back-wall hole flow (x hull) (!)")
            .help("How fast water comes through a hole mined in a ship's back wall, per pixel of hole, compared with a pixel of opening in its hull. Every pixel of a back-wall hole is an opening (a hull hole opens only along its edge), so the default was measured so a back-wall hole floods about as fast as a hull hole the same size.")
            .risk("1: a back-wall hole floods several times faster than a hull hole the same size"),
    ]
}

/// Digging ships, sinking, and room water in free fall (run 5a, plan G-0024 E0, E2; `floating/dig.rs`,
/// `floating/sinking.rs`, `floating/room_water.rs`).
fn digging_and_sinking() -> Vec<TuningRow> {
    vec![
        TuningRow::switch("floating.ships_diggable", |t| &mut t.floating.ships_diggable)
            .label("dig holes in ships")
            .help("Aim at a ship's hull and hold dig to mine it like a block (at each material's own speed): the hole lets water into its rooms. Off: digging at a ship does nothing to it."),
        TuningRow::int("floating.dig_every_ticks", 1, 30, |t| &mut t.floating.dig_every_ticks)
            .label("ship digging: cut every (ticks)")
            .help("How often a dig into a ship takes its pixels out: every 6 ticks = 10 times a second. Digging is just as fast whatever this is; lower = smoother holes but more work and more bytes to guests (each cut sends the ship's whole picture)."),
        TuningRow::switch("floating.ships_can_sink", |t| &mut t.floating.ships_can_sink)
            .label("ships can sink (!)")
            .help("On (default): a ship whose rooms fill with water gets heavier than the water it pushes aside and goes to the bottom, with whatever is in it. Off: it still floods and lists, but never goes more than the set share under.")
            .risk("on: you can lose a ship and everything in it"),
        TuningRow::float("floating.unsinkable_max_pct", 50.0, 100.0, |t| &mut t.floating.unsinkable_max_pct)
            .label("ships can't sink: most under (%)")
            .help("With 'ships can sink' off: the most of a ship (its hull and rooms) that may go under water, percent. The water holds it up harder past this, however much water is inside."),
        TuningRow::float("floating.room_water_min_g", 0.0, 1.0, |t| &mut t.floating.room_water_min_g)
            .label("water keeps its down below g (!)")
            .help("When a ship feels less pull than this (falling freely, or tumbling in space), the water inside it keeps lying the way it last lay instead of turning with the hull. 0 = it always follows the ship's own down.")
            .risk("0: water in a tumbling wreck spins round with the hull"),
    ]
}

/// A resting body's own splash (run 6a, E-0026; `floating/own_splash.rs`).
fn own_splash() -> Vec<TuningRow> {
    vec![
        TuningRow::int("floating.own_splash_px", 0, 64, |t| &mut t.floating.own_splash_px)
            .label("quiet splash near body (px) (!)")
            .help("Water that falls and lands this close to a floating body that is barely moving makes no ripple. A resting boat's tiny bob moves whole water pixels, which ran off its deck, splashed beside it and rocked it again, so the harbour never went still. 0 (the default) = every landing makes ripples, as before. Try 16: the harbour falls asleep in about 10 s.")
            .risk("16: a calm boat can fall asleep a degree or so off level, and flooding fills a little differently; 0: the harbour never falls asleep (costs time every tick)"),
        TuningRow::float("floating.own_splash_speed", 0.0, 600.0, |t| &mut t.floating.own_splash_speed)
            .label("quiet splash below speed (px/s)")
            .help("How slowly a floating body must be moving (its fastest point) for its own splash to stay quiet. A plank or stone dropped in moves faster, so it still makes ripples. Only used when the quiet splash above is above 0."),
        TuningRow::switch("floating.water_out_beside", |t| &mut t.floating.water_out_beside)
            .label("pushed water goes beside hull (!)")
            .help("When a floating body dips and covers water, that water goes out beside it (or down under it and up at its side), never up through it onto its deck. Off = as before fix run 8: the nearest free spot, which under a wide boat was its deck, so decks never stayed dry and the harbour never fell asleep.")
            .risk("off: water climbs onto resting decks and the sea never falls still"),
        TuningRow::int("floating.beside_max_rise_px", -1, 64, |t| &mut t.floating.beside_max_rise_px)
            .label("beside water max rise (px) (!)")
            .help("With the setting above on: how far above the surface of the water a body floats in its pushed-aside water may go. Without a limit the water could climb a column already standing above the sea, and a small plank built itself a tall tower of water. 3 (the default) keeps it within a few pixels of the sea's surface. -1 = no limit, as fix run 8 left it.")
            .risk("-1: towers and spikes of water can stand above the sea round floating planks and sinking boats"),
        TuningRow::switch("floating.dug_holes_stay_outside", |t| &mut t.floating.dug_holes_stay_outside)
            .label("dug holes stay outside (!)")
            .help("A hole you dig into a ship from outside stays outside: it joins none of the ship's rooms, and the room it reaches opens onto it. Off: the hole joins that room, as before fix run 9, so the room's dark colour reaches out into the open air where the hull was.")
            .risk("off: dug cabins show a jagged dark room shape above the hull"),
        // Fix run 10a (E-0058): on sloping water the push turns a small body as if square to the surface.
        TuningRow::int("floating.slope_buoyancy_px", 0, 4096, |t| &mut t.floating.slope_buoyancy_px)
            .label("slope push up to width (px) (!)")
            .help("Where the water beside a floating body is higher on one side, its push turns a body at most this wide as if it pushed square to the sloping surface, so the body comes to rest along the slope. 0 = off, as before fix run 10a: the push is straight up, and on a lasting slope that turned a small block the same way at every angle, so it spun for ever like a windmill. Wide hulls are left out: their reading of the slope is noisy and they right themselves anyway.")
            .risk("0: a small block on sloping water can spin for ever; very wide: a moored boat can rest a couple of degrees off level"),
        // Fix run 10a (E-0059): a room with no walls left stops being a room.
        TuningRow::switch("floating.wall_less_rooms_go", |t| &mut t.floating.wall_less_rooms_go)
            .label("wall-less rooms dissolve (!)")
            .help("A ship's room with no walls left (no hull beside it or above it, only its floor; doorways aren't walls) and no water in it stops being a room when your digging leaves it so: a cabin whose roof you dug away no longer draws its dark room on the deck. Off: as before fix run 10a, rooms stay for ever.")
            .risk("off: a cabin with its roof and walls dug away still draws a dark rectangle on the deck"),
    ]
}

/// Density and buoyancy (slice C, plan G-0024 C1–C4).
fn buoyancy() -> Vec<TuningRow> {
    vec![
        choice_row!("floating.density_model", DensityModel, floating.density_model)
            .label("piece mass from (!)")
            .help("How a piece's mass comes from its pixels: every material's own density (a stone keel is heavy, so it lowers a boat and rights it), or one average over the whole piece as before M3.")
            .risk("averaged: a boat's middle is its balance point, so it may float upside down"),
        TuningRow::switch("floating.buoyancy", |t| &mut t.floating.buoyancy)
            .label("water holds things up")
            .help("Water pushes up on pieces and ships with the weight of the water they push aside: planks float, stone sinks. Off: everything sinks through water as before M3."),
        TuningRow::float("floating.water_drag", 0.0, 5.0, |t| &mut t.floating.water_drag)
            .label("water drag (x) (!)")
            .help("How strongly water slows a piece moving or turning in it, times the calibrated rate: at 1 a planks block dropped into still water stops bobbing within 3 seconds; 0 = it bobs for a long time.")
            .risk("0: floating pieces and boats bob for a long time and never fall asleep (more work, more bytes)"),
        TuningRow::switch("floating.settle_afloat", |t| &mut t.floating.settle_afloat)
            .label("floating pieces settle (!)")
            .help("Off (default): a piece floating on water stays a piece; only one resting on solid ground settles back into blocks. On: floating pieces freeze into the water as blocks once they rest.")
            .risk("on: floating pieces turn into blocks hanging in the water"),
        TuningRow::switch("floating.room_water_weight", |t| &mut t.floating.room_water_weight)
            .label("water in a ship weighs")
            .help("Water inside a ship's rooms pulls the ship down where it lies, so a ship with water on one side lists that way and water running to the low side makes it roll further. Off: the water is still there but weighs nothing."),
        TuningRow::float("floating.slosh_lag_s", 0.0, 2.0, |t| &mut t.floating.slosh_lag_s)
            .label("room water slosh lag (s) (!)")
            .help("How long water inside a ship takes to run across a room when the ship tilts, in seconds: 0 = it lies level at once; longer = it sloshes behind the roll.")
            .risk("long: the water sloshes further behind the roll, so boats capsize sooner"),
    ]
}

/// Flooding through a ship's openings (run 4, plan G-0024 D4; `floating/flooding.rs`).
fn flooding() -> Vec<TuningRow> {
    vec![
        TuningRow::float("floating.leak_speed", 0.0, 5.0, |t| &mut t.floating.leak_speed)
            .label("ship leak speed (x)")
            .help("How fast water comes in or goes out through holes and doorways in a ship, times the calibrated rate: at 1 the test boat's bow hold fills in about 20 seconds through one block-sized hole a little under the water. 0 = holes never leak."),
        TuningRow::float("floating.leak_k", 0.0, 0.5, |t| &mut t.floating.leak_k)
            .label("leak per hole px (calibrated)")
            .help("The calibrated rate itself: water pixels a tick through one pixel of an opening with 1 pixel of water standing over it, at 1 g (it grows with the square root of the depth, like a tank's hole). Change 'ship leak speed' instead; this is for re-calibrating."),
        TuningRow::int("floating.leak_cap", 4, 256, |t| &mut t.floating.leak_cap)
            .label("most water per room/tick (px) (!)")
            .help("The most water pixels one room may gain or lose in a tick, however big the hole: 32 = a hold of 1,344 px can't fill in under about 0.7 s.")
            .risk("high: big holes flood almost at once, and guests are sent more room-water news"),
        // Run 4 (wrap-up finding 2): debris on a deck stays a piece.
        TuningRow::switch("floating.settle_on_ships", |t| &mut t.floating.settle_on_ships)
            .label("pieces settle on ships (!)")
            .help("Off (default): a loose piece resting on a ship or crate stays a piece, as a ship is a body and not ground. On (as before run 4): it settles into blocks, which then hang in the air and fall as rubble.")
            .risk("on: stones dropped on a deck turn to rubble and fall off (into the sea from a boat)"),
    ]
}

/// M3's floating model (slice A).
fn model() -> TuningRow {
    choice_row!("floating.model", FloatingModel, floating.model)
        .label("floating rules (M3)")
        .help("Which rules floating things follow: Spike 1 (default) or Spike 0, where everything M3 adds is off.")
        .risk("Spike 0 turns every M3 rule off")
        .legacy("Floating(Model)")
}

/// Walking aboard a ship (slice B, plan G-0024 B2–B3).
fn aboard() -> Vec<TuningRow> {
    vec![
        choice_row!("floating.aboard.frame", AboardFrame, floating.aboard.frame)
            .label("standing on a ship: frame (!)")
            .help("Where a player standing on a ship is simulated: in the ship's own frame (the deck stays under your feet as it slides and rolls) or in the world as before M3.")
            .risk("the world: a moving ship slides out from under you"),
        TuningRow::float("floating.aboard.feel", 0.0, 100.0, |t| &mut t.floating.aboard.feel)
            .label("feel ship move % (!) 100 throws")
            .help("How much of the ship's motion you feel aboard, 0-100%: 0 = the ship is a little world with its own down; 100 = exact (a roll pulls you along the deck, speeding up throws you back).")
            .risk("100% throws you about like the crate in the hold"),
        TuningRow::float("floating.aboard.feel_smoothing_s", 0.0, 1.0, |t| {
            &mut t.floating.aboard.feel_smoothing_s
        })
        .label("ship jolts spread over (s) (!) 0")
        .help("How long a sudden change of the ship's speed is spread over before you feel it, so your footing can hold it; the whole change still arrives.")
        .risk("0: a ship that changes speed in one tick throws you off your feet"),
        choice_row!("floating.aboard.jump_off", JumpOff, floating.aboard.jump_off)
            .label("leaving a ship keeps")
            .help("What you keep of the ship's speed when you jump or step off it: all of it (like a real passenger), only its upward part, or none.")
            .risk("nothing: jump off a fast ship and it leaves you far behind"),
        TuningRow::float("floating.aboard.player_weight", 0.0, 3.0, |t| {
            &mut t.floating.aboard.player_weight
        })
        .label("player weight aboard (x 3.44 kg)")
        .help("How heavy a player is on what they stand on, times 3.44 kg (their body full of water). 0 = players weigh nothing on ships and pieces."),
        TuningRow::int("floating.aboard.air_reach_px", 16, 128, |t| {
            &mut t.floating.aboard.air_reach_px
        })
        .label("still aboard up to (px) above it")
        .help("How far above a ship's top a jumping player still counts as aboard (in its frame, carried along with it)."),
        TuningRow::int("floating.aboard.leave_margin_px", 1, 16, |t| {
            &mut t.floating.aboard.leave_margin_px
        })
        .label("back in world past its side (px)")
        .help("How far past a ship's side you step before you're back in the world; the gap stops you flickering between the two at its edge."),
        // Fix run 3 (E-0013): appended after the slice B rows (append only).
        TuningRow::float("floating.aboard.player_weight_space", 0.0, 1.0, |t| {
            &mut t.floating.aboard.player_weight_space
        })
        .label("player weight in space (x)")
        .help("Above the edge of space, how much of your weight presses on the ship you stand on: 0 = walking to one end never turns the ship, 1 = it lists as on water. On water and on the ground your full weight always counts.")
        .risk("1: standing at one end of a ship in space slowly turns it (about 15 degrees, E-0013)"),
        // Fix run 3 (I-0144): where E out of a seat puts you (`ship/exit_aboard.rs`).
        choice_row!("floating.aboard.exit_mode", SeatExit, floating.aboard.exit_mode)
            .label("getting out of a seat (!)")
            .help("Where E out of a ship's seat puts you: standing up aboard where you sat when the seat's room has a way out (else beside the ship), always aboard, or always beside the ship as before fix run 1. Standing up aboard needs walking aboard on and room to stand.")
            .risk("always aboard: in a walled-in cockpit (the tiny ship) you stand up with no way out but the seat"),
        // Run 4 (E-0018): a player aboard pushes the world's water aside as on the planet.
        TuningRow::switch("floating.aboard.push_water", |t| &mut t.floating.aboard.push_water)
            .label("aboard: body pushes water aside")
            .help("On a ship's deck your body pushes the world's water out of the space it fills, as it does on land, so water poured onto you runs off instead of filling your body's space (and you can't swim up a pour). Off: as before run 4."),
        // Run 5a (E-0022): standing on a deck, the feet sit exactly on its pixel grid.
        TuningRow::switch("floating.aboard.snap_to_deck", |t| &mut t.floating.aboard.snap_to_deck)
            .label("aboard: feet sit on the deck")
            .help("Standing on a ship's deck your feet sit exactly on it, as after any landing. Off (before run 5a): standing in a little water inside a ship, your feet could rest up to a pixel into the deck."),
        // Fix run 7 (E-0032): getting aboard through any opening, from any side (append only).
        TuningRow::int("floating.aboard.enter_reach_px", 0, 8, |t| {
            &mut t.floating.aboard.enter_reach_px
        })
        .label("aboard: in through holes (px)")
        .help("How close you must get to a ship's room through an opening (a dug hole, a doorway, a broken hull), from any side, swimming or walking, to step aboard and carry on in. 0 = off: as before fix run 7, you could only get aboard by standing on the hull.")
        .risk("over 4: a hull dug down to a thin skin may let you step through it"),
        // Fix run 7 (E-0037): out of crumbs a settling ship carried you into, a few px a tick (append only).
        TuningRow::int("floating.aboard.unstick_px", 1, 256, |t| {
            &mut t.floating.aboard.unstick_px
        })
        .label("aboard: crumb lift (px/tick)")
        .help("Standing on a ship, if the ship settles and carries your body into crumbs or sand on the ground, you're lifted out of them this many pixels a tick (3 = 180 px a second: you rise through them). 256 = at once, as before fix run 7, which looked like a teleport.")
        .risk("256: a sunk ship settling into a heap of crumbs teleports you to the top of the heap"),
        // Fix run 7 (E-0030): getting out of a seat with sand round the ship: the nearest room up or sideways.
        TuningRow::int("floating.aboard.exit_search_px", 0, 64, |t| {
            &mut t.floating.aboard.exit_search_px
        })
        .label("seat exit: room search (px)")
        .help("When the spots beside a ship are blocked (it landed in a sand pile), getting out of the seat looks this far round the seat for room, level with it or higher and to the sides, never below. Nothing that close: you stay seated and a message says there's no room. 0 = off: you stay seated, as before fix run 7.")
        .risk("over 48: you may step out somewhere well away from the ship"),
    ]
}
