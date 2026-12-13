//! Windows and popups. Popup grabs follow anvil, with niri's rules for refusing
//! them.

use smithay::{
    desktop::{
        PopupKeyboardGrab, PopupKind, PopupManager, PopupPointerGrab, PopupUngrabStrategy,
        WindowSurfaceType, find_popup_root_surface, get_popup_toplevel_coords,
        layer_map_for_output,
    },
    input::{Seat, pointer::Focus},
    reexports::{
        wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as DecorationMode,
        wayland_server::protocol::{wl_output::WlOutput, wl_seat::WlSeat, wl_surface::WlSurface},
    },
    utils::Serial,
    wayland::{
        seat::WaylandFocus,
        shell::xdg::{
            PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
            decoration::XdgDecorationHandler,
        },
        xdg_activation::{
            XdgActivationHandler, XdgActivationState, XdgActivationToken, XdgActivationTokenData,
        },
        xdg_foreign::{XdgForeignHandler, XdgForeignState},
    },
};

use crate::state::State;

/// An activation request older than this is ignored.
const ACTIVATION_TIMEOUT_SECS: u64 = 10;

impl XdgShellHandler for State {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.protocols.xdg_shell
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        self.pending.push(surface);
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        self.pending.retain(|t| t != &surface);
        if let Some(window) = self.window_of(surface.wl_surface()) {
            self.unmap_window(&window);
        }
    }

    fn parent_changed(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_of(surface.wl_surface()) {
            self.settle_window(&window);
        }
    }

    fn fullscreen_request(&mut self, surface: ToplevelSurface, _output: Option<WlOutput>) {
        self.set_fullscreen(&surface, true);
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        self.set_fullscreen(&surface, false);
    }

    fn new_popup(&mut self, surface: PopupSurface, positioner: PositionerState) {
        surface.with_pending_state(|state| state.geometry = positioner.get_geometry());
        self.unconstrain(&surface);
        if let Err(err) = self.popups.track_popup(PopupKind::Xdg(surface)) {
            tracing::warn!(?err, "failed to track popup");
        }
    }

    fn popup_destroyed(&mut self, _surface: PopupSurface) {
        self.needs_redraw = true;
    }

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        self.unconstrain(&surface);
        surface.send_repositioned(token);
    }

    fn grab(&mut self, surface: PopupSurface, seat: WlSeat, serial: Serial) {
        let Some(seat) = Seat::<State>::from_resource(&seat) else {
            return;
        };
        let kind = PopupKind::Xdg(surface);
        let Ok(root) = find_popup_root_surface(&kind) else {
            return;
        };
        if !self.may_grab(&root) {
            let _ = PopupManager::dismiss_popup(&root, &kind);
            return;
        }
        let Ok(mut grab) = self.popups.grab_popup(root.clone(), kind, &seat, serial) else {
            return;
        };
        let (keyboard, pointer) = (self.keyboard.clone(), self.pointer.clone());
        let previous = grab.previous_serial().unwrap_or(serial);
        let ours = |has_grab: &dyn Fn(Serial) -> bool| has_grab(serial) || has_grab(previous);
        let with_keyboard = self.menu_takes_keyboard(&root);
        if (with_keyboard && keyboard.is_grabbed() && !ours(&|s| keyboard.has_grab(s)))
            || (pointer.is_grabbed() && !ours(&|s| pointer.has_grab(s)))
        {
            grab.ungrab(PopupUngrabStrategy::All);
            return;
        }
        // Stored first, so that focus updates leave the menu alone.
        self.popup_grab = Some((root, grab.clone()));
        if with_keyboard {
            keyboard.set_focus(self, grab.current_grab(), serial);
            keyboard.set_grab(self, PopupKeyboardGrab::new(&grab), serial);
        }
        pointer.set_grab(self, PopupPointerGrab::new(&grab), serial, Focus::Keep);
    }
}

