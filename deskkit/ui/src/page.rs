//! A page with a cover: the cover, a heading under it and the details beside or below, as Now playing and the options
//! pane lay them out. They share it so the cover is the same size in both.

use crate::{
    image::{self, Picture},
    theme,
};
use egui::{Response, RichText, Sense, Ui, vec2};
use fastframe_fonts::Weight;

/// The size of all the text under the cover: the body size, as under the albums' covers, times `scale` (the page's
/// text scale relative to the grid's).
pub fn text_size(ui: &Ui, scale: f32) -> f32 {
    egui::TextStyle::Body.resolve(ui.style()).size * scale
}

/// The size of the heading's title, the one text bigger than the rest: `Metrics::title` times the body size, growing
/// with the width of its column (half of the full growth, from at most twice the body size).
fn title_size(ui: &Ui, scale: f32) -> f32 {
    let base = egui::TextStyle::Body.resolve(ui.style()).size;
    let grown = (ui.available_width() / 30.0).clamp(base, 2.0 * base);
    (base + grown) / 2.0 * crate::theme::metrics(ui.ctx()).title * scale
}

/// The heading right under the cover: a title and a muted subtitle, centred.
pub fn heading(ui: &mut Ui, scale: f32, title: &str, subtitle: &str) {
    let (size, big) = (text_size(ui, scale), title_size(ui, scale));
    ui.add_space(size * 0.5);
    ui.vertical_centered(|ui| {
        ui.add(
            egui::Label::new(
                RichText::new(title).size(big).strong().family(theme::weighted(ui.ctx(), Weight::SemiBold)),
            )
            .truncate(),
        );
        if !subtitle.is_empty() {
            ui.add(egui::Label::new(RichText::new(subtitle).size(size).weak()).truncate());
        }
    });
}

/// The heading over a list: with the room that sets the list off.
pub fn list_heading(ui: &mut Ui, scale: f32, title: &str, subtitle: &str) {
    heading(ui, scale, title, subtitle);
    ui.add_space(text_size(ui, scale) * 1.15);
}

/// What a detail pane has under its picture: the heading, the `actions` (a key guide, a field, a note) and the
/// `pairs` as a list. Returns what `actions` did.
pub fn details<R>(
    ui: &mut Ui,
    scale: f32,
    title: &str,
    subtitle: &str,
    actions: impl FnOnce(&mut Ui) -> R,
    pairs: &[(String, String)],
) -> R {
    let size = text_size(ui, scale);
    heading(ui, scale, title, subtitle);
    ui.add_space(size * 0.3);
    let result = actions(ui);
    ui.add_space(size * 0.3);
    crate::widgets::list(ui, pairs, size, false);
    result
}

/// A square cover `side` points wide, keeping its aspect ratio; an empty placeholder until the picture exists. A
/// texture, `Option<&TextureHandle>` or a `Picture` all do.
pub fn cover<'a>(ui: &mut Ui, picture: impl Into<Picture<'a>>, side: f32, sense: Sense) -> Response {
    image::show(ui, picture.into(), vec2(side, side), sense)
}

/// The height a tall pane keeps free under the cover (the heading and about seven songs) by shrinking the cover.
const BELOW_COVER: f32 = 240.0;

/// The side of the cover on top of a tall pane `width` by `height`: a bit over half of the height, less when that would
/// crowd out the songs, never under 30%.
pub fn tall_cover(width: f32, height: f32) -> f32 {
    width.min(height * 0.55).min((height - BELOW_COVER).max(height * 0.3))
}

/// A cover with something beside it: in a wide pane the cover is on the left and `details` fill the rest, in a tall one the
/// cover is on top and `details` are below. `image` draws the cover at the side it is given.
pub fn cover_page(ui: &mut Ui, image: impl FnOnce(&mut Ui, f32), details: impl FnOnce(&mut Ui)) {
    let avail = ui.available_size();
    if avail.x > avail.y {
        let side = avail.y.min(avail.x * 0.5);
        ui.horizontal_top(|ui| {
            image(ui, side);
            ui.add_space(6.0);
            ui.allocate_ui(vec2(ui.available_width(), avail.y), |ui| ui.vertical(|ui| details(ui)));
        });
    } else {
        let side = tall_cover(avail.x, avail.y);
        ui.vertical_centered(|ui| image(ui, side));
        details(ui);
    }
}
