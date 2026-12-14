//! Who gets the keyboard, and keeping the pointer's idea of the screen current.

use smithay::{
    backend::input::InputTime,
    desktop::{PopupUngrabStrategy, Window, WindowSurfaceType, layer_map_for_output},
    input::pointer::MotionEvent,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{IsAlive, Logical, Point, SERIAL_COUNTER},
    wayland::{
        seat::WaylandFocus,
        shell::wlr_layer::{KeyboardInteractivity, Layer},
    },
};

use super::is_mapped;
use crate::state::State;

impl State {
    pub fn focused_window(&self) -> Option<Window> {
        self.workspaces.list[self.workspaces.current()]
            .focused()
            .cloned()
    }

    pub fn focus_window(&mut self, window: &Window) {
        let Some(ws) = self.workspaces.find(window) else {
            return;
        };
        self.workspaces.list[ws].focus(window);
        if let Some(monitor) = self.workspaces.monitor_of(ws) {
            self.workspaces.active = monitor;
        }
        self.layer_focus = None;
        self.restore_from_hub(self.workspaces.active);
        self.arrange();
    }

    pub fn focus_monitor(&mut self, monitor: usize) {
        if monitor != self.workspaces.active {
            self.workspaces.active = monitor;
            self.layer_focus = None;
            self.refresh_focus();
        }
    }

    /// The topmost panel or launcher that takes the keyboard for itself.
    pub fn exclusive_layer(&self) -> Option<WlSurface> {
        let active = self.active_output().into_iter();
        active.chain(&self.outputs).find_map(|output| {
            let map = layer_map_for_output(output);
            map.layers_on(Layer::Overlay)
                .rev()
                .chain(map.layers_on(Layer::Top).rev())
                .find(|l| {
                    l.cached_state().keyboard_interactivity == KeyboardInteractivity::Exclusive
                        && is_mapped(l.wl_surface())
                })
                .map(|l| l.wl_surface().clone())
        })
    }

    /// Whether a surface belongs to a panel that accepts the keyboard.
    fn is_focusable_layer(&self, surface: &WlSurface) -> bool {
        surface.alive()
            && is_mapped(surface)
            && self
                .layer_of(surface, WindowSurfaceType::TOPLEVEL)
                .is_some_and(|(_, layer)| layer.can_receive_keyboard_focus())
    }

    /// A menu takes the keyboard, unless it belongs to a panel that never does.
    pub fn menu_takes_keyboard(&self, root: &WlSurface) -> bool {
        self.layer_of(root, WindowSurfaceType::TOPLEVEL)
            .is_none_or(|(_, layer)| layer.can_receive_keyboard_focus())
    }

    fn focus_target(&self) -> Option<WlSurface> {
        if self.lock.is_locked() {
            let surface = self
                .active_output()
                .and_then(|output| self.lock.surface(output))
                .or_else(|| self.outputs.iter().find_map(|o| self.lock.surface(o)));
            return surface.map(|s| s.wl_surface().clone());
        }
        // The password prompt, or nothing until it is there: what is typed meanwhile is for no one else.
        if self.prompting() {
            return self.prompt_surface().map(|(_, l)| l.wl_surface().clone());
        }
        // A menu of a panel keeps the keyboard on that panel.
        if let Some((root, _)) = &self.popup_grab
            && self.is_focusable_layer(root)
        {
            return Some(root.clone());
        }
        if let Some(layer) = self.exclusive_layer() {
            return Some(layer);
        }
        if let Some(layer) = &self.layer_focus
            && self.is_focusable_layer(layer)
        {
            return Some(layer.clone());
        }
        let window = self.focused_window();
        // The hub takes the keyboard while it is shown, and on a workspace without windows.
        if self.hub_monitor == Some(self.workspaces.active) || window.is_none() {
            let monitor = self.workspaces.active;
            let hub = self
                .hub_surface(monitor)
                .filter(|_| self.hub_takes_empty(monitor));
            if hub.is_some() || window.is_none() {
                return hub;
            }
        }
        window.and_then(|w| w.wl_surface().map(|s| s.into_owned()))
    }

    /// Dismisses the open menu, if any.
    pub fn end_popup_grab(&mut self) {
        if let Some((_, mut grab)) = self.popup_grab.take() {
            grab.ungrab(PopupUngrabStrategy::All);
            let (keyboard, pointer) = (self.keyboard.clone(), self.pointer.clone());
            keyboard.unset_grab(self);
            pointer.unset_grab(self, SERIAL_COUNTER.next_serial(), InputTime::now());
        }
    }

    pub fn refresh_focus(&mut self) {
        let focused = self.focused_window();
        for window in self.workspaces.windows() {
            window.set_activated(Some(window) == focused.as_ref());
            if let Some(toplevel) = window.toplevel()
                && toplevel.is_initial_configure_sent()
            {
                toplevel.send_pending_configure();
            }
        }

        if self.popup_grab.as_ref().is_some_and(|(_, g)| g.has_ended()) {
            self.end_popup_grab();
        }
        let target = self.focus_target();
        if let Some((root, _)) = &self.popup_grab
            && self.menu_takes_keyboard(root)
        {
            // While a menu is open the keyboard is on the menu, not its root.
            if Some(root) == target.as_ref() {
                return;
            }
            self.end_popup_grab();
        }
        let keyboard = self.keyboard.clone();
        if keyboard.current_focus() != target {
            keyboard.set_focus(self, target, SERIAL_COUNTER.next_serial());
        }
    }

    pub fn move_pointer(&mut self, location: Point<f64, Logical>) {
        let focus = self.surface_under(location);
        let pointer = self.pointer.clone();
        pointer.motion(
            self,
            focus,
            &MotionEvent {
                location,
                serial: SERIAL_COUNTER.next_serial(),
                time: InputTime::now(),
            },
        );
        pointer.frame(self);
        self.needs_redraw = true;
    }

    /// Windows appear and vanish under a pointer that stands still.
    pub fn refresh_pointer(&mut self) {
        if self.pointer.is_grabbed() {
            return;
        }
        let location = self.pointer.current_location();
        let under = self.surface_under(location).map(|(surface, _)| surface);
        if under != self.pointer.current_focus() {
            self.move_pointer(location);
        }
    }
}
