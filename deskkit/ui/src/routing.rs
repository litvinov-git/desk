//! What a key event means to an app that has a focused page with a [`Prompt`]: the part of the routing the desktop's apps
//! share. [`command`] sorts an event into a [`Command`], and the app decides what each means for it (the player opens
//! the options of the item, the gallery its tweak panel). What goes first, such as playback keys, stays the app's:
//! it asks [`command`] and acts on the answer, or on the event itself before asking.

use crate::{
    input::{self as keyboard, Pressed, arrow, movement},
    prompt::{INVERT, Out, Prompt},
};
use crate::{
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

/// What a key does to something open over a list, an item's actions or a question, when it is none of its letters.
pub enum Over {
    /// Esc: give it up.
    Dismiss,
    /// A move: it is given up, and the list may make the move.
    Move,
    /// It stays open. Enter is here: it may be the one that opened it, pressed again, so it never confirms or moves.
    Stay,
}

/// See [`Over`].
pub fn over<T>(keys: &Keymap, event: &Event, prompt: &Prompt<T>) -> Over {
    if crate::input::plain(event, egui::Key::Escape) {
        return Over::Dismiss;
    }
    match command(keys, event, Some(prompt)) {
        Command::Move(nav) if nav != Nav::Enter => Over::Move,
        _ => Over::Stay,
    }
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

/// What [`list_event`] leaves to its caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listed {
    /// Nothing: the list dealt with it, or it was not for a list.
    Done,
    /// A letter in the sort list.
    Sort(char),
    /// The keybinds list was asked for.
    Help,
    /// The options of the highlighted item were asked for.
    Options,
}

/// The keys of the focused list: moves and Enter, search, sort and Esc.
pub fn list_event<T>(keys: &Keymap, event: &Event, prompt: &mut Prompt<T>) -> Listed {
    match command(keys, event, Some(&*prompt)) {
        // With no highlight, Enter only brings it back.
        Command::Move(nav) => {
            if !(prompt.bring_back() && nav == Nav::Enter) {
                prompt.go(nav);
            }
        }
        Command::Help => return Listed::Help,
        Command::Options => return Listed::Options,
        Command::Leave => prompt.item = false,
        // A list has no other view; the focus is the caller's.
        Command::View | Command::Focus(_) => {}
        Command::Other => {
            let out = prompt.handle(event, keys);
            // The search needs a highlight: Enter picks it.
            if prompt.takes_text() {
                prompt.bring_back();
            }
            if let Out::Sort(letter) = out {
                return Listed::Sort(letter);
            }
        }
    }
    Listed::Done
}

/// The keys of a page that is one list or grid: [`list_event`] with all four arrows (such a page has no other use for
/// left and right) and the keybinds list (`help`). An app with such a page calls this before drawing and has the
/// desktop's keys without routing of its own. Returns the letter picked in the sort list. The events the list has used
/// are taken out, so no widget drawn later sees them.
pub fn single_list<T>(ui: &egui::Ui, keys: &Keymap, prompt: &mut Prompt<T>, help: &mut bool) -> Option<char> {
    let mut sort = None;
    for event in ui.input(|i| i.events.clone()) {
        if *help {
            *help = !closes_help(keys, &event);
            continue;
        }
        let sideways = [Direction::Left, Direction::Right].into_iter().find(|&way| keyboard::plain(&event, arrow(way)));
        if let Some(way) = sideways {
            prompt.bring_back();
            prompt.go(Nav::Move(way));
            continue;
        }
        match list_event(keys, &event, prompt) {
            Listed::Sort(letter) => sort = Some(letter),
            Listed::Help => *help = true,
            // One list has, so far, no item options.
            Listed::Done | Listed::Options => {}
        }
    }
    take_used(ui, *help);
    sort
}

/// Takes out of the frame's events what the lists have used: plain arrows move the highlight, not the text cursor, and
/// under the keybinds list (`help`) nothing is typed.
pub fn take_used(ui: &egui::Ui, help: bool) {
    ui.input_mut(|i| i.events.retain(|e| !keyboard::plain_arrow(e) && !(help && matches!(e, Event::Text(_)))));
}

/// The keybinds of a [`single_list`] page as (key, what it does), with the app's sorts as (letter, name).
pub fn single_list_help(keys: &Keymap, sorts: &[(char, &str)]) -> Vec<(String, String)> {
    let pair = |key: String, does: &str| (key, does.to_string());
    let mut pairs = vec![
        pair(format!("{}, arrows", keys.motion_label()), "Move"),
        pair("Enter".into(), "Open"),
        pair(keys.search.label(), "Find"),
        pair(keys.sort.label(), "Sort"),
    ];
    let names = sorts.iter().copied().chain([(INVERT, "invert")]);
    pairs.extend(
        names.map(|(letter, name)| {
            (format!("{}, {}", keys.sort.label(), letter.to_uppercase()), format!("Sort: {name}"))
        }),
    );
    pairs.push(pair("Esc".into(), "Close"));
    pairs.push(pair(keys.help.label(), "Help"));
    pairs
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
    fn a_single_list_has_the_search_sort_and_move_keys() {
        let ctx = egui::Context::default();
        let (keys, mut prompt, mut help) = (Keymap::default(), Prompt::<()>::lit(), false);
        prompt.open_search();
        let mut send = |prompt: &mut Prompt, key: Key| {
            let mut out = (None, 0);
            let input = egui::RawInput { events: vec![press(key)], ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| {
                out.0 = single_list(ui, &keys, prompt, &mut help);
                prompt.controls(ui, "test", &[], true);
                out.1 = prompt.frame(10, 1).selected;
            });
            output.textures_delta.clear();
            out
        };
        // While typing, a motion letter is a letter.
        assert_eq!(send(&mut prompt, Key::K).1, 0);
        // Esc closes the empty search, and the letters move.
        send(&mut prompt, Key::Escape);
        assert!(prompt.idle());
        assert_eq!(send(&mut prompt, Key::K).1, 1);
        assert_eq!(send(&mut prompt, Key::I).1, 0);
        // All four arrows move, and the sideways motion keys too.
        assert_eq!(send(&mut prompt, Key::ArrowRight).1, 1);
        assert_eq!(send(&mut prompt, Key::L).1, 2);
        assert_eq!(send(&mut prompt, Key::ArrowLeft).1, 1);
        assert_eq!(send(&mut prompt, Key::J).1, 0);
        send(&mut prompt, Key::F);
        assert!(prompt.takes_text());
        send(&mut prompt, Key::Escape);
        send(&mut prompt, Key::S);
        assert_eq!(send(&mut prompt, Key::N).0, Some('n'));
    }

    #[test]
    fn a_page_without_a_prompt_still_gets_the_view_keys() {
        let keys = Keymap::default();
        assert_eq!(command::<()>(&keys, &press(Key::V), None), Command::View);
        assert_eq!(command::<()>(&keys, &press(Key::Escape), None), Command::Leave);
        assert!(closes_help(&keys, &press(Key::Escape)));
    }
}
