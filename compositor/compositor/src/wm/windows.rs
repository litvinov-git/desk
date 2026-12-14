//! The life of a window: where it opens, moves and closes.

use std::time::Instant;

use smithay::{
    backend::renderer::utils::with_renderer_surface_state,
    desktop::Window,
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::protocol::wl_surface::WlSurface,
    },
    wayland::{
        compositor::with_states,
        seat::WaylandFocus,
        shell::xdg::{SurfaceCachedState, ToplevelSurface, XdgToplevelSurfaceData},
    },
};

use super::arrange::{gap_area, gapped, set_tile, set_tiled};
use crate::{
    model::layout::{Mode, Rect},
    state::State,
};

/// Whether a surface has a buffer attached, i.e. has something to show.
pub fn is_mapped(surface: &WlSurface) -> bool {
    with_renderer_surface_state(surface, |state| state.buffer().is_some()).unwrap_or(false)
}

pub fn app_id(toplevel: &ToplevelSurface) -> Option<String> {
    with_states(toplevel.wl_surface(), |states| {
        states
            .data_map
            .get::<XdgToplevelSurfaceData>()?
            .lock()
            .ok()?
            .app_id
            .clone()
    })
}

/// Windows with a parent or a fixed size float.
fn is_dialog(toplevel: &ToplevelSurface) -> bool {
    toplevel.parent().is_some()
        || with_states(toplevel.wl_surface(), |states| {
            let mut cached = states.cached_state.get::<SurfaceCachedState>();
            let (min, max) = (cached.current().min_size, cached.current().max_size);
            min.w > 0 && min.h > 0 && min == max
        })
}

fn wants_fullscreen(toplevel: &ToplevelSurface) -> bool {
    toplevel.with_pending_state(|s| s.states.contains(xdg_toplevel::State::Fullscreen))
}

/// Where a window belongs.
struct Placement {
    workspace: usize,
    floating: bool,
    /// An application window sent to its workspace takes the user along.
    follow: bool,
}

impl State {
    pub fn window_of(&self, surface: &WlSurface) -> Option<Window> {
        self.workspaces
            .windows()
            .find(|w| w.wl_surface().is_some_and(|s| *s == *surface))
            .cloned()
    }

    fn placement(&self, toplevel: &ToplevelSurface) -> Placement {
        let floating = is_dialog(toplevel);
        let parent = toplevel
            .parent()
            .and_then(|parent| self.window_of(&parent))
            .and_then(|parent| self.workspaces.find(&parent));
        if let Some(workspace) = parent {
            return Placement {
                workspace,
                floating,
                follow: false,
            };
        }
        let app_id = app_id(toplevel);
        let rule = self.config.workspaces.iter().position(|ws| {
            ws.app
                .as_ref()
                .is_some_and(|a| Some(a.app_id) == app_id.as_deref())
        });
        Placement {
            workspace: rule.unwrap_or(self.workspaces.current()),
            floating,
            follow: rule.is_some(),
        }
    }

    fn insert_window(&mut self, window: Window, placement: Placement) {
        let ws = &mut self.workspaces.list[placement.workspace];
        ws.add(window.clone(), placement.floating);
        if let Some(toplevel) = window.toplevel()
            && wants_fullscreen(toplevel)
            && !placement.floating
        {
            ws.set_fullscreen(&window);
        }
        if placement.follow {
            self.workspaces.show(placement.workspace);
        }
        self.layer_focus = None;
        // An app appearing where the hub is shown ends it.
        if let Some(monitor) = self.workspaces.monitor_of(placement.workspace) {
            self.restore_from_hub(monitor);
        }
        self.arrange();
    }

    /// Answers a new toplevel's first commit with the size it is going to
    /// have. It is not placed yet: the other windows keep their tiles until it
    /// has something to show, so no hole opens between them.
    pub fn configure_new(&mut self, toplevel: &ToplevelSurface) {
        let placement = self.placement(toplevel);
        if !placement.floating {
            let area = self.area_of(placement.workspace);
            let ws = &self.workspaces.list[placement.workspace];
            let window = Window::new_wayland_window(toplevel.clone());
            let fullscreen = wants_fullscreen(toplevel);
            let mode = if fullscreen { Mode::Monocle } else { ws.mode };
            let gap = self.gap(mode, ws.tree.windows().len() + 1, fullscreen);
            let inner = gap_area(area, gap);
            let (mut tile, count) = ws.preview(window, inner);
            if mode == Mode::Monocle {
                tile = inner;
            }
            let tile = gapped(tile, gap);
            set_tile(toplevel, tile, self.border_width(mode, count), area);
        }
        toplevel.send_configure();
    }

