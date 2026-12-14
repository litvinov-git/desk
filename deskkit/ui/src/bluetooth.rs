//! Bluetooth devices in the apps' place: the saved ones and those a scan finds, searched, paired, connected, trusted
//! and forgotten. Enter or a click does the obvious thing to the highlighted device (pair a new one, connect a saved one,
//! open what can be done to a connected one); the options key or a right click opens that for any of them in the head.
//! What pairing asks (a PIN, a code to compare) takes the list's place until it is answered.
//!
//! This module asks ([`Act`]); the app does it and tells what came of it ([`Devices::got`]).

use crate::{
    card::{self, Card, Chip, Letter, Say},
    glyph::Glyph,
    hub::Place,
    hub::{self, At, Doing, Pen},
    input,
    keys::Keymap,
    prompt::Prompt,
    routing::Listed,
    search::fuzzy,
    system,
    theme::oled,
};
use egui::{Event as Input, Key, Rect, Ui, pos2};

pub use crate::system::DeviceKind as Kind;
use fastframe_fonts::Weight;

const ROW: f32 = 36.0;
/// The most characters of a PIN (BlueZ's limit) and of a passkey.
const PIN: usize = 16;
const PASSKEY: usize = 6;

/// The keys of the list itself, both only while its search is not being typed.
const SCAN: char = 's';
const POWER: char = 'o';
/// Answering a yes or no.
const YES: char = 'y';
const NO: char = 'n';

/// A device the adapter knows: saved, or seen by a scan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Device {
    /// What tells it from the others (its D-Bus path).
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub paired: bool,
    pub trusted: bool,
    pub connected: bool,
    /// In percent, where the device says.
    pub battery: Option<u8>,
    /// In dBm, while a scan hears it.
    pub rssi: Option<i16>,
}

impl Device {
    /// Kept by the machine: paired or trusted.
    pub fn saved(&self) -> bool {
        self.paired || self.trusted
    }

    /// The group it is listed in: connected, saved, new.
    fn group(&self) -> u8 {
        match (self.connected, self.saved()) {
            (true, _) => 0,
            (_, true) => 1,
            _ => 2,
        }
    }
}

/// The machine's adapter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Adapter {
    /// There is none.
    #[default]
    Missing,
    /// BlueZ does not run.
    NoService,
    /// The radio is blocked (rfkill); `hard` by a switch that software cannot undo.
    Blocked {
        hard: bool,
    },
    Off,
    On,
}

/// What pairing asks of the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    /// Type the device's PIN.
    Pin,
    /// Type the number the device shows.
    Passkey,
    /// Does the device show this number?
    Confirm(u32),
    /// Type `code` on the device; `typed` of its characters have been, where the device says.
    Show { code: String, typed: Option<u16> },
    /// May it pair?
    Allow,
    /// May it use this service?
    Service(String),
}

/// A question of pairing, to be answered by its `id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub id: u32,
    /// The device's [`Device::id`].
    pub device: String,
    /// Its name, which it may not be listed under yet.
    pub name: String,
    pub asked: Asked,
}

/// The answer to a [`Question`].
#[derive(Clone, PartialEq, Eq)]
pub enum Reply {
    Yes,
    No,
    Pin(String),
    Passkey(u32),
}

impl std::fmt::Debug for Reply {
    /// Never the code.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Yes => "Yes",
            Self::No => "No",
            Self::Pin(_) => "Pin",
            Self::Passkey(_) => "Passkey",
        })
    }
}

/// What the machine reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The adapter and its devices, in any order; `scanning` while a scan of ours looks for more.
    Listed { adapter: Adapter, scanning: bool, devices: Vec<Device> },
    /// What was asked succeeded, or was called off; a newer list follows.
    Done,
    /// What was asked failed: one line to show.
    Failed(String),
    /// Pairing asks something; the same `id` again replaces what it asked.
    Ask(Question),
    /// The question of this id is no longer asked.
    Unask(u32),
}

/// What is to be done. Devices are named by their [`Device::id`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Look for new devices, or stop looking.
    Scan(bool),
    /// Turn the adapter on or off.
    Power(bool),
    /// Pair, trust and connect.
    Pair(String),
    CancelPairing(String),
    Connect(String),
    Disconnect(String),
    Trust(String, bool),
    /// Remove it: unpaired, no longer trusted, gone from the list.
    Forget(String),
    Answer {
        id: u32,
        reply: Reply,
    },
}

