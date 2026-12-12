//! Wayland key events as egui events.

use egui::{Event, Modifiers};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Modifiers as WlModifiers};

pub fn modifiers(m: &WlModifiers) -> Modifiers {
    Modifiers { alt: m.alt, ctrl: m.ctrl, shift: m.shift, mac_cmd: false, command: m.ctrl }
}

/// The events for a key press (with its text) or release.
pub fn key_events(event: &KeyEvent, pressed: bool, repeat: bool, mods: Modifiers) -> Vec<Event> {
    let key = (event.keysym.raw(), event.keysym.key_char(), event.raw_code);
    let mut events: Vec<Event> = deskkit::input::key_event(key, pressed, repeat, mods).into_iter().collect();
    if pressed
        && !mods.ctrl
        && !mods.alt
        && let Some(text) = event.utf8.as_deref().filter(|t| t.chars().all(|c| !c.is_control()) && !t.is_empty())
    {
        events.push(Event::Text(text.to_string()));
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Key;
    use smithay_client_toolkit::seat::keyboard::Keysym;

    fn pressed(keysym: Keysym, raw_code: u32) -> Option<Key> {
        let event = KeyEvent { time: 0, raw_code, keysym, utf8: None };
        key_events(&event, true, false, Modifiers::NONE).into_iter().find_map(|e| match e {
            Event::Key { key, .. } => Some(key),
            _ => None,
        })
    }

    #[test]
    fn keys_follow_the_layout_and_fall_back_to_the_position() {
        assert_eq!(pressed(Keysym::f, 33), Some(Key::F));
        assert_eq!(pressed(Keysym::question, 53), Some(Key::Questionmark));
        assert_eq!(pressed(Keysym::Cyrillic_a, 33), Some(Key::F));
        assert_eq!(pressed(Keysym::Cyrillic_el, 37), Some(Key::K));
    }
}
