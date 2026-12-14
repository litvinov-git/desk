//! The one set of widgets of every app: the pill (a key hint, a choice, a button), the rows of a list, one line of text,
//! a bar, a slider, a round button, a line drawing, the processors' load, the key guide (the sort list, the options'
//! actions) and the inline text field. Sizes are in points, so Ctrl +/- zooms all of them together; colours are the
//! theme's.

use crate::{
    glyph::{self, Glyph},
    theme::{self, metrics},
};
use egui::{
    Align, Align2, Color32, FontId, Id, Label, Layout, Painter, Pos2, Rect, Response, RichText, Sense, Stroke,
    TextFormat, TextStyle, Ui, UiBuilder, Vec2, epaint::RectShape, pos2, text::LayoutJob, vec2,
};
use fastframe_fonts::Weight;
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

/// How far a pill reaches past its text at each side, and its height, as multiples of the text size.
const PILL: (f32, f32) = (0.75, 2.0);

/// The room between a row's ends and what is in it.
pub const PAD: f32 = 12.0;
/// The height of the radius of a round button.
const ROUND: f32 = 14.0;

/// The text's colour.
pub fn ink(ui: &Ui) -> Color32 {
    ui.visuals().text_color()
}

/// The colour of what is secondary.
pub fn dim(ui: &Ui) -> Color32 {
    ui.visuals().weak_text_color()
}

/// The colour of a plate: under the highlighted row, a field, the unlit part of a bar.
pub fn raise(ui: &Ui) -> Color32 {
    ui.visuals().widgets.active.bg_fill
}

/// The colour behind everything.
pub fn ground(ui: &Ui) -> Color32 {
    ui.visuals().panel_fill
}

fn font(ctx: &egui::Context, size: f32, weight: Weight) -> FontId {
    FontId::new(size, theme::weighted(ctx, weight))
}

/// Text of a size, weight and colour.
pub fn rich(ui: &Ui, text: impl Into<String>, size: f32, weight: Weight, color: Color32) -> RichText {
    RichText::new(text).font(font(ui.ctx(), size, weight)).color(color)
}

/// One line, cut with "…" where the room ends.
pub fn label(ui: &mut Ui, text: impl Into<String>, size: f32, weight: Weight, color: Color32) -> Response {
    let text = rich(ui, text, size, weight, color);
    ui.add(Label::new(text).truncate().selectable(false).show_tooltip_when_elided(false))
}

/// A name in small capitals, over what it names.
pub fn caps(ui: &mut Ui, name: &str) -> Response {
    let color = dim(ui);
    label(ui, name.to_uppercase(), 11.0, Weight::SemiBold, color)
}

/// The line that heads a part of a panel: its title in small capitals, and `beside` at its right.
pub fn heading(ui: &mut Ui, title: &str, beside: impl FnOnce(&mut Ui)) {
    let size = vec2(ui.available_width(), 20.0);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
        ui.set_min_size(size);
        beside(ui);
        leading(ui, |ui| {
            let color = dim(ui);
            label(ui, title.to_uppercase(), 12.0, Weight::SemiBold, color);
        });
    });
}