/// What can be done to a device from its head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Pair,
    Connect,
    Disconnect,
    Trust,
    Forget,
}

/// The letters of the verbs, and their names. None of them moves.
pub(crate) const VERBS: [(Verb, char, &str); 5] = [
    (Verb::Pair, 'p', "Pair"),
    (Verb::Connect, 'c', "Connect"),
    (Verb::Disconnect, 'd', "Disconnect"),
    (Verb::Trust, 't', "Trust"),
    (Verb::Forget, 'x', "Forget"),
];

/// What can be done to `device`; nothing that needs the radio while it is off.
fn verbs(device: &Device, on: bool) -> Vec<Verb> {
    let mut verbs = match device.group() {
        0 => vec![Verb::Disconnect, Verb::Trust, Verb::Forget],
        1 => vec![Verb::Connect, Verb::Trust, Verb::Forget],
        _ => vec![Verb::Pair, Verb::Connect],
    };
    verbs.retain(|v| on || matches!(v, Verb::Trust | Verb::Forget));
    verbs
}

/// The head's line while something is being done.
struct Busy {
    says: String,
    /// The device being paired: that can be called off.
    pairing: Option<String>,
}

/// What a chip at the end of the head does.
#[derive(Clone, Copy)]
enum Head {
    Scan,
    Power,
    Cancel,
}

/// What is open over the list.
enum Open {
    /// The verbs of this device.
    Verbs(String),
    /// Whether to forget this device.
    Forget(String),
}

/// The list and its state.
pub struct Devices {
    pub prompt: Prompt,
    adapter: Adapter,
    devices: Vec<Device>,
    scanning: bool,
    /// Nothing has been reported yet.
    listing: bool,
    busy: Option<Busy>,
    open: Option<Open>,
    question: Option<Question>,
    /// What has been typed for the question.
    typed: String,
    /// What went wrong, until the next key.
    error: Option<String>,
    /// The device the highlight is on.
    chosen: Option<String>,
    /// The verbs of the highlighted device were asked for.
    wanted: bool,
}

impl Default for Devices {
    /// The search open, the first device highlighted, the list awaited.
    fn default() -> Self {
        let mut prompt = Prompt::lit();
        prompt.top = true;
        Self {
            prompt,
            adapter: Adapter::Missing,
            devices: Vec::new(),
            scanning: false,
            listing: true,
            busy: None,
            open: None,
            question: None,
            typed: String::new(),
            error: None,
            chosen: None,
            wanted: false,
        }
    }
}

impl Devices {
    /// A question of pairing is open: every key is its.
    pub fn asking(&self) -> bool {
        self.question.is_some()
    }

    /// Nothing is open over the list and nothing to call off: Esc with nothing searched for leaves the list.
    pub fn at_rest(&self) -> bool {
        self.question.is_none() && self.open.is_none() && self.busy.as_ref().is_none_or(|b| b.pairing.is_none())
    }

    /// Closes the verbs, as when the focus leaves. A question stays: the pairing still waits for it.
    pub fn leave(&mut self) {
        self.open = None;
    }

    /// Takes in what the machine reported.
    pub fn got(&mut self, event: Event) {
        match event {
            Event::Listed { adapter, scanning, mut devices } => {
                devices.sort_by_cached_key(|d| (d.group(), d.name.to_lowercase(), d.id.clone()));
                (self.adapter, self.scanning, self.devices) = (adapter, scanning, devices);
                self.listing = false;
                // What was open is of a device that has gone.
                if let Some(Open::Verbs(id) | Open::Forget(id)) = &self.open
                    && self.device(id).is_none()
                {
                    self.open = None;
                }
            }
            Event::Done => (self.busy, self.question) = (None, None),
            Event::Failed(error) => {
                (self.busy, self.question, self.listing) = (None, None, false);
                self.error = Some(error);
            }
            Event::Ask(question) => {
                let again = self.question.as_ref().is_some_and(|q| q.id == question.id);
                if !again {
                    self.typed.clear();
                    self.open = None;
                    // What is typed now is the answer's, not the search's.
                    self.prompt.leave_field();
                }
                self.question = Some(question);
            }
            Event::Unask(id) => {
                if self.question.as_ref().is_some_and(|q| q.id == id) {
                    self.question = None;
                }
            }
        }
    }

