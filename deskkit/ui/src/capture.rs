//! The screenshot overlay's look: the frozen picture dimmed except what would be taken, a one point frame around that,
//! and a bar with the key guide, at the top. Used by `desk-screenshot` (drawn on the CPU) and the gallery.

use std::sync::Arc;

use egui::{Color32, FontId, Painter, Rect, Shape, TextStyle, Ui, UiBuilder, layers::ShapeIdx, pos2, vec2};

use crate::{
    keys::{Bind, Keymap},
    theme::Palette,
    widgets::{self, Entry},
};

/// How much of the picture outside the selection is covered by the window colour, out of 255.
const DIM: u8 = 153;
/// The bar's room above and below the guide.
const BAR_PAD: f32 = 10.0;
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

/// What there is around the lit target, for the guide.
#[derive(Clone, Copy, Debug, Default)]
pub struct Around {
    /// There is a window to choose.
    pub windows: bool,
    /// There is more than one monitor.
    pub monitors: bool,
    /// Esc steps back rather than cancels.
    pub stepped: bool,
}

/// The guide's entries for a target, each with what a click on it does (the motions and the drag do nothing on a click).
pub fn entries(keys: &Keymap, binds: &Binds, target: Target, around: Around) -> Vec<(Entry, Option<Action>)> {
    let entry = |key: &str, name: &str, action| (widgets::entry(key, name, false), action);
    let motion = keys.motion_label();
    let back = entry("Esc", if around.stepped { "back" } else { "cancel" }, Some(Action::Back));
    let choose = (around.windows || around.monitors).then(|| entry(&motion, "choose", None));
    let region = entry(&binds.region.label(), "region", Some(Action::Region));
    let entries = match target {
        Target::Screen => [
            Some(entry("Enter", "screen", Some(Action::Take))),
            around.windows.then(|| entry(&binds.window.label(), "window", Some(Action::Window))),
            Some(region),
            choose,
            Some(entry("Shift + drag", "adjust", None)),
            Some(back),
        ],
        Target::Window => [
            Some(entry("Space", "take", Some(Action::Take))),
            Some(entry(&binds.monitor.label(), "monitor", Some(Action::Monitor))),
            Some(region),
            choose,
            Some(back),
            None,
        ],
        Target::Region => [
            Some(entry("Space", "take", Some(Action::Take))),
            Some(entry(&motion, "move", None)),
            Some(entry(&format!("Shift + {motion}"), "resize", None)),
            Some(entry("Ctrl", "fine", None)),
            Some(back),
            None,
        ],
    };
    entries.into_iter().flatten().collect()
}

/// The colour laid over everything that would not be taken.
pub fn dim(palette: &Palette) -> Color32 {
    let [r, g, b, _] = palette.window.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, DIM)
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

/// What `draw` showed: where the bar is, and the guide entry that was clicked.
#[derive(Clone, Copy, Debug)]
pub struct Drawn {
    /// The guide's bar.
    pub bar: Rect,
    /// The entry clicked.
    pub clicked: Option<usize>,
}

/// How the bar is shown.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bar {
    /// Move to the bottom if `lit` reaches under the bar at the top and not under one at the bottom: for a region being
    /// adjusted, whose edges must be seen. Otherwise the bar stays at the top, however what is lit changes.
    pub avoid: bool,
    /// How far the light has crossed the guide's text, 0 to 1; `None` once it has.
    pub shimmer: Option<f32>,
}

/// The frame around `lit` (just outside it, or along the edge of the screen) and the guide's bar, at the top.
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
    let height = widgets::guide_height(&room, entries) + 2.0 * BAR_PAD;
    let top = screen.with_max_y(screen.top() + height);
    let bottom = screen.with_min_y(screen.bottom() - height);
    let covered = |at: Rect| lit.is_some_and(|lit| lit.intersects(at));
    let at = if bar.avoid && covered(top) && !covered(bottom) { bottom } else { top };
    ui.painter().rect_filled(at, 0.0, palette.panel);
    let place = at.shrink2(vec2(f32::from(crate::layout::MARGIN), BAR_PAD));
    let mut child = ui.new_child(UiBuilder::new().max_rect(place));
    large(&mut child);
    let first = child.painter().add(Shape::Noop);
    let clicked = widgets::guide(&mut child, entries, false);
    if let Some(progress) = bar.shimmer {
        light(&child, first, progress, palette);
    }
    Drawn { bar: at, clicked }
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
