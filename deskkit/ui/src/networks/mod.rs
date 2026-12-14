//! The network in the apps' place, three lists and a form.
//!
//! - Wi-Fi: the networks in reach, searched. Enter or a click joins the highlighted one, or, on the one in use, opens
//!   what can be done to it in the head, as a process's actions; the options key or a right click opens that for any.
//! - Saved: every saved connection.
//! - Links: the switches, the devices and the VPNs.
//! - A connection's settings, edited in place (`fields`), also those of one about to be made.
//!
//! A password is asked for in the search's place, shown as dots.
//!
//! This module asks ([`Act`]); the app does it and tells what came of it ([`Networks::got`]).

mod form;
mod model;
mod view;

pub use model::{
    Act, Connectivity, Device, Event, Field, Ip, IpField, Kind, Network, Overview, Profile, Saved, Target,
};

use crate::{
    card::{self, Letter},
    fields::Secret,
    input::{self, Pressed},
    keys::Keymap,
    nav::Direction,
    prompt::{Mode, Prompt},
    routing,
    search::fuzzy,
};
use egui::{Event as Input, Key};
use form::Form;

/// The key that scans again.
const RESCAN: char = 'r';
/// The key that makes a new connection.
const ADD: char = 'a';
/// The key that switches the radio on while it is off.
const ON: char = 'o';
/// The key that gives up what is being connected.
const CANCEL: char = 'c';

/// Which list is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Wifi,
    Saved,
    Links,
}

impl View {
    const ALL: [(Self, &str); 3] = [(Self::Wifi, "Wi-Fi"), (Self::Saved, "Saved"), (Self::Links, "Links")];

    fn next(self) -> Self {
        match self {
            Self::Wifi => Self::Saved,
            Self::Saved => Self::Links,
            Self::Links => Self::Wifi,
        }
    }

    fn previous(self) -> Self {
        self.next().next()
    }
}

/// A row of one of the lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// By its name.
    Network(String),
    /// By uuid.
    Saved(String),
    RadioSwitch,
    NetworkingSwitch,
    /// By the interface's name.
    Device(String),
    /// A network that could not be joined.
    Refused(String),
}

/// What can be done to an item from the head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Connect,
    Disconnect,
    Edit,
    Forget,
    Retry,
    /// Retry without giving up.
    Wait,
}

/// The letters of the verbs, and their names. None of them moves.
pub(crate) const VERBS: [(Verb, char, &str); 6] = [
    (Verb::Connect, 'c', "Connect"),
    (Verb::Disconnect, 'd', "Disconnect"),
    (Verb::Retry, 'r', "Retry"),
    (Verb::Wait, 'w', "Wait"),
    (Verb::Edit, 'e', "Edit"),
    (Verb::Forget, 'x', "Forget"),
];

/// The password being typed.
struct Asking {
    ssid: String,
    rejected: bool,
    typed: String,
}

impl Drop for Asking {
    fn drop(&mut self) {
        drop(Secret::new(std::mem::take(&mut self.typed)));
    }
}

/// Something being done.
struct Busy {
    says: String,
    /// It can be given up.
    cancel: bool,
    /// What is connected once the settings are saved.
    then: Option<String>,
}

/// The lists, the form and their state.
pub struct Networks {
    /// The list's highlight and search.
    pub prompt: Prompt,
    view: View,
    networks: Vec<Network>,
    overview: Overview,
    /// A list is on its way.
    scanning: bool,
    busy: Option<Busy>,
    /// The verbs of this are open, or with `true` the question whether to forget it.
    asking: Option<(Item, bool)>,
    password: Option<Asking>,
    form: Option<Box<Form>>,
    /// What went wrong, until the next key.
    error: Option<String>,
    /// The item the highlight was put on.
    chosen: Option<Item>,
    /// The verbs of the highlighted item were asked for.
    wanted: bool,
    /// A list of networks has come, and with it whether the search stays open.
    settled: bool,
}

