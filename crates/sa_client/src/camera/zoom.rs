//! # The zoom: one gliding value, the wheel and the height rule side by side (flight track, plan G-0027 part B)
//!
//! **What it's for.** Hearty's M1 play-test (I-0139): "zooming is entirely broken in m1. the steps cut to instantly
//! instead of smoothly zooming in and out, scroll wheel zooming entirely breaks ... needs to be much more connected
//! ... automatically zooms out more when needed (flying out of planet), but still needs to allow zooming all the way
//! back in".
//!
//! **What the probe found** (a throwaway test replaying `main.rs`'s frame order, before this file existed):
//! - riding 3,000 px up with "zoom out as you climb" on, every wheel notch moved only the CHOSEN step, and the height
//!   rule then put the drawn step straight back to the floor in the same frame: chosen 3× → 4× → 6× → 8× while the
//!   screen stayed at ¼× every frame. The wheel did nothing you could see until the chosen step went further out than
//!   the floor, and the notches piled up unseen (8× chosen at ¼× drawn: four notches back before anything moved);
//! - every change was a cut: 3× → 1× → ¼× from one frame to the next;
//! - one wheel event worth three notches (Windows sends 120 per notch, 360 for a quick flick) moved one step
//!   (`wheel.signum()`);
//! - pressing F4 (free camera) high up, the first notch in jumped from the drawn ¼× to the chosen 3× + 1 = 4× (16
//!   times closer in one notch), because the wheel counted from the chosen step, not the one on screen.
//!
//! **The rule now.**
//! ```text
//!   wheel delta ──WheelSteps (carries the remainder)──► whole notches
//!   height rule running (riding, setting on)?
//!     yes: notches change the OFFSET; aimed step = the rule's step + offset
//!     no:  notches change your own step; aimed step = your step
//!   aimed step held inside [the context's furthest-out limit, 8×]; the offset is trimmed to match (no dead notches)
//!   leaving the height rule (getting out, F4): your step becomes the step on screen (nothing jumps)
//!   drawn zoom ──eased_zoom (camera.zoom_smoothing s; 0 = cut)──► the aimed step; with a pointer (free camera) the
//!   world spot under it is kept still on every frame of the glide
//! ```
//! WHY an offset and not "the wheel picks the step and the rule may only go further out" (C7's rule): that is exactly
//! the fight above: the rule always wins high up. With an offset the rule says how far OUT to go by itself and the
//! wheel moves you in or out from there, so one wheel notch always moves the picture one step.
//! WHY ease in log space: zoom multiplies (½× → 1× is the same feel as 4× → 8×), so gliding the logarithm takes the
//! same time and feels the same speed for every step. Prior art: Godot's `Camera2D` position smoothing (MIT) eases a
//! camera value toward its target the same way (1 − e^(−dt ÷ time) each frame); only the pattern is used.

use super::{ViewCamera, ZOOMS, height_zoom_index, nearest_zoom_index};

/// The closest zoom step (index into `ZOOMS`).
const TOP: usize = ZOOMS.len() - 1;

/// Turns wheel deltas into whole notches, carrying what's left over to the next frame, so a fast flick moves several
/// steps and a touchpad's small deltas add up (B.4).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelSteps {
    /// Part of a notch not used yet (−1 < carry < 1).
    carry: f64,
}

impl WheelSteps {
    /// Add one frame's wheel delta (`per_notch` = what one notch reports, [`wheel_per_notch`]); returns the whole
    /// notches to zoom by (+ = in).
    pub fn add(&mut self, delta: f64, per_notch: f64) -> i32 {
        if per_notch <= 0.0 || !delta.is_finite() {
            return 0;
        }
        self.carry += delta / per_notch;
        let notches = self.carry.trunc();
        self.carry -= notches;
        notches as i32
    }
}

/// What one wheel notch reports to the game: 120 on Windows (miniquad passes `WM_MOUSEWHEEL`'s raw value on, checked
/// in miniquad 0.4.11 `native/windows.rs`), 1 elsewhere.
pub fn wheel_per_notch(windows: bool) -> f64 {
    if windows { 120.0 } else { 1.0 }
}

/// The zoom limit settings' words (`camera.zoom_out_on_foot`, `…_in_ship`, `…_in_space`; "1/4" … "3") as a zoom
/// step: the furthest out the wheel may go there. Unknown words: ¼ (the widest, today's range).
pub fn zoom_limit_index(word: &str) -> usize {
    let z = match word {
        "1/2" => 0.5,
        "1" => 1.0,
        "2" => 2.0,
        "3" => 3.0,
        _ => 0.25,
    };
    nearest_zoom_index(z)
}

