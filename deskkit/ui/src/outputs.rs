//! The sound's outputs in the apps' place: searched, the default one marked; Enter or a click makes the highlighted one
//! the default. This module asks ([`Act`]); the app does it and tells what came of it ([`Outputs::got`]).

use crate::{
    hub::{self, At, Doing, Pen},
    items,
    keys::Keymap,
    prompt::Prompt,
    routing::Listed,
    search::fuzzy,
    theme::{self, oled},
};
use egui::{Rect, Sense, Ui, pos2, vec2};
use fastframe_fonts::Weight;

const ROW: f32 = 36.0;

/// A device sound can go to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    /// What the sound server calls it.
    pub name: String,
    /// What it is, to show.
    pub description: String,
    pub default: bool,
}

/// What the machine reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Listed(Vec<Output>),
    /// The device of this name is now the default; a newer list follows.
    Done(String),
    /// What was asked failed: one line to show.
    Failed(String),
}

/// What is to be done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Make the device of this name the one sound goes to.
    Set(String),
}

/// The list and its state.
pub struct Outputs {
    pub prompt: Prompt,
    outputs: Vec<Output>,
    /// The first list is on its way.
    listing: bool,
    /// The default is being changed.
    busy: bool,
    /// What went wrong, until the next key.
    error: Option<String>,
}

impl Default for Outputs {
    /// The search open, the first device highlighted, the list awaited.
    fn default() -> Self {
        let mut prompt = Prompt::lit();
        prompt.open_search();
        prompt.top = true;
        Self { prompt, outputs: Vec::new(), listing: true, busy: false, error: None }
    }
}

impl Outputs {
    /// Takes in what the machine reported.
    pub fn got(&mut self, event: Event) {
        match event {
            Event::Listed(outputs) => (self.outputs, self.listing) = (outputs, false),
            Event::Done(_) => self.busy = false,
            Event::Failed(error) => {
                (self.busy, self.listing) = (false, false);
                self.error = Some(error);
            }
        }
    }

    /// The devices listed, as positions in the list: all of them, or the search's matches, best first.
    pub fn listed(&self) -> Vec<usize> {
        if !self.prompt.searching() {
            return (0..self.outputs.len()).collect();
        }
        fuzzy(self.outputs.iter().map(|o| o.description.as_str()), &self.prompt.query)
    }

    /// A key while the list has the focus. Says whether the keybinds list was asked for.
    pub fn event(&mut self, event: &egui::Event, keys: &Keymap) -> bool {
        if matches!(event, egui::Event::Key { pressed: true, .. }) {
            self.error = None;
        }
        hub::unsorted_event(keys, event, &mut self.prompt) == Listed::Help
    }

    fn pick(&mut self, at: usize) -> Option<Act> {
        let output = self.outputs.get(at).filter(|o| !o.default && !self.busy)?;
        self.busy = true;
        Some(Act::Set(output.name.clone()))
    }

    /// Draws the card in `rect`. Returns what Enter or a click asks for.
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
        let doing = Doing::of(&self.prompt, focused, help);
        let typed = focused && self.prompt.takes_text();
        let beside = format!("{} devices", self.outputs.len());
        let prompt = &mut self.prompt;
        let room = hub::card(ui, rect, scale, "Outputs", &beside, doing, typed, true, keys, |ui, room, font| {
            prompt.search_box(ui, "outputs", room, font, "Search outputs…", focused);
        });
        let pen = Pen::new(ui, scale);
        let (says, color) = match &self.error {
            Some(error) => (error.as_str(), ui.visuals().error_fg_color),
            None if self.busy => ("Switching…", oled::INK),
            None if self.listing => ("Listing…", oled::DIM),
            None => ("Device", oled::DIM),
        };
        let at = pos2(rect.left() + 29.0 * scale, hub::head_line(rect, scale));
        pen.text(at, At::Left, says, 12.0, Weight::Regular, color, rect.width() - 46.0 * scale);

        let listed = self.listed();
        if listed.is_empty() && !self.listing {
            let none = if self.prompt.searching() { "Nothing found" } else { "No outputs" };
            let at = room.min + vec2(12.0, 18.0) * scale;
            pen.text(at, At::Left, none, 14.0, Weight::Regular, oled::DIM, room.width());
        }
        let size = ROW * unit / theme::metrics(ui.ctx()).row;
        let mut list = hub::list_ui(ui, room, "outputs");
        let lit = focused && self.prompt.item;
        let outputs = &self.outputs;
        let picked = items::list(&mut list, &mut self.prompt, lit, pointed, listed.len(), size, |ui, i, lit| {
            row(ui, unit, lit, &outputs[listed[i]])
        });
        picked.and_then(|at| listed.get(at)).copied().and_then(|i| self.pick(i))
    }
}

/// One device: what it is, and that it is the default.
fn row(ui: &mut Ui, unit: f32, lit: bool, o: &Output) -> egui::Response {
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW * unit), Sense::click());
    let pen = Pen::new(ui, unit);
    if lit {
        pen.plate(row, 8.0, oled::RAISE);
    }
    let y = row.center().y;
    let left = row.left() + 12.0 * unit;
    let weight = if o.default { Weight::SemiBold } else { Weight::Regular };
    pen.text(pos2(left, y), At::Left, &o.description, 14.0, weight, oled::INK, row.right() - 90.0 * unit - left);
    if o.default {
        let at = pos2(row.right() - 12.0 * unit, y);
        pen.text(at, At::Right, "default", 12.0, Weight::Regular, oled::INK, row.width());
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_device_is_set_once_and_the_default_is_left() {
        let output = |name: &str, default| Output { name: name.into(), description: name.into(), default };
        let mut outputs = Outputs::default();
        outputs.got(Event::Listed(vec![output("speakers", true), output("headset", false)]));
        assert_eq!(outputs.pick(0), None);
        assert_eq!(outputs.pick(1), Some(Act::Set("headset".into())));
        assert_eq!(outputs.pick(1), None);
        outputs.got(Event::Done("headset".into()));
        outputs.prompt.query = "head".into();
        assert_eq!(outputs.listed(), [1]);
    }
}