/// A list's prompt: the search open and being typed, the first item highlighted.
fn fresh() -> Prompt {
    let mut prompt = Prompt::lit();
    prompt.open_search();
    prompt.top = true;
    prompt
}

impl Default for Networks {
    /// The Wi-Fi networks, awaited.
    fn default() -> Self {
        Self {
            prompt: fresh(),
            view: View::Wifi,
            networks: Vec::new(),
            overview: Overview::default(),
            scanning: true,
            busy: None,
            asking: None,
            password: None,
            form: None,
            error: None,
            chosen: None,
            wanted: false,
            settled: false,
        }
    }
}

impl Networks {
    /// A password or a field is being typed: every key is its.
    pub fn typing(&self) -> bool {
        self.password.is_some() || self.form.as_ref().is_some_and(|f| f.fields.typing())
    }

    /// Nothing is open over the first list: Esc with nothing searched for leaves.
    pub fn at_rest(&self) -> bool {
        self.password.is_none() && self.asking.is_none() && self.form.is_none() && self.view == View::Wifi
    }

    /// The highlight and search of what is shown.
    pub fn shown_prompt(&self) -> &Prompt {
        self.form.as_ref().map_or(&self.prompt, |f| &f.fields.prompt)
    }

    /// Closes what is open over the list, as when the focus leaves; what was typed of a password or a field is dropped.
    pub fn leave(&mut self) {
        self.asking = None;
        if let Some(form) = &mut self.form {
            form.fields.cancel();
        }
        if self.password.take().is_some() {
            self.prompt.open_search();
        }
    }

    /// Shift with a motion: the list before or after this one. Says whether there was nothing open that keeps the key.
    pub fn panel(&mut self, way: Direction) -> bool {
        if !(self.password.is_none() && self.asking.is_none() && self.form.is_none()) {
            return false;
        }
        self.switch(if way.is_backward() { self.view.previous() } else { self.view.next() });
        true
    }

    /// Takes in what the machine reported.
    pub fn got(&mut self, event: Event) {
        match event {
            Event::Listed { networks, scanning } => {
                (self.networks, self.scanning) = (networks, scanning);
                // The search is for finding a network to join: with one joined, the keys are the list's.
                let first = !self.settled && !self.networks.is_empty();
                self.settled |= first;
                if first
                    && self.networks.iter().any(|n| n.active)
                    && self.view == View::Wifi
                    && self.prompt.query.is_empty()
                {
                    self.prompt.close_search();
                }
            }
            Event::Overview(overview) => self.overview = overview,
            Event::Done(_) => self.busy = None,
            Event::Password { ssid, rejected } => {
                (self.busy, self.asking, self.form) = (None, None, None);
                self.prompt.leave_field();
                self.password = Some(Asking { ssid, rejected, typed: String::with_capacity(128) });
            }
            Event::Refused { ssid, error } => {
                (self.busy, self.form) = (None, None);
                self.prompt.leave_field();
                self.asking = Some((Item::Refused(ssid), false));
                self.error = Some(error);
            }
            Event::Edit(profile) => {
                (self.busy, self.asking) = (None, None);
                self.prompt.leave_field();
                self.form = Some(Box::new(Form::new(*profile)));
            }
            Event::Saved => {
                self.form = None;
                self.busy = self.busy.take().and_then(|busy| {
                    let name = busy.then?;
                    Some(Busy { says: format!("Connecting to {name}…"), cancel: true, then: None })
                });
            }
            Event::Invalid { field, error } => {
                self.busy = None;
                if let Some(form) = &mut self.form {
                    form.refuse(field);
                }
                self.error = Some(error);
            }
            Event::Failed(error) => {
                (self.busy, self.scanning) = (None, false);
                self.error = Some(error);
            }
        }
    }