/// [`label`] painted, for a widget that paints itself and a screen without a `Ui`. Returns its width.
#[allow(clippy::too_many_arguments)]
pub fn text(
    painter: &Painter,
    at: Pos2,
    side: Align2,
    text: &str,
    size: f32,
    weight: Weight,
    color: Color32,
    room: f32,
) -> f32 {
    let mut job = LayoutJob::simple_singleline(text.into(), font(painter.ctx(), size, weight), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
    let galley = painter.layout_job(job);
    let size = galley.size();
    painter.galley(side.anchor_size(at, size).min, galley, color);
    size.x
}

/// A pill's text: the name, with `key` underlined in it or written before it.
fn pill_job(ui: &Ui, name: &str, key: Option<&str>, on: bool) -> LayoutJob {
    let size = TextStyle::Body.resolve(ui.style()).size;
    let font_id = font(ui.ctx(), size, if on { Weight::SemiBold } else { Weight::Regular });
    let (bright, plain) = if on { (ground(ui), ground(ui)) } else { (ink(ui), dim(ui)) };
    let Some(key) = key else { return LayoutJob::simple_singleline(name.into(), font_id, plain) };
    // A letter is written as on its key; a longer name of a key as it is.
    let key = if key.chars().count() == 1 { key.to_uppercase() } else { key.into() };
    marked(&key, name, font_id, bright, plain, true)
}

/// The pill itself: filled while `on`, else an outline, brighter under the pointer.
fn paint_pill(ui: &Ui, rect: Rect, hovered: bool, on: bool) {
    // A little tighter than the rows' corners: they are small.
    let radius = theme::radius(ui.ctx()) * 0.75;
    if on {
        ui.painter().rect_filled(rect, radius, ink(ui));
    } else {
        let line = if hovered { focus_line(ui) } else { outline(ui) };
        // The ground under it, to be read over a picture.
        ui.painter().rect_filled(rect, radius, ground(ui));
        ui.painter().rect_stroke(rect, radius, Stroke::new(1.0, line), egui::StrokeKind::Inside);
    }
}

fn pill_size(ui: &Ui) -> (f32, f32) {
    let size = TextStyle::Body.resolve(ui.style()).size;
    (PILL.0 * size, PILL.1 * size)
}

/// A pill with a name: the one look of a choice, of a button with a name and of a key hint. `key` (given only while it
/// would do something) is underlined in the name; the one in use is filled (`on`).
pub fn pill(ui: &mut Ui, name: &str, key: Option<&str>, on: bool) -> Response {
    let galley = ui.painter().layout_job(pill_job(ui, name, key, on));
    let (pad, height) = pill_size(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 2.0 * pad, height), Sense::click());
    paint_pill(ui, rect, response.hovered(), on);
    let at = pos2(rect.left() + pad, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, dim(ui));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// How wide [`pill`] is.
pub fn pill_width(ui: &Ui, name: &str, key: Option<&str>, on: bool) -> f32 {
    ui.painter().layout_job(pill_job(ui, name, key, on)).size().x + 2.0 * pill_size(ui).0
}

/// A plate with the theme's corners.
pub fn plate(ui: &Ui, rect: Rect, fill: Color32) {
    ui.painter().rect_filled(rect, theme::radius(ui.ctx()), fill);
}

/// A row of a list: all the width, `height` high, clickable, with a plate behind it while `lit`. `add` fills it from
/// the right: what stands at the end first, then the rest in [`leading`].
pub fn item(ui: &mut Ui, height: f32, lit: bool, add: impl FnOnce(&mut Ui)) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    if lit {
        plate(ui, rect, raise(ui));
    }
    let inner = rect.shrink2(vec2(PAD, 0.0));
    let builder = UiBuilder::new().max_rect(inner).layout(Layout::right_to_left(Align::Center));
    let mut row = ui.new_child(builder);
    row.spacing_mut().item_spacing.x = PAD;
    add(&mut row);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// What is left of a row filled from its right, filled from its left.
pub fn leading(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.with_layout(Layout::left_to_right(Align::Center), add);
}

/// A column of a row: `width` wide, what is in it ending at its right.
pub fn column(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui)) {
    let size = vec2(width, ui.available_height());
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
        ui.set_min_size(size);
        add(ui);
    });
}

/// A name and under it a muted line about it (left out if empty), as one block in a row.
pub fn named(ui: &mut Ui, name: &str, about: &str) {
    let (ink, dim) = (ink(ui), dim(ui));
    if about.is_empty() {
        label(ui, name, 15.0, Weight::Medium, ink);
        return;
    }
    let size = vec2(ui.available_width(), 34.0);
    ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        label(ui, name, 15.0, Weight::Medium, ink);
        label(ui, about, 12.5, Weight::Regular, dim);
    });
}

/// A line drawing, `size` square.
pub fn icon(ui: &mut Ui, glyph: Glyph, size: f32, color: Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    glyph::paint(ui.painter(), glyph, rect.center(), size, color);
    response
}

fn paint_bar(ui: &Ui, rect: Rect, fraction: f32, color: Color32) {
    let radius = rect.height() / 2.0;
    ui.painter().rect_filled(rect, radius, raise(ui));
    let lit = rect.width() * fraction.clamp(0.0, 1.0);
    if lit >= 1.0 {
        let lit = Rect::from_min_size(rect.min, vec2(lit.max(rect.height()), rect.height()));
        ui.painter().rect_filled(lit, radius, color);
    }
}

