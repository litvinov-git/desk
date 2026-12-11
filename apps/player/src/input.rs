//! What the keyboard and the pointer do: every event is routed from here. `deskkit::input` says which key was
//! pressed, this says what that means given what is open and focused.

use crate::{
    app::App,
    pages::{Env, options::Keys as _, prompt::Prompt},
    player::Cmd,
    view::{Focus, View},
};
use deskkit::{
    input::{self as keyboard, Pressed},
    routing::{self, Command},
};
use deskkit_core::nav::{Direction, Nav};
use egui::{Event, Key};
use mpdgrid_core::options::{Options, Step};

/// How far the left and right arrows seek, in seconds.
const SEEK: f64 = 5.0;

impl App {
    /// Whether the pointer did something this frame and may take the focus or the highlight (config: `mouse_focus`).
    pub(crate) fn pointed(&self, ui: &egui::Ui) -> bool {
        let used = |e: &Event| matches!(e, Event::PointerMoved(_) | Event::PointerButton { .. });
        self.mouse_focus && ui.input(|i| i.events.iter().any(used))
    }

    /// Moves the focus `way`: to the page that lies that way in the split view. The single view shows one page, so any
    /// direction leads to the other one: back to the first page or on to the second.
    fn move_focus(&mut self, way: Direction, two_pages: bool) {
        if !two_pages {
            return;
        }
        if self.view == View::Split {
            if let Some(page) = self.regions.towards(self.focus, way) {
                self.focus = page;
            }
        } else {
            let now_playing = deskkit::layout::side_first(self.wide, self.sides) == way.is_backward();
            self.focus = if now_playing { Focus::NowPlaying } else { Focus::Albums };
        }
    }

    /// Moves `by` seconds through the current song.
    fn seek(&self, by: f64, env: &Env) {
        if env.playing.is_some() {
            self.backend.send(Cmd::Seek((env.elapsed.as_secs_f64() + by).max(0.0)));
        }
    }

    /// The keys of this frame. The arrow keys and, while the options or the keybinds are open, the typed keys are ours:
    /// no widget under them (the search field, say) should see them.
    pub(crate) fn input(&mut self, ui: &egui::Ui, env: &Env, two_pages: bool) {
        let events = ui.input(|i| i.events.clone());
        self.spaced = events.iter().any(|e| matches!(e, Event::Text(t) if t == " "));
        for event in &events {
            self.on_event(event, env, two_pages);
        }
        // The new playlist's name field moves its cursor with the arrows.
        let naming = self.options.as_ref().is_some_and(|o| !o.swallows_keys());
        let swallow = self.help || self.options.as_ref().is_some_and(Options::swallows_keys);
        let ours = |e: &Event| match e {
            // Plain arrows only: with Shift or Ctrl they still select and jump in a text field.
            Event::Key { key: Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight, modifiers, .. } => {
                modifiers.is_none() && !naming
            }
            Event::Text(_) => swallow,
            Event::Key { key, .. } => swallow && *key != Key::Escape,
            _ => false,
        };
        ui.input_mut(|i| i.events.retain(|e| !ours(e)));
    }

    /// Hands an event to the page with the focus: its search, sort and options keys.
    fn page_handle(&mut self, event: &Event, env: &Env, two_pages: bool) {
        if self.on_albums(two_pages) {
            self.albums.handle(event, &self.keys);
        } else {
            self.np.handle(event, &self.keys, env.queue, env.playing, &self.backend);
        }
    }

    /// The keys that act on playback from anywhere but a text field: next, previous, seek and Space. Returns whether
    /// `event` was one of them.
    fn playback(&self, event: &Event, env: &Env) -> bool {
        if self.keys.next.pressed(event) {
            self.backend.send(Cmd::Next);
        } else if self.keys.previous.pressed(event) {
            self.backend.send(Cmd::Prev);
        } else if keyboard::plain(event, Key::ArrowLeft) {
            self.seek(-SEEK, env);
        } else if keyboard::plain(event, Key::ArrowRight) {
            self.seek(SEEK, env);
        } else if keyboard::plain(event, Key::Space) && self.spaced {
            // Holding Space does not keep toggling.
            if !matches!(event, Event::Key { repeat: true, .. }) {
                self.backend.send(Cmd::Toggle);
            }
        } else {
            return false;
        }
        true
    }

