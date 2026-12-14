//! How the lists and the form are drawn: the hub's card, the head line over it and the rows.

use egui::{Color32, Rect, Sense, Ui, pos2, vec2};
use fastframe_fonts::Weight;

use super::{ADD, Act, CANCEL, Connectivity, Item, Kind, Networks, ON, RESCAN, VERBS, View};
use crate::{
    fields,
    glyph::Glyph,
    hub::{self, At, Doing, Pen},
    items,
    keys::Keymap,
    password,
    theme::{self, Palette, oled},
};

const ROW: f32 = 36.0;

/// A chip of the head line: what it is, its name and its key.
struct Chip<T> {
    what: T,
    name: &'static str,
    key: char,
}

fn chip<T>(what: T, name: &'static str, key: char) -> Chip<T> {
    Chip { what, name, key }
}

/// What a row of a list shows at its right.
enum Tail {
    /// The signal's strength, and a lock before it.
    Signal(u8, bool),
    Switch(bool),
    Note(String),
}

struct Entry {
    item: Item,
    name: String,
    /// In use: its name is heavier and its state bright.
    on: bool,
    state: String,
    tail: Tail,
}

/// Chips from `x` on the line at `y`, their keys shown only while `keyed`. Returns the one clicked.
fn chips<T: Copy>(ui: &mut Ui, pen: &Pen, x: f32, y: f32, keyed: bool, chips: &[Chip<T>]) -> Option<T> {
    let mut x = x;
    let mut picked = None;
    for c in chips {
        let (clicked, width) = hub::chip(ui, pen, pos2(x, y), c.name, c.name, keyed.then_some(c.key), false);
        x += width + 8.0 * pen.unit;
        if clicked {
            picked = Some(c.what);
        }
    }
    picked
}

/// How wide `chips` will be.
fn chips_width<T>(pen: &Pen, all: &[Chip<T>]) -> f32 {
    let width = |c: &Chip<T>| {
        let font = pen.font(13.0, Weight::Regular);
        // A key that is not the first letter is written before the name.
        let name =
            if c.name.to_lowercase().starts_with(c.key) { c.name.into() } else { format!("{} {}", c.key, c.name) };
        pen.painter.layout_no_wrap(name, font, oled::DIM).size().x + 28.0 * pen.unit
    };
    all.iter().map(width).sum::<f32>() + 8.0 * pen.unit * all.len().saturating_sub(1) as f32
}

/// The chips of the head are a little smaller than elsewhere, to stay between the lines.
fn small(pen: &Pen) -> Pen {
    Pen { unit: pen.unit * 0.85, ..pen.clone() }
}

