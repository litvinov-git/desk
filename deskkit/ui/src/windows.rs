//! The open windows in the apps' place: searched by title and app, the focused one marked. Enter or a click goes to the
//! highlighted window; a middle click, Delete, or `c` once the search is left closes it. This module asks ([`Act`]); the
//! app does it and tells what came of it ([`Windows::got`]).

use crate::{
    hub::{self, At, Doing, Pen},
    input, items,
    keys::Keymap,
    prompt::Prompt,
    routing::Listed,
    search, theme,
    theme::oled,
};
use egui::{Event as Input, Key, Rect, TextureHandle, Ui, pos2, vec2};
use fastframe_fonts::Weight;

/// The key that closes the highlighted window, besides Delete.
const CLOSE: char = 'c';
const ROW: f32 = 48.0;

/// An open window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    /// What the backend knows it by; the same for as long as the window is open.
    pub id: u64,
    /// The application's id (`org.example.App`); may be empty.
    pub app: String,
    pub title: String,
    /// The name of the workspace it is on; empty where that is not known.
    pub workspace: String,
    /// It has the keyboard, or would have it were the windows shown.
    pub focused: bool,
}

impl Window {
    /// What to call it: the title, or the application without one.
    fn name(&self) -> &str {
        [&self.title, &self.app].into_iter().find(|s| !s.trim().is_empty()).map_or("Untitled", String::as_str)
    }
}

/// What the machine reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Listed(Vec<Window>),
    /// The windows cannot be listed, or what was asked failed: one line to show.
    Failed(String),
}

/// What is to be done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Show the window of this id and give it the keyboard.
    Focus(u64),
    /// Ask it to close.
    Close(u64),
}

/// The list and its state.
pub struct Windows {
    pub prompt: Prompt,
    windows: Vec<Window>,
    /// The first list is on its way.
    listing: bool,
    /// A list has come: without one nothing is said about how many there are.
    known: bool,
    /// What went wrong, until the next key.
    error: Option<String>,
    /// The window the highlight was put on.
    chosen: Option<u64>,
    /// Closing the highlighted window was asked for.
    closing: bool,
}

impl Default for Windows {
    /// The search open, the first window highlighted, the list awaited.
    fn default() -> Self {
        let mut prompt = Prompt::lit();
        prompt.open_search();
        prompt.top = true;
        let windows = Vec::new();
        Self { prompt, windows, listing: true, known: false, error: None, chosen: None, closing: false }
    }
}

impl Windows {
    /// Takes in what the machine reported.
    pub fn got(&mut self, event: Event) {
        match event {
            Event::Listed(windows) => (self.windows, self.listing, self.known) = (windows, false, true),
            Event::Failed(error) => {
                self.listing = false;
                self.error = Some(error);
            }
        }
    }

    /// The windows as last reported.
    pub fn windows(&self) -> &[Window] {
        &self.windows
    }

    /// The windows listed, as positions in [`Windows::windows`]: all of them, or the search's matches, best first.
    pub fn listed(&self) -> Vec<usize> {
        search::weighted(self.windows.iter().map(|w| [(w.title.as_str(), 2), (w.app.as_str(), 1)]), &self.prompt.query)
    }

    /// A key while the list has the focus. Says whether the keybinds list was asked for.
    pub fn event(&mut self, event: &Input, keys: &Keymap) -> bool {
        if matches!(event, Input::Key { pressed: true, .. }) {
            self.error = None;
        }
        let close = input::plain(event, Key::Delete)
            || (!self.prompt.takes_text() && input::typed(event) == Some(CLOSE))
                && !matches!(event, Input::Key { repeat: true, .. });
        if close {
            self.closing = self.prompt.item;
            return false;
        }
        // One list, with no other use for left and right.
        if input::plain(event, Key::ArrowLeft) || input::plain(event, Key::ArrowRight) {
            return false;
        }
        hub::unsorted_event(keys, event, &mut self.prompt) == Listed::Help
    }