    /// The devices listed, as positions in the list: all of them, or the search's matches, best first.
    pub fn listed(&self) -> Vec<usize> {
        if !self.prompt.searching() {
            return (0..self.devices.len()).collect();
        }
        fuzzy(self.devices.iter().map(|d| d.name.as_str()), &self.prompt.query)
    }

    fn device(&self, id: &str) -> Option<&Device> {
        self.devices.iter().find(|d| d.id == id)
    }

    fn name(&self, id: &str) -> String {
        self.device(id).map_or_else(|| "device".to_string(), |d| d.name.clone())
    }

    fn offered(&self, id: &str) -> Vec<Verb> {
        self.device(id).map(|d| verbs(d, self.adapter == Adapter::On)).unwrap_or_default()
    }

    /// A key while the list has the focus. Returns what is to be done, and whether the keybinds list was asked for.
    pub fn event(&mut self, event: &Input, keys: &Keymap) -> (Option<Act>, bool) {
        if self.question.is_some() {
            return (self.answer_key(event), false);
        }
        if matches!(event, Input::Key { pressed: true, .. }) {
            self.error = None;
        }
        // A held key does not go on to choose, let alone to confirm.
        let letter = input::typed(event).filter(|_| !matches!(event, Input::Key { repeat: true, .. }));
        if let Some(Open::Verbs(id) | Open::Forget(id)) = &self.open {
            let id = id.clone();
            let offered = self.offered(&id);
            // `None` is the second press that forgets.
            let picks = match self.open {
                Some(Open::Forget(_)) => |c, _: &[Verb]| (c == 'x').then_some(None),
                _ => |c, offered: &[Verb]| VERBS.iter().find(|v| v.1 == c && offered.contains(&v.0)).map(|v| Some(v.0)),
            };
            match card::letter(keys, event, &self.prompt, |c| picks(c, &offered)) {
                Letter::Pick(None) => return (self.forget(id), false),
                Letter::Pick(Some(verb)) => return (self.carry(verb, id), false),
                Letter::Close => {
                    self.open = None;
                    return (None, false);
                }
                Letter::Move => self.open = None,
                Letter::Stay => return (None, false),
            }
        }
        if input::plain(event, Key::Escape)
            && let Some(id) = self.busy.as_ref().and_then(|b| b.pairing.clone())
        {
            return (Some(Act::CancelPairing(id)), false);
        }
        if !self.prompt.takes_text() {
            match letter {
                Some(SCAN) => return (self.scan(), false),
                Some(POWER) => return (self.power(), false),
                _ => {}
            }
        }
        match hub::unsorted_event(keys, event, &mut self.prompt) {
            Listed::Help => return (None, true),
            Listed::Options => self.wanted = self.prompt.item,
            Listed::Done | Listed::Sort(_) => {}
        }
        (None, false)
    }

    fn answer_key(&mut self, event: &Input) -> Option<Act> {
        let question = self.question.as_ref()?;
        let (most, digits) = match question.asked {
            Asked::Pin => (PIN, false),
            Asked::Passkey => (PASSKEY, true),
            Asked::Show { .. } => {
                let device = question.device.clone();
                return input::plain(event, Key::Escape).then(|| self.call_off(device));
            }
            Asked::Confirm(_) | Asked::Allow | Asked::Service(_) => {
                // Enter answers nothing: it may be the one that began the pairing, pressed again.
                if matches!(event, Input::Key { repeat: true, .. }) {
                    return None;
                }
                let yes = match input::typed(event) {
                    Some(YES) => true,
                    Some(NO) => false,
                    _ if input::plain(event, Key::Escape) => false,
                    _ => return None,
                };
                return self.answer(if yes { Reply::Yes } else { Reply::No });
            }
        };
        match event {
            Input::Text(text) => {
                let room = most.saturating_sub(self.typed.chars().count());
                let fits = |c: &char| if digits { c.is_ascii_digit() } else { !c.is_control() };
                self.typed.extend(text.chars().filter(fits).take(room));
            }
            _ if input::erase(event, &mut self.typed) => {}
            _ if input::plain(event, Key::Escape) => return self.answer(Reply::No),
            _ if input::plain(event, Key::Enter) && !self.typed.is_empty() => {
                let reply =
                    if digits { Reply::Passkey(self.typed.parse().ok()?) } else { Reply::Pin(self.typed.clone()) };
                return self.answer(reply);
            }
            _ => {}
        }
        None
    }

