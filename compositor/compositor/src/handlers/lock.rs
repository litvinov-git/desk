//! Whether the session is locked, the protocol for lock clients, and the starting of the lock client. The lock
//! screen itself is a separate program (`lock/` in the desk repository) that speaks ext-session-lock-v1. As in
//! niri, a client's lock is only confirmed once every monitor has stopped showing the session, and a live lock
//! cannot be taken over.
//!
//! Safe failure: the lock is only ever released by the client asking for it. If the client dies, the session stays
//! locked (the monitors show nothing) and the compositor starts the client again, which takes the dead lock over.
//! If the client cannot be started at all when the screen is to be locked, nothing is locked, so that a missing
//! program cannot lock the user out of a session that has no way back in. `VT` switching works throughout.

use std::{process::Command, time::Duration};

use smithay::{
    output::Output,
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_protocols::ext::session_lock::v1::server::ext_session_lock_v1::ExtSessionLockV1,
        wayland_server::{Resource, protocol::wl_output::WlOutput},
    },
    wayland::session_lock::{
        LockSurface, SessionLockHandler, SessionLockManagerState, SessionLocker,
    },
};

use crate::{model::layout::Rect, state::State};

#[derive(Default)]
pub struct Lock {
    /// The lock client's object; the session is locked while this is set, even
    /// if the client dies.
    owner: Option<ExtSessionLockV1>,
    /// Waiting for these monitors before confirming.
    pending: Option<(SessionLocker, Vec<Output>)>,
    surfaces: Vec<(Output, LockSurface)>,
}

impl Lock {
    pub fn is_locked(&self) -> bool {
        self.owner.is_some()
    }

    fn has_live_owner(&self) -> bool {
        self.owner.as_ref().is_some_and(|owner| owner.is_alive())
    }

    pub fn surface(&self, output: &Output) -> Option<&LockSurface> {
        self.surfaces
            .iter()
            .find(|(o, s)| o == output && s.alive())
            .map(|(_, s)| s)
    }

    /// A frame without session contents is on its way to this monitor.
    pub fn rendered(&mut self, output: &Output) {
        if let Some((_, waiting)) = &mut self.pending {
            waiting.retain(|o| o != output);
        }
        self.confirm_if_ready();
    }

    pub fn output_removed(&mut self, output: &Output) {
        self.surfaces.retain(|(o, _)| o != output);
        self.rendered(output);
    }

    fn confirm_if_ready(&mut self) {
        if let Some((locker, _)) = self.pending.take_if(|(_, waiting)| waiting.is_empty()) {
            locker.lock();
        }
    }

    /// Matches the surfaces to their monitors' sizes.
    pub fn reconfigure(&self, size_of: impl Fn(&Output) -> Rect) {
        for (output, surface) in &self.surfaces {
            configure(surface, size_of(output));
        }
    }
}

fn configure(surface: &LockSurface, output: Rect) {
    surface.with_pending_state(|state| {
        state.size = Some((output.size.w as u32, output.size.h as u32).into());
    });
    surface.send_configure();
}

impl SessionLockHandler for State {
    fn lock_state(&mut self) -> &mut SessionLockManagerState {
        &mut self.protocols.session_lock
    }

    fn lock(&mut self, locker: SessionLocker) {
        if self.lock.has_live_owner() {
            // Dropping the locker tells the newcomer that it failed.
            return;
        }
        self.cancel_prompt("the screen was locked");
        self.end_popup_grab();
        self.release_for_lock();
        self.lock.owner = Some(locker.ext_session_lock().clone());
        self.lock.surfaces.clear();
        self.lock.pending = Some((locker, self.outputs.clone()));
        self.lock.confirm_if_ready();
        self.refresh_focus();
        self.needs_redraw = true;
    }

    fn unlock(&mut self) {
        self.lock = Lock::default();
        self.arrange();
    }

    fn new_surface(&mut self, surface: LockSurface, output: WlOutput) {
        let Some(output) = Output::from_resource(&output) else {
            return;
        };
        configure(&surface, self.output_rect(&output));
        self.lock.surfaces.push((output, surface));
        self.refresh_focus();
    }
}

/// How often a lock client that died is looked for.
const WATCH: Duration = Duration::from_secs(2);

impl State {
    /// Locks the screen: starts the lock client, which asks for the lock itself. Nothing happens if a living client
    /// holds the lock or one is starting. A dead client's lock is taken over by the new one.
    pub fn lock_screen(&mut self) {
        self.cancel_prompt("the screen was locked");
        if self.lock.has_live_owner() || self.lock_client_running() {
            return;
        }
        self.start_lock_client();
    }

    /// Starts the lock client again if the session is locked and its client is gone.
    pub fn start_lock_watchdog(&mut self) {
        let timer = Timer::from_duration(WATCH);
        let inserted = self.loop_handle.insert_source(timer, |_, _, state| {
            if state.lock.is_locked()
                && !state.lock.has_live_owner()
                && !state.lock_client_running()
            {
                tracing::warn!("the lock client is gone; starting it again");
                state.start_lock_client();
            } else {
                // Only to not leave a zombie behind.
                state.lock_client_running();
            }
            TimeoutAction::ToDuration(WATCH)
        });
        if let Err(err) = inserted {
            tracing::warn!(?err, "a dead lock client will not be replaced");
        }
    }

    /// Whether the process started for the lock is still there. A finished one is reaped.
    fn lock_client_running(&mut self) -> bool {
        match self.lock_client.as_mut().map(|child| child.try_wait()) {
            Some(Ok(None)) => true,
            Some(_) => {
                self.lock_client = None;
                false
            }
            None => false,
        }
    }

    fn start_lock_client(&mut self) {
        // The keys and the pointer must not carry on behind the lock.
        self.end_popup_grab();
        self.release_for_lock();
        let mut command = Command::new(self.config.lock_command);
        self.set_client_env(&mut command);
        match command.spawn() {
            Ok(child) => self.lock_client = Some(child),
            Err(err) => tracing::error!(
                ?err,
                command = self.config.lock_command,
                "cannot start the lock client; not locking"
            ),
        }
    }
}
