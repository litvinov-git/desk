//! Whether the session is locked, and the protocol for lock clients. As in
//! niri, a client's lock is only confirmed once every monitor has stopped
//! showing the session, and a live lock cannot be taken over.

use smithay::{
    output::Output,
    reexports::{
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
    /// Locked by `crate::lockscreen`.
    builtin: bool,
}

impl Lock {
    pub fn is_locked(&self) -> bool {
        self.owner.is_some() || self.builtin
    }

    pub fn is_builtin(&self) -> bool {
        self.builtin
    }

    /// Locks for the built in lock screen. False if the session is already
    /// locked by it or by a living client.
    pub fn engage(&mut self) -> bool {
        if self.builtin || self.has_live_owner() {
            return false;
        }
        *self = Lock {
            builtin: true,
            ..Lock::default()
        };
        true
    }

    pub fn release(&mut self) {
        *self = Lock::default();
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
        if self.lock.builtin || self.lock.has_live_owner() {
            // Dropping the locker tells the newcomer that it failed.
            return;
        }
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
