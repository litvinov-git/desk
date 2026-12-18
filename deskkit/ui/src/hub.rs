//! The hub's look and layout: three columns on black (the machine, `monitor`; the applications; the processes,
//! `tasks`), with a thin line between them, what has the keys told by its highlight; the applications' card and the key
//! hints at a card's foot. Ported from `deskkit/mockup/free/focus-box.html`.
//!
//! Sizes are points, as everywhere: Ctrl +/- zooms the whole screen, and a screen too narrow for the columns makes them
//! narrower, then has fewer of them.

use crate::{
    bluetooth,
    card::{self, Chip},
    glyph::{self, Glyph},
    input::{self, Pressed},
    keys::{Bind, Keymap},
    networks,
    prompt::{INVERT, Mode, Prompt},
    routing, tasks, widgets,
};
use egui::{
    Align, Align2, Color32, FontId, Id, Layout, Rect, Response, Sense, Stroke, StrokeKind, TextureHandle, Ui,
    UiBuilder, pos2, vec2,
};
use fastframe_fonts::Weight;

/// An app's icon on its row.
pub const ICON: f32 = 36.0;
/// The columns' widths, the room between two and around them.
const COLUMNS: [f32; 4] = [556.0, 720.0, 556.0, 556.0];
const GAP: f32 = 20.0;
const MARGIN: f32 = 24.0;
/// A screen that would make the columns narrower than this share of their width has fewer of them.
const NARROWEST: f32 = 0.6;
/// The height of an app's row.
pub const ROW: f32 = 58.0;
/// The room between a card's sides and what is in it.
pub(crate) const INSET: f32 = 17.0;
/// The height of a search box.
const SEARCH: f32 = 44.0;
/// The height of a line of key hints.
const HINTS: f32 = 36.0;

/// Where the hub's columns are on a screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Columns {
    /// The machine, left out where two columns are all that fit.
    pub machine: Option<Rect>,
    pub apps: Rect,
    /// The notification center, right of the apps, where the config asks for it.
    pub notifications: Option<Rect>,
    /// The processes, left out where only one column fits.
    pub tasks: Option<Rect>,
}

/// The columns of a screen with no notification center: [`columns_with`].
pub fn columns(screen: Rect, processes: bool) -> Columns {
    columns_with(screen, processes, false)
}

/// The columns of a screen: as many of the machine, the apps, the notification center and the processes as fit,
/// together in its middle. With neither extra their place is left empty, the apps staying where they are; with one it is
/// the third column; with both the center is the third and the processes the fourth. A narrow screen leaves out the
/// machine, then the processes, then the center, and where an extra was all that was beside the apps, they take the
/// middle.
pub fn columns_with(screen: Rect, processes: bool, notifications: bool) -> Columns {
    // The places there are: machine, apps, the third, and a fourth only where both extras are.
    let places = if processes && notifications { 4 } else { 3 };
    // Which columns there are with `count` of them: the machine goes first, then those at the right.
    let shown = |count: usize| {
        if count == places { &COLUMNS[..places] } else { &COLUMNS[1..1 + count] }
    };
    let wide = |count: usize| shown(count).iter().sum::<f32>() + (count - 1) as f32 * GAP + 2.0 * MARGIN;
    let count = (2..=places).rev().find(|&n| screen.width() + 0.5 >= wide(n) * NARROWEST).unwrap_or(1);
    let count = if count == 2 && !(processes || notifications) { 1 } else { count };
    let fit = (screen.width() / wide(count)).min(1.0);
    let total = (wide(count) - 2.0 * MARGIN) * fit;
    let mut x = screen.center().x - total / 2.0;
    let mut rects = shown(count).iter().map(|&width| {
        let rect = Rect::from_min_max(pos2(x, screen.top() + MARGIN), pos2(x + width * fit, screen.bottom() - MARGIN));
        x += (width + GAP) * fit;
        rect
    });
    let machine = if count == places { rects.next() } else { None };
    let apps = rects.next().unwrap_or(screen);
    let (third, fourth) = (rects.next(), rects.next());
    // The third place is the center's if there is one, else the processes'.
    let (notifications, tasks) = match (notifications, processes) {
        (true, true) => (third, fourth),
        (true, false) => (third, None),
        (false, true) => (None, third),
        (false, false) => (None, None),
    };
    Columns { machine, apps, notifications, tasks }
}