    /// Draws the card in `rect`; `icon` gives the picture of an application id. Returns what a key or a click asks for.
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
        mut icon: impl FnMut(&egui::Context, &str) -> Option<TextureHandle>,
    ) -> Option<Act> {
        let doing = Doing::of(&self.prompt, focused, help);
        let typed = focused && self.prompt.takes_text();
        let count = if self.known { self.windows.len() } else { 0 };
        let hint = hub::search_hint(count, "window", "windows");
        let prompt = &mut self.prompt;
        let room = hub::card(ui, rect, scale, doing, typed, true, keys, &[], |ui, room, font| {
            prompt.search_box(ui, "windows", room, font, &hint, focused);
        });
        let listed = self.listed();
        if self.prompt.top {
            self.chosen = None;
        }
        // The highlight goes with its window when a new list moves it.
        if let Some(at) = self.chosen.and_then(|c| listed.iter().position(|&i| self.windows[i].id == c))
            && at != self.prompt.selected
        {
            (self.prompt.selected, self.prompt.reveal) = (at, true);
        }

        let pen = Pen::new(ui, scale);
        let y = hub::head_line(rect, scale);
        let left = rect.left() + 29.0 * scale;
        let (says, color) = match &self.error {
            Some(error) => (error.as_str(), ui.visuals().error_fg_color),
            None if self.listing => ("Listing…", oled::DIM),
            None => ("Window", oled::DIM),
        };
        let mut wide = rect.width() - 46.0 * scale;
        let mut clicked = false;
        if self.error.is_none() && !listed.is_empty() {
            // A little smaller than the chips elsewhere, to stay between the lines.
            let small = Pen { unit: scale * 0.85, ..pen.clone() };
            let key = (doing == Doing::Browsing).then_some(CLOSE);
            let font = small.font(13.0, Weight::Regular);
            let width = small.painter.layout_no_wrap("Close".into(), font, oled::DIM).size().x + 28.0 * small.unit;
            let at = pos2(rect.right() - 17.0 * scale - width, y);
            (clicked, _) = hub::chip(ui, &small, at, "close", "Close", key, false);
            wide -= width + 8.0 * scale;
        }
        pen.text(pos2(left, y), At::Left, says, 12.0, Weight::Regular, color, wide);

        if listed.is_empty() && self.known {
            let none = if self.prompt.searching() { "Nothing found" } else { "No windows" };
            let at = room.min + vec2(12.0, 18.0) * scale;
            pen.text(at, At::Left, none, 14.0, Weight::Regular, oled::DIM, room.width());
        }
        let size = ROW * unit / theme::metrics(ui.ctx()).row;
        let mut list = hub::list_ui(ui, room, "windows");
        let lit = focused && self.prompt.item;
        let windows = &self.windows;
        let ctx = list.ctx().clone();
        let before = self.prompt.selected;
        let mut middle = None;
        let picked = items::list(&mut list, &mut self.prompt, lit, pointed, listed.len(), size, |ui, i, lit| {
            let window = &windows[listed[i]];
            let beside = match (window.workspace.as_str(), window.focused) {
                ("", false) => String::new(),
                ("", true) => "focused".into(),
                (name, false) => format!("workspace {name}"),
                (name, true) => format!("focused, workspace {name}"),
            };
            let picture = icon(&ctx, &window.app);
            let app = if window.app.is_empty() { window.name() } else { &window.app };
            let initial: String = app.chars().take(1).flat_map(char::to_uppercase).collect();
            let row = hub::Entry { name: window.name(), about: &window.app, icon: picture.as_ref(), mark: &initial };
            let response = hub::beside_row(ui, unit, ROW, lit, row, &beside, window.focused);
            if response.middle_clicked() {
                middle = Some(i);
            }
            response
        });
        if self.prompt.selected != before {
            self.chosen = listed.get(self.prompt.selected).map(|&i| self.windows[i].id);
        }
        let id = |at: usize| listed.get(at).map(|&i| self.windows[i].id);
        let close = std::mem::take(&mut self.closing) || clicked;
        let act = close
            .then(|| id(self.prompt.selected))
            .flatten()
            .or_else(|| middle.and_then(id))
            .map(Act::Close)
            .or_else(|| picked.and_then(id).map(Act::Focus));
        if act.is_some() {
            ui.ctx().request_repaint();
        }
        act
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: u64, app: &str, title: &str) -> Window {
        Window { id, app: app.into(), title: title.into(), workspace: "A".into(), focused: false }
    }

    fn listed() -> Windows {
        let mut windows = Windows::default();
        windows.got(Event::Listed(vec![window(7, "foot", "zsh"), window(8, "firefox", "A page")]));
        windows
    }

    fn key(key: Key) -> Input {
        Input::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: Default::default() }
    }

    /// The keys, then a frame as the hub draws it.
    fn frame(ctx: &egui::Context, windows: &mut Windows, events: Vec<Input>) -> Option<Act> {
        let keys = Keymap::default();
        for event in &events {
            windows.event(event, &keys);
        }
        let mut act = None;
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(700.0, 400.0));
        let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| {
            act = windows.show(ui, screen, 1.0, 1.0, &keys, true, false, false, |_, _| None);
        });
        output.textures_delta.clear();
        act
    }

    #[test]
    fn enter_goes_to_the_highlighted_window_and_delete_closes_it() {
        let (ctx, mut windows) = (egui::Context::default(), listed());
        frame(&ctx, &mut windows, Vec::new());
        assert_eq!(frame(&ctx, &mut windows, vec![key(Key::Enter)]), Some(Act::Focus(7)));
        assert_eq!(frame(&ctx, &mut windows, vec![key(Key::ArrowDown)]), None);
        assert_eq!(frame(&ctx, &mut windows, vec![key(Key::Delete)]), Some(Act::Close(8)));
        // A new order: the highlight stays on its window.
        windows.got(Event::Listed(vec![window(8, "firefox", "A page"), window(7, "foot", "zsh")]));
        frame(&ctx, &mut windows, Vec::new());
        assert_eq!(frame(&ctx, &mut windows, vec![key(Key::Enter)]), Some(Act::Focus(8)));
    }

    #[test]
    fn c_is_typed_in_the_search_and_closes_once_it_is_left() {
        let (ctx, mut windows) = (egui::Context::default(), listed());
        frame(&ctx, &mut windows, Vec::new());
        frame(&ctx, &mut windows, Vec::new());
        assert_eq!(frame(&ctx, &mut windows, vec![key(Key::C)]), None);
        windows.prompt.leave_field();
        assert_eq!(frame(&ctx, &mut windows, vec![key(Key::C)]), Some(Act::Close(7)));
    }

    #[test]
    fn the_search_is_over_titles_and_apps() {
        let mut windows = listed();
        windows.prompt.query = "page".into();
        assert_eq!(windows.listed(), [1]);
        windows.prompt.query = "foot".into();
        assert_eq!(windows.listed(), [0]);
        assert_eq!(window(1, "", " ").name(), "Untitled");
        assert_eq!(window(1, "app", "").name(), "app");
    }
}
