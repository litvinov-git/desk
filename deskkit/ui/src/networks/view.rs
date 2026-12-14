//! How the lists and the form are drawn: the hub's card, the head line over it and the rows.

use egui::{Align, Layout, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use fastframe_fonts::Weight;

use super::{ADD, Act, CANCEL, Connectivity, Item, Kind, Networks, ON, RESCAN, VERBS, View};
use crate::{
    card::{self, Card, Chip, Say},
    fields,
    glyph::Glyph,
    hub::{self, Doing, Place},
    keys::Keymap,
    password,
    theme::Palette,
    widgets,
};

const ROW: f32 = 36.0;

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

impl Networks {
    /// Draws the card in `rect`. Returns what a click asks for.
    pub fn show(&mut self, ui: &mut Ui, place: Place) -> Option<Act> {
        let Place { rect, keys, focused, .. } = place;
        if self.form.is_some() {
            return self.show_form(ui, place);
        }
        let secret = self.password.is_some();
        let hint = self.hint();
        // With a password or an item's verbs open, the list's keys do nothing: none are shown.
        let taken = secret || self.asking.is_some();
        let card = Card { taken, covered: secret, ..Card::new("networks", &hint) };
        let mut card = card.show(ui, &place, &mut self.prompt);
        if let Some(asking) = &self.password {
            let field =
                password::Field { typed: asking.typed.chars().count(), failed: asking.rejected, ..Default::default() };
            password::draw(ui.painter(), hub::search_rect(rect), field, &Palette::default());
        }
        let mut act = self.head(&mut card.head, focused && card.doing == Doing::Browsing, keys);
        if let Some(error) = &self.error {
            note(&mut card.body, error);
        }
        act = self.list(&mut card.body, &place).or(act);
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
    fn head(&mut self, ui: &mut Ui, keyed: bool, keys: &Keymap) -> Option<Act> {
        if let Some(asking) = &self.password {
            let says = if asking.rejected { "Wrong password for" } else { "Password for" };
            Say::Plain(&format!("{says} {}", asking.ssid)).show(ui);
            return None;
        }
        if let Some((item, forgetting)) = self.asking.clone() {
            let name = self.name_of(&item);
            if forgetting {
                let says = format!("Forget {name}?");
                return match card::confirm(ui, &says, ("Forget", Some('x')), ("Cancel", None)) {
                    Some(true) => self.forget(item),
                    Some(false) => {
                        self.asking = None;
                        None
                    }
                    None => None,
                };
            }
            let offered = self.verbs(&item);
            let chips: Vec<_> = VERBS
                .iter()
                .filter(|v| offered.contains(&v.0))
                .map(|&(verb, key, name)| Chip::new(verb, name).key(key))
                .collect();
            let picked = card::verbs(ui, &name, "", &chips);
            return picked.and_then(|verb| self.carry(verb, item));
        }
        if let Some(busy) = &self.busy {
            ui.add_space(widgets::PAD);
            let ink = widgets::ink(ui);
            let room = ui.available_width() * 0.7;
            ui.scope(|ui| {
                ui.set_max_width(room);
                widgets::label(ui, &busy.says, 12.0, Weight::Regular, ink);
            });
            if busy.cancel {
                ui.add_space(8.0);
                if card::chips(ui, &[Chip::new((), "Cancel").key(keyed.then_some(CANCEL))]).is_some() {
                    return self.give_up();
                }
            }
            return None;
        }
        // One key steps through the lists: it is shown on the next one.
        let step = keys.view.key.chars().next().filter(|_| keyed);
        let next = self.view.next();
        let lists = View::ALL
            .map(|(view, name)| Chip::new(view, name).key(step.filter(|_| view == next)).on(view == self.view));
        if let Some(view) = card::chips(ui, &lists) {
            self.switch(view);
            ui.ctx().request_repaint();
            return None;
        }
        let mut chips = Vec::new();
        if self.view == View::Wifi && !self.overview.wifi {
            chips.push(Chip::new(ON, "On").key(keyed.then_some(ON)));
        }
        chips.push(Chip::new(ADD, "Add").key(keyed.then_some(ADD)));
        if self.view == View::Wifi && self.overview.wifi {
            chips.push(Chip::new(RESCAN, "Rescan").key(keyed.then_some(RESCAN)));
        }
        match card::ends(ui, &chips, |_| {})? {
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

    fn list(&mut self, ui: &mut Ui, place: &Place) -> Option<Act> {
        let entries = self.entries();
        let items: Vec<Item> = entries.iter().map(|e| e.item.clone()).collect();
        let empty = match self.view {
            _ if self.view == View::Wifi && self.scanning => "",
            _ if self.prompt.searching() => "Nothing found",
            View::Wifi if !self.overview.wifi => "Wi-Fi is off",
            View::Wifi => "No networks",
            View::Saved => "Nothing saved",
            View::Links => "Nothing here",
        };
        let picks =
            self.rows.show(ui, place, &mut self.prompt, &items, ROW, empty, |ui, i, lit| row(ui, lit, &entries[i]));
        if self.password.is_some() {
            return None;
        }
        if let Some(item) = picks.wanted {
            self.ask_about(item);
            ui.ctx().request_repaint();
            None
        } else {
            let item = picks.picked?;
            ui.ctx().request_repaint();
            self.pick(item)
        }
    }

    fn show_form(&mut self, ui: &mut Ui, place: Place) -> Option<Act> {
        let Place { rect, keys, focused, pointed, help } = place;
        let form = self.form.as_mut()?;
        let new = form.profile.uuid.is_none();
        let title = if new { "New connection" } else { form.profile.kind.name() };
        let beside = if form.importing() { "" } else { form.profile.title() };
        let typing = form.fields.typing();
        let keyed = focused && !typing && !help;
        let line = |top: f32, height: f32| {
            let inner = rect.shrink2(vec2(hub::INSET, 0.0));
            Rect::from_min_max(pos2(inner.left(), rect.top() + top), pos2(inner.right(), rect.top() + top + height))
        };
        let child = |ui: &mut Ui, salt: &str, rect: Rect| {
            let builder = UiBuilder::new()
                .scope_id(ui.scope_id().with(salt))
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center));
            let mut row = ui.new_child(builder);
            row.spacing_mut().item_spacing.x = 8.0;
            row
        };
        let mut heading = child(ui, "form title", line(13.0, 20.0));
        let color = if focused { widgets::ink(ui) } else { widgets::dim(ui) };
        widgets::heading(&mut heading, "", |ui| {
            let dim = widgets::dim(ui);
            widgets::label(ui, beside, 12.0, Weight::Medium, dim);
            widgets::leading(ui, |ui| {
                widgets::label(ui, title.to_uppercase(), 12.0, Weight::SemiBold, color);
            });
        });

        // What can be done with the whole of it, where the list's search is.
        let chip = |what: char, name| Chip::new(what, name).key(keyed.then_some(what));
        let mut all = Vec::new();
        if let Some(busy) = &self.busy {
            if busy.cancel {
                all.push(chip(CANCEL, "Cancel"));
            }
        } else if form.forgetting {
            all.extend([chip('x', "Forget"), Chip::new('-', "Cancel")]);
        } else if !form.importing() {
            if new {
                all.extend([chip('c', "Connect"), chip('s', "Save")]);
            } else {
                if form.profile.dirty() {
                    all.push(chip('s', "Save"));
                }
                all.extend([chip('c', "Connect"), chip('x', "Forget")]);
            }
        }
        let mut row = child(ui, "form chips", line(55.0, 28.0));
        let picked = card::chips(&mut row, &all);
        let says = match (&self.busy, form.discard, form.profile.dirty()) {
            (Some(busy), ..) => Some((busy.says.clone(), widgets::ink(ui))),
            (None, ..) if form.forgetting => Some((format!("Forget {}?", form.profile.title()), widgets::ink(ui))),
            (None, true, _) => Some(("Not saved".into(), ui.visuals().error_fg_color)),
            (None, false, true) if !new => Some(("Changed".into(), widgets::dim(ui))),
            _ => None,
        };
        if let Some((says, color)) = says {
            card::ends::<()>(&mut row, &[], |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    widgets::label(ui, says, 12.0, Weight::Regular, color);
                });
            });
        }
        let rule = rect.top() + 91.0;
        ui.painter().hline(line(0.0, 0.0).x_range(), rule, Stroke::new(1.0, widgets::outline(ui)));

        let hints = if keyed { vec![(keys.help.clone(), "Help")] } else { Vec::new() };
        let bottom = hub::hints(ui, rect, &hints);
        let top = rule + 6.0;
        let inner = line(0.0, 0.0);
        let mut room = Rect::from_min_max(pos2(inner.left(), top), pos2(inner.right(), bottom.max(top) - 4.0));
        if let Some(error) = &self.error {
            let mut at = hub::list_ui(ui, room, "form error");
            note(&mut at, error);
            room.min.y = (room.min.y + 28.0).min(room.max.y);
        }
        let rows = form.rows();
        let change = form.fields.show(ui, room, "network-form", focused, pointed, &rows);
        let asked = change.and_then(|change| form.apply(change));
        if let Some(ask) = asked {
            return self.asked(ask);
        }
        match picked? {
            '-' => {
                form.forgetting = false;
                ui.ctx().request_repaint();
                None
            }
            's' => self.save(false),
            'x' => self.delete(),
            _ if self.busy.is_some() => self.give_up(),
            _ => self.save(true),
        }
    }
}

