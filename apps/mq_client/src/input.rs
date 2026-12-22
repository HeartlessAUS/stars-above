//! Key bindings: the settings store key names ("A", "Space", "MouseLeft"; see `sa_settings::KEY_NAMES`), and this
//! turns them into macroquad keys and buttons. Change a binding in `settings.ron` (later, in the settings menu).

use macroquad::prelude::*;
use sa_settings::Settings;

/// A key or mouse button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Binding {
    Key(KeyCode),
    Mouse(MouseButton),
    Nothing,
}

/// The binding for a key name. Unknown names bind to nothing (the settings registry already refuses them).
#[rustfmt::skip] // a compact table reads better than one key per line
pub fn binding(name: &str) -> Binding {
    use KeyCode as K;
    let key = match name {
        "A" => K::A, "B" => K::B, "C" => K::C, "D" => K::D, "E" => K::E, "F" => K::F, "G" => K::G, "H" => K::H,
        "I" => K::I, "J" => K::J, "K" => K::K, "L" => K::L, "M" => K::M, "N" => K::N, "O" => K::O, "P" => K::P,
        "Q" => K::Q, "R" => K::R, "S" => K::S, "T" => K::T, "U" => K::U, "V" => K::V, "W" => K::W, "X" => K::X,
        "Y" => K::Y, "Z" => K::Z,
        "0" => K::Key0, "1" => K::Key1, "2" => K::Key2, "3" => K::Key3, "4" => K::Key4, "5" => K::Key5,
        "6" => K::Key6, "7" => K::Key7, "8" => K::Key8, "9" => K::Key9,
        "Space" => K::Space, "LeftShift" => K::LeftShift, "RightShift" => K::RightShift,
        "LeftControl" => K::LeftControl, "RightControl" => K::RightControl, "LeftAlt" => K::LeftAlt,
        "Tab" => K::Tab, "Enter" => K::Enter, "Backspace" => K::Backspace,
        "Up" => K::Up, "Down" => K::Down, "Left" => K::Left, "Right" => K::Right,
        "F1" => K::F1, "F2" => K::F2, "F3" => K::F3, "F4" => K::F4, "F5" => K::F5, "F6" => K::F6,
        "F7" => K::F7, "F8" => K::F8, "F9" => K::F9, "F10" => K::F10, "F11" => K::F11, "F12" => K::F12,
        "MouseLeft" => return Binding::Mouse(MouseButton::Left),
        "MouseRight" => return Binding::Mouse(MouseButton::Right),
        "MouseMiddle" => return Binding::Mouse(MouseButton::Middle),
        _ => return Binding::Nothing,
    };
    Binding::Key(key)
}

/// Is the action bound in setting `key` (e.g. "keys.jump") held down?
pub fn down(settings: &Settings, key: &str) -> bool {
    match binding(settings.choice(key)) {
        Binding::Key(k) => is_key_down(k),
        Binding::Mouse(b) => is_mouse_button_down(b),
        Binding::Nothing => false,
    }
}

/// Was it pressed this frame?
pub fn pressed(settings: &Settings, key: &str) -> bool {
    match binding(settings.choice(key)) {
        Binding::Key(k) => is_key_pressed(k),
        Binding::Mouse(b) => is_mouse_button_pressed(b),
        Binding::Nothing => false,
    }
}

/// Held down, or pressed at any point this frame (a click shorter than one frame still counts).
pub fn active(settings: &Settings, key: &str) -> bool {
    down(settings, key) || pressed(settings, key)
}

/// A short label for the overlay, e.g. "Space" or "left mouse".
pub fn label(settings: &Settings, key: &str) -> String {
    match settings.choice(key) {
        "MouseLeft" => "left mouse".into(),
        "MouseRight" => "right mouse".into(),
        "MouseMiddle" => "middle mouse".into(),
        other => other.into(),
    }
}

/// Background walls (G-0039): what the place key (right click) does while held, by setting `edit.right_click`:
/// (place a block in front, mine the back wall, build a back wall). Exactly one is true while `held`.
pub fn place_key_roles(settings: &Settings, held: bool) -> (bool, bool, bool) {
    match settings.choice("edit.right_click") {
        "place_block" => (held, false, false),
        "place_background" => (false, false, held),
        _ => (false, held, false), // "mine_background", the default
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_place_key_mines_the_back_wall_by_default_and_the_setting_switches_it() {
        let mut s = Settings::new(sa_settings::spike0_defs());
        assert_eq!(place_key_roles(&s, true), (false, true, false));
        assert_eq!(place_key_roles(&s, false), (false, false, false));
        s.set(
            "edit.right_click",
            sa_settings::Value::Choice("place_block".into()),
        )
        .unwrap();
        assert_eq!(place_key_roles(&s, true), (true, false, false));
        s.set(
            "edit.right_click",
            sa_settings::Value::Choice("place_background".into()),
        )
        .unwrap();
        assert_eq!(place_key_roles(&s, true), (false, false, true));
    }
    #[test]
    fn every_allowed_key_name_maps_to_something() {
        for name in sa_settings::KEY_NAMES {
            assert_ne!(
                binding(name),
                Binding::Nothing,
                "{name} has no macroquad key"
            );
        }
    }
}