/// A thin line in the middle of each gap between two columns.
pub fn separators(ui: &Ui, columns: &Columns) {
    let apps = columns.apps;
    let mut gaps = vec![columns.machine.map(|m| (m.right() + apps.left()) / 2.0)];
    let mut left = apps.right();
    for rect in [columns.notifications, columns.tasks].into_iter().flatten() {
        gaps.push(Some((left + rect.left()) / 2.0));
        left = rect.right();
    }
    for x in gaps.into_iter().flatten() {
        ui.painter().vline(x, apps.y_range(), Stroke::new(1.0, widgets::outline(ui)));
    }
}

/// Paints the ground the hub stands on: the theme's, or `wallpaper` covering the screen, its middle kept.
pub fn look(ui: &mut Ui, wallpaper: Option<&TextureHandle>) {
    if wallpaper.is_some() {
        // A list fades out into the ground's colour, which over a picture is a dark band.
        ui.spacing_mut().scroll.fade.strength = 0.0;
    }
    let screen = ui.max_rect();
    ui.painter().rect_filled(screen, 0.0, widgets::ground(ui));
    if let Some(picture) = wallpaper {
        let size = picture.resolution_vec2();
        let shown = screen.size() / (screen.width() / size.x).max(screen.height() / size.y);
        let uv = Rect::from_center_size(pos2(0.5, 0.5), shown / size);
        ui.painter().image(picture.id(), screen, uv, Color32::WHITE);
    }
}

/// How a hint writes its key: not at all for Esc, Enter and Space, which need no guide.
fn shown_key(bind: &Bind) -> Option<String> {
    let plain = !bind.ctrl && !bind.alt;
    (!(plain && ["escape", "enter", "space"].contains(&bind.key.as_str()))).then(|| bind.label())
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
pub fn hints(ui: &mut Ui, card: Rect, hints: &[Hint]) -> f32 {
    if hints.is_empty() {
        return card.bottom() - INSET;
    }
    let (left, right) = (card.left() + INSET, card.right() - INSET);
    let mut lines: Vec<Vec<(Option<String>, &str, &Bind)>> = vec![Vec::new()];
    let mut x = left;
    for (bind, does) in hints {
        let key = shown_key(bind);
        let width = widgets::pill_width(ui, does, key.as_deref(), false);
        if x + width > right && x > left {
            lines.push(Vec::new());
            x = left;
        }
        x += width + 8.0;
        if let Some(line) = lines.last_mut() {
            line.push((key, does, bind));
        }
    }
    let top = card.bottom() - 10.0 - lines.len() as f32 * HINTS;
    ui.painter().hline(left..=right, top, Stroke::new(1.0, widgets::outline(ui)));
    for (i, line) in lines.iter().enumerate() {
        let y = top + 5.0 + i as f32 * HINTS;
        let rect = Rect::from_min_max(pos2(left, y), pos2(right, y + HINTS));
        let builder = UiBuilder::new()
            .scope_id(ui.scope_id().with(("hints", i)))
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center));
        let mut row = ui.new_child(builder);
        row.spacing_mut().item_spacing.x = 8.0;
        for (key, does, bind) in line {
            if widgets::pill(&mut row, does, key.as_deref(), false).clicked() {
                row.data_mut(|data| data.insert_temp(hint_id(), Some((*bind).clone())));
                row.ctx().request_repaint();
            }
        }
    }
    top
}

/// What a card says in its list's place when it has nothing to list.
pub fn nothing(ui: &mut Ui, says: &str) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add_space(widgets::PAD);
        let color = widgets::dim(ui);
        widgets::label(ui, says, 14.0, Weight::Regular, color);
    });
}

/// Where and how a card is drawn.
pub struct Place<'a> {
    pub rect: Rect,
    pub keys: &'a Keymap,
    /// The keys come here.
    pub focused: bool,
    /// The pointer moved this frame.
    pub pointed: bool,
    /// The keybinds list is open.
    pub help: bool,
}

/// Where a card's search box is.
pub fn search_rect(card: Rect) -> Rect {
    let inner = card.shrink(INSET);
    Rect::from_min_size(inner.min, vec2(inner.width(), SEARCH))
}

