use smithay::{
    backend::renderer::utils::on_commit_buffer_handler,
    reexports::wayland_server::{Client, protocol::wl_surface::WlSurface},
    wayland::{
        compositor::{
            CompositorClientState, CompositorHandler, CompositorState, get_parent,
            is_sync_subsurface,
        },
        seat::WaylandFocus,
    },
};

use super::buffers::block_until_ready;
use crate::{
    state::{ClientState, State},
    wm::is_mapped,
};

impl CompositorHandler for State {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.protocols.compositor
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        // Every client is inserted with a `ClientState`.
        &client
            .get_data::<ClientState>()
            .expect("client data")
            .compositor_state
    }

    fn new_surface(&mut self, surface: &WlSurface) {
        block_until_ready(surface);
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        self.needs_redraw = true;
        self.cursor.commit(surface);
        if is_sync_subsurface(surface) {
            return;
        }
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }

        // A new toplevel is configured on its first commit and placed once it
        // has a buffer.
        if let Some(i) = self.pending.iter().position(|t| t.wl_surface() == surface) {
            if !self.pending[i].is_initial_configure_sent() {
                let toplevel = self.pending[i].clone();
                self.configure_new(&toplevel);
            } else if is_mapped(surface) {
                let toplevel = self.pending.remove(i);
                self.map_window(toplevel);
            }
        }

        self.commit_window(surface, &root);
        self.commit_popup(surface);
        self.commit_layer(surface);
    }
}

impl State {
    fn commit_window(&mut self, surface: &WlSurface, root: &WlSurface) {
        let Some(window) = self.window_of(root) else {
            return;
        };
        window.on_commit();
        if surface == root && !window.wl_surface().is_some_and(|s| is_mapped(&s)) {
            // Unmapped by the client: wait for it to commit again.
            self.unmap_window(&window);
            if let Some(toplevel) = window.toplevel() {
                self.pending.push(toplevel.clone());
            }
        }
    }
}
