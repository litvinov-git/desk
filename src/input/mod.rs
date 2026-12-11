//! Input events.

mod gestures;
mod hit;
mod keyboard;
mod pointer;

use std::collections::HashSet;

use smithay::{
    backend::input::{Event, InputBackend, InputEvent, KeyboardKeyEvent},
    desktop::Window,
    input::keyboard::{Keycode, Keysym, ModifiersState},
    utils::{Logical, Point},
};

use crate::{
    settings::{Action, Bind, Config, Mods},
    state::State,
};

pub struct InputState {
    /// The configured binds plus two per workspace.
    binds: Vec<Bind>,
    /// Keys whose press was handled by a bind, so the release is too.
    swallowed: HashSet<Keycode>,
    /// Super is down and nothing else has happened since.
    super_tap: bool,
    /// Split resize with Super + right button: window and last position.
    pub drag: Option<(Window, Point<f64, Logical>)>,
    /// Where a client that locked the pointer wants it to reappear.
    pub cursor_hint: Option<Point<f64, Logical>>,
}

impl InputState {
    pub fn new(config: &Config) -> Self {
        let workspaces = config.workspaces.iter().enumerate().flat_map(|(i, ws)| {
            [
                (config.show_mods, Action::Show(i)),
                (config.move_mods, Action::MoveTo(i)),
            ]
            .map(|(mods, action)| Bind {
                mods,
                key: ws.key,
                action,
            })
        });
        Self {
            binds: config.binds.iter().copied().chain(workspaces).collect(),
            swallowed: HashSet::new(),
            super_tap: false,
            drag: None,
            cursor_hint: None,
        }
    }

    fn action(&self, held: &ModifiersState, key: Keysym) -> Option<Action> {
        let held = Mods {
            logo: held.logo,
            ctrl: held.ctrl,
            alt: held.alt,
            shift: held.shift,
        };
        self.binds
            .iter()
            .find(|b| b.mods == held && Keysym::new(b.key) == key)
            .map(|b| b.action)
    }
}

impl State {
    pub fn handle_input<B: InputBackend>(&mut self, event: InputEvent<B>) {
        match event {
            InputEvent::Keyboard { event } => {
                self.on_key(event.key_code(), event.state(), event.time())
            }
            InputEvent::PointerMotion { event } => self.on_relative_motion::<B>(event),
            InputEvent::PointerMotionAbsolute { event } => self.on_absolute_motion::<B>(event),
            InputEvent::PointerButton { event } => self.on_button::<B>(event),
            InputEvent::PointerAxis { event } => self.on_axis::<B>(event),
            other => self.on_gesture(other),
        }
    }
}
