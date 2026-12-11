//! The built in lock screen: what is typed, checking it, and the clock. It is
//! drawn by `render::lock`.

pub mod auth;
pub mod ui;

use std::{ffi::CStr, time::Duration};

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    reexports::calloop::{
        LoopHandle, RegistrationToken,
        channel::{self, Sender},
        timer::{TimeoutAction, Timer},
    },
};
use zeroize::{Zeroize, Zeroizing};

use crate::state::State;

/// Room is set aside up front, so growing never leaves copies behind.
const MAX_PASSWORD: usize = 512;

pub struct Lockscreen {
    password: Zeroizing<String>,
    checking: bool,
    /// Why the last attempt failed.
    message: Option<String>,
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
            password: Zeroizing::new(String::with_capacity(MAX_PASSWORD)),
            checking: false,
            message: None,
            results,
            clock: None,
        })
    }

    pub fn typed(&self) -> usize {
        self.password.chars().count()
    }

    pub fn checking(&self) -> bool {
        self.checking
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    fn reset(&mut self) {
        self.password.zeroize();
        self.message = None;
    }
}

/// The local time in `strftime` notation.
pub fn local_time(format: &CStr) -> String {
    let mut buffer = [0u8; 64];
    // Safety: the buffer's length is passed along with it.
    let length = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut local = std::mem::zeroed();
        libc::localtime_r(&now, &mut local);
        libc::strftime(
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            format.as_ptr(),
            &local,
        )
    };
    String::from_utf8_lossy(&buffer[..length]).into_owned()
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
        self.lockscreen.reset();

        let mut minute = local_time(c"%H:%M");
        let timer = Timer::from_duration(Duration::from_secs(1));
        let inserted = self.loop_handle.insert_source(timer, move |_, _, state| {
            let now = local_time(c"%H:%M");
            if now != minute {
                minute = now;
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
        let ctrl = modifiers.ctrl;
        // Shortcuts are not part of a password.
        let shortcut = ctrl || modifiers.logo || modifiers.alt;
        let lock = &mut self.lockscreen;
        if lock.checking {
            return;
        }
        match sym {
            Keysym::Return | Keysym::KP_Enter => self.check_password(),
            Keysym::Escape => lock.reset(),
            Keysym::BackSpace if ctrl => lock.reset(),
            Keysym::u if ctrl => lock.reset(),
            Keysym::BackSpace => {
                lock.password.pop();
            }
            _ => {
                if let Some(c) = sym.key_char()
                    && !shortcut
                    && !c.is_control()
                    && lock.password.len() + c.len_utf8() <= MAX_PASSWORD
                {
                    lock.password.push(c);
                    lock.message = None;
                }
            }
        }
    }

    fn check_password(&mut self) {
        let lock = &mut self.lockscreen;
        // Not worth counting against the account.
        if lock.password.is_empty() {
            return;
        }
        let password = lock.password.clone();
        lock.password.zeroize();
        lock.message = None;
        let results = lock.results.clone();
        // Off the main thread, as PAM stalls on a wrong password.
        let spawned = std::thread::Builder::new()
            .name("pam".into())
            .spawn(move || {
                let _ = results.send(auth::check(&password));
            });
        match spawned {
            Ok(_) => lock.checking = true,
            Err(err) => lock.message = Some(format!("cannot check: {err}")),
        }
    }

    fn on_password_checked(&mut self, result: Result<(), String>) {
        self.lockscreen.checking = false;
        match result {
            Ok(()) => self.unlock_screen(),
            Err(message) => self.lockscreen.message = Some(message),
        }
        self.needs_redraw = true;
    }

    fn unlock_screen(&mut self) {
        if let Some(clock) = self.lockscreen.clock.take() {
            self.loop_handle.remove(clock);
        }
        self.lockscreen.reset();
        self.lock_renderer.clear();
        self.lock.release();
        self.arrange();
    }
}