/// One frame of easing: the drawn zoom `now` moves toward `target` (both screen px per world px), covering
/// 1 − e^(−dt ÷ `smoothing_s`) of the way in log space (see the file header), and lands exactly on the target once
/// within 0.1%. `smoothing_s` ≤ 0 = arrive at once (the old cut).
pub fn eased_zoom(now: f64, target: f64, dt: f64, smoothing_s: f64) -> f64 {
    if smoothing_s <= 0.0 || now <= 0.0 || !now.is_finite() {
        return target;
    }
    let k = 1.0 - (-dt.max(0.0) / smoothing_s).exp();
    let ln = now.ln() + (target.ln() - now.ln()) * k;
    if (ln - target.ln()).abs() < 1e-3 {
        target
    } else {
        ln.exp()
    }
}

impl ViewCamera {
    /// The wheel (and + / −): `notches` steps in (+) or out (−). Riding with the height rule on they move the offset
    /// on top of the rule's step; otherwise your own step. Never past `min_index` (the context's limit) or 8×.
    pub fn wheel(&mut self, notches: i32, min_index: usize) {
        if self.following_height {
            self.offset += notches;
        } else {
            self.chosen_index = (self.chosen_index as i32 + notches).clamp(0, TOP as i32) as usize;
        }
        self.retarget(min_index);
    }

    /// "Zoom out as you climb" this frame: `height_px` = how far the ground is below the camera's centre; `floor` =
    /// how far out the rule itself may go (`camera.space_zoom_min` and the strip's width limit); `min_index` = how far
    /// out the wheel may go (the context's limit). See [`height_zoom_index`].
    pub fn follow_height(&mut self, height_px: f64, screen_h: f64, floor: usize, min_index: usize) {
        if !self.following_height {
            self.following_height = true;
            self.offset = 0;
        }
        self.auto_index = height_zoom_index(self.chosen_index, floor, height_px, screen_h);
        self.retarget(min_index);
    }

    /// The height rule isn't running this frame (on foot, the setting off, the free camera). If it just stopped, your
    /// own step becomes the step aimed at now, so nothing jumps.
    pub fn no_height(&mut self, min_index: usize) {
        if self.following_height {
            self.following_height = false;
            self.chosen_index = self.zoom_index;
            self.offset = 0;
        }
        self.auto_index = self.chosen_index;
        self.retarget(min_index);
    }

    /// The step aimed at: the rule's step plus the offset (or your step), held inside [`min_index`, 8×]. The offset is
    /// trimmed to what's left inside, so a notch past an end is never stored (no dead notches coming back).
    fn retarget(&mut self, min_index: usize) {
        let lo = min_index.min(TOP) as i32;
        if self.following_height {
            let aim = (self.auto_index as i32 + self.offset).clamp(lo, TOP as i32);
            self.offset = aim - self.auto_index as i32;
            self.zoom_index = aim as usize;
        } else {
            self.chosen_index = (self.chosen_index as i32).clamp(lo, TOP as i32) as usize;
            self.zoom_index = self.chosen_index;
        }
    }

