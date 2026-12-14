//! The hub's look and layout: three columns on black (the machine, `monitor`; the applications; the processes,
//! `tasks`), with a thin line between them, what has the keys told by its highlight; the pieces they are drawn with ([`Pen`]), the
//! applications' card and the key hints at a card's foot. Ported from `deskkit/mockup/free/focus-box.html`; sizes and
//! positions are the ones there.
//!
//! Everything is the draft's on a 1920x1080 screen and grows with the screen. The cards do not follow the UI zoom; what
//! is listed in them does.

use crate::{
    glyph::Glyph,
    input::{self, Pressed},
    keys::{Bind, Keymap},
    prompt::{INVERT, Mode, Prompt},
    routing, tasks,
    theme::oled,
    widgets,
};
use egui::{
    Align, Align2, Color32, FontId, Id, Layout, Pos2, Rect, Response, Sense, TextureHandle, Ui, UiBuilder, pos2, vec2,
};
use fastframe_fonts::Weight;

use crate::pen::KEY_RADIUS;
pub use crate::pen::{At, Pen};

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

/// The columns of a screen: as many of the three as fit, together in its middle. Without `processes` their column is left
/// empty, the apps staying where they are; where it was all that was beside them, they take the middle.
pub fn columns(screen: Rect, processes: bool) -> Columns {
    let scale = (screen.width() / SCREEN.0).min(screen.height() / SCREEN.1).max(SMALLEST);
    // Which columns there are with one, two and three of them.
    let shown = |count: usize| match count {
        3 => &COLUMNS[..],
        2 => &COLUMNS[1..],
        _ => &COLUMNS[1..2],
    };
    let wide = |count: usize| shown(count).iter().sum::<f32>() + (count - 1) as f32 * GAP + 2.0 * MARGIN;
    let count = (2..=3).rev().find(|&n| screen.width() + 0.5 >= wide(n) * scale).unwrap_or(1);
    let count = if count == 2 && !processes { 1 } else { count };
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
    Columns { scale, machine, apps, tasks: rects.next().filter(|_| processes) }
}

/// A thin line in the middle of each gap between two columns.
pub fn separators(ui: &Ui, columns: &Columns) {
    let pen = Pen::new(ui, columns.scale);
    let apps = columns.apps;
    let gaps = [
        columns.machine.map(|m| (m.right() + apps.left()) / 2.0),
        columns.tasks.map(|t| (apps.right() + t.left()) / 2.0),
    ];
    for x in gaps.into_iter().flatten() {
        pen.line(pos2(x, apps.top()), pos2(x, apps.bottom()));
    }
}

/// Gives `ui` the hub's colours, and paints the ground it stands on: black, or `wallpaper` covering the screen, its
/// middle kept.
pub fn look(ui: &mut Ui, wallpaper: Option<&TextureHandle>) {
    colours(ui);
    if wallpaper.is_some() {
        // A list fades out into the ground's colour, which over a picture is a dark band.
        ui.spacing_mut().scroll.fade.strength = 0.0;
    }
    let screen = ui.max_rect();
    ui.painter().rect_filled(screen, 0.0, oled::GROUND);
    if let Some(picture) = wallpaper {
        let size = picture.resolution_vec2();
        let shown = screen.size() / (screen.width() / size.x).max(screen.height() / size.y);
        let uv = Rect::from_center_size(pos2(0.5, 0.5), shown / size);
        ui.painter().image(picture.id(), screen, uv, Color32::WHITE);
    }
}

/// Gives `ui` the hub's colours.
pub fn colours(ui: &mut Ui) {
    let visuals = &mut ui.style_mut().visuals;
    visuals.panel_fill = oled::GROUND;
    visuals.weak_text_color = Some(oled::DIM);
    visuals.widgets.noninteractive.fg_stroke.color = oled::INK;
    visuals.widgets.inactive.fg_stroke.color = oled::INK;
    visuals.text_cursor.stroke.color = oled::INK;
}

/// A key and what it does, as the bar at a card's foot shows them.
pub type Hint<'a> = (Bind, &'a str);

