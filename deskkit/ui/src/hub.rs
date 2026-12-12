//! The pieces of the hub (the launcher): an app result row, the clock, the quiet system stats, and the arrangements that
//! place them. Ported from the drafts `app-results`, `clock`, `system-stats` and `hub-*` (`deskkit/mockup/drafts/`); the
//! numbers are the ones measured there.

use crate::{
    battery,
    system::Battery,
    widgets::{paint_text, soft},
};
use egui::{
    Align, Align2, Color32, FontId, Rect, Response, Sense, TextStyle, TextureId, Ui, UiBuilder, Vec2, pos2, vec2,
};

/// A result row's height.
pub const RESULT_H: f32 = 44.0;
/// The icon's side in a result row.
pub const ICON: f32 = 28.0;
/// The clock's size, in points.
const TIME_SIZE: f32 = 96.0;
const DATE_SIZE: f32 = 15.0;
/// Browser line heights of the drafts, which the rows of text keep.
const TIME_ROW: f32 = TIME_SIZE * 1.2;
const DATE_ROW: f32 = DATE_SIZE * 1.25;
/// The stats' height, the width of a bar, and the space between stats.
pub const STATS_H: f32 = 20.0;
const BAR_W: f32 = 48.0;
const STAT_GAP: f32 = 28.0;

/// The text size that makes a list's rows `RESULT_H` high (`items::list`).
pub fn result_text(ctx: &egui::Context) -> f32 {
    RESULT_H / crate::theme::metrics(ctx).row
}

/// One app in the results: its name, what it is, and its icon (a stand-in square without one).
pub struct Result<'a> {
    pub name: &'a str,
    pub description: &'a str,
    pub icon: Option<TextureId>,
}

/// A result row: icon, the name and, under it, the description. `lit` is the highlighted row. Clicking it is the
/// response's click.
pub fn result_row(ui: &mut Ui, result: &Result<'_>, lit: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), RESULT_H), Sense::click());
    let body = TextStyle::Body.resolve(ui.style()).size;
    if lit {
        ui.painter().rect_filled(rect, 0.0, ui.visuals().widgets.hovered.bg_fill);
    }
    let icon = Rect::from_min_size(pos2(rect.left() + 8.0, rect.center().y - ICON / 2.0), Vec2::splat(ICON));
    match result.icon {
        Some(id) => {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(id, icon, uv, Color32::WHITE);
        }
        None => {
            ui.painter().rect_filled(icon, 0.0, ui.visuals().widgets.active.bg_fill);
        }
    }
    let small = body * 0.85;
    let (name_h, desc_h) = (body * 1.25, small * 1.25);
    // A row without a description has its name on the centre line.
    let block = if result.description.is_empty() { name_h } else { name_h + 1.0 + desc_h };
    let top = rect.center().y - block / 2.0;
    let left = icon.right() + 12.0;
    let right = rect.right() - 8.0;
    let name = Rect::from_min_max(pos2(left, top), pos2(right, top + name_h));
    paint_text(ui, name, result.name, body, soft(ui));
    let desc = Rect::from_min_max(pos2(left, name.bottom() + 1.0), pos2(right, name.bottom() + 1.0 + desc_h));
    paint_text(ui, desc, result.description, small, ui.visuals().weak_text_color());
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The width the clock's text takes, for `time`.
fn text_width(ui: &Ui, text: &str, size: f32) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(size), Color32::WHITE).size().x
}

/// The time, large, and the date under it, quiet. `align` puts them at the start of the space or on its centre line.
pub fn clock(ui: &mut Ui, time: &str, date: &str, align: Align) {
    let width = ui.available_width();
    let (text, weak) = (ui.visuals().text_color(), ui.visuals().weak_text_color());
    let line = |ui: &mut Ui, s: &str, size: f32, row: f32, color: Color32| {
        let (rect, _) = ui.allocate_exact_size(vec2(width, row), Sense::hover());
        let w = text_width(ui, s, size);
        let x = if align == Align::Center { rect.center().x - w / 2.0 } else { rect.left() };
        let at = Rect::from_min_size(pos2(x, rect.top()), vec2(w + 1.0, row));
        ui.painter().text(at.left_center(), Align2::LEFT_CENTER, s, FontId::proportional(size), color);
    };
    let spacing = std::mem::take(&mut ui.spacing_mut().item_spacing.y);
    line(ui, time, TIME_SIZE, TIME_ROW, text);
    line(ui, date, DATE_SIZE, DATE_ROW, weak);
    ui.spacing_mut().item_spacing.y = spacing;
}

