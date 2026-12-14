//! The sound's devices in the apps' place, the outputs or (Shift with a motion) the inputs: searched, the default one
//! marked; Enter or a click makes the highlighted one the default. This module asks ([`Act`]); the app does it and tells what came of it ([`Outputs::got`]).

use crate::{
    hub::{self, At, Doing, Pen},
    items,
    keys::Keymap,
    nav::Direction,
    prompt::Prompt,
    routing::Listed,
    search::fuzzy,
    theme::{self, oled},
};
use egui::{Rect, Sense, Ui, pos2, vec2};
use fastframe_fonts::Weight;

const ROW: f32 = 36.0;

/// A device sound can go to.
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    /// What the sound server calls it.
    pub name: String,
    /// What it is, to show.
    pub description: String,
    pub default: bool,
    /// It records; else it plays.
    pub input: bool,
    /// 0 to 1, more where amplified, where the server says.
    pub level: Option<f32>,
    pub muted: bool,
}

/// What the machine reports.
#[derive(Clone, Debug, PartialEq)]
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
    /// Make the output of this name the one sound goes to.
    Set(String),
    /// Make the input of this name the one sound comes from.
    SetInput(String),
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
    /// The inputs are listed.
    inputs: bool,
}

impl Default for Outputs {
    /// The search open, the first device highlighted, the list awaited.
    fn default() -> Self {
        let mut prompt = Prompt::lit();
        prompt.top = true;
        Self { prompt, outputs: Vec::new(), listing: true, busy: false, error: None, inputs: false }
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

    /// The devices listed, as positions in the list: all of the side shown, or the search's matches among them, best
    /// first.
    pub fn listed(&self) -> Vec<usize> {
        let side: Vec<usize> = (0..self.outputs.len()).filter(|&i| self.outputs[i].input == self.inputs).collect();
        if !self.prompt.searching() {
            return side;
        }
        let found = fuzzy(side.iter().map(|&i| self.outputs[i].description.as_str()), &self.prompt.query);
        found.into_iter().map(|at| side[at]).collect()
    }

    /// The default output and the default input, for a view that says what is in use.
    pub fn defaults(&self) -> (Option<&Output>, Option<&Output>) {
        let of = |input| self.outputs.iter().find(|o| o.default && o.input == input);
        (of(false), of(true))
    }

    /// Shift with a motion: the outputs or the inputs.
    pub fn panel(&mut self, way: Direction) -> bool {
        self.side(!way.is_backward());
        true
    }

    fn side(&mut self, inputs: bool) {
        if inputs != self.inputs {
            self.inputs = inputs;
            (self.prompt.selected, self.prompt.top) = (0, true);
        }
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
        let name = output.name.clone();
        Some(if output.input { Act::SetInput(name) } else { Act::Set(name) })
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
        let count = self.outputs.iter().filter(|o| o.input == self.inputs).count();
        let beside = format!("{count} devices");
        let (title, hint) = if self.inputs { ("Inputs", "Search inputs…") } else { ("Outputs", "Search outputs…") };
        let prompt = &mut self.prompt;
        let mut room = hub::card(ui, rect, scale, title, &beside, doing, typed, false, keys, |ui, room, font| {
            prompt.search_box(ui, "outputs", room, font, hint, focused);
        });
        // Under the chips, as the applications' rows are: no line.
        room.min.y = (rect.top() + 145.0 * scale).min(room.max.y);
        let pen = Pen::new(ui, scale);
        let y = hub::head_line(rect, scale);
        let said = match &self.error {
            Some(error) => Some((error.as_str(), ui.visuals().error_fg_color)),
            None if self.busy => Some(("Switching…", oled::INK)),
            None if self.listing => Some(("Listing…", oled::DIM)),
            None => None,
        };
        if let Some((says, color)) = said {
            let at = pos2(rect.left() + 29.0 * scale, y);
            pen.text(at, At::Left, says, 12.0, Weight::Regular, color, rect.width() - 46.0 * scale);
        } else {
            let mut x = rect.left() + 17.0 * scale;
            for (name, inputs) in [("Outputs", false), ("Inputs", true)] {
                let at = pos2(x, y - 2.0 * scale);
                let (clicked, width) = hub::chip(ui, &pen, at, name, name, None, inputs == self.inputs);
                x += width + 8.0 * scale;
                if clicked {
                    self.side(inputs);
                    ui.ctx().request_repaint();
                }
            }
        }

        let listed = self.listed();
        if listed.is_empty() && !self.listing {
            let none = match (self.prompt.searching(), self.inputs) {
                (true, _) => "Nothing found",
                (false, false) => "No outputs",
                (false, true) => "No inputs",
            };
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
        let output = |name: &str, default| Output {
            name: name.into(),
            description: name.into(),
            default,
            input: false,
            level: None,
            muted: false,
        };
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