/// What a list is doing, which decides the keys its foot shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    /// Another column has the keys.
    Away,
    /// The keybinds list is open.
    Help,
    /// Its search is being typed: letters type.
    Typing,
    /// The keys are the list's, whether its search is open or not.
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
            Mode::Search if prompt.takes_text() => Self::Typing,
            Mode::Search | Mode::Idle => Self::Browsing,
        }
    }
}

/// The keys at a list's foot: those that do something in it now, that one cannot guess and that are shown nowhere above.
/// So a list that is typed into, or has not the keys, shows none; nor one whose order is being picked, since its chips or
/// column names carry their keys then.
pub fn foot(keys: &Keymap, doing: Doing) -> Vec<Hint<'static>> {
    match doing {
        Doing::Browsing => {
            vec![(keys.search.clone(), "Find"), (keys.sort.clone(), "Sort"), (keys.help.clone(), "Help")]
        }
        Doing::Away | Doing::Help | Doing::Typing | Doing::Sorting => Vec::new(),
    }
}

/// Where a clicked hint's key waits for the app to take it.
fn hint_id() -> Id {
    Id::unique("hub-hint")
}

/// The press of the key whose hint was clicked, once. The app handles it with the frame's keys, so that the click does
/// what the key does.
pub fn clicked(ctx: &egui::Context) -> Option<egui::Event> {
    ctx.data_mut(|data| data.remove_temp::<Option<Bind>>(hint_id())).flatten().and_then(|bind| input::stroke(&bind))
}

