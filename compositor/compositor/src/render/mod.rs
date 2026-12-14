//! Builds what is drawn on a monitor.

pub mod capture;
mod corners;
pub mod cursor;
mod frames;
pub mod paper;

use smithay::{
    backend::renderer::{
        Color32F,
        element::{
            AsRenderElements, Id, Kind,
            memory::MemoryRenderBufferRenderElement,
            solid::SolidColorRenderElement,
            surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
            texture::TextureRenderElement,
            utils::CropRenderElement,
        },
        gles::{GlesRenderer, GlesTexture, element::PixelShaderElement},
        utils::CommitCounter,
    },
    desktop::{PopupManager, layer_map_for_output},
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    render_elements,
    utils::{Logical, Physical, Point, Rectangle, Scale},
    wayland::{seat::WaylandFocus, shell::wlr_layer::Layer},
};

use crate::{model::layout::Rect, state::State, wm::arrange::Placed};
use corners::Rounded;

pub use corners::Programs as Corners;

render_elements! {
    pub Element<=GlesRenderer>;
    Surface=WaylandSurfaceRenderElement<GlesRenderer>,
    Solid=SolidColorRenderElement,
    Memory=MemoryRenderBufferRenderElement<GlesRenderer>,
    Texture=TextureRenderElement<GlesTexture>,
    Cropped=CropRenderElement<WaylandSurfaceRenderElement<GlesRenderer>>,
    Rounded=Rounded,
    Ring=PixelShaderElement,
}

/// 0xRRGGBBAA as the premultiplied color the renderer expects.
fn color(rgba: u32) -> Color32F {
    let [r, g, b, a] = rgba.to_be_bytes().map(|c| c as f32 / 255.0);
    Color32F::from([r * a, g * a, b * a, a])
}

fn surface_tree<E: From<WaylandSurfaceRenderElement<GlesRenderer>>>(
    renderer: &mut GlesRenderer,
    surface: &WlSurface,
    location: Point<i32, Logical>,
    kind: Kind,
) -> Vec<E> {
    render_elements_from_surface_tree(renderer, surface, location.to_physical(1), 1.0, 1.0, kind)
}

/// Gives the border rectangles of a window stable identities across frames.
struct BorderIds([Id; 4]);

fn borders(
    placed: &Placed,
    origin: Point<i32, Logical>,
    color: Color32F,
    focused: bool,
) -> impl Iterator<Item = Element> {
    let ids = placed
        .window
        .user_data()
        .get_or_insert(|| BorderIds([(); 4].map(|_| Id::new())))
        .0
        .clone();
    // A new commit counter per colour makes focus changes repaint.
    let commit = CommitCounter::from(focused as usize);
    let b = placed.border;
    let Rect { loc, size, .. } = placed.rect;
    let loc = loc - origin;
    let sides = [
        (loc.x, loc.y, size.w, b),
        (loc.x, loc.y + size.h - b, size.w, b),
        (loc.x, loc.y + b, b, size.h - 2 * b),
        (loc.x + size.w - b, loc.y + b, b, size.h - 2 * b),
    ];
    ids.into_iter()
        .zip(sides)
        .filter(move |_| b > 0)
        .map(move |(id, (x, y, w, h))| {
            let rect: Rectangle<i32, Physical> = Rectangle::new((x, y).into(), (w, h).into());
            let element = SolidColorRenderElement::new(id, rect, commit, color, Kind::Unspecified);
            Element::Solid(element)
        })
}

impl State {
    pub fn background(&self) -> Color32F {
        color(self.config.background)
    }

