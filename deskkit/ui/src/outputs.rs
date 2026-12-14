//! The sound's quick settings in the apps' place, the outputs or (Shift with a motion) the inputs: searched, the default
//! one marked, each with its volume; Enter or a click makes the highlighted one the default, the arrows or the sideways
//! motions turn it down and up, `m` mutes it. This module asks ([`Act`]); the app does it and tells what came of it
//! ([`Outputs::got`]).

use crate::{
    glyph::Glyph,
    hub::{self, At, Doing, Pen},
    input::{self, Pressed},
    items,
    keys::{Bind, Keymap},
    nav::Direction,
    prompt::Prompt,
    routing::Listed,
    search::fuzzy,
    theme::{self, oled},
};
use egui::{Key, Rect, Sense, Ui, pos2, vec2};
use fastframe_fonts::Weight;

const ROW: f32 = 36.0;
/// The key that mutes the highlighted device, and unmutes it.
pub const MUTE: &str = "m";
/// What one press of an arrow changes a volume by.
const STEP: f32 = 0.05;
/// A row narrower than this, in its units, has no slider.
const SLIDER_FROM: f32 = 420.0;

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

/// A change of a device's volume.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// 0 to 1.
    Level(f32),
    /// Mute it, or unmute it.
    Mute,
}

/// What is to be done.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Make the output of this name the one sound goes to.
    Set(String),
    /// Make the input of this name the one sound comes from.
    SetInput(String),
    /// Change the volume of the device of this name.
    Change { name: String, input: bool, change: Change },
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

    /// Changes the volume of the default output, or `input`: what a view of those two asks for.
    pub fn turn(&mut self, input: bool, change: Change) -> Option<Act> {
        let at = self.outputs.iter().position(|o| o.default && o.input == input)?;
        self.change(at, change)
    }

    /// Asks for `change` of the device at `at`, and shows it before it is read back.
    fn change(&mut self, at: usize, change: Change) -> Option<Act> {
        let output = self.outputs.get_mut(at)?;
        let change = match change {
            Change::Level(level) => {
                // Not for a device whose level is not known. One that is amplified comes down by steps, not at once.
                let was = output.level?;
                let level = level.clamp(0.0, was.max(1.0));
                if was == level {
                    return None;
                }
                output.level = Some(level);
                Change::Level(level)
            }
            Change::Mute => {
                output.muted = !output.muted;
                Change::Mute
            }
        };
        Some(Act::Change { name: output.name.clone(), input: output.input, change })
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

    /// A key while the list has the focus. Returns what it asks for, and whether the keybinds list was asked for.
    pub fn event(&mut self, event: &egui::Event, keys: &Keymap) -> (Option<Act>, bool) {
        if matches!(event, egui::Event::Key { pressed: true, .. }) {
            self.error = None;
        }
        // Not while the search is typed: there these keys type and move.
        if !self.prompt.takes_text() {
            let way = |way: Direction, arrow: Key| {
                input::plain(event, arrow) || keys.motions().iter().any(|&(d, bind)| d == way && bind.pressed(event))
            };
            let step = if way(Direction::Left, Key::ArrowLeft) {
                Some(-STEP)
            } else if way(Direction::Right, Key::ArrowRight) {
                Some(STEP)
            } else {
                None
            };
            let mute = mute_bind().is_some_and(|bind| bind.pressed(event));
            if step.is_some() || mute {
                // A highlight that was dropped is brought back first.
                if self.prompt.bring_back() {
                    return (None, false);
                }
                let Some(&at) = self.listed().get(self.prompt.selected) else { return (None, false) };
                let change = match step {
                    Some(step) => match self.outputs[at].level {
                        Some(level) => Change::Level(level + step),
                        None => return (None, false),
                    },
                    None => Change::Mute,
                };
                return (self.change(at, change), false);
            }
        }
        (None, hub::unsorted_event(keys, event, &mut self.prompt) == Listed::Help)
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
        let (one, many) = if self.inputs { ("input", "inputs") } else { ("output", "outputs") };
        let hint = hub::search_hint(count, one, many);
        let prompt = &mut self.prompt;
        let more: Vec<hub::Hint> = mute_bind().map(|bind| (bind, "Mute")).into_iter().collect();
        let mut room = hub::card(ui, rect, scale, doing, typed, false, keys, &more, |ui, room, font| {
            prompt.search_box(ui, "outputs", room, font, &hint, focused);
        });
        // Under the chips, as the applications' rows are: no line.
        room.min.y = (rect.top() + 113.0 * scale).min(room.max.y);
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
        let mut turned = None;
        let picked = items::list(&mut list, &mut self.prompt, lit, pointed, listed.len(), size, |ui, i, lit| {
            let (response, change) = row(ui, unit, lit, &outputs[listed[i]]);
            turned = change.map(|change| (listed[i], change)).or(turned);
            response
        });
        if let Some((at, change)) = turned {
            ui.ctx().request_repaint();
            return self.change(at, change);
        }
        picked.and_then(|at| listed.get(at)).copied().and_then(|i| self.pick(i))
    }
}

