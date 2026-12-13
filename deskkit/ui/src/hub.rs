//! The hub's look and layout: three columns of cards on black (the machine, `monitor`; the applications; the processes,
//! `tasks`), the pieces they are drawn with ([`Pen`]) and the applications' card. Ported from
//! `deskkit/mockup/free/classic.html`; sizes and positions are the ones there.
//!
//! Everything is the draft's on a 1920x1080 screen and grows with the screen. The cards do not follow the UI zoom; what
//! is listed in them does.

use crate::{
    glyph::{self, Glyph},
    keys::{Bind, Keymap},
    routing, tasks,
    theme::{self, oled},
    widgets,
};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind,
    TextureHandle, Ui, UiBuilder, pos2, text::LayoutJob, vec2,
};
use fastframe_fonts::Weight;

/// An app's icon on its row, at the draft's scale.
pub const ICON: f32 = 36.0;
/// The draft's screen; its columns, the room between two and around them.
const SCREEN: (f32, f32) = (1920.0, 1080.0);
const COLUMNS: [f32; 3] = [556.0, 720.0, 556.0];
const GAP: f32 = 20.0;
const MARGIN: f32 = 24.0;
/// A screen that would draw it smaller than this loses columns instead.
const SMALLEST: f32 = 0.6;
/// The height of an app's row.
const ROW: f32 = 58.0;

/// Where the hub's columns are on a screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Columns {
    /// The draft's unit on this screen.
    pub scale: f32,
    /// The machine, left out where two columns are all that fit.
    pub machine: Option<Rect>,
    pub apps: Rect,
    /// The processes, left out where only one column fits.
    pub tasks: Option<Rect>,
}

/// The columns of a screen: as many of the three as fit, together in its middle.
pub fn columns(screen: Rect) -> Columns {
    let scale = (screen.width() / SCREEN.0).min(screen.height() / SCREEN.1).max(SMALLEST);
    // Which columns there are with one, two and three of them.
    let shown = |count: usize| match count {
        3 => &COLUMNS[..],
        2 => &COLUMNS[1..],
        _ => &COLUMNS[1..2],
    };
    let wide = |count: usize| shown(count).iter().sum::<f32>() + (count - 1) as f32 * GAP + 2.0 * MARGIN;
    let count = (2..=3).rev().find(|&n| screen.width() + 0.5 >= wide(n) * scale).unwrap_or(1);
    let fit = (screen.width() / (wide(count) * scale)).min(1.0) * scale;
    let total = (wide(count) - 2.0 * MARGIN) * fit;
    let mut x = screen.center().x - total / 2.0;
    let mut rects = shown(count).iter().map(|&width| {
        let rect = Rect::from_min_max(
            pos2(x, screen.top() + MARGIN * scale),
            pos2(x + width * fit, screen.bottom() - MARGIN * scale),
        );
        x += (width + GAP) * fit;
        rect
    });
    let machine = if count == 3 { rects.next() } else { None };
    let apps = rects.next().unwrap_or(screen);
    Columns { scale, machine, apps, tasks: rects.next() }
}

/// Gives `ui` the hub's colours, and paints the ground it stands on.
pub fn look(ui: &mut Ui) {
    let style = ui.style_mut();
    let visuals = &mut style.visuals;
    visuals.panel_fill = oled::GROUND;
    visuals.weak_text_color = Some(oled::DIM);
    visuals.widgets.noninteractive.fg_stroke.color = oled::INK;
    visuals.widgets.inactive.fg_stroke.color = oled::INK;
    visuals.text_cursor.stroke.color = oled::INK;
    ui.painter().rect_filled(ui.max_rect(), 0.0, oled::GROUND);
}

/// Which end of a line of text its position is.
#[derive(Clone, Copy, PartialEq)]
pub enum At {
    Left,
    Center,
    Right,
}

/// What the hub's cards are drawn with. Positions are on the screen, sizes are the draft's and grow by `unit`.
#[derive(Clone)]
pub struct Pen {
    pub painter: Painter,
    pub unit: f32,
    pub(crate) ctx: egui::Context,
}

impl Pen {
    pub fn new(ui: &Ui, unit: f32) -> Self {
        Self { painter: ui.painter().clone(), unit, ctx: ui.ctx().clone() }
    }

    pub fn font(&self, size: f32, weight: Weight) -> FontId {
        FontId::new(size * self.unit, theme::weighted(&self.ctx, weight))
    }

