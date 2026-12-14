use std::time::Duration;

use smithay::{
    backend::{
        input::{InputTime, KeyState},
        session::Session,
    },
    input::keyboard::{FilterResult, Keycode, Keysym, keysyms},
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::SERIAL_COUNTER,
    wayland::keyboard_shortcuts_inhibit::KeyboardShortcutsInhibitorSeat,
};

use crate::{
    backend::Backend,
    settings::{Action, Bind, HubView},
    state::State,
};

enum Key {
    Run(Bind),
    SwitchVt(i32),
    /// The first key after Super, unbound and typing a character: a Super tap, then the key. Holds the Super key.
    TypeInHub(Keycode),
    Swallow,
}

impl State {
    pub fn on_key(&mut self, code: Keycode, key_state: KeyState, time: InputTime) {
        // Before anything sees it: typed later, it is as if it were pressed then.
        if self.hold_key(code, key_state, time) {
            return;
        }
        let keyboard = self.keyboard.clone();
        let pressed = key_state == KeyState::Pressed;
        if pressed {
            self.cancel_drag("the user pressed a key");
        }
        // A client such as a VM or remote desktop may ask to get our shortcuts.
        let inhibited = keyboard.current_focus().is_some_and(|surface| {
            self.seat
                .keyboard_shortcuts_inhibitor_for_surface(&surface)
                .is_some_and(|inhibitor| inhibitor.is_active())
        });
        let mut tapped = false;
        // Any new key, or letting go of the repeating one, ends the repeat.
        if pressed || self.input.repeat.is_some_and(|(held, _)| held == code) {
            self.stop_repeat();
        }
        if pressed && self.config.cursor.hide_on_key_press {
            self.hide_cursor();
        }

        let key = keyboard.input(
            self,
            code,
            key_state,
            SERIAL_COUNTER.next_serial(),
            time,
            |state, modifiers, handle| {
                let sym = handle.modified_sym().raw();
                if pressed
                    && (keysyms::KEY_XF86Switch_VT_1..=keysyms::KEY_XF86Switch_VT_12).contains(&sym)
                {
                    state.input.swallowed.insert(code);
                    let vt = (sym - keysyms::KEY_XF86Switch_VT_1 + 1) as i32;
                    return FilterResult::Intercept(Key::SwitchVt(vt));
                }

                // Binds work whatever layout is selected.
                let latin = handle.raw_latin_sym_or_raw_current_sym();
                let is_super = matches!(latin, Some(Keysym::Super_L | Keysym::Super_R));
                // The Super key a tap was still possible with before this event.
                let held_super = state.input.super_tap;
                if pressed {
                    let alone = is_super && !modifiers.ctrl && !modifiers.alt && !modifiers.shift;
                    state.input.super_tap = alone.then_some(code);
                } else if is_super && state.input.super_tap.take().is_some() {
                    tapped = true;
                }

                if !pressed {
                    return if state.input.swallowed.remove(&code) {
                        FilterResult::Intercept(Key::Swallow)
                    } else {
                        FilterResult::Forward
                    };
                }
                // Behind the lock or the password prompt, only the media keys and locking work.
                let locked = state.lock.is_locked();
                let prompting = state.prompting();
                match latin.and_then(|key| state.input.bind(modifiers, key)) {
                    Some(bind)
                        if !inhibited
                            && (bind.locked || !locked)
                            && (bind.locked
                                || !prompting
                                || matches!(bind.action, Action::Lock)) =>
                    {
                        state.input.swallowed.insert(code);
                        FilterResult::Intercept(Key::Run(bind))
                    }
                    None if held_super.is_some()
                        && !inhibited
                        && handle
                            .modified_sym()
                            .key_char()
                            .is_some_and(|c| !c.is_control())
                        && state.can_type_in_hub() =>
                    {
                        held_super.map_or(FilterResult::Forward, |logo| {
                            FilterResult::Intercept(Key::TypeInHub(logo))
                        })
                    }
                    _ => FilterResult::Forward,
                }
            },
        );

        match key {
            Some(Key::Run(bind)) => {
                self.run(bind.action);
                if bind.repeat {
                    self.start_repeat(code, bind.action);
                }
            }
            Some(Key::SwitchVt(vt)) => {
                if let Some(Backend::Udev(udev)) = &mut self.backend
                    && let Err(err) = udev.session.change_vt(vt)
                {
                    tracing::warn!(?err, vt, "failed to switch VT");
                }
            }
            Some(Key::TypeInHub(logo)) => self.type_in_hub(logo, code, time),
            Some(Key::Swallow) | None => {}
        }
        if tapped
            && !inhibited
            && !self.lock.is_locked()
            && !self.prompting()
            && let Some(action) = self.config.super_tap
        {
            self.run(action);
        }
    }