    /// The Wi-Fi network in use and its address, for a view with no room for the machine's panel.
    pub fn info(&self) -> Vec<(String, String)> {
        let pair = |name: &str, value: String| (name.to_string(), value);
        let mut info = Vec::new();
        match self.networks.iter().find(|n| n.active) {
            Some(n) => info.extend([pair("network", n.ssid.clone()), pair("signal", format!("{}%", n.signal))]),
            None if !self.overview.wifi => info.push(pair("network", "off".into())),
            None => info.push(pair("network", "not connected".into())),
        }
        let linked = |kind| self.overview.devices.iter().find(|d| d.connected && d.kind == kind);
        if let Some(address) = linked(Kind::Wifi).or_else(|| linked(Kind::Wired)).and_then(|d| d.address.clone()) {
            info.push(pair("address", address));
        }
        info
    }

    /// The items of the list shown, in order, each with its name.
    fn items(&self) -> Vec<(Item, String)> {
        let saved = |s: &Saved| (Item::Saved(s.uuid.clone()), s.name.clone());
        match self.view {
            View::Wifi => self.networks.iter().map(|n| (Item::Network(n.ssid.clone()), n.ssid.clone())).collect(),
            View::Saved => self.overview.saved.iter().map(saved).collect(),
            View::Links => {
                let mut items =
                    vec![(Item::RadioSwitch, "Wi-Fi".into()), (Item::NetworkingSwitch, "Networking".into())];
                let vpn = |s: &&Saved| matches!(s.kind, Kind::Vpn | Kind::WireGuard);
                items.extend(self.overview.saved.iter().filter(vpn).map(saved));
                items.extend(self.overview.devices.iter().map(|d| (Item::Device(d.name.clone()), d.name.clone())));
                items
            }
        }
    }

    /// The items listed: all of the view's, or the search's matches, best first.
    fn listed(&self) -> Vec<Item> {
        let items = self.items();
        if !self.prompt.searching() {
            return items.into_iter().map(|i| i.0).collect();
        }
        let found = fuzzy(items.iter().map(|i| i.1.as_str()), &self.prompt.query);
        found.into_iter().map(|at| items[at].0.clone()).collect()
    }

    fn network(&self, ssid: &str) -> Option<&Network> {
        self.networks.iter().find(|n| n.ssid == ssid)
    }

    fn saved(&self, uuid: &str) -> Option<&Saved> {
        self.overview.saved.iter().find(|s| s.uuid == uuid)
    }

    fn device(&self, name: &str) -> Option<&Device> {
        self.overview.devices.iter().find(|d| d.name == name)
    }

    fn name_of(&self, item: &Item) -> String {
        match item {
            Item::Network(name) | Item::Refused(name) | Item::Device(name) => name.clone(),
            Item::Saved(uuid) => self.saved(uuid).map_or_else(String::new, |s| s.name.clone()),
            Item::RadioSwitch => "Wi-Fi".into(),
            Item::NetworkingSwitch => "Networking".into(),
        }
    }

    /// What can be done to `item` once it is asked about.
    fn verbs(&self, item: &Item) -> Vec<Verb> {
        use Verb::*;
        match item {
            Item::Network(ssid) => match self.network(ssid).map(|n| (n.active, n.saved)) {
                Some((true, true)) => vec![Disconnect, Edit, Forget],
                Some((true, false)) => vec![Disconnect],
                Some((false, true)) => vec![Connect, Edit, Forget],
                Some((false, false)) => vec![Connect, Edit],
                None => Vec::new(),
            },
            Item::Saved(uuid) => match self.saved(uuid).map(|s| s.active) {
                Some(true) => vec![Disconnect, Edit, Forget],
                Some(false) => vec![Connect, Edit, Forget],
                None => Vec::new(),
            },
            Item::Device(name) => match self.device(name) {
                Some(d) if d.connection.is_some() => vec![Disconnect, Edit],
                Some(d) if d.connected => vec![Disconnect],
                _ => Vec::new(),
            },
            Item::Refused(_) => vec![Retry, Wait, Edit, Forget],
            Item::RadioSwitch | Item::NetworkingSwitch => Vec::new(),
        }
    }