    /// One line of text centred on `at`'s height, cut with "…" at `room` points. Returns its width.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&self, at: Pos2, side: At, s: &str, size: f32, weight: Weight, color: Color32, room: f32) -> f32 {
        let mut job = LayoutJob::simple_singleline(s.into(), self.font(size, weight), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
        let galley = self.painter.layout_job(job);
        let width = galley.size().x;
        let left = match side {
            At::Left => at.x,
            At::Center => at.x - width / 2.0,
            At::Right => at.x - width,
        };
        self.painter.galley(pos2(left, at.y - galley.size().y / 2.0), galley, color);
        width
    }

    pub fn radius(&self, radius: f32) -> CornerRadius {
        CornerRadius::same((radius * self.unit).round().clamp(0.0, 255.0) as u8)
    }

    /// A filled rectangle with round corners.
    pub fn plate(&self, rect: Rect, radius: f32, fill: Color32) {
        self.painter.rect_filled(rect, self.radius(radius), fill);
    }

    pub fn border(&self, rect: Rect, radius: f32, color: Color32) {
        let stroke = Stroke::new(1.0, color);
        self.painter.rect_stroke(rect, self.radius(radius), stroke, StrokeKind::Inside);
    }

    pub fn card(&self, rect: Rect, focused: bool) {
        self.plate(rect, 16.0, oled::GROUND);
        self.border(rect, 16.0, if focused { oled::ACCENT } else { oled::LINE });
    }

    /// A card's title in capitals at its top left, `beside` at its top right.
    pub fn title(&self, card: Rect, title: &str, beside: &str) {
        let y = card.top() + 23.0 * self.unit;
        let (left, right) = (card.left() + 21.0 * self.unit, card.right() - 21.0 * self.unit);
        let room = card.width() - 42.0 * self.unit;
        self.text(pos2(left, y), At::Left, &title.to_uppercase(), 12.0, Weight::SemiBold, oled::DIM, room);
        self.text(pos2(right, y), At::Right, beside, 12.0, Weight::Medium, oled::DIM, room * 0.7);
    }

    pub fn glyph(&self, glyph: Glyph, centre: Pos2, size: f32, color: Color32) {
        glyph::paint(&self.painter, glyph, centre, size * self.unit, color);
    }

    /// A bar with round ends, `fraction` of it lit.
    pub fn bar(&self, rect: Rect, fraction: f32) {
        let radius = rect.height() / 2.0 / self.unit;
        self.plate(rect, radius, oled::RAISE);
        let lit = rect.width() * fraction.clamp(0.0, 1.0);
        if lit >= 1.0 {
            self.plate(Rect::from_min_size(rect.min, vec2(lit.max(rect.height()), rect.height())), radius, oled::INK);
        }
    }

    pub fn line(&self, from: Pos2, to: Pos2) {
        self.painter.line_segment([from, to], Stroke::new(1.0, oled::LINE));
    }

    /// Down and up arrows with what moves each way, ending at `right`.
    pub fn traffic(&self, right: Pos2, down: &str, up: &str, size: f32, color: Color32) {
        let mut x = right.x;
        for (mark, text) in [(Glyph::Up, up), (Glyph::Down, down)] {
            x -= self.text(pos2(x, right.y), At::Right, text, size, Weight::Medium, color, x) + 9.0 * self.unit;
            self.glyph(mark, pos2(x, right.y), size, color);
            x -= 14.0 * self.unit;
        }
    }

    fn cap_width(&self, key: &str) -> f32 {
        if key == SHIFT || key == ENTER {
            return 24.0 * self.unit;
        }
        let galley = self.painter.layout_no_wrap(key.into(), self.font(11.0, Weight::Medium), oled::SOFT);
        (galley.size().x + 12.0 * self.unit).max(20.0 * self.unit)
    }

    /// A key cap from `left`, centred on its height. Returns its width.
    pub fn cap(&self, left: Pos2, key: &str) -> f32 {
        let width = self.cap_width(key);
        let rect = Rect::from_min_size(pos2(left.x, left.y - 10.0 * self.unit), vec2(width, 20.0 * self.unit));
        self.border(rect, 6.0, oled::EDGE);
        match key {
            SHIFT => self.glyph(Glyph::Shift, rect.center(), 12.0, oled::SOFT),
            ENTER => self.glyph(Glyph::Enter, rect.center(), 12.0, oled::SOFT),
            _ => {
                self.text(rect.center(), At::Center, key, 11.0, Weight::Medium, oled::SOFT, width);
            }
        }
        width
    }

