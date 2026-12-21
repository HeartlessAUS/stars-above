//! # The "What happened?" box and the report messages on screen (report key run 2, plan G-0026 step 4)
//!
//! **What it's for.** F9 opens a one-line box at the bottom of the window: type a sentence, Enter saves the report,
//! Esc cancels, an empty sentence is allowed. After saving, a line says "Report saved: <folder>" for 4 s.
//!
//! **Why a hand-made box and not macroquad's `ui::widgets::Editbox`** (the plan named Editbox): macroquad draws its
//! `ui` widgets inside `next_frame`, AFTER agents' screenshots are taken, so an Editbox could never be checked in an
//! agent-window picture (the F5 panel has the same problem, `agent.rs`). This box is drawn with plain `draw_text`
//! like the F3 overlay, so screenshots show exactly what Hearty sees; typing reads macroquad's character queue
//! (`get_char_pressed`), which is the same queue Editbox reads.
//!
//! **Why the queue is emptied every frame** ([`drain_typed`]): macroquad never empties it by itself, so without this
//! every letter typed while playing (A, D, W…) would appear in the box the moment it opens.

use macroquad::prelude::*;

/// What the keyboard did to the box this frame.
#[derive(Clone, Debug, PartialEq)]
pub enum BoxKey {
    Nothing,
    /// Enter: save with the text typed.
    Save,
    /// Esc: close without saving.
    Cancel,
}

/// The text typed so far, and how long Backspace has been held (it repeats after a short wait, like any text box).
#[derive(Clone, Debug, Default)]
pub struct TypedText {
    pub text: String,
    backspace_held: f32,
}

/// The longest sentence the box takes (a sentence, not an essay: the title is its first 60 characters).
const MAX_CHARS: usize = 400;

impl TypedText {
    /// Read this frame's typing: printable characters are added, Backspace deletes (repeating while held), Enter
    /// saves, Esc cancels.
    pub fn frame(&mut self, dt: f32) -> BoxKey {
        while let Some(c) = get_char_pressed() {
            // WHY skip control characters: Enter, Backspace and Esc arrive as characters too on some platforms.
            if !c.is_control() && self.text.chars().count() < MAX_CHARS {
                self.text.push(c);
            }
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
            return BoxKey::Save;
        }
        if is_key_pressed(KeyCode::Escape) {
            return BoxKey::Cancel;
        }
        self.backspace(dt);
        BoxKey::Nothing
    }

    /// Backspace: one character on the press, then one every 40 ms after holding it for 0.4 s.
    fn backspace(&mut self, dt: f32) {
        if !is_key_down(KeyCode::Backspace) {
            self.backspace_held = 0.0;
            return;
        }
        let before = self.backspace_held;
        self.backspace_held += dt;
        let repeats = |t: f32| ((t - 0.4) / 0.04).max(-1.0).floor() as i32;
        if before == 0.0 || repeats(self.backspace_held) > repeats(before) {
            self.text.pop();
        }
    }
}

/// Throw away characters typed while the box is closed (see the file header).
pub fn drain_typed() {
    while get_char_pressed().is_some() {}
}

/// Draw the box: a dark strip near the bottom, the question, what's typed (with a cursor), and a hint line.
pub fn draw_box(text: &str, hint: &str) {
    let (w, h) = (screen_width(), screen_height());
    let (x, y, bw, bh) = (40.0, h - 170.0, (w - 80.0).max(200.0), 96.0);
    draw_rectangle(x, y, bw, bh, Color::new(0.02, 0.03, 0.08, 0.92));
    draw_rectangle_lines(x, y, bw, bh, 2.0, Color::new(1.0, 0.85, 0.3, 1.0));
    draw_text(
        "What happened?",
        x + 14.0,
        y + 26.0,
        24.0,
        Color::new(1.0, 0.85, 0.3, 1.0),
    );
    // Long sentences show their end (where you're typing).
    let cursor = if (get_time() * 2.0) as i64 % 2 == 0 {
        "_"
    } else {
        " "
    };
    let shown = tail_that_fits(text, bw - 40.0, 22);
    draw_text(format!("{shown}{cursor}"), x + 14.0, y + 56.0, 22.0, WHITE);
    draw_text(
        hint,
        x + 14.0,
        y + 84.0,
        18.0,
        Color::new(0.75, 0.75, 0.8, 1.0),
    );
}

/// The end of `text` that fits in `width` px at this font size.
fn tail_that_fits(text: &str, width: f32, size: u16) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut from = 0;
    while from < chars.len() {
        let s: String = chars[from..].iter().collect();
        if measure_text(&s, None, size, 1.0).width <= width {
            return s;
        }
        from += 1;
    }
    String::new()
}

/// A message line above the bottom of the window (report saved, auto-report saved, a failure).
pub fn draw_message(text: &str, colour: Color) {
    let y = screen_height() - 190.0;
    let w = measure_text(text, None, 22, 1.0).width;
    draw_rectangle(
        34.0,
        y - 21.0,
        w + 16.0,
        28.0,
        Color::new(0.0, 0.0, 0.0, 0.8),
    );
    draw_text(text, 42.0, y, 22.0, colour);
}
