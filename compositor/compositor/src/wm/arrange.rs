//! Window geometry.

use smithay::{
    desktop::Window,
    reexports::wayland_protocols::xdg::shell::server::xdg_toplevel,
    utils::{Logical, Point},
    wayland::shell::xdg::ToplevelSurface,
};

use crate::{
    model::layout::{Mode, Rect},
    state::State,
};

/// A window as it appears on a monitor, in global coordinates.
#[derive(Clone)]
pub struct Placed {
    pub window: Window,
    /// Area including the border.
    pub rect: Rect,
    pub border: i32,
}

impl Placed {
    /// The area inside the border.
    pub fn content(&self) -> Rect {
        let border = Point::from((self.border, self.border));
        let size = (
            self.rect.size.w - 2 * self.border,
            self.rect.size.h - 2 * self.border,
        );
        Rect::new(self.rect.loc + border, size.into())
    }

    /// Where the window's surface origin goes (client side shadows stick out).
    pub fn surface_origin(&self) -> Point<i32, Logical> {
        self.content().loc - self.window.geometry().loc
    }
}

/// Tells a client whether its window is part of a tiling, which makes it drop
/// shadows and rounded corners.
pub fn set_tiled(toplevel: &ToplevelSurface, tiled: bool) {
    toplevel.with_pending_state(|state| {
        for side in [
            xdg_toplevel::State::TiledLeft,
            xdg_toplevel::State::TiledRight,
            xdg_toplevel::State::TiledTop,
            xdg_toplevel::State::TiledBottom,
        ] {
            if tiled {
                state.states.set(side);
            } else {
                state.states.unset(side);
            }
        }
    });
}

impl State {
    /// Recomputes window geometry after any change and updates focus.
    pub fn arrange(&mut self) {
        let mut tiled = Vec::with_capacity(self.outputs.len());
        for (monitor, output) in self.outputs.iter().enumerate() {
            let area = self.usable_area(output);
            let ws = &mut self.workspaces.list[self.workspaces.shown[monitor]];
            // Arrange in both modes so the dwindle tree keeps its splits.
            let mut rects = ws.tree.arrange(area);
            if ws.mode == Mode::Monocle {
                rects.iter_mut().for_each(|(_, rect)| *rect = area);
            }
            let border = if ws.mode == Mode::Dwindle && rects.len() > 1 {
                self.config.border.width
            } else {
                0
            };
            let fullscreen = ws.fullscreen_window().cloned();

            for (window, rect) in &rects {
                let Some(toplevel) = window.toplevel() else {
                    continue;
                };
                set_tiled(toplevel, true);
                let size = (rect.size.w - 2 * border, rect.size.h - 2 * border);
                toplevel.with_pending_state(|state| {
                    state.size = Some((size.0.max(1), size.1.max(1)).into());
                    state.bounds = Some(area.size);
                    if fullscreen.as_ref() == Some(window) {
                        state.states.set(xdg_toplevel::State::Fullscreen);
                    } else {
                        state.states.unset(xdg_toplevel::State::Fullscreen);
                    }
                });
            }

            // Monocle only shows one of them.
            if ws.mode == Mode::Monocle {
                let top = ws.focused_tiled();
                rects.retain(|(window, _)| Some(window) == top.as_ref());
            }
            tiled.push(
                rects
                    .into_iter()
                    .map(|(window, rect)| Placed {
                        window,
                        rect,
                        border,
                    })
                    .collect(),
            );
        }
        self.tiled = tiled;
        self.update_window_outputs();
        self.refresh_focus();
        self.needs_redraw = true;
    }

    /// Tells every surface which monitor it is on.
    fn update_window_outputs(&self) {
        for (index, ws) in self.workspaces.list.iter().enumerate() {
            let shown_on = self.workspaces.monitor_of(index);
            for window in ws.windows() {
                window.with_surfaces(|surface, _| {
                    for (monitor, output) in self.outputs.iter().enumerate() {
                        if shown_on == Some(monitor) {
                            output.enter(surface);
                        } else {
                            output.leave(surface);
                        }
                    }
                });
            }
        }
    }

    /// Windows of a monitor from bottom to top.
    pub fn visible(&self, monitor: usize) -> Vec<Placed> {
        // The hub hides them all: nothing is drawn, hit or focused.
        if self.hub_monitor == Some(monitor) {
            return Vec::new();
        }
        let area = self.usable_area(&self.outputs[monitor]);
        let ws = &self.workspaces.list[self.workspaces.shown[monitor]];
        let mut placed = self.tiled.get(monitor).cloned().unwrap_or_default();
        let border = self.config.border.width;
        for window in &ws.floating {
            let mut size = window.geometry().size;
            size.w += 2 * border;
            size.h += 2 * border;
            let loc = (
                area.loc.x + (area.size.w - size.w) / 2,
                area.loc.y + (area.size.h - size.h) / 2,
            );
            placed.push(Placed {
                window: window.clone(),
                rect: Rect::new(loc.into(), size),
                border,
            });
        }
        placed
    }
}
