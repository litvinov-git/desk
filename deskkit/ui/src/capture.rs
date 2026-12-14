//! The screenshot overlay's look: the frozen picture dimmed except what would be taken (slightly all over while that is
//! the whole screen), a one point frame around it, and the key guide's pills at the bottom. Used by `desk-screenshot` (drawn on the CPU) and the gallery.

use std::sync::Arc;

use egui::{Color32, FontId, Painter, Rect, Shape, TextStyle, Ui, UiBuilder, layers::ShapeIdx, pos2, vec2};

use crate::{
    keys::Bind,
    theme::Palette,
    widgets::{self, Entry},
};

/// How much of the picture outside the selection is covered by the window colour, out of 255.
const DIM: u8 = 153;
/// How much the whole screen is covered while all of it would be taken: enough to see that the overlay is up.
const VEIL: u8 = 56;
/// The room between the guide and the edge of the screen.
const EDGE: f32 = 24.0;
/// The guide's text size, larger than the body's: it is read once, over a picture.
const TEXT: f32 = 17.0;
/// How long the light crossing the guide's text as it appears takes, in seconds.
pub const SHIMMER: f32 = 0.7;
/// Half the light's width.
const LIGHT: f32 = 90.0;

/// What the overlay is choosing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Target {
    /// A whole monitor.
    #[default]
    Screen,
    /// One of the windows.
    Window,
    /// A rectangle.
    Region,
}

/// What a click on a guide entry asks for, the same as its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Take what is lit.
    Take,
    /// Take a window: the lit one, else the focused one.
    Window,
    /// Take the whole monitor.
    Monitor,
    /// Choose a region.
    Region,
    /// One step back; from the screens, cancel.
    Back,
}

/// The overlay's own keys, next to the desktop's `Keymap`.
#[derive(Clone, Debug)]
pub struct Binds {
    /// Take a window.
    pub window: Bind,
    /// Choose a region.
    pub region: Bind,
    /// Take the whole monitor.
    pub monitor: Bind,
}

impl Default for Binds {
    fn default() -> Self {
        let key = |k: &str| k.parse().expect("a default key");
        Self { window: key("w"), region: key("r"), monitor: key("m") }
    }
}

/// The guide's entries, each with what a click on it does: the two keys one cannot guess, to take a window (left out
/// where there is none, `windows`) and to choose a region (left out while one is being chosen, as `target` says).
pub fn entries(binds: &Binds, windows: bool, target: Target) -> Vec<(Entry, Action)> {
    let entry = |bind: &Bind, name: &str, action| (widgets::entry(&bind.label(), name, false), action);
    let window = windows.then(|| entry(&binds.window, "window", Action::Window));
    let region = (target != Target::Region).then(|| entry(&binds.region, "region", Action::Region));
    window.into_iter().chain(region).collect()
}

/// The colour laid over everything that would not be taken.
pub fn dim(palette: &Palette) -> Color32 {
    let [r, g, b, _] = palette.window.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, DIM)
}

/// The colour laid over a whole screen that would be taken.
pub fn veil(palette: &Palette) -> Color32 {
    let [r, g, b, _] = palette.window.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, VEIL)
}

/// Dims `screen` except `lit`. For a painter over the picture; on the CPU `raster::shade` does the same faster.
pub fn shade(painter: &Painter, screen: Rect, lit: Option<Rect>, palette: &Palette) {
    let color = dim(palette);
    let Some(lit) = lit.map(|lit| lit.intersect(screen)) else {
        painter.rect_filled(screen, 0.0, color);
        return;
    };
    for part in around(screen, lit) {
        if part.is_positive() {
            painter.rect_filled(part, 0.0, color);
        }
    }
}

/// What of `outer` is not in `inner`: above, below, left, right.
fn around(outer: Rect, inner: Rect) -> [Rect; 4] {
    [
        outer.with_max_y(inner.top()),
        outer.with_min_y(inner.bottom()),
        Rect::from_min_max(pos2(outer.left(), inner.top()), pos2(inner.left(), inner.bottom())),
        Rect::from_min_max(pos2(inner.right(), inner.top()), pos2(outer.right(), inner.bottom())),
    ]
}

/// What `draw` showed: where the guide is, and its entry that was clicked.
#[derive(Clone, Copy, Debug)]
pub struct Drawn {
    /// What the guide's pills cover.
    pub bar: Rect,
    /// The entry clicked.
    pub clicked: Option<usize>,
}

