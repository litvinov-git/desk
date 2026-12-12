//! The pieces of the hub (the launcher): a large clock, the apps as tiles of the item grid, and the split view they are
//! in (the machine's panel is `monitor`). Ported from the drafts `hub` and `clock` (`deskkit/mockup/drafts/`); the numbers
//! are the ones measured there.

use crate::{grid, image::Picture, layout, widgets::soft};
use egui::{Align, Align2, FontId, Rect, Response, Sense, TextureHandle, Ui, UiBuilder, pos2, vec2};

/// An app's icon on its tile, in points.
pub const ICON: f32 = 64.0;
/// How the app tiles are sized: the item grid's tiles, lower than they are wide, as an icon needs less room than a cover.
pub const TILES: grid::Opts = grid::Opts { min_side: 140.0, aspect: 0.75, text_h: 48.0 };
/// The width of the column the search field, the sort guide and the keybinds are in.
const COLUMN: f32 = 480.0;
/// The room kept for the search field or the sort guide, open or not, so the grid does not move.
const PROMPT_H: f32 = 44.0;

/// One app as a tile: its icon (the name's first letter without one), its name and what it is, with no plate behind.
/// `lit` is the highlighted tile. Clicking the picture is the response's click.
pub fn app_tile(
    ui: &mut Ui,
    fit: &grid::Fit,
    lit: bool,
    name: &str,
    description: &str,
    icon: Option<&TextureHandle>,
) -> Response {
    let response = grid::cell(ui, fit, lit, Picture::Icon(icon, ICON), name, description);
    if icon.is_none() {
        let initial: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
        let font = FontId::proportional(ICON * 0.75);
        ui.painter().text(response.rect.center(), Align2::CENTER_CENTER, initial, font, ui.visuals().weak_text_color());
    }
    response
}

/// The date's text size under a time of `time_size`.
fn date_size(time_size: f32) -> f32 {
    (time_size * 0.14).round().clamp(15.0, 26.0)
}

/// The height the clock takes: the rows of the browser's line heights in the draft.
pub fn clock_height(time_size: f32) -> f32 {
    time_size * 1.2 + date_size(time_size) * 1.25
}

/// The time, large (`size`), and the date under it, both on the centre line.
pub fn clock(ui: &mut Ui, time: &str, date: &str, size: f32) {
    let width = ui.available_width();
    let (bright, text) = (ui.visuals().strong_text_color(), soft(ui));
    let spacing = std::mem::take(&mut ui.spacing_mut().item_spacing.y);
    for (s, size, row, color) in
        [(time, size, size * 1.2, bright), (date, date_size(size), date_size(size) * 1.25, text)]
    {
        let (rect, _) = ui.allocate_exact_size(vec2(width, row), Sense::hover());
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, s, FontId::proportional(size), color);
    }
    ui.spacing_mut().item_spacing.y = spacing;
}

/// The hub's two pages, split as the player's: `panel` where it has Now playing, `main` in the rest.
pub fn split(ui: &mut Ui, panel: impl FnOnce(&mut Ui), main: impl FnOnce(&mut Ui)) {
    let avail = ui.available_size();
    let (side, mut frame) = layout::side_panel(ui.style(), avail, layout::Sides::default(), false);
    // There is no playbar under the pages.
    if avail.x > avail.y {
        frame.inner_margin.bottom = layout::MARGIN;
    }
    side.frame(frame).show(ui, panel);
    egui::CentralPanel::default().frame(layout::grid(ui.style(), false)).show(ui, main);
}

/// Where the parts of the apps' page go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slots {
    /// The search field or the sort guide: a column on the centre line.
    pub prompt: Rect,
    /// The app tiles: the whole width, down to the foot.
    pub grid: Rect,
}

/// The column on the centre line of `rect`, for what would be too wide across the whole page.
pub fn column(rect: Rect) -> Rect {
    let width = rect.width().min(COLUMN);
    Rect::from_min_size(pos2(rect.center().x - width / 2.0, rect.top()), vec2(width, rect.height()))
}

/// The slots in `area`: the search, then the grid. The numbers are those of the draft `hub`.
pub fn slots(area: Rect) -> Slots {
    let prompt = column(Rect::from_min_size(area.min, vec2(area.width(), PROMPT_H)));
    let top = prompt.bottom().min(area.bottom());
    Slots { prompt, grid: Rect::from_min_max(pos2(area.left(), top), area.max) }
}

/// Runs `add` in a child of `ui` limited to `rect`.
pub fn place<R>(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(Align::Min)));
    add(&mut child)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_is_under_the_search_and_fills_the_page() {
        for (w, h) in [(548.0, 570.0), (1700.0, 1410.0), (300.0, 200.0)] {
            let area = Rect::from_min_size(pos2(15.0, 15.0), vec2(w, h));
            let s = slots(area);
            assert!(area.contains_rect(s.prompt) && area.contains_rect(s.grid));
            assert!(s.prompt.bottom() <= s.grid.top() && s.grid.bottom() == area.bottom());
        }
    }
}