/// A bar with round ends, `fraction` of it lit in `color`.
pub fn bar(ui: &mut Ui, width: f32, fraction: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    paint_bar(ui, rect, fraction, color);
}

/// A bar with a knob, dimmer while not `on`. Returns the level a click or a drag asks for.
pub fn slider(ui: &mut Ui, id: Id, width: f32, level: f32, on: bool) -> Option<f32> {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 2.0 * ROUND), Sense::hover());
    let track = Rect::from_center_size(rect.center(), vec2(width, 6.0));
    let response = ui.interact(rect, id, Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let mut level = level.clamp(0.0, 1.0);
    let mut asked = None;
    if (response.clicked() || response.dragged())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        level = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
        asked = Some(level);
    }
    // Under a lit row the empty track would be the row's colour.
    ui.painter().rect_filled(track, 3.0, ground(ui));
    paint_bar(ui, track, level, ink(ui));
    let at = pos2(track.left() + track.width() * level, track.center().y);
    ui.painter().circle_filled(at, 10.0, ground(ui));
    ui.painter().circle_filled(at, 7.0, if on { ink(ui) } else { focus_line(ui) });
    asked
}

/// A round button with a drawing, filled while `on`. Without `id` it only shows: nothing to click.
pub fn round(ui: &mut Ui, id: Option<Id>, glyph: Glyph, on: bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(2.0 * ROUND), Sense::hover());
    let (fill, color) = if on { (ink(ui), ground(ui)) } else { (raise(ui), dim(ui)) };
    ui.painter().circle_filled(rect.center(), ROUND, fill);
    glyph::paint(ui.painter(), glyph, rect.center(), ROUND + 1.0, color);
    id.is_some_and(|id| ui.interact(rect, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked())
}

/// Up to this many processors are numbered under their bars.
const NUMBERED: usize = 16;

/// The load of every processor as a bar, 0 to 1, in a room of `size`, each with its figure under it while they are few.
pub fn cores(ui: &mut Ui, loads: &[f32], size: Vec2) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let count = loads.len();
    if count == 0 {
        return;
    }
    let gap = if count > 32 { 1.0 } else { 4.0 };
    let width = ((rect.width() - gap * (count - 1) as f32) / count as f32).min(80.0);
    let numbered = count <= NUMBERED;
    let bottom = rect.bottom() - if numbered { 16.0 } else { 0.0 };
    for (i, &load) in loads.iter().enumerate() {
        let x = rect.left() + i as f32 * (width + gap);
        let room = Rect::from_min_max(pos2(x, rect.top()), pos2(x + width, bottom));
        let round = (width / 3.0).min(3.0);
        ui.painter().rect_filled(room, round, raise(ui));
        let lit = room.height() * load.clamp(0.0, 1.0);
        if lit >= 1.0 {
            let bar = Rect::from_min_max(pos2(room.left(), room.bottom() - lit), room.max);
            ui.painter().rect_filled(bar, round.min(lit / 2.0), ink(ui));
        }
        if numbered {
            let number = format!("{:.0}", load * 100.0);
            let at = pos2(x + width / 2.0, bottom + 9.0);
            text(ui.painter(), at, Align2::CENTER_CENTER, &number, 11.0, Weight::Regular, dim(ui), width + gap);
        }
    }
}

/// A guide's entry as text, with its key underlined in place: the first letter of the name. A key that is not that
/// letter (a playlist's digit) is written before the name. The key is bright and the rest of the name dimmed; a `current`
/// choice is on a filled pill, in the ground's colour, with nothing underlined.
fn hint(ui: &Ui, key: &str, name: &str, current: bool, size: f32) -> LayoutJob {
    let visuals = ui.visuals();
    let (bright, dim) = if current {
        (visuals.panel_fill, visuals.panel_fill)
    } else {
        (visuals.text_color(), visuals.weak_text_color())
    };
    let family = theme::weighted(ui.ctx(), if current { Weight::SemiBold } else { Weight::Regular });
    let font_id = FontId::new(size, family);
    marked(key, name, font_id, bright, dim, !current)
}