    /// Answers the question and puts it away.
    pub fn answer(&mut self, reply: Reply) -> Option<Act> {
        let question = self.question.take()?;
        self.typed.clear();
        Some(Act::Answer { id: question.id, reply })
    }

    fn call_off(&mut self, device: String) -> Act {
        self.question = None;
        Act::CancelPairing(device)
    }

    fn scan(&mut self) -> Option<Act> {
        (self.adapter == Adapter::On && self.busy.is_none()).then(|| {
            self.scanning = !self.scanning;
            Act::Scan(self.scanning)
        })
    }

    fn power(&mut self) -> Option<Act> {
        if self.busy.is_some() {
            return None;
        }
        let on = match self.adapter {
            Adapter::Off | Adapter::Blocked { hard: false } => true,
            Adapter::On => false,
            _ => return None,
        };
        let says = if on { "Turning Bluetooth on…" } else { "Turning Bluetooth off…" };
        self.busy = Some(Busy { says: says.into(), pairing: None });
        Some(Act::Power(on))
    }

    /// Does `verb` to the device, as its letter or chip does, unless something is still being done. Forgetting is only
    /// asked about: it takes a second press.
    pub fn carry(&mut self, verb: Verb, id: String) -> Option<Act> {
        match verb {
            Verb::Forget => {
                self.prompt.leave_field();
                self.open = Some(Open::Forget(id));
                return None;
            }
            // Its verbs stay: the chip shows how it is now.
            Verb::Trust => {
                let trusted = self.device(&id)?.trusted;
                return Some(Act::Trust(id, !trusted));
            }
            _ => {}
        }
        self.open = None;
        if self.busy.is_some() {
            return None;
        }
        let name = self.name(&id);
        let (says, act) = match verb {
            Verb::Pair => (format!("Pairing with {name}…"), Act::Pair(id.clone())),
            Verb::Connect => (format!("Connecting to {name}…"), Act::Connect(id.clone())),
            Verb::Disconnect => (format!("Disconnecting {name}…"), Act::Disconnect(id.clone())),
            Verb::Trust | Verb::Forget => return None,
        };
        self.busy = Some(Busy { says, pairing: (verb == Verb::Pair).then_some(id) });
        Some(act)
    }

    fn forget(&mut self, id: String) -> Option<Act> {
        self.open = None;
        if self.busy.is_some() {
            return None;
        }
        self.busy = Some(Busy { says: format!("Forgetting {}…", self.name(&id)), pairing: None });
        Some(Act::Forget(id))
    }

    /// Opens the verbs of a device, if it has any.
    pub fn ask(&mut self, id: &str) {
        if !self.offered(id).is_empty() {
            // Their letters are not typed into the search.
            self.prompt.leave_field();
            self.open = Some(Open::Verbs(id.to_string()));
            self.chosen = Some(id.to_string());
        }
    }

    /// Enter or a click on a device.
    fn pick(&mut self, at: usize) -> Option<Act> {
        let device = self.devices.get(at)?;
        let (id, group) = (device.id.clone(), device.group());
        if group == 0 {
            self.ask(&id);
            return None;
        }
        match self.adapter {
            Adapter::On => self.carry(if group == 1 { Verb::Connect } else { Verb::Pair }, id),
            _ => {
                self.error = Some("Turn Bluetooth on first".into());
                None
            }
        }
    }

