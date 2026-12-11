use smithay::{
    backend::{
        input::{InputTime, KeyState},
        session::Session,
    },
    input::keyboard::{FilterResult, Keycode, Keysym, keysyms},
    utils::SERIAL_COUNTER,
    wayland::keyboard_shortcuts_inhibit::KeyboardShortcutsInhibitorSeat,
};

use crate::{backend::Backend, settings::Action, state::State};

enum Key {
    Run(Action),
    SwitchVt(i32),
    Swallow,
}

impl State {
    pub fn on_key(&mut self, code: Keycode, key_state: KeyState, time: InputTime) {
        let keyboard = self.keyboard.clone();
        let pressed = key_state == KeyState::Pressed;
        // A client such as a VM or remote desktop may ask to get our shortcuts.
        let inhibited = keyboard.current_focus().is_some_and(|surface| {
            self.seat
                .keyboard_shortcuts_inhibitor_for_surface(&surface)
                .is_some_and(|inhibitor| inhibitor.is_active())
        });
        let mut tapped = false;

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
                if pressed {
                    state.input.super_tap =
                        is_super && !modifiers.ctrl && !modifiers.alt && !modifiers.shift;
                } else if is_super && state.input.super_tap {
                    state.input.super_tap = false;
                    tapped = true;
                }

                if !pressed {
                    return if state.input.swallowed.remove(&code) {
                        FilterResult::Intercept(Key::Swallow)
                    } else {
                        FilterResult::Forward
                    };
                }
                if state.lock.is_locked() || inhibited {
                    return FilterResult::Forward;
                }
                match latin.and_then(|key| state.input.action(modifiers, key)) {
                    Some(action) => {
                        state.input.swallowed.insert(code);
                        FilterResult::Intercept(Key::Run(action))
                    }
                    None => FilterResult::Forward,
                }
            },
        );

        match key {
            Some(Key::Run(action)) => self.run(action),
            Some(Key::SwitchVt(vt)) => {
                if let Some(Backend::Udev(udev)) = &mut self.backend
                    && let Err(err) = udev.session.change_vt(vt)
                {
                    tracing::warn!(?err, vt, "failed to switch VT");
                }
            }
            Some(Key::Swallow) | None => {}
        }
        if tapped
            && !inhibited
            && !self.lock.is_locked()
            && let Some(action) = self.config.super_tap
        {
            self.run(action);
        }
    }

    /// Releases everything held, for when the releases will not reach us (the
    /// session is switched away).
    pub fn release_all_keys(&mut self) {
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
        self.input.swallowed.clear();
        self.input.super_tap = false;
        self.input.drag = None;
    }

    /// A click or scroll while Super is down is not a tap.
    pub(super) fn cancel_super_tap(&mut self) {
        self.input.super_tap = false;
    }
}
