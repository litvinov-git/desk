//! Wayland key events as egui events.

use egui::{Event, Key, Modifiers};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym, Modifiers as WlModifiers};

pub fn modifiers(m: &WlModifiers) -> Modifiers {
    Modifiers { alt: m.alt, ctrl: m.ctrl, shift: m.shift, mac_cmd: false, command: m.ctrl }
}

/// The egui key of a keysym, for the keys the interface reacts to and the letters of shortcuts.
fn key(sym: Keysym) -> Option<Key> {
    Some(match sym {
        Keysym::Return | Keysym::KP_Enter => Key::Enter,
        Keysym::Escape => Key::Escape,
        Keysym::Up => Key::ArrowUp,
        Keysym::Down => Key::ArrowDown,
        Keysym::Left => Key::ArrowLeft,
        Keysym::Right => Key::ArrowRight,
        Keysym::Home => Key::Home,
        Keysym::End => Key::End,
        Keysym::Page_Up => Key::PageUp,
        Keysym::Page_Down => Key::PageDown,
        Keysym::BackSpace => Key::Backspace,
        Keysym::Delete => Key::Delete,
        Keysym::Tab | Keysym::ISO_Left_Tab => Key::Tab,
        Keysym::space => Key::Space,
        _ => {
            let c = sym.key_char().filter(char::is_ascii_graphic)?;
            Key::from_name(&c.to_ascii_uppercase().to_string())?
        }
    })
}

/// The key at an evdev code on a US layout, for the letters and the punctuation shortcuts use. It stands in where the
/// layout types something egui has no key for (a Cyrillic letter), as egui's own window backend does.
fn position(code: u32) -> Option<Key> {
    let (first, row) = match code {
        16..=25 => (16, "QWERTYUIOP"),
        30..=39 => (30, "ASDFGHJKL;"),
        44..=53 => (44, "ZXCVBNM,./"),
        _ => return None,
    };
    let at = (code - first) as usize;
    Key::from_name(row.get(at..=at)?)
}

/// The events for a key press (with its text) or release.
pub fn key_events(event: &KeyEvent, pressed: bool, repeat: bool, mods: Modifiers) -> Vec<Event> {
    let mut events = Vec::new();
    // A Shift+Tab arrives as its own keysym; egui wants Tab with Shift held.
    let mods = if event.keysym == Keysym::ISO_Left_Tab { Modifiers { shift: true, ..mods } } else { mods };
    let physical_key = position(event.raw_code);
    if let Some(key) = key(event.keysym).or(physical_key) {
        events.push(Event::Key { key, physical_key, pressed, repeat, modifiers: mods });
    }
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