    /// Elements of a monitor from top to bottom, in output coordinates.
    pub fn elements(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
        cursor: bool,
    ) -> Vec<Element> {
        let mut elements = Vec::new();
        let screen = self.output_rect(output);

        if cursor {
            self.cursor_elements(renderer, screen, &mut elements);
        }

        if self.lock.is_locked() {
            if let Some(lock) = self.lock.surface(output) {
                elements.extend(surface_tree::<Element>(
                    renderer,
                    lock.wl_surface(),
                    (0, 0).into(),
                    Kind::Unspecified,
                ));
            }
            return elements;
        }

        let Some(monitor) = self.outputs.iter().position(|o| o == output) else {
            return elements;
        };
        // The password prompt is shown alone, so that nothing can be put over it.
        if let Some((on, prompt)) = self.prompt_surface()
            && on == monitor
        {
            if let Some(geometry) = layer_map_for_output(output).layer_geometry(&prompt) {
                elements.extend(AsRenderElements::render_elements::<Element>(
                    &prompt,
                    renderer,
                    geometry.loc.to_physical(1),
                    Scale::from(1.0),
                    1.0,
                ));
            }
            return elements;
        }
        // Before the layer map is locked: finding the windows needs it too.
        let mut windows = Vec::new();
        self.window_elements(renderer, monitor, screen, &mut windows);
        let has_windows = !self.visible(monitor).is_empty();
        let map = layer_map_for_output(output);
        let layers = |renderer: &mut GlesRenderer, layer: Layer, elements: &mut Vec<Element>| {
            for surface in map.layers_on(layer).rev() {
                if self.leaves_out(surface, monitor, has_windows) {
                    continue;
                }
                if let Some(geometry) = map.layer_geometry(surface) {
                    elements.extend(AsRenderElements::render_elements::<Element>(
                        surface,
                        renderer,
                        geometry.loc.to_physical(1),
                        Scale::from(1.0),
                        1.0,
                    ));
                }
            }
        };

        layers(renderer, Layer::Overlay, &mut elements);
        layers(renderer, Layer::Top, &mut elements);
        elements.append(&mut windows);
        layers(renderer, Layer::Bottom, &mut elements);
        layers(renderer, Layer::Background, &mut elements);
        drop(map);
        elements.extend(
            self.paper
                .element(renderer, screen.size)
                .map(Element::Texture),
        );
        elements
    }

    /// The shaders for rounded corners, made on first use; `None` without them.
    fn corner_programs(&mut self, renderer: &mut GlesRenderer) -> Option<Corners> {
        if self.config.corner_radius <= 0 {
            return None;
        }
        self.corners
            .get_or_insert_with(|| {
                Corners::compile(renderer)
                    .inspect_err(|err| tracing::warn!(?err, "corners stay square"))
                    .ok()
            })
            .clone()
    }

    fn window_elements(
        &mut self,
        renderer: &mut GlesRenderer,
        monitor: usize,
        screen: Rect,
        elements: &mut Vec<Element>,
    ) {
        let origin = screen.loc;
        let rounding = self.corner_programs(renderer);
        let focused = self.focused_window();
        let windows = self.visible(monitor);

        // Popups go above every window, not just their own.
        for placed in windows.iter().rev() {
            let Some(surface) = placed.window.wl_surface() else {
                continue;
            };
            let location = placed.content().loc - origin;
            for (popup, offset) in PopupManager::popups_for_surface(&surface) {
                let at = location + offset - popup.geometry().loc;
                elements.extend(surface_tree::<Element>(
                    renderer,
                    popup.wl_surface(),
                    at,
                    Kind::Unspecified,
                ));
            }
        }
        for placed in windows.iter().rev() {
            let is_focused = focused.as_ref() == Some(&placed.window);
            let border = &self.config.border;
            let tint = color(if is_focused {
                border.focused
            } else {
                border.unfocused
            });
            // A window that fills its monitor keeps the monitor's corners.
            let radius = if placed.square || placed.rect == screen {
                0
            } else {
                let half = placed.rect.size.w.min(placed.rect.size.h) / 2;
                self.config.corner_radius.clamp(0, half.max(0))
            };
            let rounding = rounding.as_ref().filter(|_| radius > 0);
            match rounding {
                Some(programs) if placed.border > 0 => {
                    let mut area = placed.rect;
                    area.loc -= origin;
                    elements.push(Element::Ring(programs.border(
                        &placed.window,
                        area,
                        tint,
                        placed.border,
                        radius,
                    )));
                }
                _ => elements.extend(borders(placed, origin, tint, is_focused)),
            }

            let Some(surface) = placed.window.wl_surface() else {
                continue;
            };
            // Cropped to the tile, so shadows and oversized buffers don't spill
            // onto the neighbors.
            let mut content = placed.content();
            content.loc -= origin;
            let tree: Vec<WaylandSurfaceRenderElement<GlesRenderer>> = surface_tree(
                renderer,
                &surface,
                placed.surface_origin() - origin,
                Kind::Unspecified,
            );
            let content = content.to_physical(1);
            let inner = (radius - placed.border).max(0);
            elements.extend(tree.into_iter().filter_map(|element| {
                let element = CropRenderElement::from_element(element, 1.0, content)?;
                Some(match rounding {
                    Some(programs) if inner > 0 => {
                        Element::Rounded(Rounded::new(element, content, inner, programs))
                    }
                    _ => Element::Cropped(element),
                })
            }));
        }
    }
}
