//! The pieces that look and behave alike wherever they appear: the key guide (the sort list, the options' actions), the
//! rows of a list (the queue, an item's details, the keybinds) and the inline text field (search, a new playlist).

use crate::theme::metrics;
use egui::{
    Align, Align2, Color32, FontId, Id, Layout, Rect, Response, RichText, Sense, Stroke, TextFormat, TextStyle, Ui,
    UiBuilder, text::LayoutJob, vec2,
};
use fastframe_ui::{Input, VirtualList, input_styles};

/// An entry of a key guide: the key that picks it, its name, and whether it is the current choice.
pub type Entry = (String, String, bool);

/// A guide's entry, its name capitalized.
pub fn entry(key: &str, name: &str, current: bool) -> Entry {
    (key.to_string(), capitalized(name), current)
}

pub use crate::text::capitalized;

/// Draws one line of text vertically centred at the left of `rect`, cut with "…" if it does not fit.
pub fn paint_text(ui: &Ui, rect: Rect, text: &str, size: f32, color: Color32) {
    let mut job = LayoutJob::simple_singleline(text.to_string(), FontId::proportional(size), color);
    job.wrap.max_width = rect.width().max(0.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.painter().layout_job(job);
    let at = Align2::LEFT_CENTER.align_size_within_rect(galley.size(), rect).min;
    ui.painter().galley(at, galley, color);
}

/// A guide's entry as text, with its key underlined in place: the first letter of the name. A key that is not that
/// letter (a playlist's digit) is written before the name. The `current` choice is underlined as a whole.
fn hint(key: &str, name: &str, current: bool, color: Color32, size: f32) -> LayoutJob {
    let first = name.chars().next().filter(|c| key.eq_ignore_ascii_case(&c.to_string()));
    let (mark, rest) = match first {
        Some(c) => (name[..c.len_utf8()].to_string(), name[c.len_utf8()..].to_string()),
        None => (key.to_string(), format!(" {name}")),
    };
    let plain = TextFormat { font_id: FontId::proportional(size), color, ..Default::default() };
    let underlined = TextFormat { underline: Stroke::new(1.0, color), ..plain.clone() };
    let mut job = LayoutJob::default();
    job.append(&mark, 0.0, underlined.clone());
    job.append(&rest, 0.0, if current { underlined } else { plain });
    job
}

/// A guide laid out for a width: each entry's text, the columns' widths (their count is the entries on a line) and the
/// gap between them.
struct Layouted {
    jobs: Vec<LayoutJob>,
    columns: Vec<f32>,
    gap: f32,
}

impl Layouted {
    fn width(columns: &[f32], gap: f32) -> f32 {
        columns.iter().sum::<f32>() + gap * columns.len().saturating_sub(1) as f32
    }

    fn lines(&self) -> usize {
        self.jobs.len().div_ceil(self.columns.len().max(1))
    }
}

fn lay_out(ui: &Ui, entries: &[Entry], choice: bool) -> Layouted {
    let gap = metrics(ui.ctx()).gap;
    let avail = ui.available_width();
    let (full, dim) = (ui.visuals().text_color(), ui.visuals().weak_text_color());
    let size = TextStyle::Body.resolve(ui.style()).size;
    let jobs: Vec<_> = entries
        .iter()
        .map(|(key, name, current)| hint(key, name, *current, if choice && !current { dim } else { full }, size))
        .collect();
    let widths: Vec<f32> = jobs.iter().map(|job| ui.painter().layout_job(job.clone()).size().x + 2.0).collect();
    // As few lines as the entries fit on, shared evenly. Wrapped lines make a grid, centred as one block, so that the
    // entries line up: each column is as wide as its widest entry.
    let count = entries.len();
    let columns = |lines: usize| -> Vec<f32> {
        let per_line = count.div_ceil(lines.max(1));
        (0..per_line).map(|c| widths.iter().skip(c).step_by(per_line).copied().fold(0.0, f32::max)).collect()
    };
    let lines = (1..count).find(|&lines| Layouted::width(&columns(lines), gap) <= avail).unwrap_or(count);
    Layouted { columns: columns(lines.max(1)), jobs, gap }
}

/// The height `guide` will take in this `ui`, for whoever has to make room for it first.
pub fn guide_height(ui: &Ui, entries: &[Entry]) -> f32 {
    let lines = lay_out(ui, entries, false).lines();
    lines as f32 * metrics(ui.ctx()).line_h + lines.saturating_sub(1) as f32 * ui.spacing().item_spacing.y
}

/// A key guide: the entries on a centred line, wrapping where the width ends. In a `choice` (the sorts) all but the
/// current entries are dimmed. Returns the entry that was clicked.
pub fn guide(ui: &mut Ui, entries: &[Entry], choice: bool) -> Option<usize> {
    let line_h = metrics(ui.ctx()).line_h;
    let avail = ui.available_width();
    let Layouted { jobs, columns, gap } = lay_out(ui, entries, choice);
    let count = entries.len();
    let mut chosen = None;
    for first in (0..count).step_by(columns.len().max(1)) {
        let (row, _) = ui.allocate_exact_size(vec2(avail, line_h), Sense::hover());
        let mut x = row.center().x - Layouted::width(&columns, gap) / 2.0;
        for (n, column) in (first..count).zip(&columns) {
            let rect = Rect::from_min_size(egui::pos2(x, row.top()), vec2(*column, line_h));
            x += column + gap;
            let layout = Layout::left_to_right(Align::Center);
            let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
            let label = child.add(egui::Label::new(jobs[n].clone()).truncate().sense(Sense::click()));
            if label.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                chosen = Some(n);
            }
        }
    }
    chosen
}