/// What the search row takes, with the room under it: the list of a card whose search is not shown starts that much higher.
pub const PROMPT: f32 = SEARCH + 12.0;

/// The search of a card, in `rect`: a plate with the glass and the field, its border brighter while it is typed into. It
/// is drawn only while the search is in use (`Prompt::field_shown`): the first letter typed, or the search key, shows it.
/// Returns whether it is shown. If not, it took no room: what is under it starts [`PROMPT`] higher.
pub fn search_field<T>(ui: &mut Ui, rect: Rect, prompt: &mut Prompt<T>, salt: &str, hint: &str, focused: bool) -> bool {
    // The plate goes behind the text, and is only known to be wanted once the field has been given its input.
    let behind = ui.painter().add(egui::Shape::Noop);
    let room = Rect::from_min_max(pos2(rect.left() + 43.0, rect.top()), pos2(rect.right() - 12.0, rect.bottom()));
    let font = FontId::new(14.0, crate::theme::weighted(ui.ctx(), Weight::Regular));
    if !prompt.search_box(ui, salt, room, font, hint, focused) {
        return false;
    }
    let line = if focused && prompt.takes_text() { widgets::focus_line(ui) } else { widgets::outline(ui) };
    let radius = crate::theme::radius(ui.ctx());
    let (fill, stroke) = (widgets::raise(ui), Stroke::new(1.0, line));
    ui.painter().set(behind, egui::epaint::RectShape::new(rect, radius, fill, stroke, StrokeKind::Inside));
    let glass = pos2(rect.left() + 23.0, rect.center().y);
    glyph::paint(ui.painter(), Glyph::Search, glass, 16.0, widgets::dim(ui));
    true
}

/// What a search box says while empty: how many there are to search, which is told nowhere else; 0 while unknown.
pub fn search_hint(count: usize, one: &str, many: &str) -> String {
    match count {
        0 => format!("Search {many}…"),
        1 => format!("Search 1 {one}…"),
        n => format!("Search {n} {many}…"),
    }
}

/// The apps' card: the search box and the hints at its foot. While the order is being picked the sort chips, with their
/// keys, take the box's place. Returns the room for the list and the letter of a chip that was clicked.
#[allow(clippy::too_many_arguments)]
pub fn apps_card<T>(
    ui: &mut Ui,
    rect: Rect,
    doing: Doing,
    chips: &[Chip<'_, char>],
    keys: &Keymap,
    prompt: &mut Prompt<T>,
    (salt, hint): (&str, &str),
    focused: bool,
) -> (Rect, Option<char>) {
    let search = search_rect(rect);
    let mut picked = None;
    let shown;
    if doing == Doing::Sorting {
        let reversed = chips.iter().any(|c| c.what == INVERT && c.on);
        // The order in use is picked again only to undo its inversion.
        let keyed: Vec<_> =
            chips.iter().map(|c| c.key((!c.on || reversed || c.what == INVERT).then_some(c.what))).collect();
        let builder = UiBuilder::new()
            .scope_id(ui.scope_id().with("sorts"))
            .max_rect(search)
            .layout(Layout::left_to_right(Align::Center));
        let mut row = ui.new_child(builder);
        row.spacing_mut().item_spacing.x = 8.0;
        picked = card::chips(&mut row, &keyed);
        shown = true;
    } else {
        shown = search_field(ui, search, prompt, salt, hint, focused);
    }
    let bottom = hints(ui, rect, &foot(keys, doing));
    let top = if shown { search.bottom() + 12.0 } else { search.top() };
    let list = Rect::from_min_max(pos2(search.left(), top), pos2(search.right(), bottom.max(top)));
    (list, picked)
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
    // Its id does not follow what was drawn before it (the hints of a column that gets the keys, say): a row pressed
    // is then still the same row when the button is released.
    let id = ui.scope_id().with(salt);
    let builder = UiBuilder::new().scope_id(id).max_rect(room).layout(Layout::top_down(Align::Min));
    let mut list = ui.new_child(builder);
    list.spacing_mut().item_spacing.y = 0.0;
    list
}

/// The key that leaves a tool for the applications, where it has nothing open and nothing is typed or being sorted.
pub const QUIT: egui::Key = egui::Key::Q;

/// The columns beside the apps that the keybinds list tells the keys of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Extra {
    pub processes: bool,
    pub notifications: bool,
}

