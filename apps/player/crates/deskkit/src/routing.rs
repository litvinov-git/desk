//! What a key event means to an app that has a focused page with a [`Prompt`]: the part of the routing the desktop's apps
//! share. [`command`] sorts an event into a [`Command`], and the app decides what each means for it (the player opens
//! the options of the item, the gallery its tweak panel). What goes first, such as playback keys, stays the app's:
//! it asks [`command`] and acts on the answer, or on the event itself before asking.

use crate::{
    input::{self as keyboard, Pressed, movement},
    prompt::Prompt,
};
use deskkit_core::{
    keys::Keymap,
    nav::{Direction, Nav},
};
use egui::{Event, Key};

/// What a key event asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Move the highlight, or Enter (`Prompt::bring_back` and `Prompt::go`).
    Move(Nav),
    /// Switch between the split and the single view.
    View,
    /// Open the keybinds list.
    Help,
    /// Open the options of the highlighted item.
    Options,
    /// Move the focus that way (Shift + a motion key).
    Focus(Direction),
    /// Esc with no search or sort list open: drop the highlight.
    Leave,
    /// Anything else: the prompt's own keys (search, sort, Esc inside them) and the app's.
    Other,
}

/// Which command `event` is, given the prompt of the focused page (`None` for a page without one). While a prompt takes
/// letters only moves (Enter, the arrows) and Esc are commands; the rest is [`Command::Other`].
pub fn command<T>(keys: &Keymap, event: &Event, prompt: Option<&Prompt<T>>) -> Command {
    let (prompting, typing) = prompt.map_or((false, false), |p| (p.prompting(), p.takes_text()));
    if let Some(nav) = movement(keys, event, prompting, typing) {
        Command::Move(nav)
    } else if prompting {
        Command::Other
    } else if keys.view.pressed(event) {
        Command::View
    } else if keys.help.pressed(event) {
        Command::Help
    } else if keys.options.pressed(event) {
        Command::Options
    } else if let Some((way, _)) = keys.focus().into_iter().find(|(_, bind)| bind.pressed(event)) {
        Command::Focus(way)
    } else if keyboard::plain(event, Key::Escape) && prompt.is_none_or(Prompt::idle) {
        Command::Leave
    } else {
        Command::Other
    }
}

/// Whether `event` closes the open keybinds list: the help key or Esc.
pub fn closes_help(keys: &Keymap, event: &Event) -> bool {
    keys.help.pressed(event) || keyboard::plain(event, Key::Escape)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A press of `key` with no modifiers.
    fn press(key: Key) -> Event {
        Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: Default::default() }
    }

    #[test]
    fn keys_are_sorted_into_commands() {
        let keys = Keymap::default();
        let prompt = Prompt::<()>::default();
        let is = |key, command| assert_eq!(super::command(&keys, &press(key), Some(&prompt)), command);
        is(Key::K, Command::Move(Nav::Move(Direction::Down)));
        is(Key::Enter, Command::Move(Nav::Enter));
        is(Key::V, Command::View);
        is(Key::Semicolon, Command::Options);
        is(Key::Escape, Command::Leave);
        is(Key::F, Command::Other);
    }

    #[test]
    fn a_search_leaves_only_moves_and_escape_to_the_prompt() {
        let keys = Keymap::default();
        let mut prompt = Prompt::<()>::default();
        prompt.handle(&press(Key::F), &keys);
        assert!(prompt.takes_text());
        let is = |key, command| assert_eq!(super::command(&keys, &press(key), Some(&prompt)), command);
        // A letter that is a bind is typed, not obeyed; Esc belongs to the search.
        is(Key::V, Command::Other);
        is(Key::J, Command::Other);
        is(Key::Escape, Command::Other);
        is(Key::ArrowDown, Command::Move(Nav::Move(Direction::Down)));
    }

    #[test]
    fn a_page_without_a_prompt_still_gets_the_view_keys() {
        let keys = Keymap::default();
        assert_eq!(command::<()>(&keys, &press(Key::V), None), Command::View);
        assert_eq!(command::<()>(&keys, &press(Key::Escape), None), Command::Leave);
        assert!(closes_help(&keys, &press(Key::Escape)));
    }
}
