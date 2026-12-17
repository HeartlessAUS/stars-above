//! M3's floating settings (Spike 1 M3, G-0024; `floating/tuning.rs`). They sit on the F5 **Water** tab, under "More"
//! (generated, no hand-placed widget), until slice F gives them their own Floating tab. Slice A: the model; slice B:
//! walking aboard a ship.

use super::{TuningRow, choice_row};
use sa_net::{AboardFrame, FloatingModel, JumpOff};

/// The rows, in the order they appear.
pub(super) fn rows() -> Vec<TuningRow> {
    let mut rows = vec![model()];
    rows.extend(aboard());
    rows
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
    ]
}