    /// A key cap that ends at `right`.
    pub fn cap_to(&self, right: Pos2, key: &str) -> f32 {
        let width = self.cap_width(key);
        self.cap(right - vec2(width, 0.0), key)
    }
}

/// The keys drawn on caps as their marks: not every font has them.
pub const SHIFT: &str = "Shift";
pub const ENTER: &str = "Enter";

/// A key as it is written on caps: Shift apart.
pub fn caps(bind: &Bind) -> Vec<String> {
    let label = bind.label();
    match label.strip_prefix("Shift + ") {
        Some(rest) => vec![SHIFT.into(), rest.to_string()],
        None => vec![label],
    }
}

/// Keys and what they do, as the bar at a card's foot shows them.
pub type Hint = (Vec<String>, &'static str);

/// The key hints over the foot of `card`, under a line, in as many lines as they take. Returns the line's height, which
/// is where what is above them ends.
pub fn hints(pen: &Pen, card: Rect, hints: &[Hint]) -> f32 {
    let u = pen.unit;
    let (left, right) = (card.left() + 21.0 * u, card.right() - 21.0 * u);
    let width = |(keys, does): &Hint| {
        let caps: f32 = keys.iter().map(|k| pen.cap_width(k) + 6.0 * u).sum();
        let font = pen.font(12.5, Weight::Regular);
        caps + pen.painter.layout_no_wrap((*does).into(), font, oled::DIM).size().x
    };
    let mut lines: Vec<Vec<&Hint>> = vec![Vec::new()];
    let mut x = left;
    for hint in hints {
        let w = width(hint);
        if x + w > right && x > left {
            lines.push(Vec::new());
            x = left;
        }
        x += w + 16.0 * u;
        if let Some(line) = lines.last_mut() {
            line.push(hint);
        }
    }
    let top = card.bottom() - (10.0 + lines.len() as f32 * 36.0) * u;
    pen.line(pos2(card.left() + 1.0, top), pos2(card.right() - 1.0, top));
    for (i, line) in lines.iter().enumerate() {
        let y = top + (23.0 + i as f32 * 36.0) * u;
        let mut x = left;
        for (keys, does) in line.iter().map(|h| (&h.0, h.1)) {
            for key in keys {
                x += pen.cap(pos2(x, y), key) + 6.0 * u;
            }
            x += pen.text(pos2(x, y), At::Left, does, 12.5, Weight::Regular, oled::DIM, right - x) + 16.0 * u;
        }
    }
    top
}

/// A chip: a choice with a name, and its key while the choices are asked for. The one in use is filled. Returns whether
/// it was clicked, and its width.
pub fn chip(ui: &mut Ui, pen: &Pen, left: Pos2, id: &str, name: &str, key: Option<char>, on: bool) -> (bool, f32) {
    let u = pen.unit;
    let weight = if on { Weight::SemiBold } else { Weight::Regular };
    let font = pen.font(13.0, weight);
    let text = pen.painter.layout_no_wrap(name.into(), font, oled::DIM).size().x;
    let key = key.map(|k| k.to_uppercase().to_string());
    let extra = key.as_ref().map_or(0.0, |k| pen.cap_width(k) + 6.0 * u);
    let width = text + extra + 28.0 * u;
    let rect = Rect::from_min_size(pos2(left.x, left.y - 16.0 * u), vec2(width, 32.0 * u));
    let response = ui.interact(rect, ui.scope_id().with(("chip", id)), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if on {
        pen.plate(rect, 16.0, oled::INK);
    } else {
        pen.border(rect, 16.0, if response.hovered() { oled::ACCENT } else { oled::LINE });
    }
    let mut x = rect.left() + 14.0 * u;
    if let Some(key) = &key {
        if on {
            pen.text(pos2(x, left.y), At::Left, key, 11.0, Weight::SemiBold, oled::GROUND, width);
            x += pen.cap_width(key) + 6.0 * u;
        } else {
            x += pen.cap(pos2(x, left.y), key) + 6.0 * u;
        }
    }
    let color = if on { oled::GROUND } else { oled::DIM };
    pen.text(pos2(x, left.y), At::Left, name, 13.0, weight, color, width);
    (response.clicked(), width)
}

/// The box around a search: its plate, the glass and the key that opens it. Returns the room for the text.
pub fn search_frame(pen: &Pen, card: Rect, typed: bool, key: &str) -> Rect {
    let u = pen.unit;
    let rect = Rect::from_min_max(
        pos2(card.left() + 17.0 * u, card.top() + 49.0 * u),
        pos2(card.right() - 17.0 * u, card.top() + 93.0 * u),
    );
    pen.plate(rect, 12.0, oled::RAISE);
    pen.border(rect, 12.0, if typed { oled::ACCENT } else { oled::LINE });
    pen.glyph(Glyph::Search, pos2(rect.left() + 23.0 * u, rect.center().y), 16.0, oled::DIM);
    pen.cap_to(pos2(rect.right() - 12.0 * u, rect.center().y), key);
    Rect::from_min_max(pos2(rect.left() + 43.0 * u, rect.top()), pos2(rect.right() - 40.0 * u, rect.bottom()))
}

/// What a sort chip of the apps is: its key, its name, and whether it is in use.
pub type Chip<'a> = (char, &'a str, bool);

/// The apps' card: its title with `count`, the search box (drawn around `search`, which gets the room for the text),
/// the sort chips, with their keys while `choosing`, and the hints at its foot. Returns the room for the list and the
/// letter of a chip that was clicked.
#[allow(clippy::too_many_arguments)]
pub fn apps_card(
    ui: &mut Ui,
    rect: Rect,
    scale: f32,
    focused: bool,
    typed: bool,
    choosing: bool,
    count: usize,
    chips: &[Chip<'_>],
    keys: &Keymap,
    search: impl FnOnce(&mut Ui, Rect, FontId),
) -> (Rect, Option<char>) {
    let pen = Pen::new(ui, scale);
    let u = scale;
    pen.card(rect, focused);
    pen.title(rect, "Applications", &format!("{count} installed"));
    let room = search_frame(&pen, rect, typed, &keys.search.label());
    search(ui, room, pen.font(14.0, Weight::Regular));
    let y = rect.top() + 121.0 * u;
    let mut x = rect.left() + 17.0 * u;
    let mut picked = None;
    for &(letter, name, on) in chips {
        let (clicked, width) = chip(ui, &pen, pos2(x, y), name, name, choosing.then_some(letter), on);
        x += width + 8.0 * u;
        if clicked {
            picked = Some(letter);
        }
    }
    let cap = pen.cap_to(pos2(rect.right() - 17.0 * u, y), &keys.sort.label());
    let at = pos2(rect.right() - 23.0 * u - cap, y);
    pen.text(at, At::Right, "Sort", 12.5, Weight::Regular, oled::DIM, rect.width());
    let [(_, up), _, (_, down), _] = keys.motions();
    let [_, _, _, (_, right)] = keys.focus();
    let foot: [Hint; 6] = [
        ([caps(up), caps(down)].concat(), "Move"),
        (vec![ENTER.into()], "Open"),
        (caps(&keys.search), "Search"),
        (caps(&keys.sort), "Sort"),
        (caps(&right), "Processes"),
        (caps(&keys.help), "All keys"),
    ];
    let bottom = hints(&pen, rect, &foot);
    let list = Rect::from_min_max(
        pos2(rect.left() + 17.0 * u, rect.top() + 145.0 * u),
        pos2(rect.right() - 17.0 * u, bottom.max(rect.top() + 145.0 * u)),
    );
    (list, picked)
}

/// A child of `ui` for a list in `room`. It has its own id (`salt`): a scrolling list keeps its place under its
/// parent's, and another list is beside it.
pub fn list_ui(ui: &mut Ui, room: Rect, salt: &str) -> Ui {
    let builder = UiBuilder::new().id_salt(salt).max_rect(room).layout(Layout::top_down(Align::Min));
    let mut list = ui.new_child(builder);
    list.spacing_mut().item_spacing.y = 0.0;
    list
}

/// The keybinds list in a card: the keys of a list, those between the columns and on a process, with `sorts` the apps'
/// orders as (letter, name).
pub fn keys(ui: &mut Ui, rect: Rect, scale: f32, keys: &Keymap, sorts: &[(char, &str)]) {
    let pen = Pen::new(ui, scale);
    pen.card(rect, false);
    pen.title(rect, "Keys", "");
    let processes = tasks::SORTS.map(|(_, letter, name)| (letter, name));
    let sorts: Vec<_> = sorts.iter().copied().chain(processes).collect();
    let mut pairs = routing::single_list_help(keys, &sorts);
    let [_, left, _, right] = keys.focus().map(|(_, bind)| bind.label());
    pairs.insert(1, (format!("{left}, {right}"), "Apps, processes".into()));
    let acts = tasks::ACTIONS.map(|(_, letter, name)| (format!("Enter, {}", letter.to_uppercase()), name));
    pairs.extend(acts.map(|(key, name)| (key, format!("Process: {name}"))));
    let room = Rect::from_min_max(rect.min + vec2(21.0, 49.0) * scale, rect.max - vec2(21.0, 17.0) * scale);
    let mut inner = list_ui(ui, room, "keys");
    inner.style_mut().text_styles.values_mut().for_each(|f| f.size = 14.0 * scale);
    widgets::list(&mut inner, &pairs, 14.0 * scale, true);
}

/// The height of an app's row where the draft's unit is `unit` points.
pub fn row_height(unit: f32) -> f32 {
    ROW * unit
}

/// One app as a row: its icon (the name's first letter without one), its name and under it what it is; the highlighted
/// one (`lit`) has a plate behind it and the mark of Enter. A click anywhere on the row is the response's click.
pub fn app_row(ui: &mut Ui, unit: f32, lit: bool, name: &str, about: &str, icon: Option<&TextureHandle>) -> Response {
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), row_height(unit)), Sense::click());
    let pen = Pen::new(ui, unit);
    if lit {
        pen.plate(row, 12.0, oled::RAISE);
    }
    let middle = row.center().y;
    let size = vec2(ICON, ICON) * unit;
    let picture = Rect::from_min_size(pos2(row.left() + 12.0 * unit, middle - size.y / 2.0), size);
    match icon {
        Some(texture) => egui::Image::new(texture).paint_at(ui, picture),
        None => {
            let initial: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
            let font = pen.font(27.0, Weight::Regular);
            pen.painter.text(picture.center(), Align2::CENTER_CENTER, initial, font, oled::DIM);
        }
    }
    let left = row.left() + 62.0 * unit;
    let room = row.right() - 48.0 * unit - left;
    let line = |y: f32, text: &str, size: f32, weight: Weight, color: Color32| {
        pen.text(pos2(left, y), At::Left, text, size, weight, color, room);
    };
    if about.is_empty() {
        line(middle, name, 15.0, Weight::Medium, oled::INK);
    } else {
        line(middle - 9.0 * unit, name, 15.0, Weight::Medium, oled::INK);
        line(middle + 9.0 * unit, about, 12.5, Weight::Regular, oled::DIM);
    }
    if lit {
        pen.cap_to(pos2(row.right() - 12.0 * unit, middle), ENTER);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(w: f32, h: f32) -> Columns {
        columns(Rect::from_min_size(Pos2::ZERO, vec2(w, h)))
    }

    #[test]
    fn a_screen_of_the_drafts_shape_has_its_columns_and_a_narrow_one_fewer() {
        let drafted = at(1920.0, 1080.0);
        assert_eq!(drafted.scale, 1.0);
        let spans = [drafted.machine, Some(drafted.apps), drafted.tasks].map(|r| r.map(|r| (r.left(), r.right())));
        assert_eq!(spans, [Some((24.0, 580.0)), Some((600.0, 1320.0)), Some((1340.0, 1896.0))]);
        assert!((at(2560.0, 1440.0).apps.width() - 720.0 * 4.0 / 3.0).abs() < 0.01);
        // Wider than the draft: the three stay together in the middle.
        assert!((at(2560.0, 1080.0).apps.center().x - 1280.0).abs() < 0.01);
        let narrow = at(900.0, 600.0);
        assert!(narrow.machine.is_none() && narrow.tasks.is_some());
        assert!(at(500.0, 900.0).tasks.is_none());
        assert!(at(500.0, 900.0).apps.width() <= 500.0);
    }

    #[test]
    fn shift_is_a_cap_of_its_own() {
        let keys = Keymap::default();
        let [_, _, _, (_, right)] = keys.focus();
        assert_eq!(caps(&right), [SHIFT, "L"]);
    }
}