    /// Opens the verbs of a network, if it has any.
    pub fn ask(&mut self, ssid: &str) {
        self.ask_about(Item::Network(ssid.to_string()));
    }

    fn ask_about(&mut self, item: Item) {
        if !self.verbs(&item).is_empty() {
            // Their letters are not typed into the search.
            self.prompt.leave_field();
            self.chosen = Some(item.clone());
            self.asking = Some((item, false));
        }
    }

    /// Does `verb` to `item`, as its letter or chip does, unless something is still being done. Forgetting is only asked
    /// about: it takes a second press.
    pub fn carry(&mut self, verb: Verb, item: Item) -> Option<Act> {
        self.asking = None;
        self.error = None;
        if self.busy.is_some() {
            return None;
        }
        if verb == Verb::Forget {
            self.prompt.leave_field();
            self.asking = Some((item, true));
            return None;
        }
        let name = self.name_of(&item);
        let connecting = format!("Connecting to {name}…");
        let (says, cancel, act) = match (verb, item) {
            (Verb::Connect | Verb::Retry, Item::Network(ssid) | Item::Refused(ssid)) => {
                (connecting, true, Act::Connect { ssid, password: None })
            }
            (Verb::Connect, Item::Saved(uuid)) => (connecting, true, Act::Up(uuid)),
            (Verb::Wait, Item::Refused(ssid)) => (connecting, true, Act::Wait(ssid)),
            (Verb::Disconnect, Item::Network(ssid)) => {
                (format!("Disconnecting from {name}…"), false, Act::Disconnect(ssid))
            }
            (Verb::Disconnect, Item::Saved(uuid)) => (format!("Disconnecting {name}…"), false, Act::Down(uuid)),
            (Verb::Disconnect, Item::Device(device)) => {
                (format!("Disconnecting {name}…"), false, Act::Device { name: device, up: false })
            }
            (Verb::Edit, item) => {
                let target = match item {
                    Item::Network(ssid) | Item::Refused(ssid) => Target::Network(ssid),
                    Item::Saved(uuid) => Target::Saved(uuid),
                    Item::Device(device) => Target::Saved(self.device(&device)?.connection.as_ref()?.1.clone()),
                    Item::RadioSwitch | Item::NetworkingSwitch => return None,
                };
                (format!("Reading {name}…"), false, Act::Edit(target))
            }
            _ => return None,
        };
        self.busy = Some(Busy { says, cancel, then: None });
        Some(act)
    }

    /// Forgets `item`, once that was confirmed.
    fn forget(&mut self, item: Item) -> Option<Act> {
        self.asking = None;
        if self.busy.is_some() {
            return None;
        }
        let says = format!("Forgetting {}…", self.name_of(&item));
        let act = match item {
            Item::Network(ssid) | Item::Refused(ssid) => Act::Forget(ssid),
            Item::Saved(uuid) => Act::Delete(uuid),
            Item::Device(_) | Item::RadioSwitch | Item::NetworkingSwitch => return None,
        };
        self.busy = Some(Busy { says, cancel: false, then: None });
        Some(act)
    }

    /// Enter or a click on an item of the list.
    fn pick(&mut self, item: Item) -> Option<Act> {
        match &item {
            Item::Network(ssid) => {
                if self.network(ssid)?.active {
                    self.ask_about(item);
                    None
                } else {
                    self.carry(Verb::Connect, item)
                }
            }
            Item::Saved(uuid) => {
                // Among the links a VPN that is down is brought up at once, as a network is joined.
                if self.view == View::Links && !self.saved(uuid)?.active {
                    self.carry(Verb::Connect, item)
                } else {
                    self.ask_about(item);
                    None
                }
            }
            Item::Device(name) => {
                let device = self.device(name)?;
                if device.connected || self.busy.is_some() {
                    self.ask_about(item);
                    return None;
                }
                let name = name.clone();
                self.busy = Some(Busy { says: format!("Connecting {name}…"), cancel: true, then: None });
                Some(Act::Device { name, up: true })
            }
            Item::RadioSwitch => Some(Act::Radio(!self.overview.wifi)),
            Item::NetworkingSwitch => Some(Act::Networking(!self.overview.networking)),
            Item::Refused(_) => None,
        }
    }