    /// One key event. An open keybinds list takes the keyboard, then open options; the search field takes the
    /// letters; otherwise the keys move, switch the view, play and pause, or go to the page's search and sort.
    fn on_event(&mut self, event: &Event, env: &Env, two_pages: bool) {
        let k = &self.keys;
        // The panes that take over the keyboard come first.
        if self.help {
            if routing::closes_help(k, event) {
                self.help = false;
            } else {
                self.playback(event, env);
            }
            return;
        }
        if let Some(options) = &self.options
            && options.swallows_keys()
            && !options.takes(event)
            && self.playback(event, env)
        {
            return;
        }
        let k = &self.keys;
        if let Some(options) = &mut self.options {
            match options.handle(event, &k.options, env.playlists) {
                Step::Stay => {}
                Step::Close => self.options = None,
                Step::Do(action) => self.run_option(action, env.albums),
            }
            return;
        }
        // The keys' meaning is `deskkit::routing`'s; what each does here is below.
        let keys = self.keys.clone();
        let command = routing::command(&keys, event, Some(&*self.prompt(two_pages)));
        let (prompting, takes_text) = {
            let p = self.prompt(two_pages);
            (p.prompting(), p.takes_text())
        };
        match command {
            Command::Move(nav) => {
                // A move key brings a highlight back first. Enter then only does that, and so does any move in the queue,
                // where the highlight comes back on the playing song.
                if self.ensure_item(two_pages, env.playing) && (nav == Nav::Enter || !self.on_albums(two_pages)) {
                    return;
                }
                self.prompt(two_pages).go(nav);
            }
            Command::View => self.view = self.view.toggled(),
            Command::Help => self.help = true,
            // The highlighted item's options, or the playing one's when nothing is highlighted.
            Command::Options => self.prompt(two_pages).ask_options(),
            Command::Focus(way) => self.move_focus(way, two_pages),
            // Playback keys, unless the search field or the sort list wants the letters.
            _ if !takes_text && !(prompting && keyboard::typed(event).is_some()) && self.playback(event, env) => {}
            Command::Leave => self.prompt(two_pages).item = false,
            Command::Other => {
                self.page_handle(event, env, two_pages);
                // The search needs a highlight: Enter plays it.
                if self.prompt(two_pages).takes_text() {
                    self.ensure_item(two_pages, env.playing);
                }
            }
        }
    }

    /// The prompt of the page that has the keyboard.
    fn prompt(&mut self, two_pages: bool) -> &mut Prompt {
        if self.on_albums(two_pages) { &mut self.albums.prompt } else { &mut self.np.prompt }
    }

    /// The albums have the keys (the only page there is without a song).
    fn on_albums(&self, two_pages: bool) -> bool {
        !two_pages || self.focus == Focus::Albums
    }

    /// Gives the focused page a highlighted item if it has none (in Now playing, the playing song). Returns whether it
    /// had none.
    fn ensure_item(&mut self, two_pages: bool, playing: Option<usize>) -> bool {
        let prompt = self.prompt(two_pages);
        let missing = !std::mem::replace(&mut prompt.item, true);
        if missing && !self.on_albums(two_pages) {
            self.np.focus_playing(playing.unwrap_or(0));
        }
        missing
    }

    /// The pointer picks the focused page in the split view, only when it moves (or the focus keys would be undone).
    pub(crate) fn focus_under_pointer(&mut self, ui: &egui::Ui, pointed: bool) {
        // Not while a search is being typed: the letters would turn into keybinds on the other page.
        if self.prompt(true).takes_text() {
            return;
        }
        if let Some(page) = deskkit::focus::under_pointer(ui, pointed, &self.regions)
            && page != self.focus
        {
            self.focus = page;
            ui.ctx().request_repaint();
        }
    }
}