/// The keybinds list in the machine's place: the keys of a list, those between the columns and on a process or a
/// notification, with `sorts` the apps' orders as (letter, name). Without a column of `processes` or of notifications,
/// only the apps' keys.
pub fn keys(ui: &mut Ui, rect: Rect, keys: &Keymap, sorts: &[(char, &str)], extra: Extra) {
    let room = rect.shrink2(vec2(21.0, INSET));
    let builder = UiBuilder::new().id_salt("keys card").max_rect(room).layout(Layout::top_down(Align::Min));
    let mut card = ui.new_child(builder);
    widgets::caps(&mut card, "Keys");
    card.add_space(8.0);
    let room = card.available_rect_before_wrap();
    key_column(&mut card, room, "keys", &key_list(keys, sorts, extra), 14.0);
}

/// A column of the keybinds list in `room`.
pub(crate) fn key_column(ui: &mut Ui, room: Rect, salt: &str, pairs: &[(String, String)], size: f32) {
    let mut inner = list_ui(ui, room, salt);
    inner.style_mut().text_styles.values_mut().for_each(|f| f.size = size);
    widgets::list(&mut inner, pairs, size, true);
}

/// What the keybinds list says, as (key, what it does).
pub(crate) fn key_list(keys: &Keymap, sorts: &[(char, &str)], extra: Extra) -> Vec<(String, String)> {
    let Extra { processes, notifications } = extra;
    let orders = tasks::SORTS.map(|(_, letter, name)| (letter, name));
    // Listed with the orders, as it is picked.
    let orders = orders.into_iter().chain([(tasks::LIBRARIES, "libs")]).filter(|_| processes);
    let sorts: Vec<_> = sorts.iter().copied().chain(orders).collect();
    let mut pairs = routing::single_list_help(keys, &sorts);
    pairs.insert(1, ("Space".into(), "Actions".into()));
    pairs.insert(2, (QUIT.name().into(), "Quit a tool".into()));
    let [_, back, _, on] = keys.focus().map(|(_, bind)| bind.label());
    pairs.push((format!("{back}, {on}"), "Folders, sound and network lists".into()));
    pairs.push((format!("{}, R, A", keys.view.label()), "Networks: next list, rescan, add".into()));
    let options = keys.options.label();
    let of = |letters: Vec<char>, names: Vec<&str>| {
        (format!("{options}, {}", card::letters(letters)), names.join(", ").to_lowercase())
    };
    let (keyed, does) = of(networks::VERBS.map(|v| v.1).into(), networks::VERBS.map(|v| v.2).into());
    pairs.push((keyed, format!("Network: {does}")));
    pairs.push(("S, O, V".into(), "Bluetooth: scan, on or off, visible".into()));
    let [_, down, _, up] = keys.motion.each_ref().map(crate::keys::Bind::label);
    pairs.push((format!("{down}, {up}, arrows"), "Sound: volume".into()));
    pairs.push((crate::outputs::MUTE.to_uppercase(), "Sound: mute".into()));
    let (keyed, does) = of(bluetooth::VERBS.map(|v| v.1).into(), bluetooth::VERBS.map(|v| v.2).into());
    pairs.push((keyed, format!("Device: {does}")));
    pairs.push(("Delete, D".into(), "Clipboard: delete an entry".into()));
    pairs.push(("Shift+Delete, C".into(), "Clipboard: clear".into()));
    pairs.push(("Delete, C, middle click".into(), "Window: close".into()));
    if notifications {
        pairs.extend(crate::notification::key_pairs());
    }
    if processes || notifications {
        let [_, left, _, right] = keys.focus().map(|(_, bind)| bind.label());
        let columns = match (processes, notifications) {
            (true, true) => "Apps, notifications, processes",
            (true, false) => "Apps, processes",
            _ => "Apps, notifications",
        };
        pairs.insert(3, (format!("{left}, {right}"), columns.into()));
    }
    if processes {
        let acts = tasks::ACTIONS.map(|(_, letter, name)| (format!("Enter, {}", letter.to_uppercase()), name));
        pairs.extend(acts.map(|(key, name)| (key, format!("Process: {name}"))));
    }
    pairs
}

