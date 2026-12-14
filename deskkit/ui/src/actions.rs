//! The hub's own widgets and actions as a searched list, in the apps' place while it is asked for (Space). This module
//! says which was picked; the app does it.

use crate::{
    glyph::Glyph,
    hub::{self, Doing},
    input, items,
    keys::Keymap,
    prompt::Prompt,
    routing::Listed,
    search, theme,
};
use egui::{Rect, Ui};

/// A widget to show, or something to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Top,
    Net,
    Blu,
    Audio,
    Clp,
    Wrk,
    Pic,
    Mpd,
    Screen,
    Lock,
    Logout,
    Reboot,
    Shut,
}

/// Each action with its name, what it does and its drawing, in the order listed. What cannot be taken back is last, so
/// that Enter on a fresh list never does it.
pub const ACTIONS: [(Action, &str, &str, Glyph); 13] = [
    (Action::Top, "top", "Processes", Glyph::Cpu),
    (Action::Net, "net", "Wi-Fi networks", Glyph::Wifi),
    (Action::Blu, "blu", "Bluetooth devices", Glyph::Bluetooth),
    (Action::Audio, "audio", "Sound output", Glyph::Volume),
    (Action::Clp, "clp", "Clipboard history", Glyph::Clipboard),
    (Action::Wrk, "wrk", "Open windows", Glyph::Window),
    (Action::Pic, "pic", "Wallpaper", Glyph::Picture),
    (Action::Mpd, "mpd", "Music player", Glyph::Music),
    (Action::Screen, "screen", "Take a screenshot", Glyph::Screen),
    (Action::Lock, "lock", "Lock the screen", Glyph::Lock),
    (Action::Logout, "logout", "Back to the login screen", Glyph::Logout),
    (Action::Reboot, "reboot", "Restart the machine", Glyph::Restart),
    (Action::Shut, "shut", "Power off the machine", Glyph::Power),
];

impl Action {
    /// The session's and the machine's power: never done without Enter.
    fn power(self) -> bool {
        matches!(self, Self::Lock | Self::Logout | Self::Reboot | Self::Shut)
    }
}

/// How what is typed opens an entry without Enter. Lock, logout, reboot and shut always wait for it, whatever is set here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opening {
    /// As soon as what is typed can only mean one. Off, Enter is always needed.
    pub at_once: bool,
    /// The fewest letters for that.
    pub letters: usize,
    /// A slip of the fingers is forgiven: letters swapped, one wrong, missing or doubled.
    pub typos: bool,
}

impl Default for Opening {
    fn default() -> Self {
        Self { at_once: true, letters: 1, typos: true }
    }
}

/// The fewest letters with which a single match that is not the start of a name is taken.
const SURE: usize = 3;
/// How long after a letter the rest of a name is still expected, in seconds.
const EXPECTED: f64 = 0.7;

/// The rest of the name of what was opened before it was typed out: the letters that follow, and an Enter, are not for
/// what has opened.
#[derive(Debug, Default)]
pub struct Rest {
    letters: String,
    /// The letter typed last: a finger may give it twice.
    last: Option<char>,
    /// Letters come in any order, and one that is a slip is forgiven.
    typos: bool,
    /// That one slip is used up.
    slipped: bool,
    /// The time by which the next one comes, in egui's seconds.
    until: f64,
}

/// The letter rows of the keyboard, each half a key to the right of the one above it.
const ROWS: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];

/// Whether the two keys touch.
fn neighbours(a: char, b: char) -> bool {
    let at = |c: char| ROWS.iter().enumerate().find_map(|(row, keys)| Some((row, keys.find(c)?)));
    let (Some((row, a)), Some((other, b))) = (at(a), at(b)) else { return false };
    match other as i32 - row as i32 {
        0 => a.abs_diff(b) == 1,
        // The key below is under this one and the one before it.
        1 => b == a || b + 1 == a,
        -1 => b == a || b == a + 1,
        _ => false,
    }
}

impl Rest {
    fn new(letters: String, last: Option<char>, typos: bool, now: f64) -> Self {
        Self { letters, last, typos, slipped: false, until: now + EXPECTED }
    }

    /// Where `c` is taken from, if it is part of the name: the place in what is left of it, if it is one of those
    /// letters; and whether it is a slip.
    fn takes(&self, c: char) -> Option<(Option<usize>, bool)> {
        let c = c.to_ascii_lowercase();
        if !self.typos {
            return self.letters.starts_with(c).then_some((Some(0), false));
        }
        if let Some(at) = self.letters.find(c) {
            return Some((Some(at), false));
        }
        if self.slipped {
            return None;
        }
        let near = self.letters.find(|l| neighbours(l, c));
        near.map(|at| (Some(at), true)).or_else(|| (self.last == Some(c)).then_some((None, true)))
    }