/// The key hints over the foot of `card`, under a line, in as many lines as they take, each clickable ([`clicked`]).
/// Returns the line's height, which is where what is above them ends. Without any there is no line.
pub fn hints(ui: &mut Ui, pen: &Pen, card: Rect, hints: &[Hint]) -> f32 {
    let u = pen.unit;
    if hints.is_empty() {
        return card.bottom() - 17.0 * u;
    }
    let (left, right) = (card.left() + 17.0 * u, card.right() - 17.0 * u);
    let mut lines: Vec<Vec<&Hint>> = vec![Vec::new()];
    let mut x = left;
    for hint in hints {
        let w = pen.pill_width(&hint.0.label(), hint.1);
        if x + w > right && x > left {
            lines.push(Vec::new());
            x = left;
        }
        x += w + 8.0 * u;
        if let Some(line) = lines.last_mut() {
            line.push(hint);
        }
    }
    let top = card.bottom() - (10.0 + lines.len() as f32 * 36.0) * u;
    pen.line(pos2(left, top), pos2(right, top));
    for (i, line) in lines.iter().enumerate() {
        let y = top + (23.0 + i as f32 * 36.0) * u;
        let mut x = left;
        for (bind, does) in line.iter().map(|h| (&h.0, h.1)) {
            let key = bind.label();
            let size = vec2(pen.pill_width(&key, does), 26.0 * u);
            let rect = Rect::from_min_size(pos2(x, y - size.y / 2.0), size);
            let id = ui.scope_id().with(("hint", does, card.left().to_bits()));
            let response = ui.interact(rect, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            pen.pill(pos2(x, y), &key, does);
            if response.hovered() {
                pen.border(rect, KEY_RADIUS, oled::ACCENT);
            }
            if response.clicked() {
                ui.data_mut(|data| data.insert_temp(hint_id(), Some(bind.clone())));
                ui.ctx().request_repaint();
            }
            x += size.x + 8.0 * u;
        }
    }
    top
}

/// A chip: a choice with a name, `key` underlined in it (given only while that key would do something). The one in use is
/// filled. Returns whether it was clicked, and its width.
pub fn chip(ui: &mut Ui, pen: &Pen, left: Pos2, id: &str, name: &str, key: Option<char>, on: bool) -> (bool, f32) {
    let u = pen.unit;
    let weight = if on { Weight::SemiBold } else { Weight::Regular };
    let color = if on { oled::GROUND } else { oled::DIM };
    let text = match key {
        Some(key) => {
            let (key, font) = (key.to_uppercase().to_string(), pen.font(13.0, weight));
            let strong = if on { oled::GROUND } else { oled::INK };
            pen.painter.layout_job(widgets::marked(&key, name, font, strong, color, true))
        }
        None => pen.painter.layout_no_wrap(name.into(), pen.font(13.0, weight), color),
    };
    let width = text.size().x + 28.0 * u;
    let rect = Rect::from_min_size(pos2(left.x, left.y - 16.0 * u), vec2(width, 32.0 * u));
    let response = ui.interact(rect, ui.scope_id().with(("chip", id)), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if on {
        pen.plate(rect, 8.0, oled::INK);
    } else {
        pen.border(rect, 8.0, if response.hovered() { oled::ACCENT } else { oled::LINE });
    }
    let at = pos2(rect.left() + 14.0 * u, left.y - text.size().y / 2.0);
    pen.painter.galley(at, text, oled::DIM);
    (response.clicked(), width)
}

/// How wide [`chip`] draws a chip: a key that is not in its name is written before it.
pub fn chip_width(pen: &Pen, name: &str, key: Option<char>) -> f32 {
    let font = pen.font(13.0, Weight::Regular);
    let text = match key {
        Some(key) => {
            let key = key.to_uppercase().to_string();
            pen.painter.layout_job(widgets::marked(&key, name, font, oled::INK, oled::DIM, true))
        }
        None => pen.painter.layout_no_wrap(name.into(), font, oled::DIM),
    };
    text.size().x + 28.0 * pen.unit
}

/// What a card says in its list's `room` when it has nothing to list.
pub fn nothing(pen: &Pen, room: Rect, says: &str) {
    let u = pen.unit;
    let at = room.min + vec2(12.0, 18.0) * u;
    pen.text(at, At::Left, says, 14.0, Weight::Regular, oled::DIM, room.width() - 24.0 * u);
}

/// Where and how a card is drawn.
pub struct Place<'a> {
    pub rect: Rect,
    /// The scale of the card, and that of what follows the UI zoom (its list).
    pub scale: f32,
    pub unit: f32,
    pub keys: &'a Keymap,
    /// The keys come here.
    pub focused: bool,
    /// The pointer moved this frame.
    pub pointed: bool,
    /// The keybinds list is open.
    pub help: bool,
}

/// Where a card's search box is.
pub fn search_rect(card: Rect, unit: f32) -> Rect {
    Rect::from_min_max(
        pos2(card.left() + 17.0 * unit, card.top() + 17.0 * unit),
        pos2(card.right() - 17.0 * unit, card.top() + 61.0 * unit),
    )
}

/// The box around a search: its plate and the glass. Returns the room for the text.
pub fn search_frame(pen: &Pen, card: Rect, typed: bool) -> Rect {
    let u = pen.unit;
    let rect = search_rect(card, u);
    pen.plate(rect, 10.0, oled::RAISE);
    pen.border(rect, 10.0, if typed { oled::ACCENT } else { oled::LINE });
    pen.glyph(Glyph::Search, pos2(rect.left() + 23.0 * u, rect.center().y), 16.0, oled::DIM);
    Rect::from_min_max(pos2(rect.left() + 43.0 * u, rect.top()), pos2(rect.right() - 12.0 * u, rect.bottom()))
}

/// What a sort chip of the apps is: its key, its name, and whether it is in use.
pub type Chip<'a> = (char, &'a str, bool);

/// What a search box says while empty: how many there are to search, which is told nowhere else; 0 while unknown.
pub fn search_hint(count: usize, one: &str, many: &str) -> String {
    match count {
        0 => format!("Search {many}…"),
        1 => format!("Search 1 {one}…"),
        n => format!("Search {n} {many}…"),
    }
}

