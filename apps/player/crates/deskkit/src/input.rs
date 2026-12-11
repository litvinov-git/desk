//! Keys and keybinds, matched against egui events. Everything is matched against egui's key events, not against the typed text: egui names a key by
//! the layout's character when it knows it and by the key's position (US layout) otherwise, so `f` is still found on a
//! Russian layout. Modifiers are matched too: a press with Ctrl, Alt or Shift that no bind asks for is left alone.

use deskkit_core::{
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

/// Drops Tab, which does nothing in these apps, before egui moves the keyboard focus between widgets with it. Call it
/// from `eframe::App::raw_input_hook`.
pub fn drop_tab(raw: &mut egui::RawInput) {
    raw.events.retain(|e| !matches!(e, Event::Key { key: Key::Tab, .. }));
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

/// Whether `event` presses the fixed key `key` with no modifier at all.
pub fn plain(event: &Event, key: Key) -> bool {
    press(event).is_some_and(|(got, _, held)| got == key && held.is_none())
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
        for name in deskkit_core::keys::NAMED {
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
