//! The hub's look and layout: three columns on black (the machine, `monitor`; the applications; the processes,
//! `tasks`), with a box only around the list that has the keys, the pieces they are drawn with ([`Pen`]), the
//! applications' card and the key hints at a card's foot. Ported from `deskkit/mockup/free/focus-box.html`; sizes and
//! positions are the ones there.
//!
//! Everything is the draft's on a 1920x1080 screen and grows with the screen. The cards do not follow the UI zoom; what
//! is listed in them does.

use crate::{
    glyph::Glyph,
    keys::{Bind, Keymap},
    prompt::{INVERT, Mode, Prompt},
    routing, tasks,
    theme::oled,
    widgets,
};
use egui::{
    Align, Align2, Color32, FontId, Layout, Pos2, Rect, Response, Sense, TextureHandle, Ui, UiBuilder, pos2, vec2,
};
use fastframe_fonts::Weight;

pub use crate::pen::{At, DOWN, ENTER, Pen, SHIFT, UP};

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

/// A key as it is written on caps: Shift apart.
pub fn caps(bind: &Bind) -> Vec<String> {
    let label = bind.label();
    match label.strip_prefix("Shift + ") {
        Some(rest) => vec![SHIFT.into(), rest.to_string()],
        None => vec![label],
    }
}

/// Keys and what they do, as the bar at a card's foot shows them.
pub type Hint<'a> = (Vec<String>, &'a str);

/// What a list is doing, which decides the keys its foot shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    /// Another column has the keys.
    Away,
    /// The keybinds list is open.
    Help,
    /// Its search is being typed; `searched` once there is something in it.
    Typing {
        searched: bool,
    },
    /// Its search is open, and the keys are the list's.
    Searched,
    Browsing,
    /// An order is being picked.
    Sorting,
}

impl Doing {
    pub fn of<T>(prompt: &Prompt<T>, focused: bool, help: bool) -> Self {
        match prompt.mode {
            _ if help => Self::Help,
            _ if !focused => Self::Away,
            Mode::Sort => Self::Sorting,
            Mode::Search if prompt.takes_text() => Self::Typing { searched: prompt.searching() },
            Mode::Search => Self::Searched,
            Mode::Idle => Self::Browsing,
        }
    }
}

/// What the hints of a list are made of.
pub struct Foot<'s, 'a> {
    /// What Enter does to the highlighted item.
    pub enter: &'a str,
    /// The key that brings the keys to this list, under the list's name.
    pub here: Hint<'a>,
    /// The same for the list beside it.
    pub there: Hint<'a>,
    /// The orders, as (letter, name).
    pub sorts: &'s [(char, &'a str)],
}

/// The keys that do something in a list as it is now.
pub fn foot<'a>(keys: &Keymap, doing: Doing, of: &Foot<'_, 'a>) -> Vec<Hint<'a>> {
    let [(_, up), _, (_, down), _] = keys.motions();
    let moves = |shown| -> Hint<'a> { (shown, "Move") };
    let motions = || moves([caps(up), caps(down)].concat());
    let enter = (vec![ENTER.into()], of.enter);
    let there = of.there.clone();
    let esc = |does| (vec!["Esc".into()], does);
    match doing {
        Doing::Away => vec![of.here.clone()],
        Doing::Help => vec![([caps(&keys.help), vec!["Esc".into()]].concat(), "Close")],
        Doing::Typing { searched } => vec![
            moves(vec![UP.into(), DOWN.into()]),
            enter,
            esc(if searched { "Leave search" } else { "Close search" }),
            there,
        ],
        Doing::Searched | Doing::Browsing => {
            let open = doing == Doing::Searched;
            let mut hints = vec![motions(), enter, (caps(&keys.search), if open { "Edit search" } else { "Search" })];
            hints.push((caps(&keys.sort), "Sort"));
            if open {
                hints.push(esc("Close search"));
            }
            hints.extend([there, (caps(&keys.help), "All keys")]);
            hints
        }
        Doing::Sorting => {
            let letter = |&(letter, name): &(char, &'a str)| (vec![letter.to_uppercase().to_string()], name);
            let mut hints: Vec<_> = of.sorts.iter().map(letter).collect();
            hints.push(letter(&(INVERT, "Invert")));
            hints.push(esc("Close"));
            hints
        }
    }
}

/// The key hints over the foot of `card`, under a line, in as many lines as they take. Returns the line's height, which
/// is where what is above them ends.
pub fn hints(pen: &Pen, card: Rect, hints: &[Hint]) -> f32 {
    let u = pen.unit;
    let (left, right) = (card.left() + 17.0 * u, card.right() - 17.0 * u);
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
        x += w + 10.0 * u;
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
            x += pen.text(pos2(x, y), At::Left, does, 12.5, Weight::Regular, oled::DIM, right - x) + 10.0 * u;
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
    doing: Doing,
    typed: bool,
    choosing: bool,
    count: usize,
    chips: &[Chip<'_>],
    keys: &Keymap,
    search: impl FnOnce(&mut Ui, Rect, FontId),
) -> (Rect, Option<char>) {
    let pen = Pen::new(ui, scale);
    let u = scale;
    pen.card(rect, !matches!(doing, Doing::Away));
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
    let [_, (_, left), _, (_, right)] = keys.focus();
    // "Inverted" is the chip's name, not an order's: the hints have their own word for it.
    let sorts: Vec<_> = chips.iter().filter(|c| c.0 != INVERT).map(|&(letter, name, _)| (letter, name)).collect();
    let of = Foot { enter: "Open", here: (caps(&left), "Apps"), there: (caps(&right), "Processes"), sorts: &sorts };
    let bottom = hints(&pen, rect, &foot(keys, doing, &of));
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

/// The keybinds list in the machine's place: the keys of a list, those between the columns and on a process, with `sorts` the apps'
/// orders as (letter, name).
pub fn keys(ui: &mut Ui, rect: Rect, scale: f32, keys: &Keymap, sorts: &[(char, &str)]) {
    let pen = Pen::new(ui, scale);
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
    fn the_foot_shows_the_keys_that_work() {
        let keys = Keymap::default();
        let [_, (_, left), _, (_, right)] = keys.focus();
        let sorts = [('c', "CPU")];
        let (here, there) = ((caps(&left), "Apps"), (caps(&right), "Processes"));
        let of = Foot { enter: "Open", here, there, sorts: &sorts };
        let does = |doing| foot(&keys, doing, &of).iter().map(|h| h.1).collect::<Vec<_>>();
        assert_eq!(does(Doing::Away), ["Apps"]);
        assert_eq!(does(Doing::Help), ["Close"]);
        assert_eq!(does(Doing::Typing { searched: false }), ["Move", "Open", "Close search", "Processes"]);
        assert_eq!(does(Doing::Typing { searched: true })[2], "Leave search");
        assert_eq!(does(Doing::Browsing), ["Move", "Open", "Search", "Sort", "Processes", "All keys"]);
        assert_eq!(does(Doing::Searched)[2..5], ["Edit search", "Sort", "Close search"]);
        assert_eq!(does(Doing::Sorting), ["CPU", "Invert", "Close"]);
    }

    #[test]
    fn shift_is_a_cap_of_its_own() {
        let keys = Keymap::default();
        let [_, _, _, (_, right)] = keys.focus();
        assert_eq!(caps(&right), [SHIFT, "L"]);
    }
}