/// A muted line in the middle where there is nothing to show ("No playlists yet").
pub fn note(ui: &mut Ui, text: &str) {
    ui.vertical_centered(|ui| ui.label(RichText::new(text).weak()));
}

/// What went wrong, in the error colour, wrapping.
pub fn error(ui: &mut Ui, text: &str) {
    ui.colored_label(ui.visuals().error_fg_color, text);
}

/// The text of a list's rows: softer than full brightness.
pub fn soft(ui: &Ui) -> Color32 {
    ui.visuals().text_color().gamma_multiply(0.8)
}

/// A scrolling list of `len` rows for text of `size`; a row is `Metrics::row` times as high as the text.
pub fn rows(ui: &Ui, len: usize, size: f32) -> VirtualList<'static> {
    VirtualList::new(len).row_height(size * metrics(ui.ctx()).row).scrollable(|s| s.auto_shrink(false))
}

/// One full-width row: a muted `lead` in a column `lead_w` wide, then `text`, cut to leave `trail_w` free at the right.
/// `background` fills the row. Returns the row and the free space.
pub fn row(
    ui: &mut Ui,
    size: f32,
    (lead, lead_w): (&str, f32),
    (text, color): (&str, Color32),
    trail_w: f32,
    background: Option<Color32>,
) -> (Response, Rect) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), size * metrics(ui.ctx()).row), Sense::click());
    if let Some(fill) = background {
        ui.painter().rect_filled(rect, 0.0, fill);
    }
    let inner = rect.shrink2(vec2(size * 0.6, 0.0));
    let (text_left, trail_left) = (inner.left() + lead_w, inner.right() - trail_w);
    paint_text(ui, inner.with_max_x(text_left), lead, size, ui.visuals().weak_text_color());
    paint_text(ui, inner.with_min_x(text_left).with_max_x(trail_left), text, size, color);
    (response, inner.with_min_x(trail_left))
}

/// A list of pairs in the queue's rows. Details are a muted name and its value; with `keys`, a pair is a key and what
/// it does, shown the other way round: the action, then the key, muted, at the right. Rows without a value are left out.
pub fn list(ui: &mut Ui, pairs: &[(String, String)], size: f32, keys: bool) {
    let pairs: Vec<_> = pairs.iter().filter(|(_, v)| !v.is_empty()).collect();
    rows(ui, pairs.len(), size).show(ui, |ui, i| {
        let (first, second) = pairs[i];
        let color = soft(ui);
        if keys {
            let (_, trail) = row(ui, size, ("", 0.0), (second, color), size * 6.0, None);
            let layout = Layout::right_to_left(Align::Center);
            let key = RichText::new(first).size(size).color(ui.visuals().weak_text_color());
            ui.new_child(UiBuilder::new().max_rect(trail).layout(layout)).label(key);
        } else {
            row(ui, size, (first, size * 8.0), (second, color), 0.0, None);
        }
    });
}

/// A text field without a box, as wide as the space; it takes the keyboard when `focus` is set (once).
pub fn field(ui: &mut Ui, input: Input<'_>, id: Id, focus: &mut bool) -> Response {
    let shown = input.id(id).style(&input_styles::Inline).width(ui.available_width()).show(ui);
    if std::mem::take(focus) {
        Input::focus(ui.ctx(), id);
    }
    shown.response
}

/// A clickable numbered row: number, title and a monospace text at the right (a duration, a count). A `marked` row (the
/// one playing, the one open) has its own background and a brighter title; the highlighted row has the hover background
/// (a lighter one on a marked row, to still show).
pub fn numbered_row(ui: &mut Ui, size: f32, n: usize, title: &str, trail: &str, marked: bool, lit: bool) -> Response {
    let v = ui.visuals();
    let (active, hovered) = (v.widgets.active.bg_fill, v.widgets.hovered.bg_fill);
    let fill = match (marked, lit) {
        (true, true) => Some(active.lerp_to_gamma(Color32::WHITE, 0.08)),
        (true, false) => Some(active),
        (false, true) => Some(hovered),
        (false, false) => None,
    };
    let color = if marked { v.text_color() } else { soft(ui) };
    // Room for the duration: wider for a song of an hour or more.
    let trail_w = size * 0.64 * trail.len().max(5) as f32;
    let (resp, trail_rect) = row(ui, size, (&n.to_string(), size * 2.0), (title, color), trail_w, fill);
    let (font, weak) = (FontId::monospace(size), ui.visuals().weak_text_color());
    ui.painter().text(trail_rect.right_center(), Align2::RIGHT_CENTER, trail, font, weak);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