impl State {
    /// Only what the user is looking at may open a menu that takes all input.
    fn may_grab(&self, root: &WlSurface) -> bool {
        if self.lock.is_locked() || self.prompting() {
            return false;
        }
        let exclusive = self.exclusive_layer();
        if self.layer_of(root, WindowSurfaceType::TOPLEVEL).is_some() {
            return exclusive.is_none_or(|l| l == *root);
        }
        exclusive.is_none()
            && self
                .focused_window()
                .is_some_and(|w| w.wl_surface().is_some_and(|s| *s == *root))
    }

    pub fn commit_popup(&mut self, surface: &WlSurface) {
        self.popups.commit(surface);
        if let Some(PopupKind::Xdg(popup)) = self.popups.find_popup(surface)
            && !popup.is_initial_configure_sent()
            && let Err(err) = popup.send_configure()
        {
            tracing::warn!(?err, "failed to configure popup");
        }
    }

    /// Keeps a popup on the monitor of its window or panel.
    pub fn unconstrain(&self, popup: &PopupSurface) {
        let kind = PopupKind::Xdg(popup.clone());
        let Ok(root) = find_popup_root_surface(&kind) else {
            return;
        };
        let window = (0..self.outputs.len()).find_map(|monitor| {
            self.visible(monitor)
                .into_iter()
                .find(|p| p.window.wl_surface().is_some_and(|s| *s == root))
                .map(|p| (self.output_rect(&self.outputs[monitor]), p.content().loc))
        });
        let layer = || {
            let (output, layer) = self.layer_of(&root, WindowSurfaceType::TOPLEVEL)?;
            let screen = self.output_rect(&output);
            let at = layer_map_for_output(&output).layer_geometry(&layer)?.loc;
            Some((screen, screen.loc + at))
        };
        let Some((mut target, parent)) = window.or_else(layer) else {
            return;
        };
        target.loc -= parent;
        target.loc -= get_popup_toplevel_coords(&kind);
        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }
}

/// Windows are never decorated by the client; borders are drawn by us.
impl XdgDecorationHandler for State {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        server_side(&toplevel);
    }

    fn request_mode(&mut self, toplevel: ToplevelSurface, _mode: DecorationMode) {
        server_side(&toplevel);
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        server_side(&toplevel);
    }

    fn decoration_destroyed(&mut self, _toplevel: ToplevelSurface) {}
}

fn server_side(toplevel: &ToplevelSurface) {
    toplevel.with_pending_state(|state| state.decoration_mode = Some(DecorationMode::ServerSide));
    if toplevel.is_initial_configure_sent() {
        toplevel.send_pending_configure();
    }
}

/// Lets one client hand focus to another, e.g. a link opening in the browser or
/// a clicked notification.
impl XdgActivationHandler for State {
    fn activation_state(&mut self) -> &mut XdgActivationState {
        &mut self.protocols.xdg_activation
    }

    /// Only tokens backed by a recent input event of ours count (as in anvil).
    fn token_created(&mut self, _token: XdgActivationToken, data: XdgActivationTokenData) -> bool {
        let Some((serial, seat)) = data.serial else {
            return false;
        };
        Seat::from_resource(&seat) == Some(self.seat.clone())
            && [self.keyboard.last_enter(), self.pointer.last_enter()]
                .into_iter()
                .flatten()
                .any(|last| serial.is_no_older_than(&last))
    }

    fn request_activation(
        &mut self,
        token: XdgActivationToken,
        data: XdgActivationTokenData,
        surface: WlSurface,
    ) {
        self.claim_held_keys(&token, &surface);
        if data.timestamp.elapsed().as_secs() < ACTIVATION_TIMEOUT_SECS
            && !self.lock.is_locked()
            && let Some(window) = self.window_of(&surface)
            && let Some(workspace) = self.workspaces.find(&window)
        {
            if self.workspaces.monitor_of(workspace).is_none() {
                self.show_workspace(workspace);
            }
            self.focus_window(&window);
        }
        self.protocols.xdg_activation.remove_token(&token);
    }
}

/// Portal dialogs (file pickers) name their parent window through this.
impl XdgForeignHandler for State {
    fn xdg_foreign_state(&mut self) -> &mut XdgForeignState {
        &mut self.protocols.xdg_foreign
    }
}