    /// Switches to another list; a search that was being typed goes on being typed.
    fn switch(&mut self, view: View) {
        if view == self.view {
            return;
        }
        let typing = self.prompt.takes_text();
        self.view = view;
        self.prompt = fresh();
        if !typing {
            self.prompt.close_search();
        }
        (self.asking, self.chosen, self.error) = (None, None, None);
    }

    fn rescan(&mut self) -> Option<Act> {
        if self.scanning || self.busy.is_some() {
            return None;
        }
        self.scanning = true;
        Some(Act::Rescan)
    }

    fn add(&mut self) {
        if self.busy.is_none() {
            self.prompt.leave_field();
            self.asking = None;
            self.form = Some(Box::new(Form::add()));
        }
    }

    fn give_up(&mut self) -> Option<Act> {
        let busy = self.busy.as_mut()?;
        if !std::mem::take(&mut busy.cancel) {
            return None;
        }
        busy.says = "Cancelling…".into();
        Some(Act::Cancel)
    }

    /// A key while it has the focus. Returns what is to be done, and whether the keybinds list was asked for.
    pub fn event(&mut self, event: &Input, keys: &Keymap) -> (Option<Act>, bool) {
        if matches!(event, Input::Key { pressed: true, .. }) {
            self.error = None;
        }
        if self.form.is_some() {
            return self.form_event(event, keys);
        }
        if self.password.is_some() {
            return (self.type_password(event), false);
        }
        if let Some((item, forgetting)) = self.asking.clone() {
            let offered = if forgetting { vec![Verb::Forget] } else { self.verbs(&item) };
            let picks = |c| VERBS.iter().find(|v| v.1 == c && offered.contains(&v.0)).map(|v| v.0);
            match card::letter(keys, event, &self.prompt, picks) {
                Letter::Pick(_) if forgetting => return (self.forget(item), false),
                Letter::Pick(verb) => return (self.carry(verb, item), false),
                Letter::Close => {
                    self.asking = None;
                    return (None, false);
                }
                Letter::Move => self.asking = None,
                Letter::Stay => return (None, false),
            }
        }
        if !self.prompt.takes_text() {
            if keys.view.pressed(event) {
                self.switch(self.view.next());
                return (None, false);
            }
            match input::typed(event) {
                Some(RESCAN) if self.view == View::Wifi => return (self.rescan(), false),
                Some(ADD) => {
                    self.add();
                    return (None, false);
                }
                Some(ON) if self.view == View::Wifi && !self.overview.wifi => {
                    return (Some(Act::Radio(true)), false);
                }
                Some(CANCEL) if self.busy.is_some() => return (self.give_up(), false),
                _ => {}
            }
        }
        // Esc with nothing searched for goes back to the first list.
        if self.view != View::Wifi && !self.prompt.searching() && input::plain(event, Key::Escape) {
            self.switch(View::Wifi);
            return (None, false);
        }
        match crate::hub::unsorted_event(keys, event, &mut self.prompt) {
            routing::Listed::Help => return (None, true),
            routing::Listed::Options => self.wanted = self.prompt.item,
            routing::Listed::Done | routing::Listed::Sort(_) => {}
        }
        (None, false)
    }

