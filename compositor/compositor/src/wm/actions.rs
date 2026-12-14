//! Things a key can do.

use smithay::desktop::Window;

use super::outputs::center;
use crate::{
    model::layout::{Axis, Direction, Mode, neighbor},
    settings::Action,
    state::State,
};

impl State {
    pub fn run(&mut self, action: Action) {
        match action {
            Action::Spawn(command) => self.spawn(command),
            Action::Open(command) => self.open(command),
            Action::Close => {
                // With the hub in front, it is what closes: never a window that is under it or hidden for it.
                if !self.close_hub()
                    && let Some(toplevel) =
                        self.focused_window().as_ref().and_then(|w| w.toplevel())
                {
                    toplevel.send_close();
                }
            }
            Action::ToggleMonocle => {
                self.workspaces.current_mut().toggle_monocle();
                self.arrange();
            }
            Action::Lock => self.lock_screen(),
            Action::ToggleHub => self.toggle_hub(),
            Action::ToggleFullHub => self.toggle_full_hub(),
            Action::ToggleCard => self.toggle_card(),
            Action::ToggleSplit => self.toggle_split(),
            Action::Focus(direction) => self.focus_direction(direction),
            Action::Swap(direction) => self.swap(direction),
            Action::Resize(direction) => {
                let step = self.config.resize_step;
                let delta = if direction.is_forward() { step } else { -step };
                if let Some(window) = self.focused_window() {
                    self.resize_split(&window, direction.axis(), delta);
                }
            }
            // Only selecting a workspace starts its application.
            Action::Show(index) => {
                self.show_workspace(index);
                self.launch_app(index);
            }
            Action::MoveTo(index) => self.move_to_workspace(index),
            Action::Custom(custom) => custom(self),
            Action::Quit => self.loop_signal.stop(),
        }
    }

    pub fn resize_split(&mut self, window: &Window, axis: Axis, delta: i32) {
        let Some(output) = self.active_output() else {
            return;
        };
        let area = self.usable_area(output);
        self.workspaces
            .current_mut()
            .tree
            .resize(window, axis, delta, area);
        self.arrange();
    }

    /// Does nothing in monocle, where the splits are out of sight.
    fn toggle_split(&mut self) {
        let Some(focused) = self.focused_window() else {
            return;
        };
        let ws = self.workspaces.current_mut();
        if ws.mode == Mode::Dwindle {
            ws.tree.toggle_split(&focused);
            self.arrange();
        }
    }

    /// Brings the pointer along when the keyboard moves focus.
    fn warp_to_focused(&mut self) {
        let monitor = self.workspaces.active;
        let Some(focused) = self.focused_window() else {
            return;
        };
        if monitor >= self.outputs.len() {
            return;
        }
        let rect = self
            .visible(monitor)
            .into_iter()
            .find(|p| p.window == focused)
            .map(|p| p.rect);
        if let Some(rect) = rect
            && !rect.to_f64().contains(self.pointer.current_location())
        {
            self.move_pointer(center(rect));
        }
    }

    fn focus_direction(&mut self, direction: Direction) {
        let monitor = self.workspaces.active;
        if monitor >= self.outputs.len() {
            return;
        }
        let ws = &self.workspaces.list[self.workspaces.current()];
        if let Some(focused) = ws.focused().cloned() {
            let next = if ws.mode == Mode::Monocle {
                // Cycle through the stacked windows.
                let windows = ws.tree.windows();
                windows.iter().position(|w| *w == focused).and_then(|i| {
                    let len = windows.len();
                    let step = if direction.is_forward() { 1 } else { len - 1 };
                    (len > 1).then(|| windows[(i + step) % len].clone())
                })
            } else {
                let rects: Vec<_> = self
                    .visible(monitor)
                    .into_iter()
                    .map(|p| (p.window, p.rect))
                    .collect();
                neighbor(&rects, &focused, direction)
            };
            if let Some(next) = next {
                self.focus_window(&next);
                self.warp_to_focused();
                return;
            }
        }

        // Nothing that way on this monitor: go to the next monitor.
        let monitors: Vec<_> = self
            .outputs
            .iter()
            .enumerate()
            .map(|(i, o)| (i, self.output_rect(o)))
            .collect();
        if let Some(other) = neighbor(&monitors, &monitor, direction) {
            self.focus_monitor(other);
            if self.focused_window().is_some() {
                self.warp_to_focused();
            } else {
                self.move_pointer(center(monitors[other].1));
            }
        }
    }

    fn swap(&mut self, direction: Direction) {
        let monitor = self.workspaces.active;
        let (Some(focused), Some(tiled)) = (self.focused_window(), self.tiled.get(monitor)) else {
            return;
        };
        if self.workspaces.list[self.workspaces.current()].mode == Mode::Monocle {
            return;
        }
        let rects: Vec<_> = tiled.iter().map(|p| (p.window.clone(), p.rect)).collect();
        if let Some(other) = neighbor(&rects, &focused, direction) {
            self.workspaces.current_mut().tree.swap(&focused, &other);
            self.arrange();
            self.warp_to_focused();
        }
    }
}