/// The apps' card: the search box (drawn around `search`, which gets the room for the text) and the hints at its foot.
/// While the order is being picked the sort chips, with their keys, take the box's place. Returns the room for the list
/// and the letter of a chip that was clicked.
#[allow(clippy::too_many_arguments)]
pub fn apps_card(
    ui: &mut Ui,
    rect: Rect,
    scale: f32,
    doing: Doing,
    typed: bool,
    chips: &[Chip<'_>],
    keys: &Keymap,
    search: impl FnOnce(&mut Ui, Rect, FontId),
) -> (Rect, Option<char>) {
    let pen = Pen::new(ui, scale);
    let u = scale;
    let mut picked = None;
    if doing == Doing::Sorting {
        let y = search_rect(rect, u).center().y;
        let mut x = rect.left() + 17.0 * u;
        let reversed = chips.iter().any(|&(letter, _, on)| letter == INVERT && on);
        for &(letter, name, on) in chips {
            // The order in use is picked again only to undo its inversion.
            let key = (!on || reversed || letter == INVERT).then_some(letter);
            let (clicked, width) = chip(ui, &pen, pos2(x, y), name, name, key, on);
            x += width + 8.0 * u;
            if clicked {
                picked = Some(letter);
            }
        }
    } else {
        let room = search_frame(&pen, rect, typed);
        search(ui, room, pen.font(14.0, Weight::Regular));
    }
    let bottom = hints(ui, &pen, rect, &foot(keys, doing));
    let list = Rect::from_min_max(
        pos2(rect.left() + 17.0 * u, rect.top() + 73.0 * u),
        pos2(rect.right() - 17.0 * u, bottom.max(rect.top() + 73.0 * u)),
    );
    (list, picked)
}

/// A card that takes the apps' place with a list that has no orders of its own (the actions, the networks, the outputs):
/// its search box (drawn by `search`, which gets the room for the text) and the hints at its foot. With a `head` there
/// is a line over the list, `head_line` high, for the caller to fill. `more` are the hints of the list's own keys. Returns the room for the list.
#[allow(clippy::too_many_arguments)]
pub fn card(
    ui: &mut Ui,
    rect: Rect,
    scale: f32,
    doing: Doing,
    typed: bool,
    head: bool,
    keys: &Keymap,
    more: &[Hint],
    search: impl FnOnce(&mut Ui, Rect, FontId),
) -> Rect {
    let pen = Pen::new(ui, scale);
    let room = search_frame(&pen, rect, typed);
    search(ui, room, pen.font(14.0, Weight::Regular));
    let top = rect.top() + if head { 113.0 } else { 73.0 } * scale;
    if head {
        let y = head_line(rect, scale) + 15.0 * scale;
        pen.line(pos2(rect.left() + 17.0 * scale, y), pos2(rect.right() - 17.0 * scale, y));
    }
    let mut shown: Vec<_> = foot(keys, doing).into_iter().filter(|h| h.0 != keys.sort).collect();
    // The list's own keys, while they would work, before the help's.
    if doing == Doing::Browsing {
        let at = shown.len().saturating_sub(1);
        shown.splice(at..at, more.iter().cloned());
    }
    let bottom = hints(ui, &pen, rect, &shown);
    Rect::from_min_max(pos2(rect.left() + 17.0 * scale, top), pos2(rect.right() - 17.0 * scale, bottom.max(top)))
}

/// The middle of the line over a card's list, under the search box.
pub fn head_line(card: Rect, unit: f32) -> f32 {
    card.top() + 89.0 * unit
}

/// A key in a list without orders: as `routing::list_event`, but the sort key does nothing.
pub fn unsorted_event<T>(keys: &Keymap, event: &egui::Event, prompt: &mut Prompt<T>) -> routing::Listed {
    if !prompt.takes_text() && keys.sort.pressed(event) {
        return routing::Listed::Done;
    }
    routing::list_event(keys, event, prompt)
}

/// A child of `ui` for a list in `room`. It has its own id (`salt`): a scrolling list keeps its place under its
/// parent's, and another list is beside it.
pub fn list_ui(ui: &mut Ui, room: Rect, salt: &str) -> Ui {
    let builder = UiBuilder::new().id_salt(salt).max_rect(room).layout(Layout::top_down(Align::Min));
    let mut list = ui.new_child(builder);
    list.spacing_mut().item_spacing.y = 0.0;
    list
}

/// The key that leaves a tool for the applications, where it has nothing open and nothing is typed or being sorted.
pub const QUIT: egui::Key = egui::Key::Q;

/// The keybinds list in the machine's place: the keys of a list, those between the columns and on a process, with `sorts` the apps'
/// orders as (letter, name). Without a column of `processes`, only the apps' keys.
pub fn keys(ui: &mut Ui, rect: Rect, scale: f32, keys: &Keymap, sorts: &[(char, &str)], processes: bool) {
    let pen = Pen::new(ui, scale);
    pen.title(rect, "Keys", "", false);
    let pairs = key_list(keys, sorts, processes);
    let room = Rect::from_min_max(rect.min + vec2(21.0, 49.0) * scale, rect.max - vec2(21.0, 17.0) * scale);
    let mut inner = list_ui(ui, room, "keys");
    inner.style_mut().text_styles.values_mut().for_each(|f| f.size = 14.0 * scale);
    widgets::list(&mut inner, &pairs, 14.0 * scale, true);
}

/// What the keybinds list says, as (key, what it does).
pub(crate) fn key_list(keys: &Keymap, sorts: &[(char, &str)], processes: bool) -> Vec<(String, String)> {
    let orders = tasks::SORTS.map(|(_, letter, name)| (letter, name));
    // Listed with the orders, as it is picked.
    let orders = orders.into_iter().chain([(tasks::LIBRARIES, "libs")]).filter(|_| processes);
    let sorts: Vec<_> = sorts.iter().copied().chain(orders).collect();
    let mut pairs = routing::single_list_help(keys, &sorts);
    pairs.insert(1, ("Space".into(), "Actions".into()));
    pairs.insert(2, (QUIT.name().into(), "Quit a tool".into()));
    let [_, back, _, on] = keys.focus().map(|(_, bind)| bind.label());
    pairs.push((format!("{back}, {on}"), "Folders, inputs, network lists".into()));
    pairs.push((format!("{}, R, A", keys.view.label()), "Networks: next list, rescan, add".into()));
    let options = keys.options.label();
    pairs.push((format!("{options}, C D E X"), "Network: connect, disconnect, edit, forget".into()));
    pairs.push(("S, O".into(), "Bluetooth: scan, on or off".into()));
    let [_, down, _, up] = keys.motion.each_ref().map(crate::keys::Bind::label);
    pairs.push((format!("{down}, {up}, arrows"), "Sound: volume".into()));
    pairs.push((crate::outputs::MUTE.to_uppercase(), "Sound: mute".into()));
    pairs.push((format!("{options}, P C D T X"), "Device: pair, connect, disconnect, trust, forget".into()));
    pairs.push(("Delete, D".into(), "Clipboard: delete an entry".into()));
    pairs.push(("Shift+Delete, C".into(), "Clipboard: clear".into()));
    pairs.push(("Delete, C, middle click".into(), "Window: close".into()));
    if processes {
        let [_, left, _, right] = keys.focus().map(|(_, bind)| bind.label());
        pairs.insert(3, (format!("{left}, {right}"), "Apps, processes".into()));
        let acts = tasks::ACTIONS.map(|(_, letter, name)| (format!("Enter, {}", letter.to_uppercase()), name));
        pairs.extend(acts.map(|(key, name)| (key, format!("Process: {name}"))));
    }
    pairs
}

/// The height of an app's row where the draft's unit is `unit` points.
pub fn row_height(unit: f32) -> f32 {
    ROW * unit
}

/// One app as a row: its icon (the name's first letter without one), its name and under it what it is; the highlighted
/// one (`lit`) has a plate behind it. A click anywhere on the row is the response's click.
pub fn app_row(ui: &mut Ui, unit: f32, lit: bool, name: &str, about: &str, icon: Option<&TextureHandle>) -> Response {
    let initial: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
    entry_row(ui, unit, lit, name, about, icon, &initial)
}

/// One of the hub's own actions as a row, as an app's, with a line drawing for its icon.
pub fn action_row(ui: &mut Ui, unit: f32, lit: bool, name: &str, about: &str, glyph: Glyph) -> Response {
    let response = entry_row(ui, unit, lit, name, about, None, "");
    let centre = pos2(response.rect.left() + (12.0 + ICON / 2.0) * unit, response.rect.center().y);
    Pen::new(ui, unit).glyph(glyph, centre, 22.0, oled::DIM);
    response
}

/// A typed command among the apps: a prompt's mark for an icon, the command and that it is run.
pub fn command_row(ui: &mut Ui, unit: f32, lit: bool, command: &str) -> Response {
    entry_row(ui, unit, lit, command, "Run the command", None, ">_")
}

fn entry_row(
    ui: &mut Ui,
    unit: f32,
    lit: bool,
    name: &str,
    about: &str,
    icon: Option<&TextureHandle>,
    mark: &str,
) -> Response {
    beside_row(ui, unit, ROW, lit, Entry { name, about, icon, mark }, "", false)
}

/// What a row of [`beside_row`] is of: its name, the muted line under it, and its icon, or `mark` in its place.
#[derive(Clone, Copy)]
pub struct Entry<'a> {
    pub name: &'a str,
    pub about: &'a str,
    pub icon: Option<&'a TextureHandle>,
    pub mark: &'a str,
}

