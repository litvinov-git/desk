//! The hub: a layer surface on the background layer that shows through when the windows of a monitor are hidden
//! (Super tapped), or when its workspace is empty.

use smithay::{
    desktop::{LayerSurface, layer_map_for_output},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    wayland::shell::wlr_layer::Layer,
};

use super::is_mapped;
use crate::state::State;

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
    /// (unless `Hub::under_windows`).
    pub fn leaves_out(&self, layer: &LayerSurface, has_windows: bool) -> bool {
        let hub = &self.config.hub;
        has_windows && !hub.under_windows && layer.namespace() == hub.namespace
    }

    /// Hides the focused monitor's windows and gives the hub the keyboard; or brings the windows back.
    pub fn toggle_hub(&mut self) {
        let monitor = self.workspaces.active;
        if self.hub_monitor == Some(monitor) {
            self.restore_from_hub(monitor);
            return;
        }
        if self.hub_surface(monitor).is_none() {
            if let Some(command) = self.config.hub.fallback {
                self.spawn(command);
            }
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