/// A name with its key marked in place: the first letter of the name in `bright`, underlined with `underline`, the rest
/// in `dim`. A key that is not that letter is written before the name.
pub(crate) fn marked(
    key: &str,
    name: &str,
    font_id: FontId,
    bright: Color32,
    dim: Color32,
    underline: bool,
) -> LayoutJob {
    let first = name.chars().next().filter(|c| key.eq_ignore_ascii_case(&c.to_string()));
    let (mark, rest) = match first {
        Some(c) => (&name[..c.len_utf8()], name[c.len_utf8()..].to_string()),
        None => (key, format!(" {name}")),
    };
    let underline = if underline { Stroke::new(1.0, bright) } else { Stroke::NONE };
    let mut job = LayoutJob::default();
    job.append(mark, 0.0, TextFormat { font_id: font_id.clone(), color: bright, underline, ..Default::default() });
    job.append(&rest, 0.0, TextFormat { font_id, color: dim, ..Default::default() });
    job
}

/// A guide laid out for a width: each entry's text, the columns' widths (their count is the entries on a line) and the
/// gap between them.
struct Layouted {
    jobs: Vec<LayoutJob>,
    columns: Vec<f32>,
    gap: f32,
    /// The body size the entries are written in.
    size: f32,
}

impl Layouted {
    fn width(columns: &[f32], gap: f32) -> f32 {
        columns.iter().sum::<f32>() + gap * columns.len().saturating_sub(1) as f32
    }

    fn lines(&self) -> usize {
        self.jobs.len().div_ceil(self.columns.len().max(1))
    }
}

fn lay_out(ui: &Ui, entries: &[Entry]) -> Layouted {
    let size = TextStyle::Body.resolve(ui.style()).size;
    // Larger text has wider pills, which still keep apart.
    let gap = metrics(ui.ctx()).gap.max(2.0 * PILL.0 * size + 6.0);
    // The outer pills stay inside.
    let avail = ui.available_width() - 2.0 * PILL.0 * size;
    let jobs: Vec<_> = entries.iter().map(|(key, name, current)| hint(ui, key, name, *current, size)).collect();
    let widths: Vec<f32> = jobs.iter().map(|job| ui.painter().layout_job(job.clone()).size().x + 2.0).collect();
    // As few lines as the entries fit on, shared evenly. Wrapped lines make a grid, centred as one block, so that the
    // entries line up: each column is as wide as its widest entry.
    let count = entries.len();
    let columns = |lines: usize| -> Vec<f32> {
        let per_line = count.div_ceil(lines.max(1));
        (0..per_line).map(|c| widths.iter().skip(c).step_by(per_line).copied().fold(0.0, f32::max)).collect()
    };
    let lines = (1..count).find(|&lines| Layouted::width(&columns(lines), gap) <= avail).unwrap_or(count);
    Layouted { columns: columns(lines.max(1)), jobs, gap, size }
}

/// The height `guide` will take in this `ui`, for whoever has to make room for it first.
pub fn guide_height(ui: &Ui, entries: &[Entry]) -> f32 {
    let lines = lay_out(ui, entries).lines();
    lines as f32 * metrics(ui.ctx()).line_h + lines.saturating_sub(1) as f32 * ui.spacing().item_spacing.y
}

/// A key guide: the entries as pills on a centred line, wrapping where the width ends. In a `choice` (the sorts) the
/// current entries are filled. Returns the entry that was clicked.
pub fn guide(ui: &mut Ui, entries: &[Entry], choice: bool) -> Option<usize> {
    guide_bounds(ui, entries, choice).0
}

