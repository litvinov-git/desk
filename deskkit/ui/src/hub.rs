//! The pieces of the hub (the launcher): its look (`theme::quiet`, the bundled font), the split view with the machine's
//! panel (`monitor`) beside the apps, the apps' head (the search or the sort guide) and the app tiles. Ported from
//! `deskkit/mockup/free/narrow.html`; the positions are the ones there.

use crate::{
    grid, monitor,
    theme::{self, quiet},
    widgets,
};
use egui::{
    Align, Align2, FontId, Frame, Layout, Margin, Panel, Rect, Response, Sense, TextureHandle, Ui, UiBuilder, pos2,
    vec2,
};

/// An app's icon on its tile, in points.
pub const ICON: f32 = 80.0;
/// The hub's text size.
const TEXT: f32 = 14.0;
/// The margins of the apps' page at its right and foot, and where its grid starts.
const RIGHT: f32 = 48.0;
const BOTTOM: f32 = 32.0;
const HEAD: f32 = 96.0;
/// The plate behind the highlighted tile.
const PLATE: (f32, f32) = (160.0, 166.0);

/// The tiles: columns as the screen allows, the text under the icon as high as a row's pitch asks.
pub const TILES: grid::Opts = grid::Opts { min_side: 172.0, aspect: 1.0, text_h: 6.0 };

/// Gives `ui` and what is drawn in it the hub's colours and font.
fn look(ui: &mut Ui) {
    let family = theme::figtree(ui.ctx(), 400);
    let style = ui.style_mut();
    for (name, font) in &mut style.text_styles {
        if *name != egui::TextStyle::Monospace {
            font.family = family.clone();
            font.size *= TEXT / 13.0;
        }
    }
    let visuals = &mut style.visuals;
    visuals.panel_fill = quiet::GROUND;
    visuals.weak_text_color = Some(quiet::DIM);
    visuals.widgets.noninteractive.fg_stroke.color = quiet::INK;
}

/// The hub's two pages: `panel` (the machine) at the left of a wide window and at the top of a tall one, `main` (the
/// apps) in the rest. The panel is as large as `monitor::scale` draws it in its half.
pub fn split(ui: &mut Ui, panel: impl FnOnce(&mut Ui), main: impl FnOnce(&mut Ui)) {
    look(ui);
    let avail = ui.available_size();
    let wide = avail.x > avail.y;
    let half = if wide { vec2(avail.x / 2.0, avail.y) } else { vec2(avail.x, avail.y / 2.0) };
    let scale = monitor::scale(half);
    let (before, column) = (monitor::BEFORE * scale, monitor::WIDTH * scale);
    let (side, size) = if wide {
        (Panel::left("side_panel"), (before + column + monitor::AFTER * scale).round())
    } else {
        (Panel::top("side_panel"), half.y.floor())
    };
    let frame = Frame::new().fill(quiet::GROUND);
    side.exact_size(size).resizable(false).show_separator_line(false).frame(frame).show(ui, |ui| {
        let room = ui.max_rect();
        let rect = Rect::from_min_size(room.min + vec2(before, 0.0), vec2(column, room.height()));
        place(ui, rect, panel);
    });
    let left = if wide { 0 } else { before as i8 };
    let margin = Margin { left, right: (RIGHT - grid::SPARE) as i8, top: 0, bottom: BOTTOM as i8 };
    egui::CentralPanel::default().frame(Frame::new().fill(quiet::GROUND).inner_margin(margin)).show(ui, main);
}

/// Runs `add` in a child of `ui` limited to `rect`.
fn place(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui)) {
    add(&mut ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min))));
}

/// The keybinds list where the panel is: (action, keys) pairs.
pub fn keys(ui: &mut Ui, pairs: &[(String, String)]) {
    ui.add_space(32.0);
    let size = egui::TextStyle::Body.resolve(ui.style()).size;
    widgets::list(ui, pairs, size, true);
}

/// The top of the apps' page: `controls` (the search field or the sort guide, while open) in a band of its own, so the
/// grid under it stays where it is.
pub fn head<R>(ui: &mut Ui, controls: impl FnOnce(&mut Ui) -> R) -> R {
    let height = HEAD.min((ui.available_height() * 0.12).floor().max(48.0));
    let (band, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let rect = Rect::from_min_max(pos2(band.left() + 22.0, band.bottom() - 46.0), band.max);
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)));
    controls(&mut child)
}

/// One app as a tile: its icon (the name's first letter without one) and its name; the highlighted one (`lit`) has a
/// plate behind it. A click anywhere on the tile is the response's click.
pub fn app_tile(ui: &mut Ui, fit: &grid::Fit, lit: bool, name: &str, icon: Option<&TextureHandle>) -> Response {
    let (cell, response) = ui.allocate_exact_size(vec2(fit.side, fit.cell_h), Sense::click());
    // The middle of the row's pitch, which is the cell and the gap under it.
    let middle = pos2(cell.center().x, cell.top() + (fit.cell_h + fit.gap) / 2.0);
    let plate = Rect::from_center_size(middle, vec2(PLATE.0.min(fit.side), PLATE.1));
    let painter = ui.painter();
    if lit {
        painter.rect_filled(plate, 0.0, quiet::PLATE);
    }
    let picture = Rect::from_min_size(pos2(middle.x - ICON / 2.0, middle.y - 55.0), vec2(ICON, ICON));
    let family = theme::figtree(ui.ctx(), 400);
    match icon {
        Some(texture) => egui::Image::new(texture).paint_at(ui, picture),
        None => {
            let initial: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
            let font = FontId::new(ICON * 0.75, family.clone());
            painter.text(picture.center(), Align2::CENTER_CENTER, initial, font, quiet::DIM);
        }
    }
    let mut job = egui::text::LayoutJob::simple_singleline(name.to_string(), FontId::new(15.0, family), quiet::INK);
    job.wrap = egui::text::TextWrapping::truncate_at_width((plate.width() - 12.0).max(0.0));
    let galley = painter.layout_job(job);
    let at = pos2(middle.x - galley.size().x / 2.0, middle.y + 54.0 - galley.size().y / 2.0);
    painter.galley(at, galley, quiet::INK);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