    fn type_password(&mut self, event: &Input) -> Option<Act> {
        let asking = self.password.as_mut()?;
        match event {
            Input::Text(text) | Input::Paste(text) => asking.typed.extend(text.chars().filter(|c| !c.is_control())),
            _ if input::erase(event, &mut asking.typed) => {}
            _ if input::plain(event, Key::Escape) => self.leave(),
            _ if input::plain(event, Key::Enter) && !asking.typed.is_empty() => {
                let mut asking = self.password.take()?;
                let (ssid, password) = (asking.ssid.clone(), std::mem::take(&mut asking.typed));
                if self.prompt.mode == Mode::Search {
                    self.prompt.open_search();
                }
                self.busy = Some(Busy { says: format!("Connecting to {ssid}…"), cancel: true, then: None });
                return Some(Act::Connect { ssid, password: Some(password) });
            }
            _ => {}
        }
        None
    }

    fn form_event(&mut self, event: &Input, keys: &Keymap) -> (Option<Act>, bool) {
        let Some(form) = &mut self.form else { return (None, false) };
        if !form.fields.typing() {
            if input::plain(event, Key::Escape) {
                if std::mem::take(&mut form.forgetting) {
                } else if form.profile.dirty() && !form.discard && self.busy.is_none() {
                    form.discard = true;
                } else {
                    self.form = None;
                }
                return (None, false);
            }
            let held = matches!(event, Input::Key { repeat: true, .. });
            if matches!(event, Input::Key { pressed: true, .. }) {
                form.discard = false;
                form.forgetting &= input::typed(event) == Some('x');
            }
            match input::typed(event) {
                Some('s') => return (self.save(false), false),
                Some('c') if self.busy.as_ref().is_some_and(|b| b.cancel) => return (self.give_up(), false),
                Some('c') => return (self.save(true), false),
                Some('x') if !held => return (self.delete(), false),
                _ => {}
            }
        }
        let Some(form) = &mut self.form else { return (None, false) };
        let rows = form.rows();
        let (change, help) = form.fields.event(event, keys, &rows);
        let asked = change.and_then(|change| form.apply(change));
        (asked.and_then(|ask| self.asked(ask)), help)
    }

    fn asked(&mut self, ask: form::Ask) -> Option<Act> {
        match ask {
            form::Ask::Import(path) => {
                if self.busy.is_some() {
                    return None;
                }
                self.busy = Some(Busy { says: "Importing…".into(), cancel: false, then: None });
                Some(Act::Import(path))
            }
        }
    }

    /// Saves the form, and connects what it describes with `connect`.
    fn save(&mut self, connect: bool) -> Option<Act> {
        let form = self.form.as_mut()?;
        if self.busy.is_some() {
            return None;
        }
        form.fields.cancel();
        if form.importing() {
            return None;
        }
        let new = form.profile.uuid.is_none();
        if !new && !form.profile.dirty() {
            let uuid = form.profile.uuid.clone().filter(|_| connect)?;
            let name = form.profile.title().to_string();
            self.form = None;
            self.busy = Some(Busy { says: format!("Connecting to {name}…"), cancel: true, then: None });
            return Some(Act::Up(uuid));
        }
        let profile = Box::new(form.profile.clone());
        let then = connect.then(|| profile.title().to_string());
        self.busy = Some(Busy { says: "Saving…".into(), cancel: false, then });
        Some(Act::Save { profile, connect })
    }

    /// Forgets the saved connection in the form; the first time only asks.
    fn delete(&mut self) -> Option<Act> {
        if self.busy.is_some() {
            return None;
        }
        let form = self.form.as_mut()?;
        let uuid = form.profile.uuid.clone()?;
        if !std::mem::replace(&mut form.forgetting, true) {
            return None;
        }
        let says = format!("Forgetting {}…", form.profile.title());
        self.form = None;
        self.busy = Some(Busy { says, cancel: false, then: None });
        Some(Act::Delete(uuid))
    }
}

#[cfg(test)]
mod tests;
