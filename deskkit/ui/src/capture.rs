//! The screenshot overlay's look: the frozen picture dimmed except what would be taken, a one point frame around that,
//! and a bar with the key guide. Used by `desk-screenshot` (drawn on the CPU) and the gallery.

use egui::{Color32, Painter, Rect, Ui, UiBuilder, pos2, vec2};

use crate::{
    keys::{Bind, Keymap},
    theme::Palette,
    widgets::{self, Entry},
};

/// How much of the picture outside the selection is covered by the window colour, out of 255.
const DIM: u8 = 153;
/// The bar's room above and below the guide.
const BAR_PAD: f32 = 8.0;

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
    /// Choose a window.
    Window,
    /// Choose a region.
    Region,
    /// One step back; from the screens, cancel.
    Back,
}

/// The overlay's own keys, next to the desktop's `Keymap`.
#[derive(Clone, Debug)]
pub struct Binds {
    /// Choose a window.
    pub window: Bind,
    /// Choose a region.
    pub region: Bind,
}

impl Default for Binds {
    fn default() -> Self {
        let key = |k: &str| k.parse().expect("a default key");
        Self { window: key("w"), region: key("r") }
    }
}

/// The guide's entries for a target, each with what a click on it does (the motions do nothing on a click). `windows`:
/// there is one to choose; `monitors`: there is more than one.
pub fn entries(
    keys: &Keymap,
    binds: &Binds,
    target: Target,
    windows: bool,
    monitors: bool,
) -> Vec<(Entry, Option<Action>)> {
    let entry = |key: &str, name: &str, action| (widgets::entry(key, name, false), action);
    let motion = keys.motion_label();
    match target {
        Target::Screen => [
            Some(entry("Enter", "screen", Some(Action::Take))),
            windows.then(|| entry(&binds.window.label(), "window", Some(Action::Window))),
            Some(entry(&binds.region.label(), "region", Some(Action::Region))),
            monitors.then(|| entry(&motion, "monitor", None)),
            Some(entry("Esc", "cancel", Some(Action::Back))),
        ]
        .into_iter()
        .flatten()
        .collect(),
        Target::Window => vec![
            entry("Space", "take", Some(Action::Take)),
            entry(&motion, "move", None),
            entry("Esc", "back", Some(Action::Back)),
        ],
        Target::Region => vec![
            entry("Space", "take", Some(Action::Take)),
            entry(&motion, "move", None),
            entry(&format!("Shift + {motion}"), "resize", None),
            entry("Ctrl", "fine", None),
            entry("Esc", "back", Some(Action::Back)),
        ],
    }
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

/// The frame around `lit` (just outside it, or along the edge of the screen) and the guide's bar. The bar is at the
/// bottom, unless that hides an edge of what is lit and the top does not.
pub fn draw(ui: &mut Ui, screen: Rect, lit: Option<Rect>, entries: &[Entry], palette: &Palette) -> Drawn {
    if let Some(lit) = lit {
        let outer = lit.expand(1.0).intersect(screen);
        for side in around(outer, outer.shrink(1.0)) {
            ui.painter().rect_filled(side, 0.0, palette.text);
        }
    }
    let inner = screen.shrink2(vec2(f32::from(crate::layout::MARGIN), 0.0));
    let room = ui.new_child(UiBuilder::new().max_rect(inner));
    let height = widgets::guide_height(&room, entries) + 2.0 * BAR_PAD;
    let bottom = screen.with_min_y(screen.bottom() - height);
    let top = screen.with_max_y(screen.top() + height);
    let covered = |bar: Rect| lit.is_some_and(|lit| lit.intersects(bar));
    let bar = if covered(bottom) && !covered(top) { top } else { bottom };
    ui.painter().rect_filled(bar, 0.0, palette.panel);
    let place = bar.shrink2(vec2(f32::from(crate::layout::MARGIN), BAR_PAD));
    let mut child = ui.new_child(UiBuilder::new().max_rect(place));
    let clicked = widgets::guide(&mut child, entries, false);
    Drawn { bar, clicked }
}
