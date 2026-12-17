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
    /// Its corners are not rounded (`Config::smart_gaps`).
    pub square: bool,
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

/// Asks a tiled window to take the size of its tile.
pub fn set_tile(toplevel: &ToplevelSurface, tile: Rect, border: i32, area: Rect) {
    set_tiled(toplevel, true);
    let size = (tile.size.w - 2 * border, tile.size.h - 2 * border);
    toplevel.with_pending_state(|state| {
        state.size = Some((size.0.max(1), size.1.max(1)).into());
        state.bounds = Some(area.size);
    });
}

/// The area tiles are arranged in for a gap: the gap is left at its top and left, and each tile then leaves one at
/// its right and bottom (`gapped`).
pub fn gap_area(area: Rect, gap: i32) -> Rect {
    gapped(
        Rect::new(area.loc + Point::from((gap, gap)), area.size),
        gap,
    )
}

/// A tile without the gap at its right and bottom.
pub fn gapped(tile: Rect, gap: i32) -> Rect {
    let size = ((tile.size.w - gap).max(1), (tile.size.h - gap).max(1));
    Rect::new(tile.loc, size.into())
}

impl State {
    /// Whether a layout with this many tiles shows one window that gets no gaps, border and square corners
    /// (`Config::smart_gaps` for one tile, `Config::smart_gaps_monocle` for monocle). Floating windows over it do not count.
    fn alone(&self, mode: Mode, tiles: usize) -> bool {
        (self.look.smart_gaps && tiles <= 1)
            || (self.look.smart_gaps_monocle && mode == Mode::Monocle)
    }

    /// The gap around the tiles of a workspace.
    pub fn gap(&self, mode: Mode, tiles: usize) -> i32 {
        if self.alone(mode, tiles) {
            0
        } else {
            self.look.gap.max(0)
        }
    }

    /// The border of the tiles of a workspace: drawn wherever there are gaps, and wherever `alone` does not say
    /// otherwise; none for a window that is alone (smart gaps).
    pub fn border_width(&self, mode: Mode, tiles: usize) -> i32 {
        if self.alone(mode, tiles) {
            0
        } else {
            self.look.border.width
        }
    }

    /// Recomputes window geometry after any change and updates focus.
    pub fn arrange(&mut self) {
        let mut tiled = Vec::with_capacity(self.outputs.len());
        for (monitor, output) in self.outputs.iter().enumerate() {
            let area = self.usable_area(output);
            let index = self.workspaces.shown[monitor];
            let ws = &mut self.workspaces.list[index];
            let mode = ws.mode;
            let fullscreen = ws.fullscreen_window().cloned();
            let tiles = ws.tree.windows().len();
            let gap = self.gap(mode, tiles);
            let square = self.alone(mode, tiles);
            let ws = &mut self.workspaces.list[index];
            let inner = gap_area(area, gap);
            // Arrange in both modes so the dwindle tree keeps its splits.
            let mut rects = ws.tree.arrange(inner);
            if mode == Mode::Monocle {
                rects.iter_mut().for_each(|(_, rect)| *rect = inner);
            }
            rects
                .iter_mut()
                .for_each(|(_, rect)| *rect = gapped(*rect, gap));

            let border = self.border_width(mode, rects.len());
            let ws = &self.workspaces.list[index];

            for (window, rect) in &rects {
                let Some(toplevel) = window.toplevel() else {
                    continue;
                };
                set_tile(toplevel, *rect, border, area);
                toplevel.with_pending_state(|state| {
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
                        square,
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
        let border = self.look.border.width;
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
                square: false,
            });
        }
        placed
    }
}
