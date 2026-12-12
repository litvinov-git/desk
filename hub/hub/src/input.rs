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
            let c = sym.key_char().filter(char::is_ascii_alphanumeric)?;
            Key::from_name(&c.to_ascii_uppercase().to_string())?
        }
    })
}

/// The events for a key press (with its text) or release.
pub fn key_events(event: &KeyEvent, pressed: bool, repeat: bool, mods: Modifiers) -> Vec<Event> {
    let mut events = Vec::new();
    // A Shift+Tab arrives as its own keysym; egui wants Tab with Shift held.
    let mods = if event.keysym == Keysym::ISO_Left_Tab { Modifiers { shift: true, ..mods } } else { mods };
    if let Some(key) = key(event.keysym) {
        events.push(Event::Key { key, physical_key: None, pressed, repeat, modifiers: mods });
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