    /// Draws the card in `rect`. Returns what a click asks for.
    pub fn show(&mut self, ui: &mut Ui, place: Place) -> Option<Act> {
        let code = self.question.as_ref().is_some_and(|q| matches!(q.asked, Asked::Pin | Asked::Passkey));
        let count = if self.adapter == Adapter::On { self.devices.len() } else { 0 };
        let hint = hub::search_hint(count, "device", "devices");
        // With a question or a device's verbs open, the list's keys do nothing: none are shown.
        let taken = self.question.is_some() || self.open.is_some();
        let card = Card { taken, covered: code, ..Card::new("bluetooth", &hint) };
        let (room, doing) = card.show(ui, &place, &mut self.prompt);
        let Place { rect, scale, unit, focused, pointed, .. } = place;
        let pen = Pen::new(ui, scale);
        if let Some(question) = self.question.clone() {
            if code {
                self.code_field(&pen, rect);
            }
            return self.head(ui, &pen, rect, false).or(self.question_panel(ui, &pen, room, &question));
        }
        let mut act = self.head(ui, &pen, rect, focused && doing == Doing::Browsing);

        let listed = self.listed();
        // The highlight goes with its device when a new list orders them differently.
        self.prompt.keep_on(&mut self.chosen, |c| listed.iter().position(|&i| &self.devices[i].id == c));
        if listed.is_empty() {
            let none = match self.adapter {
                _ if self.listing => "",
                Adapter::Missing => "No Bluetooth adapter",
                Adapter::NoService => "The Bluetooth service is not running",
                _ if self.prompt.searching() => "Nothing found",
                _ if self.scanning => "No devices yet",
                _ => "No devices",
            };
            hub::nothing(&pen, room, none);
        }
        let devices = &self.devices;
        let mut other = None;
        let len = listed.len();
        let picked = card::list(ui, room, "bluetooth", &mut self.prompt, focused, pointed, len, ROW * unit, {
            |ui, i, lit| {
                let response = row(ui, unit, lit, &devices[listed[i]]);
                if response.secondary_clicked() {
                    other = Some(i);
                }
                response
            }
        });
        self.chosen = listed.get(self.prompt.selected).map(|&i| self.devices[i].id.clone());
        let wanted = std::mem::take(&mut self.wanted).then_some(self.prompt.selected).or(other);
        if let Some(&i) = wanted.and_then(|at| listed.get(at)) {
            let id = self.devices[i].id.clone();
            self.ask(&id);
            ui.ctx().request_repaint();
        } else if let Some(&i) = picked.and_then(|at| listed.get(at)) {
            act = self.pick(i).or(act);
            ui.ctx().request_repaint();
        }
        act
    }

    /// The line over the list: the verbs of a device, the question whether to forget one, what went wrong or is being
    /// done, else the column's name; with what turns the scan and the adapter on and off at its end.
    fn head(&mut self, ui: &mut Ui, pen: &Pen, rect: Rect, keyed: bool) -> Option<Act> {
        if let Some(question) = &self.question {
            let says = format!("Pairing with {}", question.name);
            Say::Plain(&says).show(ui, pen, rect, card::width(pen, rect));
            return None;
        }
        match &self.open {
            Some(Open::Verbs(id)) => {
                let id = id.clone();
                let offered = self.offered(&id);
                let trusted = self.device(&id).is_some_and(|d| d.trusted);
                let chips: Vec<_> = VERBS
                    .iter()
                    .filter(|v| offered.contains(&v.0))
                    .map(|&(verb, key, name)| Chip::new(verb, name).key(key).on(verb == Verb::Trust && trusted))
                    .collect();
                let picked = card::verbs(ui, pen, rect, &self.name(&id), "", &chips);
                return picked.and_then(|verb| self.carry(verb, id));
            }
            Some(Open::Forget(id)) => {
                let id = id.clone();
                let says = format!("Forget {}?", self.name(&id));
                return match card::confirm(ui, pen, rect, &says, ("Forget", Some('x')), ("Cancel", None)) {
                    Some(true) => self.forget(id),
                    Some(false) => {
                        self.open = None;
                        None
                    }
                    None => None,
                };
            }
            None => {}
        }

        // The chips at the end. The power's says whether the adapter is on, filled while it is; a click or its key turns
        // it over.
        let pairing = self.busy.as_ref().and_then(|b| b.pairing.clone());
        let mut chips = Vec::new();
        if pairing.is_some() {
            chips.push(Chip::new(Head::Cancel, "Cancel"));
        } else {
            if self.adapter == Adapter::On {
                chips.push(Chip::new(Head::Scan, "Scan").key(keyed.then_some(SCAN)).on(self.scanning));
            }
            let power = match self.adapter {
                Adapter::On => Some(("On", true)),
                Adapter::Off | Adapter::Blocked { hard: false } => Some(("Off", false)),
                _ => None,
            };
            if let Some((name, on)) = power {
                chips.push(Chip::new(Head::Power, name).key(keyed.then_some(POWER)).on(on));
            }
        }
        let say = match (&self.error, &self.busy) {
            (Some(error), _) => Say::Error(error),
            (None, Some(busy)) => Say::Plain(&busy.says),
            _ if self.listing => Say::Quiet("Listing…"),
            _ => match self.adapter {
                Adapter::Off => Say::Plain("Bluetooth is off"),
                Adapter::Blocked { hard: false } => Say::Plain("Blocked (rfkill)"),
                Adapter::Blocked { hard: true } => Say::Plain("Blocked by a hardware switch"),
                _ if self.scanning => Say::Quiet("Scanning…"),
                _ => Say::Quiet("Device"),
            },
        };
        say.show(ui, pen, rect, card::width(pen, rect) - card::chips_width(pen, &chips) - 12.0 * pen.unit);
        match card::chips_end(ui, pen, rect, &chips)? {
            Head::Cancel => pairing.map(Act::CancelPairing),
            Head::Power => self.power(),
            Head::Scan => self.scan(),
        }
    }

