//! # Spike 1 M2 water in the game window (plan G-0023): the F3 water line
//!
//! Which water rules run, bodies, levelling and falling in the last tick; run 2 adds waves and currents. (Before the
//! Spike 1 bridge this file also sent the `water.*` settings to the server when a world started; that is now one loop
//! for every seeding setting, `seed_world.rs`.)

use sa_client::session::Session;

/// The F3 overlay's water line.
pub fn f3_line(session: &Session) -> String {
    let w = session.tuning().water;
    let st = session.water_stats();
    format!(
        "Water: {} rules, levelling {} | {} bodies, re-checked {} areas ({} waiting) | levelled {} px | {} falling, fastest {} px/s | waves {} ({} springs here) | currents {} ({} blocks)",
        w.model.name(),
        w.levelling.name(),
        st.bodies,
        st.rescans,
        st.waiting_chunks,
        st.levelled_px,
        st.falling,
        st.fall_speed_px_s,
        w.waves.name(),
        session.waves.springs.len(),
        if w.currents { "on" } else { "off" },
        st.current_blocks
    )
}
