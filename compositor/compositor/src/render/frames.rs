//! Frame callbacks: telling clients to draw their next frame.

use std::time::Duration;

use smithay::{
    desktop::{layer_map_for_output, utils::send_frames_surface_tree},
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    wayland::compositor::SurfaceData,
};

use crate::state::State;

impl State {
    /// To everything visible on a monitor.
    pub fn send_frames(&mut self, output: &Output) {
        let time = self.clock.now();
        let throttle = Some(Duration::ZERO);
        let on_output = |_: &WlSurface, _: &SurfaceData| Some(output.clone());
        let send = |surface: &WlSurface| {
            send_frames_surface_tree(surface, output, time, throttle, on_output)
        };

        if self.lock.is_locked() {
            if let Some(lock) = self.lock.surface(output) {
                send(lock.wl_surface());
            }
        } else if let Some(monitor) = self.outputs.iter().position(|o| o == output) {
            for placed in self.visible(monitor) {
                // New subsurfaces have not been told their monitor yet.
                placed
                    .window
                    .with_surfaces(|surface, _| output.enter(surface));
                placed.window.send_frame(output, time, throttle, on_output);
            }
            // A hub under windows is not drawn, so it gets no frames: it reads the machine only when asked for one.
            let has_windows = !self.visible(monitor).is_empty();
            for layer in layer_map_for_output(output).layers() {
                if self.leaves_out(layer, monitor, has_windows) {
                    continue;
                }
                layer.send_frame(output, time, throttle, on_output);
            }
        }
        self.cursor.surfaces().for_each(send);
    }
}
