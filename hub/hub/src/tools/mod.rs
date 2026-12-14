//! The hub's tools: what takes the apps' place besides the menu and the processes. Each is a `deskkit` widget with the
//! backend that does what it asks, on a thread of its own.
//!
//! A backend runs nothing until [`Tool::go_live`], which only the running hub calls; before that what is asked is only
//! noted, so a test never touches the machine. (The one exception a tool may make is to read, never to change.)

pub mod aud;
pub mod blu;
pub mod clp;
pub mod mus;
pub mod net;
pub mod pic;
pub mod wrk;

use deskkit::{hub::Place, keys::Keymap, mini::Sound, nav::Direction, prompt::Prompt};
use egui::{Context, Event, Ui};

/// A tool's line to its backend, which is made only once the hub runs; until then what is asked is noted, for the tests.
pub struct Link<B, A> {
    ctx: Option<Context>,
    pub backend: Option<B>,
    /// What was asked where nothing runs.
    #[cfg(test)]
    pub sent: Vec<A>,
    #[cfg(not(test))]
    sent: std::marker::PhantomData<A>,
}

impl<B, A> Default for Link<B, A> {
    fn default() -> Self {
        Self { ctx: None, backend: None, sent: Default::default() }
    }
}

impl<B, A> Link<B, A> {
    pub fn go_live(&mut self, ctx: &Context) {
        self.ctx = Some(ctx.clone());
    }

    /// Starts the backend anew, if the hub runs.
    pub fn open(&mut self, start: impl FnOnce(Context) -> B) {
        self.backend = self.ctx.clone().map(start);
    }

    pub fn close(&mut self) {
        self.backend = None;
    }

    /// The hub's context, once it runs.
    pub fn ctx(&self) -> Option<&Context> {
        self.ctx.as_ref()
    }

    pub fn ask(&mut self, act: A, send: impl FnOnce(&B, A)) {
        match &self.backend {
            Some(backend) => send(backend, act),
            #[cfg(test)]
            None => self.sent.push(act),
            #[cfg(not(test))]
            None => {}
        }
    }
}

/// What a backend calls from its thread when it has something to report.
pub fn wake(ctx: Context) -> impl Fn() + Clone + Send + Sync + 'static {
    move || ctx.request_repaint()
}

/// What the mini hub's header says while a tool is shown.
pub enum Header {
    /// The machine in brief: the tool has nothing more to say.
    Brief,
    /// None: the tool's list takes the whole card.
    Bare,
    /// What matters about the tool's subject, as (name, value).
    Info(Vec<(String, String)>),
    /// The output and the input in use.
    Sound(Option<Sound>, Option<Sound>),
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
    /// Shift with a motion: goes to the panel that way (a directory, a list). Says whether it has panels and took it;
    /// else the key is the hub's, for its columns.
    fn panel(&mut self, _way: Direction) -> bool {
        false
    }
    /// The machine is read again: what changes by itself is looked at anew.
    fn sample(&mut self) {}
    /// It takes all of the hub's room, or the whole of the mini hub's card with no header over it.
    fn fills(&self) -> bool {
        false
    }
    /// Esc had nothing left to close in it: it is to be left. Says so once.
    fn left(&mut self) -> bool {
        false
    }
    /// A key while it has the focus. Says whether the keybinds list was asked for.
    fn event(&mut self, event: &Event, keys: &Keymap) -> bool;
    fn show(&mut self, ui: &mut Ui, place: Place);
    /// What was done ends the visit to the hub (a window picked, a clip taken). Says so once.
    fn done(&mut self) -> bool {
        false
    }
    /// The mini hub's header while it is shown.
    fn header(&self) -> Header {
        Header::Brief
    }
}