    /// One frame of the glide toward the aimed step (`dt` s, `smoothing_s` = `camera.zoom_smoothing`). With
    /// `pointer` (its offset from the screen centre in screen px; the free camera), the world spot under it stays
    /// still while the zoom moves.
    pub fn ease(&mut self, dt: f64, smoothing_s: f64, pointer: Option<(f64, f64)>) {
        let old = self.drawn;
        let new = eased_zoom(old, self.target_zoom(), dt, smoothing_s);
        if let Some((px, py)) = pointer
            && old > 0.0
        {
            // The spot under the pointer is at camera + pointer ÷ zoom; keep it the same before and after.
            self.x += px / old - px / new;
            self.y += py / old - py / new;
        }
        self.drawn = new;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::space_zoom_floor;

    const DT: f64 = 1.0 / 60.0;

    /// B.7: the glide reaches its step (exactly, within half a second at 0.15 s), never overshoots, and 0 s is the old
    /// instant cut.
    #[test]
    fn easing_reaches_the_target_without_overshooting() {
        let (mut z, target) = (0.25, 4.0);
        let (mut frames, mut nearly) = (0, None);
        while z != target {
            let next = eased_zoom(z, target, DT, 0.15);
            assert!(next > z && next <= target, "{z} -> {next}");
            z = next;
            frames += 1;
            if nearly.is_none() && (target / z).ln() < 0.05 * (target / 0.25f64).ln() {
                nearly = Some(frames); // 95% of the way (in log space)
            }
            assert!(frames < 120, "still gliding after 2 s");
        }
        // 0.15 s: 95% of the way in 3 × 0.15 s = 27 frames; exactly there (within 0.1%) after about 1.2 s.
        assert_eq!(nearly, Some(27));
        assert!((60..=80).contains(&frames), "{frames} frames");
        assert_eq!(eased_zoom(0.25, 4.0, DT, 0.0), 4.0, "0 s = cut");
        let out = eased_zoom(8.0, 0.5, DT, 0.15);
        assert!(out < 8.0 && out > 0.5, "zooming out glides too: {out}");
    }

    /// B.4: a notch is a step; a quick flick (3 notches in one event) is three; a touchpad's small deltas add up.
    #[test]
    fn wheel_deltas_accumulate() {
        let mut w = WheelSteps::default();
        let n = wheel_per_notch(true);
        assert_eq!(w.add(120.0, n), 1);
        assert_eq!(w.add(360.0, n), 3);
        assert_eq!((w.add(40.0, n), w.add(40.0, n), w.add(40.0, n)), (0, 0, 1));
        assert_eq!(w.add(-240.0, n), -2);
        assert_eq!(w.add(1.0, wheel_per_notch(false)), 1);
        assert_eq!(w.add(f64::NAN, n), 0);
    }

    /// B.3 (fail-first against the probe above): riding 3,000 px up the height rule holds ¼× by itself, and every
    /// notch in moves the aimed step one step in, all the way to 8×; out again, one step out per notch, never past ¼×
    /// and with no dead notches. Before the fix the same notches left the screen at ¼× (`zoom_index` 0) throughout.
    #[test]
    fn the_wheel_and_the_height_rule_never_fight() {
        let (sh, floor) = (720.0, space_zoom_floor("1/4"));
        let mut c = ViewCamera::new(0.0, 0.0, 3.0);
        c.follow_height(3000.0, sh, floor, 0);
        assert_eq!(c.target_zoom(), 0.25, "the rule zooms out by itself");
        let mut seen = vec![];
        for _ in 0..9 {
            c.wheel(1, 0);
            c.follow_height(3000.0, sh, floor, 0); // the next frame's rule doesn't undo it
            seen.push(c.target_zoom());
        }
        assert_eq!(seen, [0.5, 1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 8.0, 8.0]);
        c.wheel(-1, 0);
        c.follow_height(3000.0, sh, floor, 0);
        assert_eq!(
            c.target_zoom(),
            6.0,
            "one notch out moves at once: no dead notches"
        );
        for _ in 0..10 {
            c.wheel(-1, 0);
        }
        assert_eq!(c.target_zoom(), 0.25, "never past the limit");
    }

    /// B.3: climbing, the rule pulls out step by step; your offset stays on top; coming back down to the pad it lands
    /// where you left it, and getting out keeps the step on screen (your step becomes it).
    #[test]
    fn offset_and_height_rule_add_up_and_getting_out_keeps_the_view() {
        let (sh, floor) = (720.0, space_zoom_floor("1/4"));
        let mut c = ViewCamera::new(0.0, 0.0, 3.0);
        c.follow_height(0.0, sh, floor, 0);
        c.wheel(1, 0); // on the pad, one notch in: 4×
        assert_eq!(c.target_zoom(), 4.0);
        c.follow_height(200.0, sh, floor, 0); // the rule wants ½× at 200 px; plus the notch: 1×
        assert_eq!(c.target_zoom(), 1.0);
        c.follow_height(0.0, sh, floor, 0);
        assert_eq!(c.target_zoom(), 4.0, "back on the pad: where you left it");
        c.no_height(0); // got out
        assert_eq!((c.target_zoom(), ZOOMS[c.chosen_index]), (4.0, 4.0));
    }

    /// B.7: in the free camera the spot under the pointer stays still on EVERY frame of the glide (old code: still
    /// only before and after one cut); and F4 high up no longer jumps 16× in one notch: it glides from the step on
    /// screen, one step.
    #[test]
    fn zoom_to_pointer_keeps_the_spot_still_while_it_glides() {
        let pointer = (300.0, -120.0);
        let under = |c: &ViewCamera| (c.x + pointer.0 / c.zoom(), c.y + pointer.1 / c.zoom());
        let mut c = ViewCamera::new(1000.0, 500.0, 3.0);
        c.follow_height(3000.0, 720.0, 0, 0);
        c.ease(10.0, 0.15, None); // arrived at ¼× while riding
        c.no_height(0); // F4: the free camera
        let spot = under(&c);
        c.wheel(1, 0);
        assert_eq!(c.target_zoom(), 0.5, "one step from the step on screen");
        for _ in 0..90 {
            c.ease(DT, 0.15, Some(pointer));
            let now = under(&c);
            assert!((now.0 - spot.0).abs() < 1e-6 && (now.1 - spot.1).abs() < 1e-6);
        }
        assert_eq!(c.zoom(), 0.5);
    }

    /// B.5: a context limit stops the wheel there, and a limit that tightens (getting out of a ship onto your feet)
    /// pulls your step in to it.
    #[test]
    fn the_context_limit_holds_the_wheel() {
        assert_eq!(ZOOMS[zoom_limit_index("1/4")], 0.25);
        assert_eq!(ZOOMS[zoom_limit_index("2")], 2.0);
        assert_eq!(ZOOMS[zoom_limit_index("banana")], 0.25);
        let mut c = ViewCamera::new(0.0, 0.0, 3.0);
        c.wheel(-10, zoom_limit_index("1"));
        assert_eq!(c.target_zoom(), 1.0);
        c.no_height(zoom_limit_index("2"));
        assert_eq!(c.target_zoom(), 2.0);
    }
}
