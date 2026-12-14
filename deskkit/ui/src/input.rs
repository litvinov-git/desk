//! Keys and keybinds, matched against egui events. Everything is matched against egui's key events, not against the typed text: egui names a key by
//! the layout's character when it knows it and by the key's position (US layout) otherwise, so `f` is still found on a
//! Russian layout. Modifiers are matched too: a press with Ctrl, Alt or Shift that no bind asks for is left alone.

use crate::{
    keys::{Bind, Keymap},
    nav::{Direction, Nav},
};
use egui::{Event, Key, Modifiers};

/// Matching a configured key against egui's key events.
pub trait Pressed {
    /// Whether `event` presses this key with exactly these modifiers.
    fn pressed(&self, event: &Event) -> bool;
}

/// The egui key of a configured key: a character or one of `keys::NAMED`.
fn egui_key(name: &str) -> Option<Key> {
    let mut capitalized = name.to_string();
    capitalized.get_mut(..1)?.make_ascii_uppercase();
    let by_name = match name {
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        _ => &capitalized,
    };
    Key::from_name(name).or_else(|| Key::from_name(by_name))
}

impl Pressed for Bind {
    fn pressed(&self, event: &Event) -> bool {
        let Some((key, at, held)) = press(event) else { return false };
        let Some(wanted) = egui_key(&self.key) else { return false };
        // Layouts such as the Russian one type a comma with Shift and the `/` key, which would hide the `?` there.
        let question = wanted == Key::Questionmark && at == Some(Key::Slash) && held.shift;
        (key == wanted || question)
            && (held.command || held.ctrl) == self.ctrl
            && held.alt == self.alt
            && self.shift.is_none_or(|shift| shift == held.shift)
    }
}

/// A key going down: the key, its position and the modifiers held.
fn press(event: &Event) -> Option<(Key, Option<Key>, Modifiers)> {
    match event {
        Event::Key { key, physical_key, pressed: true, modifiers, .. } => Some((*key, *physical_key, *modifiers)),
        _ => None,
    }
}

/// The press of a configured key, for a click that does what the key does. `None` for a key egui has no name for.
pub fn stroke(bind: &Bind) -> Option<Event> {
    let key = egui_key(&bind.key)?;
    let modifiers = Modifiers {
        alt: bind.alt,
        ctrl: bind.ctrl,
        command: bind.ctrl,
        shift: bind.shift == Some(true),
        ..Default::default()
    };
    Some(Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers })
}

/// Drops Tab, which does nothing in these apps, before egui moves the keyboard focus between widgets with it. Call it
/// from `eframe::App::raw_input_hook`.
pub fn drop_tab(raw: &mut egui::RawInput) {
    raw.events.retain(|e| !matches!(e, Event::Key { key: Key::Tab, .. }));
}

/// The egui key of an xkb keysym, for the screens that read Wayland themselves. `character` is what the keysym types,
/// if anything; only a Latin one names a key.
fn keysym_key(keysym: u32, character: Option<char>) -> Option<Key> {
    Some(match keysym {
        // Return and the keypad's Enter.
        0xff0d | 0xff8d => Key::Enter,
        0xff1b => Key::Escape,
        0xff52 => Key::ArrowUp,
        0xff54 => Key::ArrowDown,
        0xff51 => Key::ArrowLeft,
        0xff53 => Key::ArrowRight,
        0xff50 => Key::Home,
        0xff57 => Key::End,
        0xff55 => Key::PageUp,
        0xff56 => Key::PageDown,
        0xff08 => Key::Backspace,
        0xffff => Key::Delete,
        0xff09 | 0xfe20 => Key::Tab,
        0x20 => Key::Space,
        _ => Key::from_name(&character.filter(char::is_ascii_graphic)?.to_ascii_uppercase().to_string())?,
    })
}

