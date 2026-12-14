//! The Wi-Fi networks in the apps' place: searched, joined, left and forgotten. Enter or a click joins the highlighted
//! one, or, on the one in use, opens what can be done to it in the head, as a process's actions; the options key or a
//! right click opens that for any saved one. A password is asked for in the search's place, shown as dots.
//!
//! This module asks ([`Act`]); the app does it and tells what came of it ([`Networks::got`]).

use crate::{
    glyph::Glyph,
    hub::{self, At, Doing, Pen},
    input, items,
    keys::Keymap,
    password,
    prompt::Prompt,
    routing::{self, Listed},
    search::fuzzy,
    theme::{self, Palette, oled},
};
use egui::{Event as Input, Key, Rect, Sense, Ui, pos2, vec2};
use fastframe_fonts::Weight;

/// The key that scans again.
const RESCAN: char = 'r';
const ROW: f32 = 36.0;

/// A network in reach, all its access points as one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    pub ssid: String,
    /// 0 to 100.
    pub signal: u8,
    /// A password (or more) is needed to join it.
    pub secured: bool,
    /// There is a saved connection for it.
    pub saved: bool,
    /// The machine is on it.
    pub active: bool,
}

/// What the machine reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The networks, the one in use first and then the strongest. While `scanning`, a newer list follows.
    Listed { networks: Vec<Network>, scanning: bool },
    /// What was asked of this network succeeded; a newer list follows.
    Done(String),
    /// Joining needs a password: `Act::Connect` again with one. `rejected` when one was tried and did not do.
    Password { ssid: String, rejected: bool },
    /// What was asked failed: one line to show.
    Failed(String),
}

/// What is to be done.
#[derive(Clone, PartialEq, Eq)]
pub enum Act {
    Rescan,
    Connect { ssid: String, password: Option<String> },
    Disconnect(String),
    Forget(String),
}

impl std::fmt::Debug for Act {
    /// Never the password.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rescan => write!(f, "Rescan"),
            Self::Connect { ssid, password } => {
                write!(f, "Connect({ssid:?}, password: {})", password.is_some())
            }
            Self::Disconnect(ssid) => write!(f, "Disconnect({ssid:?})"),
            Self::Forget(ssid) => write!(f, "Forget({ssid:?})"),
        }
    }
}

/// What can be done to a network from its head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Connect,
    Disconnect,
    Forget,
}

/// The letters of the verbs, and their names. None of them moves.
const VERBS: [(Verb, char, &str); 3] =
    [(Verb::Connect, 'c', "Connect"), (Verb::Disconnect, 'd', "Disconnect"), (Verb::Forget, 'x', "Forget")];

/// What can be done to `network` once it is asked about; joining a new one needs no asking.
fn verbs(network: &Network) -> Vec<Verb> {
    match (network.active, network.saved) {
        (true, true) => vec![Verb::Disconnect, Verb::Forget],
        (true, false) => vec![Verb::Disconnect],
        (false, true) => vec![Verb::Connect, Verb::Forget],
        (false, false) => Vec::new(),
    }
}

/// The password being typed.
struct Asking {
    ssid: String,
    rejected: bool,
    typed: String,
}

/// The list and its state.
pub struct Networks {
    pub prompt: Prompt,
    networks: Vec<Network>,
    /// A list is on its way.
    scanning: bool,
    /// What is being done, to say.
    busy: Option<String>,
    /// The verbs of this network are open.
    asking: Option<String>,
    password: Option<Asking>,
    /// What went wrong, until the next key.
    error: Option<String>,
    /// The network the highlight was put on.
    chosen: Option<String>,
    /// The verbs of the highlighted network were asked for.
    wanted: bool,
}

impl Default for Networks {
    /// The search open, the first network highlighted, the list awaited.
    fn default() -> Self {
        let mut prompt = Prompt::lit();
        prompt.open_search();
        prompt.top = true;
        Self {
            prompt,
            networks: Vec::new(),
            scanning: true,
            busy: None,
            asking: None,
            password: None,
            error: None,
            chosen: None,
            wanted: false,
        }
    }
}