    /// The PIN or number being typed, in the search's place.
    fn code_field(&self, pen: &Pen, rect: Rect) {
        let u = pen.unit;
        let area = hub::search_rect(rect, u);
        // Over the card's search box and its glass.
        pen.plate(area, 10.0, oled::RAISE);
        pen.border(area, 10.0, oled::ACCENT);
        let at = pos2(area.left() + 16.0 * u, area.center().y);
        if self.typed.is_empty() {
            let hint = match self.question.as_ref().map(|q| &q.asked) {
                Some(Asked::Passkey) => "Passkey",
                _ => "PIN",
            };
            pen.text(at, At::Left, hint, 14.0, Weight::Regular, oled::DIM, area.width() - 32.0 * u);
        } else {
            let width = pen.text(at, At::Left, &self.typed, 16.0, Weight::Medium, oled::INK, area.width() - 32.0 * u);
            let x = at.x + width + 2.0 * u;
            pen.line(pos2(x, at.y - 9.0 * u), pos2(x, at.y + 9.0 * u));
        }
    }

    /// The question, where the list was.
    fn question_panel(&mut self, ui: &mut Ui, pen: &Pen, room: Rect, question: &Question) -> Option<Act> {
        let u = pen.unit;
        let (x, width) = (room.center().x, room.width() - 24.0 * u);
        let line = |y: f32, text: &str, size: f32, weight: Weight, color| {
            pen.text(pos2(x, room.top() + y * u), At::Center, text, size, weight, color, width);
        };
        let name = &question.name;
        let (title, code, note) = match &question.asked {
            Asked::Pin => (format!("Type the PIN of {name}"), None, "Often 0000 or 1234".to_string()),
            Asked::Passkey => (format!("Type the number {name} shows"), None, String::new()),
            Asked::Confirm(number) => {
                (format!("Does {name} show this number?"), Some(spaced(&format!("{number:06}"))), String::new())
            }
            Asked::Show { code, typed } => {
                let typed = typed.filter(|&n| n > 0).map(|n| format!(" ({n} typed)")).unwrap_or_default();
                (format!("Type this on {name}"), Some(spaced(code)), format!("Then press Enter there{typed}"))
            }
            Asked::Allow => (format!("Allow {name} to pair?"), None, String::new()),
            Asked::Service(service) => (format!("Allow {name} to connect?"), None, format!("Service {service}")),
        };
        line(24.0, &title, 14.0, Weight::Medium, oled::INK);
        if let Some(code) = &code {
            line(64.0, code, 34.0, Weight::SemiBold, oled::INK);
        }
        line(if code.is_some() { 100.0 } else { 52.0 }, &note, 12.5, Weight::Regular, oled::DIM);
        let chips = match question.asked {
            Asked::Confirm(_) | Asked::Allow | Asked::Service(_) => {
                vec![Chip::new(true, "Yes").key(YES), Chip::new(false, "No").key(NO)]
            }
            _ => vec![Chip::new(false, "Cancel")],
        };
        let left = x - card::chips_width(pen, &chips) / 2.0;
        let y = room.top() + if code.is_some() { 132.0 } else { 88.0 } * u;
        match (card::chips(ui, pen, pos2(left, y), &chips)?, &question.asked) {
            (true, _) => self.answer(Reply::Yes),
            (false, Asked::Show { .. }) => Some(self.call_off(question.device.clone())),
            (false, _) => self.answer(Reply::No),
        }
    }
}