/// The key at an evdev code on a US layout, for the letters and the punctuation shortcuts use. It stands in where the
/// layout types something egui has no key for (a Cyrillic letter), as egui's own window backend does.
fn position_key(code: u32) -> Option<Key> {
    let (first, row) = match code {
        16..=25 => (16, "QWERTYUIOP"),
        30..=39 => (30, "ASDFGHJKL;"),
        44..=53 => (44, "ZXCVBNM,./"),
        _ => return None,
    };
    let at = (code - first) as usize;
    Key::from_name(row.get(at..=at)?)
}

/// The egui event of a Wayland key, for the screens that read Wayland themselves: the keysym, what it types, the evdev
/// code, and the modifiers held. Named by the layout's Latin character, else by the position, so that binds work on any
/// layout. `None` for a key egui has no name for.
pub fn key_event(
    (keysym, character, code): (u32, Option<char>, u32),
    pressed: bool,
    repeat: bool,
    mut modifiers: Modifiers,
) -> Option<Event> {
    // A Shift+Tab arrives as its own keysym; egui wants Tab with Shift held.
    modifiers.shift |= keysym == 0xfe20;
    let physical_key = position_key(code);
    let key = keysym_key(keysym, character).or(physical_key)?;
    Some(Event::Key { key, physical_key, pressed, repeat, modifiers })
}

/// The arrow key that points `way`.
pub fn arrow(way: Direction) -> Key {
    match way {
        Direction::Up => Key::ArrowUp,
        Direction::Left => Key::ArrowLeft,
        Direction::Down => Key::ArrowDown,
        Direction::Right => Key::ArrowRight,
    }
}

/// The move a key stands for: up, down or Enter, or one of the keymap's motion letters (while no letters are being typed
/// into a prompt). The left and right arrows move only while typing in the search field; otherwise an app may use them
/// (to seek, say).
pub fn movement(keys: &Keymap, event: &Event, prompting: bool, typing: bool) -> Option<Nav> {
    if plain(event, Key::Enter) {
        return Some(Nav::Enter);
    }
    let sideways = |way: Direction| matches!(way, Direction::Left | Direction::Right);
    let by_arrow = Direction::ALL.into_iter().find(|&way| plain(event, arrow(way)) && (typing || !sideways(way)));
    let by_letter =
        || keys.motions().into_iter().find(|(_, bind)| !prompting && bind.pressed(event)).map(|(way, _)| way);
    by_arrow.or_else(by_letter).map(Nav::Move)
}

/// An arrow key with no modifiers: the highlight's (or the app's), never egui's focus between widgets. With Shift or
/// Ctrl an arrow still selects and jumps in a text field.
pub fn plain_arrow(event: &Event) -> bool {
    matches!(
        event,
        Event::Key { key: Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight, modifiers, .. }
            if modifiers.is_none()
    )
}

/// Whether `event` presses the fixed key `key` with no modifier at all.
pub fn plain(event: &Event, key: Key) -> bool {
    press(event).is_some_and(|(got, _, held)| got == key && held.is_none())
}

/// Backspace in a line that is typed at its end: a character goes, all of them with Ctrl. Says whether `event` was it.
pub fn erase(event: &Event, text: &mut String) -> bool {
    let Event::Key { key: Key::Backspace, pressed: true, modifiers, .. } = event else { return false };
    if modifiers.ctrl || modifiers.command {
        text.clear();
    } else {
        text.pop();
    }
    true
}

