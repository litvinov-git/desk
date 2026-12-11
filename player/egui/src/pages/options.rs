//! The options of an item (add to a playlist, queue, new playlist) and the pane that shows them: the pane takes the
//! place of Now playing and shows the cover and the details of the album or song, with the options below.

use super::{Env, cover_page, heading, text_size};
use crate::covers::Covers;
use deskkit::input::{self as keyboard, Pressed};
use deskkit::widgets::{entry, field, guide, list};
use deskkit_core::keys::Bind;
use egui::{Event, Id, Key, Ui};
use fastframe_ui::Input;
use mpdgrid_core::options::{Action, Item, MENU, Options, Stage, Step, item};

/// What the keyboard does to the options (the steps are in the core).
pub trait Keys {
    /// Options are open and no text field is: no key should reach a widget behind them.
    fn swallows_keys(&self) -> bool;
    /// Whether `event` types a letter or digit this step has a use for.
    fn takes(&self, event: &Event) -> bool;
    /// One key event: a letter picks an option, Escape (or the options key) steps back or closes.
    fn handle(&mut self, event: &Event, close: &Bind, playlists: &[String]) -> Step;
}

impl Keys for Options {
    fn swallows_keys(&self) -> bool {
        self.stage != Stage::Name
    }

    fn takes(&self, event: &Event) -> bool {
        let Some(c) = keyboard::typed(event) else { return false };
        match self.stage {
            Stage::Menu => MENU.iter().any(|(key, _)| key.starts_with(c)),
            Stage::Playlists => c.is_ascii_digit(),
            Stage::Name => true,
        }
    }

    fn handle(&mut self, event: &Event, close: &Bind, playlists: &[String]) -> Step {
        let pressed = |k: Key| keyboard::plain(event, k);
        let back = pressed(Key::Escape) || close.pressed(event);
        match self.stage {
            Stage::Menu | Stage::Playlists if back => self.back(),
            // The name field takes the letters.
            Stage::Name if pressed(Key::Escape) => self.back(),
            Stage::Name if pressed(Key::Enter) => self.submit(),
            Stage::Name => Step::Stay,
            _ => keyboard::typed(event).map_or(Step::Stay, |c| self.pick(&c.to_string(), playlists)),
        }
    }
}

/// The options of this step as a key guide (or the new playlist's name field). Returns what a click chose.
fn actions(ui: &mut Ui, options: &mut Options, playlists: &[String]) -> Option<Action> {
    let entries: Vec<_> = match options.stage {
        Stage::Menu => MENU.map(|(key, name)| entry(key, name, false)).into(),
        Stage::Playlists if playlists.is_empty() => {
            ui.vertical_centered(|ui| ui.label(egui::RichText::new("No playlists yet").weak()));
            return None;
        }
        // A playlist's name is shown as it is, not capitalized like the other entries.
        Stage::Playlists => {
            playlists.iter().take(9).enumerate().map(|(i, p)| ((i + 1).to_string(), p.clone(), false)).collect()
        }
        Stage::Name => {
            let name = Input::new(&mut options.name).placeholder("New playlist name").align(egui::Align::Center);
            field(ui, name, Id::unique("new-playlist"), &mut options.focus);
            return None;
        }
    };
    let clicked = guide(ui, &entries, false)?;
    match options.pick(&entries[clicked].0, playlists) {
        Step::Do(action) => Some(action),
        _ => None,
    }
}

/// Draws the pane over the whole `ui`, laid out like Now playing (the cover and the heading are the same size). Returns what a
/// click on an option chose.
pub fn show(ui: &mut Ui, options: &mut Options, env: &Env, covers: &mut Covers) -> Option<Action> {
    let item = item(&options.target, env.albums, env.queue);
    let mut chosen = None;
    cover_page(ui, &item.cover, covers, |ui| chosen = details(ui, &item, options, env));
    chosen
}

/// The heading, the options and, under them, the details as a list.
fn details(ui: &mut Ui, item: &Item, options: &mut Options, env: &Env) -> Option<Action> {
    let size = text_size(ui, env.np_scale);
    heading(ui, env.np_scale, &item.title, &item.subtitle);
    ui.add_space(size * 0.3);
    let chosen = actions(ui, options, env.playlists);
    ui.add_space(size * 0.3);
    list(ui, &item.details, size, false);
    chosen
}
