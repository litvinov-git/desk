//! Type-ahead for what a key opens (`Action::Open`): the program is started with an xdg-activation token, what is typed
//! is held, and once the program that showed the token has the keyboard it is typed to it. Without this it would go to
//! the window that still has the keyboard while the program comes up.

use smithay::{
    backend::input::{InputTime, KeyState},
    input::keyboard::Keycode,
    reexports::{
        calloop::{
            RegistrationToken,
            timer::{TimeoutAction, Timer},
        },
        wayland_server::{Resource, protocol::wl_surface::WlSurface},
    },
    wayland::xdg_activation::XdgActivationToken,
};

use crate::state::State;

/// Keys waiting to be typed, in order.
#[derive(Default)]
struct Queue(Vec<(Keycode, KeyState, InputTime)>);

impl Queue {
    /// Takes an event, unless it is the release of a key that went down before the queue began: whoever saw that key go
    /// down must see it come up.
    fn take(&mut self, code: Keycode, key_state: KeyState, time: InputTime) -> bool {
        let ours = key_state == KeyState::Pressed
            || self
                .0
                .iter()
                .any(|&(held, state, _)| held == code && state == KeyState::Pressed);
        if ours {
            self.0.push((code, key_state, time));
        }
        ours
    }
}

pub(super) struct Hold {
    token: XdgActivationToken,
    /// The surface the token was shown for.
    claimed: Option<WlSurface>,
    queue: Queue,
    timer: RegistrationToken,
}

impl State {
    /// Starts a program that takes the keyboard, and holds what is typed until it has it.
    pub fn open(&mut self, command: &str) {
        self.hold_for(|state, token| state.spawn_with_token(command, token));
    }

    /// Holds what is typed for whatever `start` brings up, which is given the token to show; without one, if keys
    /// cannot be held.
    pub(crate) fn hold_for(&mut self, start: impl FnOnce(&Self, Option<&str>)) {
        self.drop_held_keys();
        let timer = Timer::from_duration(self.config.typeahead_timeout);
        let timer = self.loop_handle.insert_source(timer, |_, _, state| {
            // The timer is removed by returning.
            if let Some(hold) = state.input.hold.take() {
                state.protocols.xdg_activation.remove_token(&hold.token);
            }
            TimeoutAction::Drop
        });
        let timer = match timer {
            Ok(timer) => timer,
            Err(err) => {
                tracing::warn!(?err, "failed to hold keys");
                return start(self, None);
            }
        };
        let token = self
            .protocols
            .xdg_activation
            .create_external_token(None)
            .0
            .clone();
        start(self, Some(token.as_str()));
        self.input.hold = Some(Hold {
            token,
            claimed: None,
            queue: Queue::default(),
            timer,
        });
    }

    /// Whether a key event was put by for later.
    pub(super) fn hold_key(&mut self, code: Keycode, key_state: KeyState, time: InputTime) -> bool {
        self.input
            .hold
            .as_mut()
            .is_some_and(|hold| hold.queue.take(code, key_state, time))
    }

    /// The program that the keys are held for has shown its token.
    pub fn claim_held_keys(&mut self, token: &XdgActivationToken, surface: &WlSurface) {
        if let Some(hold) = &mut self.input.hold
            && hold.token == *token
        {
            hold.claimed = Some(surface.clone());
        }
    }

    /// Types the held keys once the keyboard is where they are meant to go.
    pub fn type_held_keys(&mut self) {
        let focus = self.keyboard.current_focus();
        let arrived = self.input.hold.as_ref().is_some_and(|hold| {
            matches!((&hold.claimed, &focus), (Some(claimed), Some(focus))
                if claimed.id().same_client_as(&focus.id()))
        });
        if !arrived {
            return;
        }
        for (code, key_state, time) in self.end_hold() {
            self.on_key(code, key_state, time);
        }
    }

    /// Forgets the held keys, when they must not reach anyone.
    pub fn drop_held_keys(&mut self) {
        self.end_hold();
    }

    fn end_hold(&mut self) -> Vec<(Keycode, KeyState, InputTime)> {
        let Some(hold) = self.input.hold.take() else {
            return Vec::new();
        };
        self.loop_handle.remove(hold.timer);
        self.protocols.xdg_activation.remove_token(&hold.token);
        hold.queue.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_is_held_only_if_its_press_was() {
        let (print, w) = (Keycode::new(107), Keycode::new(25));
        let mut queue = Queue::default();
        let now = InputTime::now();
        assert!(queue.take(w, KeyState::Pressed, now));
        // The key that opened the program, let go of after the hold began.
        assert!(!queue.take(print, KeyState::Released, now));
        assert!(queue.take(w, KeyState::Released, now));
        let held: Vec<_> = queue
            .0
            .iter()
            .map(|&(code, state, _)| (code, state))
            .collect();
        assert_eq!(held, [(w, KeyState::Pressed), (w, KeyState::Released)]);
    }
}
