//! The hub: a layer surface on the background layer that shows through when the windows of a monitor are hidden
//! (Super tapped), or when its workspace is empty.

use std::{os::unix::net::UnixDatagram, path::Path};

use smithay::{
    desktop::{LayerSurface, layer_map_for_output},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    wayland::shell::wlr_layer::{KeyboardInteractivity, Layer},
};

use super::is_mapped;
use crate::{settings::HubView, state::State};

impl State {
    /// The hub's surface on a monitor, if it is there and takes the keyboard.
    pub fn hub_surface(&self, monitor: usize) -> Option<WlSurface> {
        let output = self.outputs.get(monitor)?;
        let namespace = self.config.hub.namespace;
        let map = layer_map_for_output(output);
        map.layers_on(Layer::Background)
            .find(|l| {
                l.namespace() == namespace
                    && l.can_receive_keyboard_focus()
                    && is_mapped(l.wl_surface())
            })
            .map(|l| l.wl_surface().clone())
    }

    /// Whether a layer surface is neither drawn nor hit on a monitor: the hub, while there are windows over it
    /// (unless `Hub::under_windows`), or on an empty workspace that has the card instead of it.
    pub fn leaves_out(&self, layer: &LayerSurface, monitor: usize, has_windows: bool) -> bool {
        let hub = &self.config.hub;
        layer.namespace() == hub.namespace
            && (has_windows && !hub.under_windows
                || !has_windows && !self.full_hub_on(monitor) && hub.empty_view == HubView::Mini)
    }

    /// The full hub was asked for on this monitor.
    fn full_hub_on(&self, monitor: usize) -> bool {
        self.hub_monitor == Some(monitor)
    }

    /// Whether the full hub may have the keyboard on a monitor that shows no window.
    pub fn hub_takes_empty(&self, monitor: usize) -> bool {
        self.full_hub_on(monitor) || self.config.hub.empty_view == HubView::Full
    }

    /// Which view what is asked of the hub goes to on the focused monitor.
    pub fn hub_view(&self) -> HubView {
        let monitor = self.workspaces.active;
        if self.full_hub_on(monitor) {
            HubView::Full
        } else if self.visible(monitor).is_empty() {
            self.config.hub.empty_view
        } else {
            self.config.hub.view
        }
    }

    /// Whether the hub's card is up, on any monitor.
    fn mini_hub_up(&self) -> bool {
        let namespace = self.config.hub.mini.namespace;
        self.outputs.iter().any(|output| {
            layer_map_for_output(output).layers_on(Layer::Top).any(|l| {
                l.namespace() == namespace
                    && l.cached_state().keyboard_interactivity == KeyboardInteractivity::Exclusive
                    && is_mapped(l.wl_surface())
            })
        })
    }

    /// Asks for the card, which shows it or puts it away: the message to the hub, else the command. `token` is the one
    /// it is to show to be typed to.
    fn ask_card(&self, token: Option<&str>) {
        let mini = &self.config.hub.mini;
        if !(mini.send && self.send_card(token)) {
            self.spawn_with_token(mini.command, token);
        }
    }

    /// Sends the hub of this display its message. Says whether there was one to take it; never waits for it.
    fn send_card(&self, token: Option<&str>) -> bool {
        let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") else {
            return false;
        };
        let path = protocol::card_socket(Path::new(&dir), &self.socket_name);
        let message = protocol::card_message(None, token);
        UnixDatagram::unbound()
            .and_then(|socket| {
                socket.set_nonblocking(true)?;
                socket.send_to(message.as_bytes(), path)
            })
            .is_ok()
    }

    /// Brings the card up, holding what is typed until it has the keyboard.
    pub(crate) fn open_card(&mut self) {
        self.hold_for(|state, token| state.ask_card(token));
    }

    /// Puts the card away if it is up, else brings it up.
    pub fn toggle_card(&mut self) {
        if self.mini_hub_up() {
            self.ask_card(None);
        } else {
            self.open_card();
        }
    }

    /// Puts away whatever of the hub is in front on the focused monitor: the card, or the full hub that hid the
    /// windows. Says whether there was such a thing.
    pub fn close_hub(&mut self) -> bool {
        let monitor = self.workspaces.active;
        if self.mini_hub_up() {
            self.ask_card(None);
        } else if self.full_hub_on(monitor) {
            self.restore_from_hub(monitor);
        } else {
            return false;
        }
        true
    }

    /// Puts the card away if it is up; else brings the full hub's windows back; else brings up the view there is for
    /// this workspace.
    pub fn toggle_hub(&mut self) {
        if self.mini_hub_up() {
            return self.ask_card(None);
        }
        match self.hub_view() {
            HubView::Mini if self.hub_surface(self.workspaces.active).is_some() => {
                self.open_card();
            }
            _ => self.toggle_full_hub(),
        }
    }

    /// Hides the focused monitor's windows and gives the hub the keyboard; or brings the windows back. The card, if it
    /// is up, gives way to it.
    pub fn toggle_full_hub(&mut self) {
        let monitor = self.workspaces.active;
        let card = self.mini_hub_up();
        if card {
            self.ask_card(None);
        }
        if self.full_hub_on(monitor) && !card {
            self.restore_from_hub(monitor);
            return;
        }
        if self.hub_surface(monitor).is_none() {
            return;
        }
        self.show_hub();
    }

    /// Hides the focused monitor's windows and gives the hub the keyboard, if they are not hidden already.
    pub fn show_hub(&mut self) {
        let monitor = self.workspaces.active;
        self.hub_monitor = Some(monitor);
        self.layer_focus = None;
        self.input.drag = None;
        self.end_popup_grab();
        self.needs_redraw = true;
        self.refresh_focus();
        self.refresh_pointer();
    }

    /// Shows the windows of a monitor again, if the hub had hidden them.
    pub fn restore_from_hub(&mut self, monitor: usize) {
        if self.hub_monitor == Some(monitor) {
            self.hub_monitor = None;
            self.needs_redraw = true;
        }
    }
}
