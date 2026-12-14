//! What is under the pointer.

use smithay::{
    desktop::{LayerSurface, Window, WindowSurfaceType, layer_map_for_output},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point},
    wayland::shell::wlr_layer::Layer,
};

use crate::{state::State, wm::arrange::Placed};

pub enum Target {
    Window(Window),
    Layer(LayerSurface),
    /// The lock screen or the password prompt: nothing else can be reached.
    Modal,
}

pub struct Hit {
    pub target: Target,
    /// The surface that gets pointer events; none on a window's border.
    pub surface: Option<(WlSurface, Point<f64, Logical>)>,
}

impl State {
    /// Looks through a monitor in the order it is drawn, top first.
    pub fn hit(&self, location: Point<f64, Logical>) -> Option<Hit> {
        let monitor = self.monitor_at(location)?;
        let output = &self.outputs[monitor];
        let screen = self.output_rect(output).loc.to_f64();

        if self.lock.is_locked() {
            let surface = self.lock.surface(output)?.wl_surface().clone();
            return Some(Hit {
                target: Target::Modal,
                surface: Some((surface, screen)),
            });
        }
        if self.prompting() {
            let (on, prompt) = self.prompt_surface()?;
            let at = layer_map_for_output(output).layer_geometry(&prompt)?.loc;
            return (on == monitor).then(|| Hit {
                target: Target::Modal,
                surface: Some((prompt.wl_surface().clone(), screen + at.to_f64())),
            });
        }

        let windows = self.visible(monitor);
        let map = layer_map_for_output(output);
        let layer_hit = |layers: [Layer; 2]| {
            layers.into_iter().find_map(|layer| {
                let mut surfaces = map.layers_on(layer).rev();
                surfaces.find_map(|surface| {
                    if self.leaves_out(surface, monitor, !windows.is_empty()) {
                        return None;
                    }
                    let at = screen + map.layer_geometry(surface)?.loc.to_f64();
                    let (s, p) = surface.surface_under(location - at, WindowSurfaceType::ALL)?;
                    Some(Hit {
                        target: Target::Layer(surface.clone()),
                        surface: Some((s, p.to_f64() + at)),
                    })
                })
            })
        };

        let window_hit = |p: &Placed, kind| {
            let origin = p.surface_origin().to_f64();
            let (s, at) = p.window.surface_under(location - origin, kind)?;
            Some(Hit {
                target: Target::Window(p.window.clone()),
                surface: Some((s, at.to_f64() + origin)),
            })
        };
        // Popups are above all windows.
        let popup_hit = || {
            windows
                .iter()
                .rev()
                .find_map(|p| window_hit(p, WindowSurfaceType::POPUP))
        };
        // Nothing else of a window reaches outside its tile.
        let tile_hit = || {
            let placed = windows
                .iter()
                .rev()
                .find(|p| p.rect.to_f64().contains(location))?;
            let kind = WindowSurfaceType::TOPLEVEL | WindowSurfaceType::SUBSURFACE;
            let inside = placed.content().to_f64().contains(location);
            let hit = inside.then(|| window_hit(placed, kind)).flatten();
            Some(hit.unwrap_or_else(|| Hit {
                target: Target::Window(placed.window.clone()),
                surface: None,
            }))
        };

        layer_hit([Layer::Overlay, Layer::Top])
            .or_else(popup_hit)
            .or_else(tile_hit)
            .or_else(|| layer_hit([Layer::Bottom, Layer::Background]))
    }

    /// The surface the pointer is over, with its global position.
    pub fn surface_under(
        &self,
        location: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        self.hit(location)?.surface
    }

    pub fn window_under(&self, location: Point<f64, Logical>) -> Option<Window> {
        match self.hit(location)?.target {
            Target::Window(window) => Some(window),
            _ => None,
        }
    }
}