/// One line over a list, cut with "…".
fn note(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(widgets::PAD);
        let color = ui.visuals().error_fg_color;
        widgets::label(ui, text, 12.5, Weight::Regular, color);
    });
    ui.add_space(4.0);
}

/// One row of a list: its name, its state, and what is at its right.
fn row(ui: &mut Ui, lit: bool, e: &Entry) -> egui::Response {
    widgets::item(ui, ROW, lit, |row| {
        let (ink, dim) = (widgets::ink(row), widgets::dim(row));
        let weight = if e.on { Weight::SemiBold } else { Weight::Regular };
        let color = if e.on { ink } else { dim };
        match &e.tail {
            &Tail::Signal(signal, secured) => {
                widgets::column(row, 32.0, |ui| {
                    let soft = widgets::soft(ui);
                    widgets::label(ui, format!("{signal}%"), 14.0, Weight::Regular, soft);
                });
                widgets::bar(row, 56.0, f32::from(signal) / 100.0, ink);
                widgets::column(row, 14.0, |ui| {
                    if secured {
                        widgets::icon(ui, Glyph::Lock, 13.0, dim);
                    }
                });
            }
            &Tail::Switch(on) => {
                let (track, _) = row.allocate_exact_size(vec2(30.0, 16.0), Sense::hover());
                fields::switch(row, track, on);
            }
            Tail::Note(note) => {
                let width = if e.state.is_empty() { 100.0 } else { 152.0 };
                widgets::column(row, width, |ui| {
                    let soft = widgets::soft(ui);
                    widgets::label(ui, note, 12.0, Weight::Regular, soft);
                });
            }
        }
        if !e.state.is_empty() {
            row.scope(|ui| {
                ui.set_max_width(100.0);
                widgets::label(ui, &e.state, 12.0, Weight::Regular, color);
            });
        }
        widgets::leading(row, |ui| {
            widgets::label(ui, &e.name, 14.0, weight, ink);
        });
    })
}
