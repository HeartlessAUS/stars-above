//! M3's floating settings (Spike 1 M3, G-0024; `floating/tuning.rs`). They sit on the F5 **Water** tab, under "More"
//! (generated, no hand-placed widget), until slice F gives them their own Floating tab. Slice A: the model; slice B:
//! walking aboard a ship; slice C: density and buoyancy.

use super::{TuningRow, choice_row};
use sa_net::{AboardFrame, DensityModel, FloatingModel, JumpOff, SeatExit};

/// The rows, in the order they appear.
pub(super) fn rows() -> Vec<TuningRow> {
    let mut rows = vec![model()];
    rows.extend(aboard());
    rows.extend(buoyancy());
    rows.extend(flooding()); // run 4 (D4)
    rows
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
            .label("leak rate per hole pixel (calibrated)")
            .help("The calibrated rate itself: water pixels a tick through one pixel of an opening with 1 pixel of water standing over it, at 1 g (it grows with the square root of the depth, like a tank's hole). Change 'ship leak speed' instead; this is for re-calibrating."),
        TuningRow::int("floating.leak_cap", 4, 256, |t| &mut t.floating.leak_cap)
            .label("most water into a room a tick (px) (!)")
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
            .label("feel the ship move % (!) 100 throws")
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
        .label("player weight on ships (x 3.44 kg)")
        .help("How heavy a player is on what they stand on, times 3.44 kg (their body full of water). 0 = players weigh nothing on ships and pieces."),
        TuningRow::int("floating.aboard.air_reach_px", 16, 128, |t| {
            &mut t.floating.aboard.air_reach_px
        })
        .label("still aboard up to (px) above it")
        .help("How far above a ship's top a jumping player still counts as aboard (in its frame, carried along with it)."),
        TuningRow::int("floating.aboard.leave_margin_px", 1, 16, |t| {
            &mut t.floating.aboard.leave_margin_px
        })
        .label("back in the world past its side (px)")
        .help("How far past a ship's side you step before you're back in the world; the gap stops you flickering between the two at its edge."),
        // Fix run 3 (E-0013): appended after the slice B rows (append only).
        TuningRow::float("floating.aboard.player_weight_space", 0.0, 1.0, |t| {
            &mut t.floating.aboard.player_weight_space
        })
        .label("player weight on ships in space (x)")
        .help("Above the edge of space, how much of your weight presses on the ship you stand on: 0 = walking to one end never turns the ship, 1 = it lists as on water. On water and on the ground your full weight always counts.")
        .risk("1: standing at one end of a ship in space slowly turns it (about 15 degrees, E-0013)"),
        // Fix run 3 (I-0144): where E out of a seat puts you (`ship/exit_aboard.rs`).
        choice_row!("floating.aboard.exit_mode", SeatExit, floating.aboard.exit_mode)
            .label("getting out of a seat (!)")
            .help("Where E out of a ship's seat puts you: standing up aboard where you sat when the seat's room has a way out (else beside the ship), always aboard, or always beside the ship as before fix run 1. Standing up aboard needs walking aboard on and room to stand.")
            .risk("always aboard: in a walled-in cockpit (the tiny ship) you stand up with no way out but the seat"),
        // Run 4 (E-0018): a player aboard pushes the world's water aside as on the planet.
        TuningRow::switch("floating.aboard.push_water", |t| &mut t.floating.aboard.push_water)
            .label("aboard: your body pushes water aside")
            .help("On a ship's deck your body pushes the world's water out of the space it fills, as it does on land, so water poured onto you runs off instead of filling your body's space (and you can't swim up a pour). Off: as before run 4."),
    ]
}