impl Networks {
    /// A password is being typed: every key is its.
    pub fn typing_password(&self) -> bool {
        self.password.is_some()
    }

    /// Nothing is open over the list: Esc with nothing searched for leaves the list.
    pub fn at_rest(&self) -> bool {
        self.password.is_none() && self.asking.is_none()
    }

    /// Closes what is open over the list, as when the focus leaves; what was typed of a password is dropped.
    pub fn leave(&mut self) {
        self.asking = None;
        if self.password.take().is_some() {
            self.prompt.open_search();
        }
    }

    /// Takes in what the machine reported.
    pub fn got(&mut self, event: Event) {
        match event {
            Event::Listed { networks, scanning } => (self.networks, self.scanning) = (networks, scanning),
            Event::Done(_) => self.busy = None,
            Event::Password { ssid, rejected } => {
                self.busy = None;
                self.asking = None;
                self.prompt.leave_field();
                self.password = Some(Asking { ssid, rejected, typed: String::new() });
            }
            Event::Failed(error) => {
                (self.busy, self.scanning) = (None, false);
                self.error = Some(error);
            }
        }
    }

    /// The networks listed, as positions in the list: all of them, or the search's matches, best first.
    pub fn listed(&self) -> Vec<usize> {
        if !self.prompt.searching() {
            return (0..self.networks.len()).collect();
        }
        fuzzy(self.networks.iter().map(|n| n.ssid.as_str()), &self.prompt.query)
    }

    /// A key while the list has the focus. Returns what is to be done, and whether the keybinds list was asked for.
    pub fn event(&mut self, event: &Input, keys: &Keymap) -> (Option<Act>, bool) {
        if matches!(event, Input::Key { pressed: true, .. }) {
            self.error = None;
        }
        if self.password.is_some() {
            return (self.type_password(event), false);
        }
        if let Some(ssid) = self.asking.clone() {
            if input::plain(event, Key::Escape) {
                self.asking = None;
                return (None, false);
            }
            if let Some(letter) = input::typed(event)
                && let Some(&(verb, ..)) = VERBS.iter().find(|v| v.1 == letter)
                && self.offered(&ssid).contains(&verb)
            {
                return (self.carry(verb, ssid), false);
            }
            match routing::command(keys, event, Some(&self.prompt)) {
                routing::Command::Move(crate::nav::Nav::Enter) => return (None, false),
                routing::Command::Move(_) => self.asking = None,
                _ => return (None, false),
            }
        }
        if !self.prompt.takes_text() && input::typed(event) == Some(RESCAN) {
            return (self.rescan(), false);
        }
        match hub::unsorted_event(keys, event, &mut self.prompt) {
            Listed::Help => return (None, true),
            Listed::Options => self.wanted = self.prompt.item,
            Listed::Done | Listed::Sort(_) => {}
        }
        (None, false)
    }

    fn type_password(&mut self, event: &Input) -> Option<Act> {
        let asking = self.password.as_mut()?;
        match event {
            Input::Text(text) => asking.typed.push_str(text),
            Input::Key { key: Key::Backspace, pressed: true, modifiers, .. } => {
                if modifiers.ctrl || modifiers.command {
                    asking.typed.clear();
                } else {
                    asking.typed.pop();
                }
            }
            _ if input::plain(event, Key::Escape) => self.leave(),
            _ if input::plain(event, Key::Enter) && !asking.typed.is_empty() => {
                let Asking { ssid, typed, .. } = self.password.take()?;
                self.prompt.open_search();
                self.busy = Some(format!("Connecting to {ssid}…"));
                return Some(Act::Connect { ssid, password: Some(typed) });
            }
            _ => {}
        }
        None
    }

