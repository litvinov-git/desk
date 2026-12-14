//! The sound's quick settings in the apps' place, the outputs, the inputs or the cards' profiles (Shift with a motion):
//! searched, the one in use marked, each device with its volume; Enter or a click makes the highlighted device the default
//! or puts its card in the highlighted profile, the arrows or the sideways motions turn a device down and up, `m` mutes
//! it. This module asks ([`Act`]); the app does it and tells what came of it ([`Outputs::got`]).

use crate::{
    card::{self, Card, Chip, Level, Say},
    hub::{self, Place},
    input::{self, Pressed},
    keys::{Bind, Keymap},
    nav::Direction,
    prompt::Prompt,
    routing::Listed,
    search::fuzzy,
    widgets,
};
use egui::{Key, Ui};
use fastframe_fonts::Weight;

const ROW: f32 = 36.0;
/// The key that mutes the highlighted device, and unmutes it.
pub const MUTE: &str = "m";
/// What one press of an arrow changes a volume by.
const STEP: f32 = 0.05;
/// A row with less room than this has no slider.
const SLIDER_FROM: f32 = 390.0;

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

/// One of the ways a sound card can work: a headset's better sound, or its worse with a microphone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// What the sound server calls the card, and the profile.
    pub card: String,
    pub name: String,
    /// What they are, to show.
    pub device: String,
    pub description: String,
    /// The card is in it.
    pub active: bool,
}

/// What is listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Outputs,
    Inputs,
    Profiles,
}

impl Side {
    const ALL: [(Self, &str); 3] = [(Self::Outputs, "Outputs"), (Self::Inputs, "Inputs"), (Self::Profiles, "Profiles")];
}

/// What the machine reports.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Listed(Vec<Output>),
    /// The cards' profiles.
    Profiles(Vec<Profile>),
    /// The device of this name is now the default, or the card in the profile of it; a newer list follows.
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
    /// Put the card of this name in the profile of this one.
    Profile { card: String, profile: String },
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
    profiles: Vec<Profile>,
    side: Side,
}

impl Default for Outputs {
    /// The search open, the first device highlighted, the list awaited.
    fn default() -> Self {
        let mut prompt = Prompt::lit();
        prompt.top = true;
        let (outputs, profiles, side) = (Vec::new(), Vec::new(), Side::default());
        Self { prompt, outputs, listing: true, busy: false, error: None, profiles, side }
    }
}

impl Outputs {
    /// Takes in what the machine reported.
    pub fn got(&mut self, event: Event) {
        match event {
            Event::Listed(outputs) => (self.outputs, self.listing) = (outputs, false),
            Event::Profiles(profiles) => self.profiles = profiles,
            Event::Done(_) => self.busy = false,
            Event::Failed(error) => {
                (self.busy, self.listing) = (false, false);
                self.error = Some(error);
            }
        }
    }

    /// What the side shown lists, each as the search reads it.
    fn shown(&self) -> Vec<(usize, String)> {
        let of = |input| self.outputs.iter().enumerate().filter(move |(_, o)| o.input == input);
        match self.side {
            Side::Outputs => of(false).map(|(i, o)| (i, o.description.clone())).collect(),
            Side::Inputs => of(true).map(|(i, o)| (i, o.description.clone())).collect(),
            Side::Profiles => {
                let said = |p: &Profile| format!("{} {}", p.description, p.device);
                self.profiles.iter().enumerate().map(|(i, p)| (i, said(p))).collect()
            }
        }
    }