/// The Latin letter or digit pressed, in lower case: the letters of the sort list and the options. Shift is allowed
/// with a digit only (some layouts need it), Ctrl and Alt never.
pub fn typed(event: &Event) -> Option<char> {
    let (key, _, held) = press(event)?;
    let mut chars = key.name().chars();
    let c = chars.next().filter(|c| chars.next().is_none() && c.is_ascii_alphanumeric())?;
    let modified = held.ctrl || held.command || held.alt || (held.shift && c.is_alphabetic());
    (!modified).then(|| c.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key press as egui-winit reports it: the key, the position, and the modifiers held.
    fn pressed(key: Key, at: Key, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: Some(at), pressed: true, repeat: false, modifiers }
    }

    fn bind(text: &str) -> Bind {
        text.parse().unwrap()
    }

    #[test]
    fn every_named_key_is_an_egui_key() {
        for name in crate::keys::NAMED {
            assert!(egui_key(name).is_some(), "{name}");
        }
    }

    #[test]
    fn modifiers_must_be_exactly_those_of_the_bind() {
        let f = |modifiers| pressed(Key::F, Key::F, modifiers);
        assert!(bind("f").pressed(&f(Modifiers::NONE)));
        for held in [Modifiers::COMMAND, Modifiers::ALT, Modifiers::SHIFT] {
            assert!(!bind("f").pressed(&f(held)));
        }
        assert!(bind("ctrl+f").pressed(&f(Modifiers::COMMAND)));
        assert!(!bind("ctrl+f").pressed(&f(Modifiers::NONE)));
        assert!(!plain(&pressed(Key::Space, Key::Space, Modifiers::COMMAND), Key::Space));
    }

    #[test]
    fn binds_follow_the_layouts_latin_letter_or_the_position() {
        // A Latin layout that has moved `f` elsewhere.
        assert!(bind("f").pressed(&pressed(Key::F, Key::Y, Modifiers::NONE)));
        assert!(!bind("f").pressed(&pressed(Key::U, Key::F, Modifiers::NONE)));
    }

    #[test]
    fn question_mark_works_where_shift_slash_types_a_comma() {
        assert!(bind("?").pressed(&pressed(Key::Questionmark, Key::Slash, Modifiers::SHIFT)));
        assert!(bind("?").pressed(&pressed(Key::Comma, Key::Slash, Modifiers::SHIFT)));
        assert!(!bind("?").pressed(&pressed(Key::Slash, Key::Slash, Modifiers::NONE)));
    }

    #[test]
    fn wayland_keys_follow_the_layout_and_fall_back_to_the_position() {
        let key = |keysym, character, code| match key_event((keysym, character, code), true, false, Modifiers::NONE) {
            Some(Event::Key { key, .. }) => Some(key),
            _ => None,
        };
        assert_eq!(key(0x66, Some('f'), 33), Some(Key::F));
        // Cyrillic: the position.
        assert_eq!(key(0x6c1, Some('а'), 33), Some(Key::F));
        assert_eq!(key(0x6c3, Some('ц'), 17), Some(Key::W));
        assert_eq!(key(0xff1b, Some('\u{1b}'), 1), Some(Key::Escape));
        assert_eq!(key(0xffe1, None, 42), None);
    }

    #[test]
    fn typed_gives_letters_and_digits_only() {
        assert_eq!(typed(&pressed(Key::A, Key::A, Modifiers::NONE)), Some('a'));
        assert_eq!(typed(&pressed(Key::A, Key::A, Modifiers::COMMAND)), None);
        assert_eq!(typed(&pressed(Key::Num3, Key::Num3, Modifiers::SHIFT)), Some('3'));
        assert_eq!(typed(&pressed(Key::Semicolon, Key::Semicolon, Modifiers::NONE)), None);
    }

    #[test]
    fn the_move_letters_and_arrows_move() {
        let keys = Keymap::default();
        let press = |key| pressed(key, key, Modifiers::NONE);
        for (letter, arrow) in
            [(Key::I, Key::ArrowUp), (Key::K, Key::ArrowDown), (Key::J, Key::ArrowLeft), (Key::L, Key::ArrowRight)]
        {
            let moved = movement(&keys, &press(letter), false, false);
            assert!(moved.is_some() && movement(&keys, &press(arrow), true, true) == moved);
            // While a prompt takes letters, they do not move.
            assert!(movement(&keys, &press(letter), true, true).is_none());
        }
        // Outside a text field the left and right arrows are for the app.
        assert!(movement(&keys, &press(Key::ArrowLeft), false, false).is_none());
        assert!(movement(&keys, &press(Key::ArrowUp), false, false).is_some());
    }
}