    fn rescan(&mut self) -> Option<Act> {
        if self.scanning || self.busy.is_some() {
            return None;
        }
        self.scanning = true;
        Some(Act::Rescan)
    }

    fn offered(&self, ssid: &str) -> Vec<Verb> {
        self.networks.iter().find(|n| n.ssid == ssid).map(verbs).unwrap_or_default()
    }

    /// Does `verb` to the network, as its letter or chip does, unless something is still being done.
    pub fn carry(&mut self, verb: Verb, ssid: String) -> Option<Act> {
        self.asking = None;
        if self.busy.is_some() {
            return None;
        }
        let (says, act) = match verb {
            Verb::Connect => ("Connecting to", Act::Connect { ssid: ssid.clone(), password: None }),
            Verb::Disconnect => ("Disconnecting from", Act::Disconnect(ssid.clone())),
            Verb::Forget => ("Forgetting", Act::Forget(ssid.clone())),
        };
        self.busy = Some(format!("{says} {ssid}…"));
        Some(act)
    }

    /// Opens the verbs of a network, if it has any.
    pub fn ask(&mut self, ssid: &str) {
        if !self.offered(ssid).is_empty() {
            // Their letters are not typed into the search.
            self.prompt.leave_field();
            self.asking = Some(ssid.to_string());
            self.chosen = Some(ssid.to_string());
        }
    }

    /// Enter or a click on a network.
    fn pick(&mut self, at: usize) -> Option<Act> {
        let network = self.networks.get(at)?;
        let (ssid, active) = (network.ssid.clone(), network.active);
        if active {
            self.ask(&ssid);
            None
        } else {
            self.carry(Verb::Connect, ssid)
        }
    }