    /// Whether a key typed with Super can go to the hub: tapping Super shows it, it is there to be shown, and nothing
    /// that keeps the keyboard to itself is up.
    fn can_type_in_hub(&self) -> bool {
        matches!(self.config.super_tap, Some(Action::ToggleHub))
            && !self.lock.is_locked()
            && !self.prompting()
            && self.exclusive_layer().is_none()
            && self.hub_surface(self.workspaces.active).is_some()
    }

    /// Turns Super + an unbound key into a Super tap and then the key: Super is released (the client that had the
    /// keyboard sees it go up), the hub is brought up, and the key reaches it without Super (held for the card, which
    /// takes a moment to have the keyboard). The real release of Super, later,
    /// is then of a key that is not down, which the keyboard ignores.
    fn type_in_hub(&mut self, logo: Keycode, code: Keycode, time: InputTime) {
        let keyboard = self.keyboard.clone();
        keyboard.input::<(), _>(
            self,
            logo,
            KeyState::Released,
            SERIAL_COUNTER.next_serial(),
            time,
            |_, _, _| FilterResult::Forward,
        );
        if self.hub_view() == HubView::Mini {
            // The press is on record already: it is taken back, to no one, or the held one would count as a repeat.
            keyboard.input::<(), _>(
                self,
                code,
                KeyState::Released,
                SERIAL_COUNTER.next_serial(),
                time,
                |_, _, _| FilterResult::Intercept(()),
            );
            self.open(self.config.hub.mini.command);
            self.hold_key(code, KeyState::Pressed, time);
            return;
        }
        self.show_hub();
        keyboard.input_forward(
            self,
            code,
            KeyState::Pressed,
            SERIAL_COUNTER.next_serial(),
            time,
            false,
        );
    }

    /// Releases everything held, for when the releases will not reach us (the
    /// session is switched away).
    pub fn release_all_keys(&mut self) {
        self.drop_held_keys();
        let keyboard = self.keyboard.clone();
        for code in keyboard.pressed_keys() {
            keyboard.input::<(), _>(
                self,
                code,
                KeyState::Released,
                SERIAL_COUNTER.next_serial(),
                InputTime::now(),
                |_, _, _| FilterResult::Forward,
            );
        }
        self.stop_repeat();
        self.input.swallowed.clear();
        self.input.super_tap = None;
        self.input.drag = None;
    }

    /// Ends whatever was going on, so none of it carries on behind a lock.
    pub fn release_for_lock(&mut self) {
        self.drop_held_keys();
        self.cancel_drag("the session is locking or a prompt is opening");
        self.stop_repeat();
        self.input.super_tap = None;
        self.input.drag = None;
    }

    /// Runs an action like a held key types, until `stop_repeat`.
    fn start_repeat(&mut self, code: Keycode, action: Action) {
        let delay = Duration::from_millis(self.config.keyboard.repeat_delay.max(0) as u64);
        let rate = self.config.keyboard.repeat_rate.max(1) as f64;
        let interval = Duration::from_secs_f64(1.0 / rate);
        let timer = Timer::from_duration(delay);
        let inserted = self.loop_handle.insert_source(timer, move |_, _, state| {
            state.run(action);
            TimeoutAction::ToDuration(interval)
        });
        match inserted {
            Ok(token) => self.input.repeat = Some((code, token)),
            Err(err) => tracing::warn!(?err, "failed to repeat a key"),
        }
    }

    fn stop_repeat(&mut self) {
        if let Some((_, token)) = self.input.repeat.take() {
            self.loop_handle.remove(token);
        }
    }

    /// A click or scroll while Super is down is not a tap.
    pub(crate) fn cancel_super_tap(&mut self) {
        self.input.super_tap = None;
    }
}
