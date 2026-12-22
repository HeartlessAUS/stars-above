//! # Background walls as this window sees them: the F3 line and the bug report's lines (plan G-0039)
//!
//! **What it's for.** Bug reporting is a living feature (Hearty): when back walls misbehave, the F3 line says what is
//! behind the pixel under the cursor and how much back wall has been mined and built, and an F9 report says what the
//! back walls near the player look like (so "the wall didn't go" can be checked against what the game thought).
//!
//! ```text
//!   F3:  "Back walls: under cursor stone (natural) | mined 412 px, built 64 px, ship back walls 30 px mined"
//!   F9:  "back walls near the player (±3 blocks): 290 natural, 64 built, 98 open (sky shows)"
//! ```

use super::Session;
use super::sim_thread::ServerRead;
use sa_world::{BLOCK_PX, Material, is_built};

impl Session {
    /// Back-wall pixels mined and built in the world, and ships' back-wall pixels mined, since the start (a guest:
    /// zeros; its server is the host's).
    pub fn background_totals(&self) -> (u64, u64, u64) {
        self.srv()
            .map(ServerRead::background_totals)
            .unwrap_or_default()
    }

    /// What is behind world pixel (x, y), in words: "stone (natural)", "dirt (built)" or "nothing (open)".
    pub fn back_words(&self, x: i64, y: i64) -> String {
        let b = self.world.back_cell(x, y);
        if b == 0 {
            return "nothing (open)".to_string();
        }
        let kind = if is_built(b) { "built" } else { "natural" };
        format!("{} ({kind})", Material::from_u8(b).name())
    }

    /// The F3 line: what is behind the cursor (`at`, world pixels) and the running totals.
    pub fn background_f3_line(&self, at: (f64, f64)) -> String {
        let (mined, built, ship) = self.background_totals();
        format!(
            "Back walls: under cursor {} | mined {mined} px, built {built} px, ship back walls {ship} px mined",
            self.back_words(at.0.floor() as i64, at.1.floor() as i64)
        )
    }

    /// The bug report's line: back-wall pixels within 3 blocks of the player's centre (`at`), by kind.
    pub fn background_report_line(&self, at: (f64, f64)) -> String {
        let r = 3 * BLOCK_PX;
        let (cx, cy) = (at.0.floor() as i64, at.1.floor() as i64);
        let (mut natural, mut built, mut open) = (0, 0, 0);
        for y in cy - r..cy + r {
            for x in cx - r..cx + r {
                match self.world.back_cell(x, y) {
                    0 => open += 1,
                    b if is_built(b) => built += 1,
                    _ => natural += 1,
                }
            }
        }
        let (mined, placed, ship) = self.background_totals();
        format!(
            "back walls near the player (±3 blocks): {natural} natural, {built} built, {open} open (sky shows); \
             since the start: {mined} px mined, {placed} px built, {ship} ship back-wall px mined"
        )
    }
}