/// An app's row of `height` (the draft's) with a few words at its right end, `beside`, which `strong` makes as bright as
/// the name (the one in use).
pub fn beside_row(
    ui: &mut Ui,
    unit: f32,
    height: f32,
    lit: bool,
    entry: Entry<'_>,
    beside: &str,
    strong: bool,
) -> Response {
    let Entry { name, about, icon, mark } = entry;
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), height * unit), Sense::click());
    let pen = Pen::new(ui, unit);
    if lit {
        pen.plate(row, 10.0, oled::RAISE);
    }
    let middle = row.center().y;
    let size = vec2(ICON, ICON) * unit;
    let picture = Rect::from_min_size(pos2(row.left() + 12.0 * unit, middle - size.y / 2.0), size);
    match icon {
        Some(texture) => egui::Image::new(texture).paint_at(ui, picture),
        None => {
            let font = pen.font(if mark.chars().count() > 1 { 19.0 } else { 27.0 }, Weight::Regular);
            pen.painter.text(picture.center(), Align2::CENTER_CENTER, mark, font, oled::DIM);
        }
    }
    let left = row.left() + 62.0 * unit;
    let mut right = row.right() - 12.0 * unit;
    if !beside.is_empty() {
        let color = if strong { oled::INK } else { oled::DIM };
        let used = pen.text(pos2(right, middle), At::Right, beside, 12.0, Weight::Regular, color, row.width() * 0.4);
        right -= used + 12.0 * unit;
    }
    let room = right - left;
    let line = |y: f32, text: &str, size: f32, weight: Weight, color: Color32| {
        pen.text(pos2(left, y), At::Left, text, size, weight, color, room);
    };
    if about.is_empty() {
        line(middle, name, 15.0, Weight::Medium, oled::INK);
    } else {
        line(middle - 9.0 * unit, name, 15.0, Weight::Medium, oled::INK);
        line(middle + 9.0 * unit, about, 12.5, Weight::Regular, oled::DIM);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(w: f32, h: f32) -> Columns {
        columns(Rect::from_min_size(Pos2::ZERO, vec2(w, h)), true)
    }

    #[test]
    fn without_the_processes_the_apps_stay_in_the_middle() {
        let without = |w, h| columns(Rect::from_min_size(Pos2::ZERO, vec2(w, h)), false);
        let wide = without(1920.0, 1080.0);
        assert_eq!((wide.apps, wide.machine, wide.tasks), (at(1920.0, 1080.0).apps, at(1920.0, 1080.0).machine, None));
        // Where only the apps and the processes fitted.
        let narrow = without(900.0, 600.0);
        assert!(narrow.machine.is_none() && narrow.tasks.is_none());
        assert!((narrow.apps.center().x - 450.0).abs() < 0.01);
    }

    #[test]
    fn the_keys_list_is_of_what_there_is() {
        let does = |processes| {
            let pairs = key_list(&Keymap::default(), &[('a', "name")], processes);
            pairs.into_iter().map(|p| p.1).collect::<Vec<_>>().join("; ")
        };
        assert!(does(true).contains("Sort: cpu") && does(true).contains("Process: kill"));
        assert!(!does(false).to_lowercase().contains("process") && !does(false).contains("cpu"));
        assert!(does(false).contains("Sort: name"));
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
    fn the_foot_shows_only_the_keys_that_work_and_are_shown_nowhere_else() {
        let keys = Keymap::default();
        let does = |doing| foot(&keys, doing).iter().map(|h| h.1).collect::<Vec<_>>();
        for doing in [Doing::Away, Doing::Help, Doing::Typing, Doing::Sorting] {
            assert!(does(doing).is_empty(), "{doing:?}");
        }
        assert_eq!(does(Doing::Browsing), ["Find", "Sort", "Help"]);
    }
}
