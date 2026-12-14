//! The hub's own widgets and actions as a searched list, in the apps' place while it is asked for (Space). This module
//! says which was picked; the app does it.

use crate::{
    glyph::Glyph,
    hub::{self, Doing},
    items,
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
    Screen,
    Lock,
    Reboot,
    Shut,
}

/// Each action with its name, what it does and its drawing, in the order listed. What cannot be taken back is last, so
/// that Enter on a fresh list never does it.
pub const ACTIONS: [(Action, &str, &str, Glyph); 11] = [
    (Action::Top, "top", "Processes", Glyph::Cpu),
    (Action::Net, "net", "Wi-Fi networks", Glyph::Wifi),
    (Action::Blu, "blu", "Bluetooth devices", Glyph::Bluetooth),
    (Action::Audio, "audio", "Sound output", Glyph::Volume),
    (Action::Clp, "clp", "Clipboard history", Glyph::Clipboard),
    (Action::Wrk, "wrk", "Open windows", Glyph::Window),
    (Action::Pic, "pic", "Wallpaper", Glyph::Picture),
    (Action::Screen, "screen", "Take a screenshot", Glyph::Screen),
    (Action::Lock, "lock", "Lock the screen", Glyph::Lock),
    (Action::Reboot, "reboot", "Restart the machine", Glyph::Restart),
    (Action::Shut, "shut", "Power off the machine", Glyph::Power),
];

/// The list and its state.
pub struct Menu {
    pub prompt: Prompt,
}

impl Default for Menu {
    /// The search open and being typed, the first action highlighted.
    fn default() -> Self {
        let mut prompt = Prompt::lit();
        prompt.open_search();
        prompt.top = true;
        Self { prompt }
    }
}

impl Menu {
    /// The actions listed, as positions in `ACTIONS`: all of them, or the search's matches, best first.
    pub fn listed(&self) -> Vec<usize> {
        search::weighted(ACTIONS.iter().map(|a| [(a.1, 4), (a.2, 1)]), &self.prompt.query)
    }

    /// A key while the list has the focus. Says whether the keybinds list was asked for.
    pub fn event(&mut self, event: &egui::Event, keys: &Keymap) -> bool {
        hub::unsorted_event(keys, event, &mut self.prompt) == Listed::Help
    }

    /// Draws the card in `rect`. Returns the action picked by Enter or a click.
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
