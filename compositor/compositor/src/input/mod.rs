//! Input events.

pub mod devices;
mod gestures;
mod hit;
mod keyboard;
mod pointer;
mod typeahead;

use std::collections::HashSet;

use smithay::{
    backend::input::{
        Event as _, InputBackend, InputEvent, KeyboardKeyEvent, Switch as HardwareSwitch,
        SwitchState, SwitchToggleEvent,
    },
    desktop::Window,
    input::keyboard::{Keycode, Keysym, ModifiersState},
    reexports::calloop::RegistrationToken,
    utils::{Logical, Point},
};

use crate::{
    api::{Event, Switch},
    settings::{Action, Bind, Config, Keymap, Mods},
    state::State,
};

pub struct InputState {
    /// The one in use, which follows the keyboard being typed on.
    keymap: Keymap,
    /// The configured binds plus two per workspace.
    binds: Vec<Bind>,
    /// Keys whose press was handled by a bind, so the release is too.
    swallowed: HashSet<Keycode>,
    /// The held key whose bind is repeating, and its timer.
    repeat: Option<(Keycode, RegistrationToken)>,
    /// The Super key that is down, while nothing else has happened since.
    super_tap: Option<Keycode>,
    /// Keys held for a program that was just opened.
    hold: Option<typeahead::Hold>,
    /// Split resize with Super + right button: window and last position.
    pub drag: Option<(Window, Point<f64, Logical>)>,
    /// Mouse buttons the user is holding down.
    pub buttons: HashSet<u32>,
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
                locked: false,
                repeat: false,
            })
        });
        Self {
            binds: config.binds.iter().copied().chain(workspaces).collect(),
            keymap: config.keyboard.keymap,
            swallowed: HashSet::new(),
            repeat: None,
            super_tap: None,
            hold: None,
            drag: None,
            buttons: HashSet::new(),
            cursor_hint: None,
        }
    }

    fn bind(&self, held: &ModifiersState, key: Keysym) -> Option<Bind> {
        let held = Mods {
            logo: held.logo,
            ctrl: held.ctrl,
            alt: held.alt,
            shift: held.shift,
        };
        self.binds
            .iter()
            .find(|b| b.mods == held && Keysym::new(b.key) == key)
            .copied()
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
            InputEvent::SwitchToggle { event } => {
                let switch = match event.switch() {
                    Some(HardwareSwitch::Lid) => Switch::Lid,
                    Some(HardwareSwitch::TabletMode) => Switch::TabletMode,
                    _ => return,
                };
                self.events.push(Event::Switch {
                    switch,
                    on: event.state() == SwitchState::On,
                });
            }
            other => self.on_gesture(other),
        }
    }
}