    /// Whether `event` is still part of the name, and so is to be dropped. Anything else ends the expecting.
    pub fn eats(&mut self, event: &egui::Event, now: f64) -> bool {
        if now > self.until {
            return false;
        }
        match event {
            egui::Event::Text(text) => {
                let mut chars = text.chars();
                let (Some(c), None) = (chars.next(), chars.next()) else { return false };
                let Some((at, slip)) = self.takes(c) else { return false };
                if let Some(at) = at {
                    self.letters.remove(at);
                }
                self.slipped |= slip;
                self.last = Some(c.to_ascii_lowercase());
                self.until = now + EXPECTED;
                true
            }
            egui::Event::Key { key: egui::Key::Enter, pressed: true, .. } => {
                self.letters.clear();
                self.last = None;
                true
            }
            egui::Event::Key { pressed: true, .. } => {
                if input::typed(event).is_some_and(|c| self.takes(c).is_some()) {
                    return true;
                }
                self.until = 0.0;
                false
            }
            _ => false,
        }
    }

    /// Whether nothing of the name has come for `seconds`, or nothing more is expected.
    pub fn quiet(&self, now: f64, seconds: f64) -> bool {
        now > self.until || now >= self.until - EXPECTED + seconds
    }
}

/// The list and its state.
pub struct Menu {
    pub prompt: Prompt,
    pub how: Opening,
    /// What was typed when the list was last looked at.
    seen: String,
    /// Of what was last picked by typing alone.
    rest: Option<Rest>,
}

impl Default for Menu {
    /// The search open and being typed, the first action highlighted.
    fn default() -> Self {
        let mut prompt = Prompt::lit();
        prompt.open_search();
        prompt.top = true;
        Self { prompt, how: Opening::default(), seen: String::new(), rest: None }
    }
}

impl Menu {
    /// The actions listed, as positions in `ACTIONS`: all of them, or the search's matches, best first.
    pub fn listed(&self) -> Vec<usize> {
        let found = search::weighted(ACTIONS.iter().map(|a| [(a.1, 4), (a.2, 1)]), &self.prompt.query);
        if found.is_empty() && self.how.typos {
            return search::typos(ACTIONS.iter().map(|a| a.1), &self.prompt.query);
        }
        found
    }

    /// The action that what is typed can only mean, which is taken without Enter: the only one whose name starts so;
    /// else, from three letters on, the only one whose name is a slip away, or the only one listed. Never a power one.
    fn settled(&self) -> Option<usize> {
        let query = self.prompt.query.to_lowercase();
        let letters = query.chars().count();
        if !self.how.at_once || letters < self.how.letters.max(1) {
            return None;
        }
        let only = |found: &[usize]| match found {
            &[at] => Some(at),
            _ => None,
        };
        let named: Vec<usize> = (0..ACTIONS.len()).filter(|&i| ACTIONS[i].1.starts_with(&query)).collect();
        let at = if !named.is_empty() {
            only(&named)?
        } else if letters >= SURE {
            // A name mistyped comes before a description that happens to hold the letters.
            let close = self.how.typos.then(|| search::typos(ACTIONS.iter().map(|a| a.1), &query));
            match close.as_deref() {
                Some(close) if !close.is_empty() => only(close)?,
                _ => only(&self.listed())?,
            }
        } else {
            return None;
        };
        (!ACTIONS[at].0.power()).then_some(at)
    }

    /// The rest of the name of `name` that `typed` has not given.
    fn left(name: &str, typed: &str) -> String {
        let mut left = name.to_string();
        for c in typed.chars() {
            if let Some(at) = left.find(c) {
                left.remove(at);
            }
        }
        left
    }

    /// The rest of the name of what was last picked by typing, once.
    pub fn take_rest(&mut self) -> Option<Rest> {
        self.rest.take()
    }

    /// A key while the list has the focus. Says whether the keybinds list was asked for.
    pub fn event(&mut self, event: &egui::Event, keys: &Keymap) -> bool {
        hub::unsorted_event(keys, event, &mut self.prompt) == Listed::Help
    }

