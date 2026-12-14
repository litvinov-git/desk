//! The hub's tools: what takes the apps' place besides the menu and the processes. Each is a `deskkit` widget with the
//! backend that does what it asks, on a thread of its own.
//!
//! A backend runs nothing until [`Tool::go_live`], which only the running hub calls; before that what is asked is only
//! noted, so a test never touches the machine. (The one exception a tool may make is to read, never to change.)

pub mod audio;
pub mod blu;
pub mod clp;
pub mod net;
pub mod pic;
pub mod wrk;

use deskkit::{keys::Keymap, prompt::Prompt};
use egui::{Context, Event, Rect, Ui};

/// Where and how a tool is drawn.
pub struct Place<'a> {
    pub rect: Rect,
    /// The scale of the card, and that of what follows the UI zoom (its list).
    pub scale: f32,
    pub unit: f32,
    pub keys: &'a Keymap,
    /// The keys come here.
    pub focused: bool,
    /// The pointer moved this frame.
    pub pointed: bool,
    /// The keybinds list is open.
    pub help: bool,
}

pub trait Tool {
    /// The hub runs: from now on the tool may start threads and programs, with `ctx` to repaint from them.
    fn go_live(&mut self, ctx: &Context);
    /// Shown: a fresh list, and the backend started.
    fn open(&mut self);
    /// Put away. What the backend was doing is still done.
    fn close(&mut self);
    /// Takes in what the backend has reported.
    fn update(&mut self) {}
    /// The prompt of its list.
    fn prompt(&self) -> &Prompt;
    /// Something is being typed that every key is part of (a password, a field).
    fn captures(&self) -> bool {
        false
    }
    /// Nothing is open over the list: Esc with nothing searched for leaves the tool.
    fn at_rest(&self) -> bool {
        true
    }
    /// The focus left.
    fn leave(&mut self) {}
    /// A key while it has the focus. Says whether the keybinds list was asked for.
    fn event(&mut self, event: &Event, keys: &Keymap) -> bool;
    fn show(&mut self, ui: &mut Ui, place: Place);
    /// What was done ends the visit to the hub (a window picked, a clip taken). Says so once.
    fn done(&mut self) -> bool {
        false
    }
    /// What matters about its subject at a glance, as (name, value), for a view with no room for the machine's panel.
    fn info(&self) -> Vec<(String, String)> {
        Vec::new()
    }
}
