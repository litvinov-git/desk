//! The item grid: tiles that grow from a minimum so the columns fill the width, each a picture with a name and a muted
//! line under it (an album cover, an app's icon, a wallpaper). Only the rows in view are laid out.
//!
//! `fit` and `cell` are the pieces; `items::grid` is the whole thing with the highlight, Enter and clicks.

use crate::{
    image::{self, Picture},
    theme,
};
use egui::{Align, Layout, Response, RichText, Sense, Ui, vec2};
use fastframe_fonts::Weight;
use fastframe_ui::VirtualList;

/// Width left unused when sizing the tiles (see `fit`): the list measures its width again inside its scroll area, where
/// it can come out a hair narrower, and with an exact fit it would drop a whole column.
pub const SPARE: f32 = 2.0;

/// How the tiles are sized.
#[derive(Clone, Copy, Debug)]
pub struct Opts {
    /// The smallest picture width; tiles grow from here to fill the row.
    pub min_side: f32,
    /// The picture's height as a multiple of its width (1.0: square).
    pub aspect: f32,
    /// The height under the picture: the name and the second line (~41) plus the empty space before the next row.
    pub text_h: f32,
}

impl Default for Opts {
    /// Square pictures at least 180 pt wide, 48 pt of text under them.
    fn default() -> Self {
        Self { min_side: 180.0, aspect: 1.0, text_h: 48.0 }
    }
}

/// The size of the tiles for the width available.
#[derive(Clone, Copy, Debug)]
pub struct Fit {
    /// The picture's width.
    pub side: f32,
    /// The picture's height.
    pub height: f32,
    /// How many tiles are in a row.
    pub cols: usize,
    /// The space between tiles.
    pub gap: f32,
    /// The height of a tile: the picture and the text under it.
    pub cell_h: f32,
}

/// Fits tiles into the width of `ui`.
pub fn fit(ui: &Ui, opts: &Opts) -> Fit {
    let gap = ui.spacing().item_spacing.x;
    let cols = ((ui.available_width() + gap) / (opts.min_side + gap)).floor().max(1.0);
    let side = ((ui.available_width() - SPARE - gap * (cols - 1.0)) / cols).floor().max(1.0);
    let height = (side * opts.aspect).round().max(1.0);
    // The grid spaces rows by `gap` too; shorten the cell so rows keep the pitch the text height was tuned for.
    let cell_h = height + opts.text_h + ui.spacing().item_spacing.y - gap;
    Fit { side, height, cols: cols as usize, gap, cell_h }
}

/// The scrolling grid of `len` tiles.
pub fn list(len: usize, fit: &Fit) -> VirtualList<'static> {
    VirtualList::grid(len, vec2(fit.side, fit.cell_h), fit.gap).scrollable(|s| s.auto_shrink(false))
}

/// A tile: the picture, marked when `highlighted`, then the `name` and a muted `sub` line, cut to fit. Returns the
/// picture's response, which is what is clicked and hovered.
pub fn cell(ui: &mut Ui, fit: &Fit, highlighted: bool, picture: Picture, name: &str, sub: &str) -> Response {
    let centred = matches!(picture, Picture::Icon(..));
    let resp = image::show(ui, picture, vec2(fit.side, fit.height), Sense::click());
    if highlighted {
        let radius = theme::rounder(ui.ctx(), 2.0);
        ui.painter().rect_stroke(resp.rect, radius, ui.visuals().widgets.hovered.fg_stroke, egui::StrokeKind::Inside);
    }
    ui.add_space(6.0); // air between the picture and the name
    // An icon has no edges to line the text up with, so its name is centred under it.
    let align = if centred { Align::Center } else { Align::Min };
    ui.with_layout(Layout::top_down(align), |ui| {
        ui.add(
            egui::Label::new(RichText::new(name).strong().family(theme::weighted(ui.ctx(), Weight::Medium))).truncate(),
        );
        if !sub.is_empty() {
            ui.add(egui::Label::new(RichText::new(sub).weak()).truncate());
        }
    });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Thumbnail resolution for an on-screen edge, in 128 px steps so resizing reuses cached files.
pub fn thumb_px(ui: &Ui, side: f32) -> u32 {
    ((side * ui.pixels_per_point() / 128.0).ceil() as u32).clamp(2, 8) * 128
}