    /// Draws the card in `rect`. Returns the action picked by Enter or a click, or by what has just been typed.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        scale: f32,
        unit: f32,
        keys: &Keymap,
        focused: bool,
        pointed: bool,
        help: bool,
    ) -> Option<Action> {
        let doing = Doing::of(&self.prompt, focused, help);
        let typed = focused && self.prompt.takes_text();
        let prompt = &mut self.prompt;
        let room = hub::card(ui, rect, scale, "Actions", "", doing, typed, false, keys, |ui, room, font| {
            prompt.search_box(ui, "actions", room, font, "Search actions…", focused);
        });
        if self.seen != self.prompt.query {
            self.seen.clone_from(&self.prompt.query);
            if let Some(at) = self.settled() {
                let (action, name, ..) = ACTIONS[at];
                let typed = self.prompt.query.to_lowercase();
                let now = ui.input(|i| i.time);
                self.rest = Some(Rest::new(Self::left(name, &typed), typed.chars().last(), self.how.typos, now));
                return Some(action);
            }
        }
        let listed = self.listed();
        let size = hub::row_height(unit) / theme::metrics(ui.ctx()).row;
        let mut list = hub::list_ui(ui, room, "actions");
        let lit = focused && self.prompt.item;
        let picked = items::list(&mut list, &mut self.prompt, lit, pointed, listed.len(), size, |ui, i, lit| {
            let (_, name, about, glyph) = ACTIONS[listed[i]];
            hub::action_row(ui, unit, lit, name, about, glyph)
        });
        picked.and_then(|i| listed.get(i)).map(|&at| ACTIONS[at].0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settled(query: &str) -> Option<&'static str> {
        let mut menu = Menu::default();
        menu.prompt.query = query.into();
        menu.settled().map(|at| ACTIONS[at].1)
    }

    #[test]
    fn a_name_is_taken_as_soon_as_no_other_starts_so() {
        for (query, name) in
            [("n", "net"), ("a", "audio"), ("m", "mpd"), ("t", "top"), ("sc", "screen"), ("wall", "pic")]
        {
            assert_eq!(settled(query), Some(name), "{query}");
        }
        // Two start so, or nothing says which; a slip is forgiven.
        for query in ["", "s", "zz"] {
            assert_eq!(settled(query), None, "{query}");
        }
        assert_eq!(settled("sreen"), Some("screen"));
        // Power waits for Enter.
        for query in ["l", "lock", "r", "reboot", "sh", "shut"] {
            assert_eq!(settled(query), None, "{query}");
        }
        // A slip lists it, and it waits still.
        for (query, name) in [("lcok", "lock"), ("rebot", "reboot"), ("shtu", "shut")] {
            let mut menu = Menu::default();
            menu.prompt.query = query.into();
            assert!(menu.listed().iter().any(|&at| ACTIONS[at].1 == name), "{query}");
            assert_eq!(menu.settled(), None, "{query}");
        }
    }

    #[test]
    fn the_rest_of_the_name_is_not_for_what_opened() {
        let key = |key| egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        let text = |t: &str| egui::Event::Text(t.into());
        let mut rest = Rest::new("et".into(), Some('n'), false, 0.0);
        let events = [key(egui::Key::E), text("e"), key(egui::Key::T), text("t"), key(egui::Key::Enter)];
        assert!(events.iter().all(|e| rest.eats(e, 0.1)));
        // Another key is for what is open, and so is everything after it; so is a letter that comes late.
        let mut rest = Rest::new("et".into(), Some('n'), false, 0.0);
        assert!(!rest.eats(&key(egui::Key::F), 0.1) && !rest.eats(&key(egui::Key::E), 0.2));
        assert!(!Rest::new("et".into(), Some('n'), false, 0.0).eats(&key(egui::Key::E), 1.0));
    }

    /// Types `name` letter by letter into the menu; what it opens, at which letter, and whether all the letters after
    /// that are taken as its name's.
    fn typed_out(how: Opening, name: &str) -> Option<(&'static str, usize, bool)> {
        let mut menu = Menu { how, ..Menu::default() };
        for (at, c) in name.char_indices() {
            menu.prompt.query.push(c);
            let Some(found) = menu.settled() else { continue };
            let found = ACTIONS[found].1;
            let typed = &menu.prompt.query;
            let mut rest = Rest::new(Menu::left(found, typed), typed.chars().last(), how.typos, 0.0);
            let all = name[at + 1..].chars().all(|c| rest.eats(&egui::Event::Text(c.into()), 0.1));
            return Some((found, at + 1, all));
        }
        None
    }

    #[test]
    fn slips_still_lead_to_the_tool() {
        let how = Opening::default();
        for (typed, found, at) in [
            ("net", "net", 1),
            ("nte", "net", 1),
            ("nrt", "net", 1),
            ("nett", "net", 1),
            ("tpo", "top", 1),
            ("ent", "net", 3),
        ] {
            assert_eq!(typed_out(how, typed), Some((found, at, true)), "{typed}");
        }
        let three = Opening { letters: 3, ..how };
        for (typed, found) in [("net", "net"), ("nte", "net"), ("tpo", "top"), ("aduio", "audio")] {
            let opened = typed_out(three, typed).map(|(name, _, all)| (name, all));
            assert_eq!(opened, Some((found, true)), "{typed}");
        }
        assert_eq!(typed_out(three, "ne"), None);
    }

    #[test]
    fn where_the_first_letters_do_not_settle_it_a_slip_is_still_forgiven() {
        // Both "screen" and "shut" start with an "s", as a later tool might share another's first letter.
        // "sre" is also a slip away from "reboot", so it waits for one letter more.
        for (typed, at) in [("sreen", 4), ("secreen", 3), ("sceren", 2)] {
            let opened = typed_out(Opening::default(), typed).map(|(name, at, _)| (name, at));
            assert_eq!(opened, Some(("screen", at)), "{typed}");
        }
    }

    #[test]
    fn opening_is_as_it_is_set() {
        let how = Opening::default();
        assert_eq!(typed_out(Opening { at_once: false, ..how }, "net"), None);
        assert_eq!(typed_out(Opening { letters: 2, ..how }, "net"), Some(("net", 2, true)));
        let exact = Opening { typos: false, ..how };
        assert_eq!(typed_out(exact, "ent"), None);
        assert_eq!(typed_out(exact, "nte"), Some(("net", 1, false)));
    }
}