/// `guide`, returning also what its pills cover.
pub(crate) fn guide_bounds(ui: &mut Ui, entries: &[Entry], choice: bool) -> (Option<usize>, Rect) {
    let line_h = metrics(ui.ctx()).line_h;
    let avail = ui.available_width();
    // Outside a choice nothing is current.
    let plain: Vec<Entry>;
    let entries = if choice {
        entries
    } else {
        plain = entries.iter().map(|(key, name, _)| (key.clone(), name.clone(), false)).collect();
        &plain
    };
    let Layouted { jobs, columns, gap, size } = lay_out(ui, entries);
    let count = entries.len();
    let mut chosen = None;
    let mut covered = Rect::NOTHING;
    for first in (0..count).step_by(columns.len().max(1)) {
        let (row, _) = ui.allocate_exact_size(vec2(avail, line_h), Sense::hover());
        let mut x = row.center().x - Layouted::width(&columns, gap) / 2.0;
        for (n, column) in (first..count).zip(&columns) {
            let rect = Rect::from_min_size(egui::pos2(x, row.top()), vec2(*column, line_h));
            x += column + gap;
            let text_w = ui.painter().layout_job(jobs[n].clone()).size().x;
            let pill = Rect::from_min_size(rect.min, vec2(text_w, line_h));
            let pill = pill.expand2(vec2(PILL.0 * size, 0.0));
            let pill = Rect::from_center_size(pill.center(), vec2(pill.width(), PILL.1 * size));
            let response = ui.interact(pill, ui.scope_id().with(("guide", n)), Sense::click());
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            covered = covered.union(pill);
            paint_pill(ui, pill, response.hovered(), entries[n].2);
            let layout = Layout::left_to_right(Align::Center);
            let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
            child.add(egui::Label::new(jobs[n].clone()).truncate().selectable(false));
            if response.clicked() {
                chosen = Some(n);
            }
        }
    }
    (chosen, covered)
}

/// The colour of thin borders: of pills, key caps and a field at rest.
pub fn outline(ui: &Ui) -> Color32 {
    ui.visuals().widgets.noninteractive.bg_stroke.color
}

/// The colour of the border of a field that has the keyboard.
pub fn focus_line(ui: &Ui) -> Color32 {
    ui.visuals().weak_text_color().gamma_multiply(0.87)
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
        ui.painter().rect_filled(rect, theme::radius(ui.ctx()), fill);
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
            key_cap(ui, trail, first, size);
        } else {
            row(ui, size, (first, size * 8.0), (second, color), 0.0, None);
        }
    });
}

/// A key on a cap, at the right end of `room`.
fn key_cap(ui: &Ui, room: Rect, key: &str, size: f32) {
    let color = ui.visuals().text_color().gamma_multiply(0.85);
    let galley = ui.painter().layout_no_wrap(key.into(), FontId::proportional(size * 0.85), color);
    let cap = vec2(galley.size().x + size * 0.9, size * 1.55);
    let cap = Rect::from_min_size(egui::pos2(room.right() - cap.x, room.center().y - cap.y / 2.0), cap);
    let line = Stroke::new(1.0, outline(ui));
    ui.painter().rect_stroke(cap, size * 0.45, line, egui::StrokeKind::Inside);
    let at = Align2::CENTER_CENTER.align_size_within_rect(galley.size(), cap).min;
    ui.painter().galley(at, galley, color);
}

/// A text field on a plate, as wide as the space; it takes the keyboard when `focus` is set (once).
pub fn field(ui: &mut Ui, input: Input<'_>, id: Id, focus: &mut bool) -> Response {
    // The plate goes behind the field, around wherever it ends up.
    let behind = ui.painter().add(egui::Shape::Noop);
    let shown = input.id(id).style(&input_styles::Plain).width(ui.available_width()).show(ui);
    let line = if shown.response.has_focus() { focus_line(ui) } else { outline(ui) };
    let plate = shown.response.rect.expand2(vec2(4.0, 3.0));
    let (radius, fill) = (theme::radius(ui.ctx()), ui.visuals().widgets.active.bg_fill);
    let stroke = Stroke::new(1.0, line);
    ui.painter().set(behind, RectShape::new(plate, radius, fill, stroke, egui::StrokeKind::Inside));
    if std::mem::take(focus) {
        Input::focus(ui.ctx(), id);
    }
    shown.response
}

/// A clickable numbered row: number, title and a muted text at the right (a duration, a count). A `marked` row (the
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
    let (font, weak) = (FontId::proportional(size), ui.visuals().weak_text_color());
    ui.painter().text(trail_rect.right_center(), Align2::RIGHT_CENTER, trail, font, weak);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