/// A quiet reading: its label, its value and a thin bar filled to `fraction` (0 to 1).
pub struct Stat<'a> {
    pub label: &'a str,
    pub value: &'a str,
    pub fraction: f32,
}

/// The stats and then the battery on one line, `align`ed in the space (start, centre or end).
pub fn stats(ui: &mut Ui, stats: &[Stat<'_>], battery: Option<Battery>, align: Align) {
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
    let mut x = match align {
        Align::Min => rect.left(),
        Align::Center => rect.center().x - total / 2.0,
        Align::Max => rect.right() - total,
    };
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

/// How the hub's three parts are placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrangement {
    /// Clock on top, search below it, stats at the foot, all on the centre line.
    Centred,
    /// Two columns: the clock with the stats at its foot on the left, the search on the right.
    Split,
    /// The clock in the top left corner, the search on the centre line, the stats in the bottom right.
    Corner,
}

impl Arrangement {
    pub const ALL: [Arrangement; 3] = [Arrangement::Centred, Arrangement::Split, Arrangement::Corner];

    /// The name of the arrangement in a config or a flag.
    pub fn name(self) -> &'static str {
        match self {
            Arrangement::Centred => "centred",
            Arrangement::Split => "split",
            Arrangement::Corner => "corner",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.name() == name)
    }
}

/// Where each part goes, and how it is aligned in its rectangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slots {
    pub clock: Rect,
    pub clock_align: Align,
    pub search: Rect,
    pub stats: Rect,
    pub stats_align: Align,
}

/// The arrangement's slots in `area`. The numbers are measured in the drafts (`hub-centred`, `hub-split`, `hub-corner`).
pub fn slots(arrangement: Arrangement, area: Rect) -> Slots {
    let (w, h) = (area.width(), area.height());
    let at = |x: f32, y: f32, width: f32, height: f32| {
        Rect::from_min_size(area.min + vec2(x, y), vec2(width.max(0.0), height.max(0.0)))
    };
    let clock_h = TIME_ROW + DATE_ROW;
    match arrangement {
        Arrangement::Centred => {
            let column = w.min(480.0);
            Slots {
                clock: at(0.0, 12.0, w, clock_h),
                clock_align: Align::Center,
                search: at((w - column) / 2.0, 170.0, column, h - 170.0 - STATS_H - 8.0),
                stats: at(0.0, h - 4.0 - STATS_H, w, STATS_H),
                stats_align: Align::Center,
            }
        }
        Arrangement::Split => {
            let column = (w / 2.0).min(400.0);
            Slots {
                clock: at(24.0, 40.0, w / 2.0 - 24.0, clock_h),
                clock_align: Align::Min,
                search: at(w - 24.0 - column, 40.0, column, h - 40.0),
                stats: at(24.0, h - 4.0 - STATS_H, w / 2.0 - 24.0, STATS_H),
                stats_align: Align::Min,
            }
        }
        Arrangement::Corner => {
            let column = w.min(440.0);
            Slots {
                clock: at(24.0, 8.0, w / 2.0 - 24.0, clock_h),
                clock_align: Align::Min,
                search: at((w - column) / 2.0, 150.0, column, h - 150.0 - STATS_H - 8.0),
                stats: at(24.0, h - 4.0 - STATS_H, w - 48.0, STATS_H),
                stats_align: Align::Max,
            }
        }
    }
}

/// Runs `add` in a child of `ui` limited to `rect`.
pub fn place<R>(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(Align::Min)));
    child.spacing_mut().item_spacing.y = 0.0;
    add(&mut child)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_arrangement_stays_inside_the_area() {
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(868.0, 388.0));
        for arrangement in Arrangement::ALL {
            let s = slots(arrangement, area);
            for rect in [s.clock, s.search, s.stats] {
                assert!(area.expand(0.5).contains_rect(rect), "{arrangement:?}: {rect:?}");
            }
        }
    }

    #[test]
    fn the_centred_search_is_a_480_column_on_the_centre_line() {
        let s = slots(Arrangement::Centred, Rect::from_min_size(pos2(0.0, 0.0), vec2(868.0, 388.0)));
        assert_eq!((s.search.left(), s.search.width(), s.search.top()), (194.0, 480.0, 170.0));
    }

    #[test]
    fn names_round_trip() {
        for a in Arrangement::ALL {
            assert_eq!(Arrangement::parse(a.name()), Some(a));
        }
    }
}