    /// Draws the card in `rect`. Returns what a click asks for.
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
    ) -> Option<Act> {
        let secret = self.password.is_some();
        // With a password or a network's verbs open, the list's keys do nothing: none are shown.
        let taken = secret || self.asking.is_some();
        let doing = if taken && focused && !help { Doing::Typing } else { Doing::of(&self.prompt, focused, help) };
        let typed = focused && self.prompt.takes_text();
        let beside = format!("{} in reach", self.networks.len());
        let prompt = &mut self.prompt;
        let room = hub::card(ui, rect, scale, "Networks", &beside, doing, typed, true, keys, |ui, room, font| {
            if !secret {
                prompt.search_box(ui, "networks", room, font, "Search networks…", focused);
            }
        });
        if let Some(asking) = &self.password {
            let field =
                password::Field { typed: asking.typed.chars().count(), checking: false, failed: asking.rejected };
            password::draw(ui.painter(), hub::search_rect(rect, scale), field, &Palette::default());
        }
        let pen = Pen::new(ui, scale);
        let mut act = self.head(ui, &pen, rect, focused && doing == Doing::Browsing);

        let listed = self.listed();
        if self.prompt.top {
            self.chosen = None;
        }
        // The highlight goes with its network when a new list orders them differently.
        if let Some(at) = self.chosen.as_ref().and_then(|c| listed.iter().position(|&i| &self.networks[i].ssid == c))
            && at != self.prompt.selected
        {
            (self.prompt.selected, self.prompt.reveal) = (at, true);
        }
        let before = self.prompt.selected;
        if listed.is_empty() && !self.scanning {
            let none = if self.prompt.searching() { "Nothing found" } else { "No networks" };
            let at = room.min + vec2(12.0, 18.0) * scale;
            pen.text(at, At::Left, none, 14.0, Weight::Regular, oled::DIM, room.width());
        }
        let size = ROW * unit / theme::metrics(ui.ctx()).row;
        let mut list = hub::list_ui(ui, room, "networks");
        let lit = focused && self.prompt.item;
        let networks = &self.networks;
        let mut other = None;
        let picked = items::list(&mut list, &mut self.prompt, lit, pointed, listed.len(), size, |ui, i, lit| {
            let response = row(ui, unit, lit, &networks[listed[i]]);
            if response.secondary_clicked() {
                other = Some(i);
            }
            response
        });
        if self.prompt.selected != before {
            self.chosen = listed.get(self.prompt.selected).map(|&i| self.networks[i].ssid.clone());
        }
        let wanted = std::mem::take(&mut self.wanted).then_some(self.prompt.selected).or(other);
        if self.password.is_none() {
            if let Some(&i) = wanted.and_then(|at| listed.get(at)) {
                let ssid = self.networks[i].ssid.clone();
                self.ask(&ssid);
                ui.ctx().request_repaint();
            } else if let Some(&i) = picked.and_then(|at| listed.get(at)) {
                act = self.pick(i).or(act);
                ui.ctx().request_repaint();
            }
        }
        act
    }

    /// The line over the list: the verbs of a network, or the password's network, what went wrong or what is being done;
    /// else the column's name. `keyed` while the rescan key would work.
    fn head(&mut self, ui: &mut Ui, pen: &Pen, rect: Rect, keyed: bool) -> Option<Act> {
        let u = pen.unit;
        let y = hub::head_line(rect, u);
        let (left, right) = (rect.left() + 29.0 * u, rect.right() - 17.0 * u);
        let room = right - left;
        let say = |text: &str, color| {
            pen.text(pos2(left, y), At::Left, text, 12.0, Weight::Regular, color, room);
        };
        // A little smaller than the chips elsewhere, to stay between the lines.
        let small = Pen { unit: u * 0.85, ..pen.clone() };
        if let Some(asking) = &self.password {
            let says = if asking.rejected { "Wrong password for" } else { "Password for" };
            say(&format!("{says} {}", asking.ssid), oled::INK);
            return None;
        }
        if let Some(ssid) = self.asking.clone() {
            let used = pen.text(pos2(left, y), At::Left, &ssid, 14.0, Weight::Medium, oled::INK, room * 0.5);
            let mut x = left + used + 16.0 * u;
            let offered = self.offered(&ssid);
            let mut picked = None;
            for &(verb, letter, name) in VERBS.iter().filter(|v| offered.contains(&v.0)) {
                let (clicked, width) = hub::chip(ui, &small, pos2(x, y), name, name, Some(letter), false);
                x += width + 8.0 * u;
                if clicked {
                    picked = Some(verb);
                }
            }
            return picked.and_then(|verb| self.carry(verb, ssid));
        }
        if let Some(error) = &self.error {
            say(error, ui.visuals().error_fg_color);
        } else if let Some(busy) = &self.busy {
            say(busy, oled::INK);
            return None;
        } else if self.scanning {
            say("Scanning…", oled::DIM);
            return None;
        } else {
            say("Network", oled::DIM);
        }
        if self.error.is_some() {
            return None;
        }
        let key = keyed.then_some(RESCAN);
        let width =
            small.painter.layout_no_wrap("Rescan".into(), small.font(13.0, Weight::Regular), oled::DIM).size().x
                + 28.0 * small.unit;
        let (clicked, _) = hub::chip(ui, &small, pos2(right - width, y), "rescan", "Rescan", key, false);
        if clicked { self.rescan() } else { None }
    }
}