/// A code in threes, to be read and compared.
fn spaced(code: &str) -> String {
    if code.len() != 6 || !code.is_ascii() {
        return code.to_string();
    }
    format!("{} {}", &code[..3], &code[3..])
}

/// One device: what it is, its name, whether it is connected, saved or new, and its battery or how well a scan hears it.
fn row(ui: &mut Ui, unit: f32, lit: bool, d: &Device) -> egui::Response {
    let (row, response, pen) = card::row(ui, unit, ROW, lit);
    let y = row.center().y;
    let right = |inset: f32| pos2(row.right() - inset * unit, y);
    pen.glyph(d.kind.glyph(), pos2(row.left() + 22.0 * unit, y), 16.0, if d.connected { oled::INK } else { oled::DIM });
    let left = row.left() + 42.0 * unit;
    let weight = if d.connected { Weight::SemiBold } else { Weight::Regular };
    pen.text(pos2(left, y), At::Left, &d.name, 14.0, weight, oled::INK, row.right() - 196.0 * unit - left);
    let state = match d.group() {
        0 => "connected",
        1 => "saved",
        _ => "new",
    };
    let color = if d.connected { oled::INK } else { oled::DIM };
    pen.text(right(112.0), At::Right, state, 12.0, Weight::Regular, color, row.width());
    if let Some(battery) = d.battery {
        let color = card::battery_color(battery <= system::LOW, oled::SOFT);
        pen.glyph(Glyph::Battery(battery), right(70.0), 17.0, color);
        pen.text(right(12.0), At::Right, &format!("{battery}%"), 14.0, Weight::Regular, color, row.width());
    } else if let Some(rssi) = d.rssi.filter(|_| !d.connected) {
        let bar = Rect::from_min_max(
            pos2(row.right() - 68.0 * unit, y - 3.0 * unit),
            pos2(row.right() - 12.0 * unit, y + 3.0 * unit),
        );
        // -90 dBm is barely heard, -40 is next to the adapter.
        pen.bar(bar, (f32::from(rssi) + 90.0) / 50.0);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, paired: bool, connected: bool) -> Device {
        Device { id: id.into(), name: id.into(), paired, trusted: paired, connected, ..Device::default() }
    }

    fn listed() -> Devices {
        let mut devices = Devices::default();
        let all = vec![device("mouse", false, false), device("keys", true, false), device("buds", true, true)];
        devices.got(Event::Listed { adapter: Adapter::On, scanning: false, devices: all });
        devices
    }

    fn key(key: Key, repeat: bool) -> Input {
        let modifiers = Default::default();
        Input::Key { key, physical_key: Some(key), pressed: true, repeat, modifiers }
    }

    fn press(devices: &mut Devices, k: Key) -> Option<Act> {
        devices.event(&key(k, false), &Keymap::default()).0
    }

    fn question(asked: Asked) -> Event {
        Event::Ask(Question { id: 7, device: "mouse".into(), name: "mouse".into(), asked })
    }

    #[test]
    fn connected_saved_and_new_are_listed_in_that_order_and_picked_each_its_way() {
        let mut d = listed();
        assert_eq!(d.devices.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), ["buds", "keys", "mouse"]);
        assert_eq!(d.pick(0), None, "a connected one opens its verbs");
        assert!(!d.at_rest());
        assert_eq!(press(&mut d, Key::D), Some(Act::Disconnect("buds".into())));
        assert_eq!(d.pick(1), None, "one thing at a time");
        d.got(Event::Done);
        assert_eq!(d.pick(1), Some(Act::Connect("keys".into())));
        d.got(Event::Done);
        assert_eq!(d.pick(2), Some(Act::Pair("mouse".into())));
        assert!(!d.at_rest(), "Esc calls the pairing off");
        assert_eq!(press(&mut d, Key::Escape), Some(Act::CancelPairing("mouse".into())));
        d.got(Event::Done);
        assert!(d.at_rest());
    }

    #[test]
    fn forgetting_takes_two_presses_and_not_a_held_key() {
        let mut d = listed();
        d.ask("keys");
        assert_eq!(press(&mut d, Key::X), None);
        assert_eq!(d.event(&key(Key::X, true), &Keymap::default()).0, None);
        assert_eq!(press(&mut d, Key::Enter), None);
        press(&mut d, Key::Escape);
        assert!(d.at_rest());
        d.ask("keys");
        press(&mut d, Key::X);
        assert_eq!(press(&mut d, Key::X), Some(Act::Forget("keys".into())));
    }

    #[test]
    fn trust_toggles_and_leaves_the_verbs_open() {
        let mut d = listed();
        d.ask("keys");
        assert_eq!(press(&mut d, Key::T), Some(Act::Trust("keys".into(), false)));
        assert!(!d.at_rest());
        // A new device has nothing to forget.
        d.ask("mouse");
        assert_eq!(press(&mut d, Key::X), None);
        assert!(matches!(d.open, Some(Open::Verbs(_))));
    }

    #[test]
    fn scan_and_power_are_letters_once_the_search_is_left() {
        let mut d = listed();
        press(&mut d, Key::F);
        assert_eq!(press(&mut d, Key::S), None, "typed");
        press(&mut d, Key::Escape);
        assert_eq!(press(&mut d, Key::S), Some(Act::Scan(true)));
        assert_eq!(press(&mut d, Key::S), Some(Act::Scan(false)));
        assert_eq!(press(&mut d, Key::O), Some(Act::Power(false)));
        assert_eq!(press(&mut d, Key::O), None);
        d.got(Event::Done);
        d.got(Event::Listed { adapter: Adapter::Off, scanning: false, devices: vec![device("keys", true, false)] });
        assert_eq!(press(&mut d, Key::S), None);
        assert_eq!(d.pick(0), None);
        assert_eq!(d.error.as_deref(), Some("Turn Bluetooth on first"));
        assert_eq!(press(&mut d, Key::O), Some(Act::Power(true)));
        d.got(Event::Done);
        d.got(Event::Listed { adapter: Adapter::Blocked { hard: true }, scanning: false, devices: Vec::new() });
        assert_eq!(press(&mut d, Key::O), None, "a hardware switch");
    }

    #[test]
    fn a_number_is_confirmed_by_y_and_never_by_enter() {
        let mut d = listed();
        d.got(question(Asked::Confirm(42)));
        assert!(d.asking() && !d.at_rest());
        assert_eq!(press(&mut d, Key::Enter), None);
        assert_eq!(d.event(&key(Key::Y, true), &Keymap::default()).0, None);
        assert_eq!(press(&mut d, Key::Y), Some(Act::Answer { id: 7, reply: Reply::Yes }));
        d.got(question(Asked::Allow));
        assert_eq!(press(&mut d, Key::Escape), Some(Act::Answer { id: 7, reply: Reply::No }));
    }

    #[test]
    fn a_pin_and_a_passkey_are_typed_and_not_printed() {
        let mut d = listed();
        d.got(question(Asked::Passkey));
        for text in ["1", "a", "2", " ", "34567890"] {
            assert_eq!(d.event(&Input::Text(text.into()), &Keymap::default()).0, None);
        }
        press(&mut d, Key::Backspace);
        assert_eq!(press(&mut d, Key::Enter), Some(Act::Answer { id: 7, reply: Reply::Passkey(12345) }));
        d.got(question(Asked::Pin));
        assert_eq!(press(&mut d, Key::Enter), None, "nothing typed");
        d.event(&Input::Text("s3cret".into()), &Keymap::default());
        let act = press(&mut d, Key::Enter).unwrap();
        assert!(!format!("{act:?}").contains("s3cret"));
        assert_eq!(act, Act::Answer { id: 7, reply: Reply::Pin("s3cret".into()) });
    }

    #[test]
    fn a_shown_code_is_called_off_with_esc_and_a_question_taken_back_goes() {
        let mut d = listed();
        d.got(question(Asked::Show { code: "123456".into(), typed: None }));
        assert_eq!(press(&mut d, Key::Y), None);
        assert_eq!(press(&mut d, Key::Escape), Some(Act::CancelPairing("mouse".into())));
        d.got(question(Asked::Allow));
        d.got(Event::Unask(3));
        assert!(d.asking());
        d.got(Event::Unask(7));
        assert!(!d.asking());
        assert_eq!(press(&mut d, Key::Y), None);
    }
}