/// How the guide is shown.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bar {
    /// Move to the top if `lit` reaches under the guide at the bottom and not under one at the top: for a region being
    /// adjusted, whose edges must be seen. Otherwise the guide stays at the bottom, however what is lit changes.
    pub avoid: bool,
    /// How far the light has crossed the guide's text, 0 to 1; `None` once it has.
    pub shimmer: Option<f32>,
}

/// The frame around `lit` (just outside it, or along the edge of the screen) and the guide, at the bottom.
pub fn draw(ui: &mut Ui, screen: Rect, lit: Option<Rect>, entries: &[Entry], palette: &Palette, bar: Bar) -> Drawn {
    if let Some(lit) = lit {
        let outer = lit.expand(1.0).intersect(screen);
        for side in around(outer, outer.shrink(1.0)) {
            ui.painter().rect_filled(side, 0.0, palette.text);
        }
    }
    let inner = screen.shrink2(vec2(f32::from(crate::layout::MARGIN), 0.0));
    let large = |ui: &mut Ui| {
        ui.style_mut().text_styles.insert(TextStyle::Body, FontId::proportional(TEXT));
    };
    let mut room = ui.new_child(UiBuilder::new().max_rect(inner));
    large(&mut room);
    let height = widgets::guide_height(&room, entries);
    let row = |y: f32| Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), height));
    let (top, bottom) = (row(screen.top() + EDGE), row(screen.bottom() - EDGE - height));
    let covered = |at: Rect| lit.is_some_and(|lit| lit.intersects(at));
    let at = if bar.avoid && covered(bottom) && !covered(top) { top } else { bottom };
    let mut child = ui.new_child(UiBuilder::new().max_rect(at));
    large(&mut child);
    let first = child.painter().add(Shape::Noop);
    let (clicked, pills) = widgets::guide_bounds(&mut child, entries, false);
    if let Some(progress) = bar.shimmer {
        light(&child, first, progress, palette);
    }
    Drawn { bar: pills, clicked }
}

/// A light on its way through the text painted in `ui`'s layer since `first`, from left of it to right of it: the glyphs
/// it has not reached are dim, those under it bright, those it has passed as they were. Only glyphs and underlines
/// change, so nothing else is repainted differently.
fn light(ui: &Ui, first: ShapeIdx, progress: f32, palette: &Palette) {
    let end = ui.painter().add(Shape::Noop);
    let layer = ui.layer_id();
    ui.ctx().graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        let (mut left, mut right) = (f32::INFINITY, f32::NEG_INFINITY);
        for i in first.0..end.0 {
            list.mutate_shape(ShapeIdx(i), |clipped| {
                if let Shape::Text(text) = &clipped.shape {
                    let bounds = text.galley.mesh_bounds;
                    left = left.min(text.pos.x + bounds.left());
                    right = right.max(text.pos.x + bounds.right());
                }
            });
        }
        let middle = left - LIGHT + (right - left + 2.0 * LIGHT) * progress.clamp(0.0, 1.0);
        for i in first.0..end.0 {
            list.mutate_shape(ShapeIdx(i), |clipped| {
                let Shape::Text(text) = &mut clipped.shape else { return };
                for placed in &mut Arc::make_mut(&mut text.galley).rows {
                    let x = text.pos.x + placed.pos.x;
                    for vertex in &mut Arc::make_mut(&mut placed.row).visuals.mesh.vertices {
                        let from_middle = (x + vertex.pos.x - middle) / LIGHT;
                        vertex.color = lit_color(vertex.color, from_middle, palette);
                    }
                }
            });
        }
    });
}

/// A text colour `from_middle` of the light's half widths away from it: behind it below -1, ahead of it above 1.
fn lit_color(color: Color32, from_middle: f32, palette: &Palette) -> Color32 {
    if from_middle <= -1.0 {
        return color;
    }
    // The soft edges of an underline are partly transparent, and stay so.
    let faded = |to: Color32| to.gamma_multiply_u8(color.a());
    let near = (1.0 - from_middle.abs()).max(0.0);
    let base = if from_middle > 0.0 { faded(palette.secondary) } else { color };
    base.lerp_to_gamma(faded(palette.accent_hover), near)
}