impl Networks {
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
        if self.form.is_some() {
            return self.show_form(ui, rect, scale, unit, keys, focused, pointed, help);
        }
        let secret = self.password.is_some();
        // With a password or an item's verbs open, the list's keys do nothing: none are shown.
        let taken = secret || self.asking.is_some();
        let doing = if taken && focused && !help { Doing::Typing } else { Doing::of(&self.prompt, focused, help) };
        let typed = focused && self.prompt.takes_text();
        let hint = self.hint();
        let prompt = &mut self.prompt;
        let mut room = hub::card(ui, rect, scale, doing, typed, true, keys, &[], |ui, room, font| {
            if !secret {
                prompt.search_box(ui, "networks", room, font, &hint, focused);
            }
        });
        if let Some(asking) = &self.password {
            let field =
                password::Field { typed: asking.typed.chars().count(), checking: false, failed: asking.rejected };
            password::draw(ui.painter(), hub::search_rect(rect, scale), field, &Palette::default());
        }
        let pen = Pen::new(ui, scale);
        let mut act = self.head(ui, &pen, rect, focused && doing == Doing::Browsing, keys);
        if let Some(error) = &self.error {
            note(&pen, &mut room, error, ui.visuals().error_fg_color);
        }
        act = self.list(ui, room, unit, focused, pointed).or(act);
        act
    }

    /// What the empty search says: how many the list has, or the state that matters more.
    fn hint(&self) -> String {
        let said = |what: &str, state: &str| format!("Search {what}… · {state}");
        match self.view {
            View::Wifi if self.overview.blocked => said("networks", "switched off by hardware"),
            View::Wifi if !self.overview.wifi => said("networks", "Wi-Fi is off"),
            View::Wifi if self.overview.connectivity == Connectivity::Portal => said("networks", "sign-in needed"),
            View::Wifi if self.scanning => said("networks", "scanning…"),
            View::Wifi => hub::search_hint(self.networks.len(), "network", "networks"),
            View::Saved => hub::search_hint(self.overview.saved.len(), "saved connection", "saved connections"),
            View::Links => match self.overview.connectivity {
                Connectivity::Unknown => "Search links…".into(),
                Connectivity::Offline => said("links", "no internet"),
                Connectivity::Portal => said("links", "sign-in needed"),
                Connectivity::Limited => said("links", "limited internet"),
                Connectivity::Online => said("links", "online"),
            },
        }
    }

    /// The line over the list: the password's network, the verbs of an item, what is being done, or the lists and what
    /// can be done to them. `keyed` while the letters would work.
    fn head(&mut self, ui: &mut Ui, pen: &Pen, rect: Rect, keyed: bool, keys: &Keymap) -> Option<Act> {
        let u = pen.unit;
        let y = hub::head_line(rect, u);
        let (left, right) = (rect.left() + 29.0 * u, rect.right() - 17.0 * u);
        let room = right - left;
        let small = small(pen);
        if let Some(asking) = &self.password {
            let says = if asking.rejected { "Wrong password for" } else { "Password for" };
            let says = format!("{says} {}", asking.ssid);
            pen.text(pos2(left, y), At::Left, &says, 12.0, Weight::Regular, oled::INK, room);
            return None;
        }
        if let Some(item) = self.asking.clone() {
            let offered = self.verbs(&item);
            let all: Vec<_> =
                VERBS.iter().filter(|v| offered.contains(&v.0)).map(|&(v, key, name)| chip(v, name, key)).collect();
            let used = chips_width(&small, &all);
            let name = self.name_of(&item);
            let used = pen.text(
                pos2(left, y),
                At::Left,
                &name,
                14.0,
                Weight::Medium,
                oled::INK,
                (room - used - 16.0 * u).max(room * 0.2),
            );
            let picked = chips(ui, &small, left + used + 16.0 * u, y, true, &all);
            return picked.and_then(|verb| self.carry(verb, item));
        }
        if let Some(busy) = &self.busy {
            let used = pen.text(pos2(left, y), At::Left, &busy.says, 12.0, Weight::Regular, oled::INK, room * 0.7);
            if busy.cancel {
                let all = [chip((), "Cancel", CANCEL)];
                if chips(ui, &small, left + used + 16.0 * u, y, keyed, &all).is_some() {
                    return self.give_up();
                }
            }
            return None;
        }
        // One key steps through the lists: it is shown on the next one.
        let step = keys.view.key.chars().next().filter(|_| keyed);
        let next = self.view.next();
        let mut x = rect.left() + 17.0 * u;
        let mut picked = None;
        for (view, name) in View::ALL {
            let key = step.filter(|_| view == next);
            let (clicked, width) = hub::chip(ui, &small, pos2(x, y), name, name, key, view == self.view);
            x += width + 6.0 * u;
            if clicked {
                picked = Some(view);
            }
        }
        if let Some(view) = picked {
            self.switch(view);
            ui.ctx().request_repaint();
            return None;
        }
        let mut all = Vec::new();
        if self.view == View::Wifi && !self.overview.wifi {
            all.push(chip(ON, "On", ON));
        }
        all.push(chip(ADD, "Add", ADD));
        if self.view == View::Wifi && self.overview.wifi {
            all.push(chip(RESCAN, "Rescan", RESCAN));
        }
        match chips(ui, &small, right - chips_width(&small, &all), y, keyed, &all)? {
            ADD => self.add(),
            ON => return Some(Act::Radio(true)),
            _ => return self.rescan(),
        }
        ui.ctx().request_repaint();
        None
    }

    fn entries(&self) -> Vec<Entry> {
        let listed = self.listed();
        listed.into_iter().filter_map(|item| self.entry(item)).collect()
    }

    fn entry(&self, item: Item) -> Option<Entry> {
        let name = self.name_of(&item);
        let switch = |on| (on, String::new(), Tail::Switch(on));
        let (on, state, tail) = match &item {
            Item::Network(ssid) => {
                let n = self.network(ssid)?;
                let state = if n.active {
                    "connected"
                } else if n.saved {
                    "saved"
                } else {
                    ""
                };
                (n.active, state.into(), Tail::Signal(n.signal, n.secured))
            }
            Item::Saved(uuid) => {
                let s = self.saved(uuid)?;
                let state = if s.active {
                    "connected"
                } else if !s.autoconnect && s.kind != Kind::Vpn && s.kind != Kind::WireGuard {
                    "by hand"
                } else {
                    ""
                };
                (s.active, state.into(), Tail::Note(s.kind.name().into()))
            }
            Item::RadioSwitch => switch(self.overview.wifi),
            Item::NetworkingSwitch => switch(self.overview.networking),
            Item::Device(device) => {
                let d = self.device(device)?;
                let state = d.connection.as_ref().map_or_else(|| d.state.clone(), |c| c.0.clone());
                let note = d.address.clone().unwrap_or_else(|| d.kind.name().into());
                (d.connected, state, Tail::Note(note))
            }
            Item::Refused(_) => return None,
        };
        Some(Entry { item, name, on, state, tail })
    }

    fn list(&mut self, ui: &mut Ui, room: Rect, unit: f32, focused: bool, pointed: bool) -> Option<Act> {
        let pen = Pen::new(ui, unit);
        let entries = self.entries();
        if self.prompt.top {
            self.chosen = None;
        }
        // The highlight goes with its item when a new list orders them differently.
        if let Some(at) = self.chosen.as_ref().and_then(|c| entries.iter().position(|e| &e.item == c))
            && at != self.prompt.selected
        {
            (self.prompt.selected, self.prompt.reveal) = (at, true);
        }
        let before = self.prompt.selected;
        if entries.is_empty() && !(self.view == View::Wifi && self.scanning) {
            let none = if self.prompt.searching() {
                "Nothing found"
            } else {
                match self.view {
                    View::Wifi if !self.overview.wifi => "Wi-Fi is off",
                    View::Wifi => "No networks",
                    View::Saved => "Nothing saved",
                    View::Links => "Nothing here",
                }
            };
            let at = room.min + vec2(12.0 * pen.unit, 18.0 * pen.unit);
            pen.text(at, At::Left, none, 14.0, Weight::Regular, oled::DIM, room.width());
        }
        let size = ROW * unit / theme::metrics(ui.ctx()).row;
        let mut list = hub::list_ui(ui, room, "networks");
        let lit = focused && self.prompt.item;
        let mut other = None;
        let picked = items::list(&mut list, &mut self.prompt, lit, pointed, entries.len(), size, |ui, i, lit| {
            let response = row(ui, unit, lit, &entries[i]);
            if response.secondary_clicked() {
                other = Some(i);
            }
            response
        });
        if self.prompt.selected != before {
            self.chosen = entries.get(self.prompt.selected).map(|e| e.item.clone());
        }
        let wanted = std::mem::take(&mut self.wanted).then_some(self.prompt.selected).or(other);
        if self.password.is_some() {
            return None;
        }
        if let Some(entry) = wanted.and_then(|at| entries.get(at)) {
            self.ask_about(entry.item.clone());
            ui.ctx().request_repaint();
            None
        } else {
            let item = entries.get(picked?)?.item.clone();
            ui.ctx().request_repaint();
            self.pick(item)
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn show_form(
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
        let form = self.form.as_mut()?;
        let pen = Pen::new(ui, scale);
        let u = scale;
        let new = form.profile.uuid.is_none();
        let title = if new { "New connection" } else { form.profile.kind.name() };
        let beside = if form.importing() { "" } else { form.profile.title() };
        pen.title(rect, title, beside, focused);
        let typing = form.fields.typing();
        let keyed = focused && !typing && !help;

        // What can be done with the whole of it, where the list's search is.
        let y = rect.top() + 69.0 * u;
        let small = small(&pen);
        let mut all = Vec::new();
        if let Some(busy) = &self.busy {
            if busy.cancel {
                all.push(chip(CANCEL, "Cancel", CANCEL));
            }
        } else if !form.importing() {
            if new {
                all.push(chip('c', "Connect", 'c'));
                all.push(chip('s', "Save", 's'));
            } else {
                if form.profile.dirty() {
                    all.push(chip('s', "Save", 's'));
                }
                all.push(chip('c', "Connect", 'c'));
                all.push(chip('x', "Forget", 'x'));
            }
        }
        let width = chips_width(&small, &all);
        let picked = chips(ui, &small, rect.left() + 17.0 * u, y, keyed, &all);
        let says = match (&self.busy, form.discard, form.profile.dirty()) {
            (Some(busy), ..) => Some((busy.says.clone(), oled::INK)),
            (None, true, _) => Some(("Not saved".into(), ui.visuals().error_fg_color)),
            (None, false, true) if !new => Some(("Changed".into(), oled::DIM)),
            _ => None,
        };
        if let Some((says, color)) = says {
            let left = rect.left() + 29.0 * u + width;
            let room = rect.right() - 21.0 * u - left;
            pen.text(pos2(rect.right() - 21.0 * u, y), At::Right, &says, 12.0, Weight::Regular, color, room);
        }
        let line = y + 22.0 * u;
        pen.line(pos2(rect.left() + 17.0 * u, line), pos2(rect.right() - 17.0 * u, line));

        let hints = if keyed { vec![(keys.help.clone(), "Help")] } else { Vec::new() };
        let bottom = hub::hints(ui, &pen, rect, &hints);
        let mut room = Rect::from_min_max(
            pos2(rect.left() + 17.0 * u, line + 6.0 * u),
            pos2(rect.right() - 17.0 * u, bottom.max(line + 6.0 * u) - 4.0 * u),
        );
        if let Some(error) = &self.error {
            note(&pen, &mut room, error, ui.visuals().error_fg_color);
        }
        let rows = form.rows();
        let change = form.fields.show(
            ui,
            room,
            unit.min(scale * ui.ctx().zoom_factor()),
            "network-form",
            focused,
            pointed,
            &rows,
        );
        let asked = change.and_then(|change| form.apply(change));
        if let Some(ask) = asked {
            return self.asked(ask);
        }
        match picked? {
            's' => self.save(false),
            'x' => self.delete(),
            _ if self.busy.is_some() => self.give_up(),
            _ => self.save(true),
        }
    }
}

/// One line over a list, cut with "…", taken from its room.
fn note(pen: &Pen, room: &mut Rect, text: &str, color: Color32) {
    let u = pen.unit;
    let at = pos2(room.left() + 12.0 * u, room.top() + 12.0 * u);
    pen.text(at, At::Left, text, 12.5, Weight::Regular, color, room.width() - 24.0 * u);
    room.min.y = (room.min.y + 28.0 * u).min(room.max.y);
}

/// One row of a list: its name, its state, and what is at its right.
fn row(ui: &mut Ui, unit: f32, lit: bool, e: &Entry) -> egui::Response {
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW * unit), Sense::click());
    let pen = Pen::new(ui, unit);
    if lit {
        pen.plate(row, 8.0, oled::RAISE);
    }
    let y = row.center().y;
    let right = |inset: f32| pos2(row.right() - inset * unit, y);
    let left = row.left() + 12.0 * unit;
    let weight = if e.on { Weight::SemiBold } else { Weight::Regular };
    let color = if e.on { oled::INK } else { oled::DIM };
    // Where the state ends, from the row's right, and where the name has to.
    let (state_at, name_end) = match &e.tail {
        Tail::Signal(..) => (144.0, 236.0),
        Tail::Switch(_) => (60.0, 200.0),
        // With no state the name may run on to the note.
        Tail::Note(_) if e.state.is_empty() => (172.0, 128.0),
        Tail::Note(_) => (172.0, 280.0_f32.min(row.width() / unit * 0.55)),
    };
    pen.text(pos2(left, y), At::Left, &e.name, 14.0, weight, oled::INK, row.right() - name_end * unit - left);
    let state_room = (name_end - state_at - 8.0).max(80.0) * unit;
    pen.text(right(state_at), At::Right, &e.state, 12.0, Weight::Regular, color, state_room);
    match &e.tail {
        &Tail::Signal(signal, secured) => {
            if secured {
                pen.glyph(Glyph::Lock, right(124.0), 13.0, oled::DIM);
            }
            let bar = Rect::from_min_max(
                pos2(row.right() - 108.0 * unit, y - 3.0 * unit),
                pos2(row.right() - 52.0 * unit, y + 3.0 * unit),
            );
            pen.bar(bar, f32::from(signal) / 100.0);
            let percent = format!("{signal}%");
            pen.text(right(12.0), At::Right, &percent, 14.0, Weight::Regular, oled::SOFT, row.width());
        }
        &Tail::Switch(on) => {
            let track = Rect::from_min_size(pos2(row.right() - 42.0 * unit, y - 8.0 * unit), vec2(30.0, 16.0) * unit);
            fields::switch(&pen, track, on);
        }
        Tail::Note(note) => {
            pen.text(right(12.0), At::Right, note, 12.0, Weight::Regular, oled::SOFT, 152.0 * unit);
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
