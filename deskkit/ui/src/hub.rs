//! The pieces of the hub (the launcher): a large clock, the apps as tiles of the item grid, the quiet system stats, and
//! where they go on the screen. Ported from the drafts `hub`, `clock` and `system-stats` (`deskkit/mockup/drafts/`); the
//! numbers are the ones measured there.

use crate::{battery, grid, image::Picture, system::Battery, widgets::soft};
use egui::{
    Align, Align2, Color32, FontId, Rect, Response, Sense, TextStyle, TextureHandle, Ui, UiBuilder, pos2, vec2,
};

/// An app's icon on its tile, in points.
pub const ICON: f32 = 64.0;
/// How the app tiles are sized: the item grid's tiles, lower than they are wide, as an icon needs less room than a cover.
pub const TILES: grid::Opts = grid::Opts { min_side: 140.0, aspect: 0.75, text_h: 48.0 };
/// The width of the column the search field, the sort guide and the keybinds are in.
const COLUMN: f32 = 480.0;
/// The room kept for the search field or the sort guide, open or not, so the grid does not move.
const PROMPT_H: f32 = 44.0;
/// The stats' height, the width of a bar, and the space between stats.
const STATS_H: f32 = 20.0;
pub const BAR_W: f32 = 48.0;
const STAT_GAP: f32 = 28.0;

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

/// The width a line of text takes.
fn text_width(ui: &Ui, text: &str, size: f32) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(size), Color32::WHITE).size().x
}

/// The date's text size under a time of `time_size`.
fn date_size(time_size: f32) -> f32 {
    (time_size * 0.14).round().clamp(15.0, 26.0)
}

/// The height the clock takes: the rows of the browser's line heights in the draft.
fn clock_height(time_size: f32) -> f32 {
    time_size * 1.2 + date_size(time_size) * 1.25
}

/// The time, large (`size`, see `slots`), and the date under it, both on the centre line.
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

/// A quiet reading: its label, its value and a thin bar filled to `fraction` (0 to 1).
pub struct Stat<'a> {
    pub label: &'a str,
    pub value: &'a str,
    pub fraction: f32,
}

/// The stats and then the battery on one line, on the centre line.
pub fn stats(ui: &mut Ui, stats: &[Stat<'_>], battery: Option<Battery>) {
    let body = TextStyle::Body.resolve(ui.style()).size;
    let small = body * 0.85;
    let weak = ui.visuals().weak_text_color();
    let layout = |ui: &Ui, s: &Stat<'_>| {
        let label = text_width(ui, s.label, small);
        let value = text_width(ui, s.value, body);
        (label, value, label + 8.0 + value + 8.0 + BAR_W)
    };
    let widths: Vec<_> = stats.iter().map(|s| layout(ui, s)).collect();
    let mut total: f32 = widths.iter().map(|w| w.2).sum::<f32>() + STAT_GAP * stats.len().saturating_sub(1) as f32;
    let battery_w = battery.map(|b| battery::width(ui.painter(), b, body));
    total += battery_w.map_or(0.0, |w| STAT_GAP + w);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), STATS_H), Sense::hover());
    let mut x = rect.center().x - total / 2.0;
    let (outline, fill) = (ui.visuals().widgets.noninteractive.bg_stroke.color, weak);
    for (s, (label, value, whole)) in stats.iter().zip(widths) {
        let y = rect.center().y;
        let painter = ui.painter();
        painter.text(pos2(x, y), Align2::LEFT_CENTER, s.label, FontId::proportional(small), weak);
        painter.text(pos2(x + label + 8.0, y), Align2::LEFT_CENTER, s.value, FontId::proportional(body), weak);
        let bar = Rect::from_min_size(pos2(x + label + 8.0 + value + 8.0, y - 1.0), vec2(BAR_W, 2.0));
        painter.rect_filled(bar, 0.0, outline);
        let filled = Rect::from_min_size(bar.min, vec2(BAR_W * s.fraction.clamp(0.0, 1.0), 2.0));
        painter.rect_filled(filled, 0.0, fill);
        x += whole + STAT_GAP;
    }
    if let (Some(state), Some(w)) = (battery, battery_w) {
        let right = pos2(x + w, rect.center().y);
        battery::draw(ui.painter(), right, state, body, weak, ui.visuals().panel_fill);
    }
}

/// Where the hub's parts go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slots {
    pub clock: Rect,
    /// The time's text size: it grows with the screen.
    pub time_size: f32,
    /// The search field or the sort guide: a column on the centre line.
    pub prompt: Rect,
    /// The app tiles: the whole width, down to the stats.
    pub grid: Rect,
    pub stats: Rect,
}

/// The column on the centre line of `rect`, for what would be too wide across the whole screen.
pub fn column(rect: Rect) -> Rect {
    let width = rect.width().min(COLUMN);
    Rect::from_min_size(pos2(rect.center().x - width / 2.0, rect.top()), vec2(width, rect.height()))
}

/// The slots in `area`, the clock on top, then the search, the grid, and the stats at the foot. The numbers are those of
/// the draft `hub`.
pub fn slots(area: Rect) -> Slots {
    let (w, h) = (area.width(), area.height());
    let time_size = (h * 0.17).min(w * 0.25).round().clamp(48.0, 200.0);
    let air = (h * 0.03).round();
    let row = |top: f32, height: f32| Rect::from_min_size(pos2(area.left(), top), vec2(w, height.max(0.0)));
    let clock = row(area.top() + air, clock_height(time_size));
    let prompt = column(row(clock.bottom() + air, PROMPT_H));
    let stats = row(area.bottom() - STATS_H, STATS_H);
    let grid = row(prompt.bottom(), stats.top() - 8.0 - prompt.bottom());
    Slots { clock, time_size, prompt, grid, stats }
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
    fn the_parts_are_stacked_inside_the_area() {
        for (w, h) in [(868.0, 388.0), (1890.0, 1050.0), (2530.0, 1410.0), (1050.0, 1890.0), (400.0, 900.0)] {
            let area = Rect::from_min_size(pos2(15.0, 15.0), vec2(w, h));
            let s = slots(area);
            for rect in [s.clock, s.prompt, s.grid, s.stats] {
                assert!(area.expand(0.5).contains_rect(rect), "{w}x{h}: {rect:?}");
            }
            assert!(s.clock.bottom() <= s.prompt.top() && s.prompt.bottom() <= s.grid.top());
            assert!(s.grid.bottom() < s.stats.top() && s.grid.height() > 0.0);
        }
    }

    #[test]
    fn the_time_grows_with_the_screen() {
        let size = |w, h| slots(Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))).time_size;
        assert_eq!((size(868.0, 388.0), size(1890.0, 1050.0), size(2530.0, 1410.0)), (66.0, 179.0, 200.0));
        assert_eq!(size(300.0, 900.0), 75.0);
    }
}