/// One network: its name, whether it is in use or saved, a lock if it needs a password, and how strong it is.
fn row(ui: &mut Ui, unit: f32, lit: bool, n: &Network) -> egui::Response {
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW * unit), Sense::click());
    let pen = Pen::new(ui, unit);
    if lit {
        pen.plate(row, 8.0, oled::RAISE);
    }
    let y = row.center().y;
    let right = |inset: f32| pos2(row.right() - inset * unit, y);
    let left = row.left() + 12.0 * unit;
    let weight = if n.active { Weight::SemiBold } else { Weight::Regular };
    pen.text(pos2(left, y), At::Left, &n.ssid, 14.0, weight, oled::INK, row.right() - 236.0 * unit - left);
    let state = if n.active {
        "connected"
    } else if n.saved {
        "saved"
    } else {
        ""
    };
    let color = if n.active { oled::INK } else { oled::DIM };
    pen.text(right(144.0), At::Right, state, 12.0, Weight::Regular, color, row.width());
    if n.secured {
        pen.glyph(Glyph::Lock, right(124.0), 13.0, oled::DIM);
    }
    let bar = Rect::from_min_max(
        pos2(row.right() - 108.0 * unit, y - 3.0 * unit),
        pos2(row.right() - 52.0 * unit, y + 3.0 * unit),
    );
    pen.bar(bar, f32::from(n.signal) / 100.0);
    pen.text(right(12.0), At::Right, &format!("{}%", n.signal), 14.0, Weight::Regular, oled::SOFT, row.width());
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(ssid: &str, saved: bool, active: bool) -> Network {
        Network { ssid: ssid.into(), signal: 70, secured: true, saved, active }
    }

    fn listed() -> Networks {
        let mut networks = Networks::default();
        let all = vec![network("home", true, true), network("cafe", false, false), network("work", true, false)];
        networks.got(Event::Listed { networks: all, scanning: false });
        networks
    }

    fn press(networks: &mut Networks, key: Key) -> Option<Act> {
        let modifiers = Default::default();
        let event = Input::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers };
        networks.event(&event, &Keymap::default()).0
    }

    #[test]
    fn the_one_in_use_is_asked_about_and_another_joined_at_once() {
        let mut n = listed();
        assert_eq!(n.pick(0), None);
        assert_eq!(press(&mut n, Key::C), None, "it is joined already");
        assert_eq!(press(&mut n, Key::D), Some(Act::Disconnect("home".into())));
        // Nothing else is begun while that is being done.
        assert_eq!(n.pick(1), None);
        n.got(Event::Done("home".into()));
        assert_eq!(n.pick(1), Some(Act::Connect { ssid: "cafe".into(), password: None }));
        n.got(Event::Done("cafe".into()));
        n.ask("work");
        assert_eq!(press(&mut n, Key::X), Some(Act::Forget("work".into())));
        n.got(Event::Done("work".into()));
        // A new network has nothing to ask about.
        n.ask("cafe");
        assert!(n.at_rest());
    }

    #[test]
    fn a_password_takes_every_key_and_is_not_shown_in_what_is_printed() {
        let mut n = listed();
        n.got(Event::Password { ssid: "cafe".into(), rejected: false });
        for text in ["r", "J", " ", "x", "y"] {
            assert_eq!(n.event(&Input::Text(text.into()), &Keymap::default()).0, None);
        }
        press(&mut n, Key::Backspace);
        let act = press(&mut n, Key::Enter).unwrap();
        assert_eq!(act, Act::Connect { ssid: "cafe".into(), password: Some("rJ x".into()) });
        assert!(!format!("{act:?}").contains("rJ x"));
        assert!(n.at_rest());
        // Rejected: asked again, empty; Enter with nothing typed does nothing and Esc drops it.
        n.got(Event::Password { ssid: "cafe".into(), rejected: true });
        assert_eq!(press(&mut n, Key::Enter), None);
        press(&mut n, Key::Escape);
        assert!(n.at_rest() && n.prompt.takes_text());
    }

    #[test]
    fn rescan_is_a_letter_once_the_search_is_left() {
        let mut n = listed();
        assert_eq!(press(&mut n, Key::R), None, "typed");
        press(&mut n, Key::Escape);
        assert_eq!(press(&mut n, Key::R), Some(Act::Rescan));
        assert_eq!(press(&mut n, Key::R), None, "one scan at a time");
        press(&mut n, Key::S);
        assert!(n.prompt.mode != crate::prompt::Mode::Sort);
        n.got(Event::Failed("nmcli is not installed".into()));
        assert!(!n.scanning);
    }
}