fn mute_bind() -> Option<Bind> {
    MUTE.parse().ok()
}

/// One device: what it is, that it is the default, its volume's slider and the button that mutes it. Returns the row's
/// response, for making it the default, and what the slider or the button asks for.
fn row(ui: &mut Ui, unit: f32, lit: bool, o: &Output) -> (egui::Response, Option<Change>) {
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW * unit), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let pen = Pen::new(ui, unit);
    if lit {
        pen.plate(row, 8.0, oled::RAISE);
    }
    let y = row.center().y;
    let left = row.left() + 12.0 * unit;
    let right = |inset: f32| row.right() - inset * unit;
    let mut change = None;
    let mut end = right(12.0);
    if let Some(level) = o.level {
        let id = ui.scope_id().with(("volume", &o.name, o.input));
        let glyph = match (o.input, o.muted) {
            (false, false) => Glyph::Volume,
            (false, true) => Glyph::Muted,
            (true, false) => Glyph::Mic,
            (true, true) => Glyph::MicOff,
        };
        if pen.toggle(ui, id.with("mute"), pos2(right(18.0), y), 12.0, glyph, !o.muted) {
            change = Some(Change::Mute);
        }
        let reads = if o.muted { "Muted".into() } else { format!("{:.0}%", level * 100.0) };
        let color = if o.muted { oled::DIM } else { oled::INK };
        pen.text(pos2(right(38.0), y), At::Right, &reads, 12.5, Weight::Regular, color, 48.0 * unit);
        end = right(90.0);
        if row.width() >= SLIDER_FROM * unit {
            let track = Rect::from_min_max(pos2(right(270.0), y - 3.0 * unit), pos2(right(98.0), y + 3.0 * unit));
            // The row under it is lit the colour of an empty track.
            if lit {
                pen.plate(track, 3.0, oled::GROUND);
            }
            if let Some(level) = pen.slider(ui, id, track, level, !o.muted, 6.0) {
                change = Some(Change::Level(level));
            }
            end = right(286.0);
        }
    }
    if o.default {
        let at = pos2(end, y);
        end -= pen.text(at, At::Right, "default", 12.0, Weight::Regular, oled::DIM, row.width()) + 12.0 * unit;
    }
    let weight = if o.default { Weight::SemiBold } else { Weight::Regular };
    pen.text(pos2(left, y), At::Left, &o.description, 14.0, weight, oled::INK, end - left);
    (response, change)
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

    #[test]
    fn the_arrows_and_the_sideways_motions_set_the_volume_and_m_mutes() {
        let output = |name: &str, input, level| Output {
            name: name.into(),
            description: name.into(),
            default: true,
            input,
            level,
            muted: false,
        };
        let mut outputs = Outputs::default();
        outputs.got(Event::Listed(vec![output("speakers", false, Some(0.98)), output("mic", true, None)]));
        let keys = Keymap::default();
        let press = |outputs: &mut Outputs, key| {
            let event = egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            };
            outputs.event(&event, &keys).0
        };
        let change = |change| Some(Act::Change { name: "speakers".into(), input: false, change });
        assert_eq!(press(&mut outputs, Key::ArrowRight), change(Change::Level(1.0)));
        assert_eq!(press(&mut outputs, Key::L), None, "it is at the top already");
        assert_eq!(press(&mut outputs, Key::J), change(Change::Level(0.95)));
        assert_eq!(press(&mut outputs, Key::M), change(Change::Mute));
        assert!(outputs.defaults().0.is_some_and(|o| o.muted), "shown before it is read back");
        // A device with no level is left alone, and typing is not heard as a change.
        assert_eq!(outputs.turn(true, Change::Level(0.5)), None);
        outputs.prompt.open_search();
        assert_eq!(press(&mut outputs, Key::M), None);
    }
}