    /// The rows listed, as positions among the devices or, on their side, the profiles: all of the side shown, or the
    /// search's matches among them, best first.
    pub fn listed(&self) -> Vec<usize> {
        let side = self.shown();
        if !self.prompt.searching() {
            return side.into_iter().map(|s| s.0).collect();
        }
        let found = fuzzy(side.iter().map(|s| s.1.as_str()), &self.prompt.query);
        found.into_iter().map(|at| side[at].0).collect()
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

    /// Shift with a motion: the side before or after this one.
    pub fn panel(&mut self, way: Direction) -> bool {
        let at = Side::ALL.iter().position(|s| s.0 == self.side).unwrap_or(0);
        let step = if way.is_backward() { Side::ALL.len() - 1 } else { 1 };
        self.turn_to(Side::ALL[(at + step) % Side::ALL.len()].0);
        true
    }

    fn turn_to(&mut self, side: Side) {
        if side != self.side {
            self.side = side;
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
            if (step.is_some() || mute) && self.side != Side::Profiles {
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
        if self.busy {
            return None;
        }
        let act = if self.side == Side::Profiles {
            let profile = self.profiles.get(at).filter(|p| !p.active)?;
            Act::Profile { card: profile.card.clone(), profile: profile.name.clone() }
        } else {
            let output = self.outputs.get(at).filter(|o| !o.default)?;
            let name = output.name.clone();
            if output.input { Act::SetInput(name) } else { Act::Set(name) }
        };
        self.busy = true;
        Some(act)
    }

    /// Draws the card in `rect`. Returns what Enter or a click asks for.
    pub fn show(&mut self, ui: &mut Ui, place: Place) -> Option<Act> {
        let (one, many, nothing) = match self.side {
            Side::Outputs => ("output", "outputs", "No outputs"),
            Side::Inputs => ("input", "inputs", "No inputs"),
            Side::Profiles => ("profile", "profiles", "No sound cards"),
        };
        let hint = hub::search_hint(self.shown().len(), one, many);
        // Nothing to mute among the profiles.
        let mute = mute_bind().filter(|_| self.side != Side::Profiles);
        let more: Vec<hub::Hint> = mute.map(|bind| (bind, "Mute")).into_iter().collect();
        let mut card = Card { more: &more, ..Card::new("outputs", &hint) }.show(ui, &place, &mut self.prompt);
        let said = match &self.error {
            Some(error) => Some(Say::Error(error)),
            None if self.busy => Some(Say::Plain("Switching…")),
            None if self.listing => Some(Say::Quiet("Listing…")),
            None => None,
        };
        if let Some(say) = said {
            say.show(&mut card.head);
        } else {
            let sides = Side::ALL.map(|(side, name)| Chip::new(side, name).on(side == self.side));
            if let Some(side) = card::chips(&mut card.head, &sides) {
                self.turn_to(side);
                ui.ctx().request_repaint();
            }
        }

        let listed = self.listed();
        if listed.is_empty() && !self.listing {
            hub::nothing(&mut card.body, if self.prompt.searching() { "Nothing found" } else { nothing });
        }
        let (outputs, profiles, side) = (&self.outputs, &self.profiles, self.side);
        let mut turned = None;
        let picked = card::list(&mut card.body, &mut self.prompt, &place, listed.len(), ROW, |ui, i, lit| {
            if side == Side::Profiles {
                return profile_row(ui, lit, &profiles[listed[i]]);
            }
            let (response, change) = row(ui, lit, &outputs[listed[i]]);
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
fn row(ui: &mut Ui, lit: bool, o: &Output) -> (egui::Response, Option<Change>) {
    let mut change = None;
    let id = ui.scope_id().with(("volume", &o.name, o.input));
    let response = widgets::item(ui, ROW, lit, |row| {
        if let Some(level) = o.level {
            // Without room for a slider there are only the button and the figure.
            let width = if row.available_width() >= SLIDER_FROM { 264.0 } else { 86.0 };
            let control =
                Level { glyph: card::sound_glyph(o.input, o.muted), level: Some(level), muted: o.muted, mutes: true };
            change = control.show(row, id, width);
        }
        if o.default {
            let dim = widgets::dim(row);
            widgets::label(row, "default", 12.0, Weight::Regular, dim);
        }
        widgets::leading(row, |ui| {
            let weight = if o.default { Weight::SemiBold } else { Weight::Regular };
            let ink = widgets::ink(ui);
            widgets::label(ui, &o.description, 14.0, weight, ink);
        });
    });
    (response, change)
}

/// One profile: what it is, that the card is in it, and the card.
fn profile_row(ui: &mut Ui, lit: bool, p: &Profile) -> egui::Response {
    widgets::item(ui, ROW, lit, |row| {
        let dim = widgets::dim(row);
        widgets::label(row, &p.device, 12.0, Weight::Regular, dim);
        if p.active {
            widgets::label(row, "active", 12.0, Weight::Regular, dim);
        }
        widgets::leading(row, |ui| {
            let weight = if p.active { Weight::SemiBold } else { Weight::Regular };
            let ink = widgets::ink(ui);
            widgets::label(ui, &p.description, 14.0, weight, ink);
        });
    })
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

    #[test]
    fn a_profile_is_picked_on_its_own_side() {
        let profile = |name: &str, active| Profile {
            card: "headset".into(),
            name: name.into(),
            device: "Headset".into(),
            description: name.into(),
            active,
        };
        let mut outputs = Outputs::default();
        outputs.got(Event::Listed(Vec::new()));
        outputs.got(Event::Profiles(vec![profile("music", true), profile("calls", false)]));
        outputs.panel(Direction::Left);
        assert_eq!(outputs.listed(), [0, 1], "before the outputs is the last side");
        assert_eq!(outputs.pick(0), None, "it is in it");
        assert_eq!(outputs.pick(1), Some(Act::Profile { card: "headset".into(), profile: "calls".into() }));
        outputs.panel(Direction::Right);
        assert!(outputs.listed().is_empty());
    }
}
