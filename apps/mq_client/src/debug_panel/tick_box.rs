//! # F5 tick boxes that say what they mean (fix run 8, E-0043)
//!
//! Hearty: "today, checkboxes are either light or dark, not really helpful as a checkbox to what it means, swap to a
//! low effort change, this menu will not survive production".
//!
//! macroquad's tick box is a plain 19 px square, light when on and dark when off, so nothing says which is which.
//! The low-effort change: one skin for the F5 panel ([`with_tick_skin`]) whose tick box is drawn from two small
//! pictures made here, and every tick box in the panel goes through [`tick_box`].
//!
//! ```text
//!   off:  ┌───┐  dark, an empty box with a light outline        on:  ┌───┐  green, with a white tick
//!         │   │                                                       │ ✓ │
//!         └───┘                                                       └───┘
//! ```
//!
//! WHY no "On"/"Off" word beside it (the plan suggested one): macroquad's tick box is a fixed 19 px square with no
//! room for a word, and its UI can't put text beside a widget without hand-measuring the panel's columns (fragile,
//! for a menu that "will not survive production"). Green with a tick against dark and empty is the usual meaning
//! of a tick box, so the word isn't needed.

use macroquad::prelude::*;
use macroquad::ui::{Skin, Ui};
use std::cell::OnceCell;

/// The tick box's size in macroquad's UI (px; fixed by its `Checkbox` widget).
const BOX_PX: u16 = 19;

/// A tick box with `label`: flips `on` when clicked. Draw it inside [`with_tick_skin`] so it shows a tick.
pub(crate) fn tick_box(ui: &mut Ui, id: u64, label: &str, on: &mut bool) {
    ui.checkbox(id, label, on);
}

/// A button that only works while `on`; else it is grey and a click does nothing. True = clicked.
pub(crate) fn button_if(ui: &mut Ui, on: bool, label: &str) -> bool {
    if on {
        return ui.button(None, label);
    }
    thread_local! {
        // macroquad's skin is made once: see [`with_tick_skin`].
        static SKIN: OnceCell<Skin> = const { OnceCell::new() };
    }
    let skin = SKIN.with(|s| s.get_or_init(|| grey_skin(ui)).clone());
    ui.push_skin(&skin);
    ui.button(None, label);
    ui.pop_skin();
    false
}

/// The panel's skin with grey buttons that don't light up under the mouse.
fn grey_skin(ui: &Ui) -> Skin {
    let (face, text) = (
        Color::from_rgba(204, 204, 204, 70),
        Color::from_rgba(0, 0, 0, 90),
    );
    let button_style = ui
        .style_builder()
        .margin(RectOffset::new(2.0, 2.0, 2.0, 2.0)) // (the default button's)
        .color(face)
        .color_hovered(face)
        .color_clicked(face)
        .text_color(text)
        .text_color_hovered(text)
        .text_color_clicked(text)
        .build();
    Skin {
        button_style,
        ..ui.default_skin()
    }
}

/// Run `draw` (the panel's contents) with the tick-box skin on `ui`, then put the old skin back.
pub(crate) fn with_tick_skin<R>(ui: &mut Ui, draw: impl FnOnce(&mut Ui) -> R) -> R {
    thread_local! {
        // WHY made once: each skin's pictures go into the UI's own atlas for good; making it every frame would fill it.
        static SKIN: OnceCell<Skin> = const { OnceCell::new() };
    }
    let skin = SKIN.with(|s| s.get_or_init(|| tick_skin(ui)).clone());
    ui.push_skin(&skin);
    let out = draw(ui);
    ui.pop_skin();
    out
}

/// The panel's default skin with the tick box drawn from [`box_picture`]: empty when off, ticked when on. Hovering
/// tints it a little blue so it reads as clickable.
fn tick_skin(ui: &Ui) -> Skin {
    let checkbox_style = ui
        .style_builder()
        .background(box_picture(false))
        .background_clicked(box_picture(true))
        .color(WHITE)
        .color_hovered(Color::new(0.85, 0.9, 1.0, 1.0))
        .color_clicked(Color::new(0.7, 0.8, 1.0, 1.0))
        .color_selected(WHITE)
        .color_selected_hovered(Color::new(0.85, 0.9, 1.0, 1.0))
        .build();
    Skin {
        checkbox_style,
        ..ui.default_skin()
    }
}

/// A 19 px tick box picture: `ticked` = green with a white tick; else dark and empty. Both have a light outline.
pub(crate) fn box_picture(ticked: bool) -> Image {
    let fill = if ticked {
        Color::new(0.15, 0.55, 0.25, 1.0)
    } else {
        Color::new(0.12, 0.12, 0.15, 1.0)
    };
    let mut img = Image::gen_image_color(BOX_PX, BOX_PX, fill);
    let edge = Color::new(0.85, 0.85, 0.9, 1.0);
    let last = BOX_PX as u32 - 1;
    for i in 0..BOX_PX as u32 {
        for (x, y) in [(i, 0), (i, last), (0, i), (last, i)] {
            img.set_pixel(x, y, edge);
        }
    }
    if ticked {
        // The tick: a short stroke down-right, then a long one up-right, two pixels thick.
        for (a, b) in [((4, 9), (7, 13)), ((7, 13), (14, 5))] {
            line(&mut img, a, b, WHITE);
        }
    }
    img
}

/// A two-pixel-thick straight line from `a` to `b` on `img` (whole pixels, inside it).
fn line(img: &mut Image, a: (i32, i32), b: (i32, i32), colour: Color) {
    let steps = (b.0 - a.0).abs().max((b.1 - a.1).abs()).max(1);
    for s in 0..=steps {
        let x = a.0 + (b.0 - a.0) * s / steps;
        let y = a.1 + (b.1 - a.1) * s / steps;
        for (dx, dy) in [(0, 0), (0, 1)] {
            img.set_pixel((x + dx) as u32, (y + dy) as u32, colour);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two pictures differ in what matters: the ticked one has white tick pixels inside the outline, the empty
    /// one has none, and both are the widget's 19 px square.
    #[test]
    fn a_ticked_box_has_a_tick_and_an_empty_one_has_none() {
        let white_inside = |img: &Image| {
            (1..BOX_PX as u32 - 1)
                .flat_map(|y| (1..BOX_PX as u32 - 1).map(move |x| (x, y)))
                .filter(|&(x, y)| img.get_pixel(x, y) == WHITE)
                .count()
        };
        let (on, off) = (box_picture(true), box_picture(false));
        assert_eq!((on.width, on.height), (BOX_PX, BOX_PX));
        assert!(white_inside(&on) >= 20, "the tick shows");
        assert_eq!(white_inside(&off), 0, "an empty box when off");
    }
}