/// What stands at the start of a row for its icon.
#[derive(Clone, Copy)]
pub enum Mark<'a> {
    Icon(&'a TextureHandle),
    /// A line drawing.
    Glyph(Glyph),
    /// A letter or two, where there is no picture.
    Letters(&'a str),
}

/// What a row of [`beside_row`] is of: its name, the muted line under it, and its mark.
#[derive(Clone, Copy)]
pub struct Entry<'a> {
    pub name: &'a str,
    pub about: &'a str,
    pub mark: Mark<'a>,
}

/// One app as a row: its icon (the name's first letter without one), its name and under it what it is; the highlighted
/// one (`lit`) has a plate behind it. A click anywhere on the row is the response's click.
pub fn app_row(ui: &mut Ui, lit: bool, name: &str, about: &str, icon: Option<&TextureHandle>) -> Response {
    let initial: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
    let mark = icon.map_or(Mark::Letters(&initial), Mark::Icon);
    beside_row(ui, ROW, lit, Entry { name, about, mark }, "", false)
}

/// One of the hub's own actions as a row, as an app's, with a line drawing for its icon.
pub fn action_row(ui: &mut Ui, lit: bool, name: &str, about: &str, glyph: Glyph) -> Response {
    beside_row(ui, ROW, lit, Entry { name, about, mark: Mark::Glyph(glyph) }, "", false)
}

/// A typed command among the apps: a prompt's mark for an icon, the command and that it is run.
pub fn command_row(ui: &mut Ui, lit: bool, command: &str) -> Response {
    let entry = Entry { name: command, about: "Run the command", mark: Mark::Letters(">_") };
    beside_row(ui, ROW, lit, entry, "", false)
}

/// An app's row of `height` with a few words at its right end, `beside`, which `strong` makes as bright as the name (the
/// one in use).
pub fn beside_row(ui: &mut Ui, height: f32, lit: bool, entry: Entry<'_>, beside: &str, strong: bool) -> Response {
    let Entry { name, about, mark } = entry;
    widgets::item(ui, height, lit, |row| {
        if !beside.is_empty() {
            let color = if strong { widgets::ink(row) } else { widgets::dim(row) };
            let room = row.available_width() * 0.4;
            row.scope(|ui| {
                ui.set_max_width(room);
                widgets::label(ui, beside, 12.0, Weight::Regular, color);
            });
        }
        widgets::leading(row, |ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let (rect, _) = ui.allocate_exact_size(vec2(ICON, ICON), Sense::hover());
            let dim = widgets::dim(ui);
            match mark {
                Mark::Icon(texture) => egui::Image::new(texture).paint_at(ui, rect),
                Mark::Glyph(glyph) => glyph::paint(ui.painter(), glyph, rect.center(), 22.0, dim),
                Mark::Letters(letters) => {
                    let size = if letters.chars().count() > 1 { 19.0 } else { 27.0 };
                    let font = FontId::proportional(size);
                    ui.painter().text(rect.center(), Align2::CENTER_CENTER, letters, font, dim);
                }
            }
            widgets::named(ui, name, about);
        });
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Pos2;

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
            let pairs = key_list(&Keymap::default(), &[('a', "name")], Extra { processes, notifications: false });
            pairs.into_iter().map(|p| p.1).collect::<Vec<_>>().join("; ")
        };
        assert!(does(true).contains("Sort: cpu") && does(true).contains("Process: kill"));
        assert!(!does(false).to_lowercase().contains("process") && !does(false).contains("cpu"));
        assert!(does(false).contains("Sort: name"));
    }

    #[test]
    fn a_screen_of_the_drafts_shape_has_its_columns_and_a_narrow_one_fewer() {
        let drafted = at(1920.0, 1080.0);
        let spans = [drafted.machine, Some(drafted.apps), drafted.tasks].map(|r| r.map(|r| (r.left(), r.right())));
        assert_eq!(spans, [Some((24.0, 580.0)), Some((600.0, 1320.0)), Some((1340.0, 1896.0))]);
        // A larger screen does not make them larger.
        assert_eq!(at(2560.0, 1440.0).apps.width(), 720.0);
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
