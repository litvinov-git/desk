//! Runs the built in lock screen inside the compositor. `prompt`, `auth` and
//! `ui` stand on their own; this ties them to the event loop, and
//! `render::lock` draws them.

pub mod auth;
pub mod battery;
mod prompt;
pub mod ui;

use std::time::Duration;

use self::{battery::Battery, prompt::Prompt, ui::local_time};
use crate::state::State;
use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    reexports::calloop::{
        LoopHandle, RegistrationToken,
        channel::{self, Sender},
        timer::{TimeoutAction, Timer},
    },
};

pub struct Lockscreen {
    pub prompt: Prompt,
    /// Looked at every second while locked.
    pub battery: Option<Battery>,
    results: Sender<Result<(), String>>,
    clock: Option<RegistrationToken>,
}

impl Lockscreen {
    pub fn new(handle: &LoopHandle<'static, State>) -> Result<Self, Box<dyn std::error::Error>> {
        let (results, checked) = channel::channel();
        handle.insert_source(checked, |event, _, state| {
            if let channel::Event::Msg(result) = event {
                state.on_password_checked(result);
            }
        })?;
        Ok(Self {
            prompt: Prompt::default(),
            battery: None,
            results,
            clock: None,
        })
    }
}

impl State {
    /// Locks the session with the built in lock screen, unless a lock client
    /// already holds it. One that died is taken over, so it can be unlocked.
    pub fn lock_screen(&mut self) {
        if !self.lock.engage() {
            return;
        }
        self.end_popup_grab();
        self.release_for_lock();
        self.lockscreen.prompt.clear();

        self.lockscreen.battery = battery::read();
        let mut minute = local_time(c"%H:%M");
        let timer = Timer::from_duration(Duration::from_secs(1));
        let inserted = self.loop_handle.insert_source(timer, move |_, _, state| {
            let now = local_time(c"%H:%M");
            let battery = battery::read();
            if now != minute || battery != state.lockscreen.battery {
                minute = now;
                state.lockscreen.battery = battery;
                state.needs_redraw = true;
            }
            TimeoutAction::ToDuration(Duration::from_secs(1))
        });
        match inserted {
            Ok(token) => self.lockscreen.clock = Some(token),
            Err(err) => tracing::warn!(?err, "the lock screen's clock will not tick"),
        }
        self.refresh_focus();
        self.needs_redraw = true;
    }

    /// A key pressed on the built in lock screen.
    pub fn on_lock_key(&mut self, sym: Keysym, modifiers: ModifiersState) {
        let shortcut = modifiers.logo || modifiers.alt;
        let prompt = &mut self.lockscreen.prompt;
        if let Some(password) = prompt.key(sym, modifiers.ctrl, shortcut) {
            let results = self.lockscreen.results.clone();
            // Off the main thread, as PAM stalls on a wrong password.
            let spawned = std::thread::Builder::new()
                .name("pam".into())
                .spawn(move || {
                    let _ = results.send(auth::check(&password));
                });
            if let Err(err) = spawned {
                prompt.checked(Err(format!("cannot check: {err}")));
            }
        }
    }

    fn on_password_checked(&mut self, result: Result<(), String>) {
        if self.lockscreen.prompt.checked(result) {
            self.unlock_screen();
        }
        self.needs_redraw = true;
    }

    fn unlock_screen(&mut self) {
        if let Some(clock) = self.lockscreen.clock.take() {
            self.loop_handle.remove(clock);
        }
        self.lockscreen.prompt.clear();
        self.lock_renderer.clear();
        self.lock.release();
        self.arrange();
    }
}