    /// Puts a new toplevel on its workspace.
    pub fn map_window(&mut self, toplevel: ToplevelSurface) {
        let placement = self.placement(&toplevel);
        self.insert_window(Window::new_wayland_window(toplevel), placement);
    }

    /// Places a window again if a parent declared late changes where it
    /// belongs.
    pub fn settle_window(&mut self, window: &Window) {
        let (Some(toplevel), Some(index)) = (window.toplevel(), self.workspaces.find(window))
        else {
            return;
        };
        let mut placement = self.placement(toplevel);
        // Without a rule or parent a window stays where it first appeared.
        if !placement.follow && toplevel.parent().is_none() {
            placement.workspace = index;
        }
        let floating = self.workspaces.list[index].floating.contains(window);
        if placement.workspace == index && placement.floating == floating {
            return;
        }
        placement.follow &= placement.workspace != index;
        if placement.floating {
            set_tiled(toplevel, false);
            // Let the client pick its own size.
            toplevel.with_pending_state(|state| state.size = None);
        }
        self.workspaces.list[index].remove(window);
        self.insert_window(window.clone(), placement);
    }

    /// The area windows of a workspace are laid out in.
    fn area_of(&self, workspace: usize) -> Rect {
        self.workspaces
            .monitor_of(workspace)
            .and_then(|monitor| self.outputs.get(monitor))
            .or(self.active_output())
            .map(|output| self.usable_area(output))
            .unwrap_or_default()
    }

    pub fn unmap_window(&mut self, window: &Window) {
        if let Some(ws) = self.workspaces.find(window) {
            let area = self.area_of(ws);
            self.workspaces.list[ws].close(window, area);
            self.input.drag = None;
            self.arrange();
        }
    }

    /// An application's own fullscreen request.
    pub fn set_fullscreen(&mut self, surface: &ToplevelSurface, fullscreen: bool) {
        // Remembered here for windows that are not placed yet.
        surface.with_pending_state(|s| {
            if fullscreen {
                s.states.set(xdg_toplevel::State::Fullscreen);
            } else {
                s.states.unset(xdg_toplevel::State::Fullscreen);
            }
        });
        if let Some(window) = self.window_of(surface.wl_surface())
            && let Some(index) = self.workspaces.find(&window)
        {
            let ws = &mut self.workspaces.list[index];
            if !fullscreen {
                ws.unset_fullscreen(&window);
            } else if !ws.floating.contains(&window) {
                ws.set_fullscreen(&window);
            }
            self.arrange();
        }
        // The request must be answered, even if nothing changed.
        if surface.is_initial_configure_sent() {
            surface.send_configure();
        }
    }

    pub fn show_workspace(&mut self, index: usize) {
        self.layer_focus = None;
        self.workspaces.show(index);
        self.restore_from_hub(self.workspaces.active);
        tracing::debug!(name = self.workspaces.list[index].name, "showing workspace");
        self.arrange();
    }

    pub fn move_to_workspace(&mut self, index: usize) {
        let from = self.workspaces.current();
        let Some(window) = self.focused_window() else {
            return;
        };
        if from != index {
            let floating = self.workspaces.list[from].floating.contains(&window);
            let area = self.area_of(from);
            self.workspaces.list[from].close(&window, area);
            self.workspaces.list[index].add(window, floating);
        }
        self.show_workspace(index);
    }

    /// Starts the workspace's application unless it already has a window.
    pub fn launch_app(&mut self, index: usize) {
        let Some(app) = &self.config.workspaces[index].app else {
            return;
        };
        let running = self.workspaces.windows().any(|w| {
            w.toplevel()
                .is_some_and(|t| app_id(t).as_deref() == Some(app.app_id))
        });
        let recently = self
            .launched
            .get(&index)
            .is_some_and(|t| t.elapsed() < self.config.launch_cooldown);
        if !running && !recently {
            self.launched.insert(index, Instant::now());
            self.spawn(app.command);
        }
    }
}
