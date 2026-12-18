//! What the tools in the apps' place are made of, so that each says only what is its own: the card with its search, the
//! line over the list (what it says, its chips, an item's verbs, a question), the list of rows that the highlight stays
//! on, and a level's control.

use egui::{Align, Id, Layout, Rect, Response, Stroke, Ui, UiBuilder, pos2, vec2};
use fastframe_fonts::Weight;

use crate::{
    glyph::Glyph,
    hub::{self, Doing, Hint, Place},
    input, items,
    keys::Keymap,
    outputs::Change,
    password,
    prompt::Prompt,
    routing::{self, Listed, Over},
    theme, widgets,
};

/// The height of the line over the list, and where it and the list under it start, from the card's top.
const HEAD: f32 = 32.0;
const HEAD_TOP: f32 = 73.0;
const BODY_TOP: f32 = 113.0;
/// The room between two chips.
const BETWEEN: f32 = 8.0;
/// The width of a level's figure.
const FIGURE: f32 = 48.0;

/// A card with a searched list, as a tool has it.
pub struct Card<'a> {
    /// Tells its search box from the other cards'.
    pub salt: &'a str,
    /// What the empty search says.
    pub hint: &'a str,
    /// Something open over the list takes the keys: the foot shows none.
    pub taken: bool,
    /// Something else is typed where the search is (a password, a PIN): the search is not drawn.
    pub covered: bool,
    /// There is a line over the list, under the search.
    pub head: bool,
    /// The hints of the list's own keys.
    pub more: &'a [Hint<'a>],
}

/// A card's parts, to be filled.
pub struct Parts {
    /// The line over the list, filled from its left.
    pub head: Ui,
    /// The list's room.
    pub body: Ui,
    /// What the list is doing.
    pub doing: Doing,
}

impl<'a> Card<'a> {
    pub fn new(salt: &'a str, hint: &'a str) -> Self {
        Self { salt, hint, taken: false, covered: false, head: true, more: &[] }
    }

    /// Draws the card's search, the line under its head and its foot.
    pub fn show<T>(self, ui: &mut Ui, place: &Place, prompt: &mut Prompt<T>) -> Parts {
        let Place { rect, keys, focused, help, .. } = *place;
        let doing = if self.taken && focused && !help { Doing::Typing } else { Doing::of(prompt, focused, help) };
        let search = hub::search_rect(rect);
        // The row of the search stays where something else is typed in its place; else it is there only while in use.
        let lift = if self.covered || hub::search_field(ui, search, prompt, self.salt, self.hint, focused) {
            0.0
        } else {
            hub::PROMPT
        };
        let mut shown: Vec<_> = hub::foot(keys, doing).into_iter().filter(|h| h.0 != keys.sort).collect();
        // The list's own keys, while they would work, before the help's.
        if doing == Doing::Browsing {
            let at = shown.len().saturating_sub(1);
            shown.splice(at..at, self.more.iter().cloned());
        }
        let bottom = hub::hints(ui, rect, &shown);
        let (left, right) = (search.left(), search.right());
        let line = Rect::from_min_max(
            pos2(left, rect.top() + HEAD_TOP - lift),
            pos2(right, rect.top() + HEAD_TOP - lift + HEAD),
        );
        let builder = UiBuilder::new()
            .scope_id(ui.scope_id().with((self.salt, "head")))
            .max_rect(line)
            .layout(Layout::left_to_right(Align::Center));
        let mut head = ui.new_child(builder);
        head.spacing_mut().item_spacing.x = BETWEEN;
        if self.head {
            ui.painter().hline(left..=right, line.bottom() - 1.0, Stroke::new(1.0, widgets::outline(ui)));
        }
        let top = rect.top() + if self.head { BODY_TOP } else { HEAD_TOP } - lift;
        let room = Rect::from_min_max(pos2(left, top), pos2(right, bottom.max(top)));
        Parts { head, body: hub::list_ui(ui, room, self.salt), doing }
    }
}

/// What the line over a list says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Say<'a> {
    /// What the list is, or that it is awaited.
    Quiet(&'a str),
    /// What is being done, or what is to be known.
    Plain(&'a str),
    /// What went wrong.
    Error(&'a str),
}

impl Say<'_> {
    pub fn show(self, ui: &mut Ui) {
        let (says, color) = match self {
            Self::Quiet(says) => (says, widgets::dim(ui)),
            Self::Plain(says) => (says, widgets::ink(ui)),
            Self::Error(says) => (says, ui.visuals().error_fg_color),
        };
        ui.add_space(widgets::PAD);
        widgets::label(ui, says, 12.0, Weight::Regular, color);
    }
}

/// A chip of a row of chips.
#[derive(Clone, Copy)]
pub struct Chip<'a, T> {
    /// What clicking it picks.
    pub what: T,
    pub name: &'a str,
    /// Underlined in the name while it would do something.
    pub key: Option<char>,
    /// The one in use: filled.
    pub on: bool,
}

impl<'a, T: Copy> Chip<'a, T> {
    pub fn new(what: T, name: &'a str) -> Self {
        Self { what, name, key: None, on: false }
    }

    pub fn key(mut self, key: impl Into<Option<char>>) -> Self {
        self.key = key.into();
        self
    }

    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }

    fn show(&self, ui: &mut Ui) -> Option<T> {
        let key = self.key.map(|k| k.to_string());
        widgets::pill(ui, self.name, key.as_deref(), self.on).clicked().then_some(self.what)
    }

    fn width(&self, ui: &Ui) -> f32 {
        let key = self.key.map(|k| k.to_string());
        widgets::pill_width(ui, self.name, key.as_deref(), self.on)
    }
}

/// Chips, one after another. Returns what the one clicked picks.
pub fn chips<T: Copy>(ui: &mut Ui, all: &[Chip<T>]) -> Option<T> {
    all.iter().fold(None, |picked, chip| chip.show(ui).or(picked))
}

/// How wide [`chips`] are with the room between them.
pub fn chips_width<T: Copy>(ui: &Ui, all: &[Chip<T>]) -> f32 {
    all.iter().map(|c| c.width(ui)).sum::<f32>() + BETWEEN * all.len().saturating_sub(1) as f32
}

/// [`chips`] at the line's end, then `rest` in what is left of it.
pub fn ends<T: Copy>(ui: &mut Ui, all: &[Chip<T>], rest: impl FnOnce(&mut Ui)) -> Option<T> {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let picked = all.iter().rev().fold(None, |picked, chip| chip.show(ui).or(picked));
        widgets::leading(ui, rest);
        picked
    })
    .inner
}

/// The line over the list while an item's verbs are open: its name, a muted `detail` after it (may be empty), and the
/// verbs. The name gives way to them.
pub fn verbs<T: Copy>(ui: &mut Ui, name: &str, detail: &str, all: &[Chip<T>]) -> Option<T> {
    ui.add_space(widgets::PAD);
    let room = ui.available_width();
    let beside = if detail.is_empty() {
        0.0
    } else {
        let font = egui::FontId::proportional(14.0);
        ui.painter().layout_no_wrap(detail.into(), font, widgets::dim(ui)).size().x + BETWEEN
    };
    let left = (room - chips_width(ui, all) - beside - 16.0).max(room * 0.2);
    ui.scope(|ui| {
        ui.set_max_width(left);
        let ink = widgets::ink(ui);
        widgets::label(ui, name, 14.0, Weight::Medium, ink);
    });
    if !detail.is_empty() {
        let dim = widgets::dim(ui);
        widgets::label(ui, detail, 14.0, Weight::Regular, dim);
    }
    ui.add_space(8.0);
    chips(ui, all)
}

/// A question on the line over the list, with its two answers at the line's end: `yes`, which does it, then `no`, at the
/// very end, where the chip that asked may have been, so that a second click in place does nothing. Each answer is its
/// name and key. Returns the one clicked.
pub fn confirm(ui: &mut Ui, question: &str, yes: (&str, Option<char>), no: (&str, Option<char>)) -> Option<bool> {
    let all = [Chip::new(true, yes.0).key(yes.1), Chip::new(false, no.0).key(no.1)];
    ends(ui, &all, |ui| {
        ui.add_space(widgets::PAD);
        let ink = widgets::ink(ui);
        widgets::label(ui, question, 14.0, Weight::Medium, ink);
    })
}

/// What a key is to an item whose verbs, or whose question, are open.
pub enum Letter<T> {
    /// The letter of one of them.
    Pick(T),
    /// Esc: closed, and nothing else.
    Close,
    /// A move: closed, and the list moves.
    Move,
    /// Nothing to them: they stay.
    Stay,
}

/// Reads `event` against what is open: `picks` says what a letter picks. A held key picks nothing.
pub fn letter<T>(
    keys: &Keymap,
    event: &egui::Event,
    prompt: &Prompt,
    picks: impl FnOnce(char) -> Option<T>,
) -> Letter<T> {
    let held = matches!(event, egui::Event::Key { repeat: true, .. });
    if !held && let Some(picked) = input::typed(event).and_then(picks) {
        return Letter::Pick(picked);
    }
    match routing::over(keys, event, prompt) {
        Over::Dismiss => Letter::Close,
        Over::Move => Letter::Move,
        Over::Stay => Letter::Stay,
    }
}

/// The letters of a table of verbs, as the keybinds list writes them.
pub(crate) fn letters(of: impl IntoIterator<Item = char>) -> String {
    of.into_iter().map(|c| c.to_ascii_uppercase().to_string()).collect::<Vec<_>>().join(" ")
}

/// The scrolling list of a card: `len` rows, `height` high, with the highlight of `prompt`, lit while the card is
/// `focused`. Returns the row picked.
pub fn list<T>(
    ui: &mut Ui,
    prompt: &mut Prompt<T>,
    place: &Place,
    len: usize,
    height: f32,
    row: impl FnMut(&mut Ui, usize, bool) -> Response,
) -> Option<usize> {
    let size = height / theme::metrics(ui.ctx()).row;
    let lit = place.focused && prompt.item;
    items::list(ui, prompt, lit, place.pointed, len, size, row)
}

/// What a list of things that are told apart (by a `K`) keeps beside its search: what the highlight was put on, so that
/// it goes with it when a new list orders them differently, and whether that one's verbs were asked for.
pub struct Rows<K> {
    chosen: Option<K>,
    wanted: bool,
}

impl<K> Default for Rows<K> {
    fn default() -> Self {
        Self { chosen: None, wanted: false }
    }
}

/// What was done to a list's rows in a frame.
pub struct Picks<K> {
    /// Enter or a click.
    pub picked: Option<K>,
    /// The options key or a right click: its verbs.
    pub wanted: Option<K>,
    /// A middle click.
    pub middle: Option<K>,
    /// What the highlight is on.
    pub current: Option<K>,
}

impl<K: Clone + PartialEq> Rows<K> {
    /// Puts the highlight on `what`, or on nothing in particular.
    pub fn choose(&mut self, what: impl Into<Option<K>>) {
        self.chosen = what.into();
    }

    /// The desktop's keys for a list without orders, after the tool's own. The options key asks for the verbs of the
    /// highlighted row.
    pub fn key<T>(&mut self, keys: &Keymap, event: &egui::Event, prompt: &mut Prompt<T>) -> Listed {
        let listed = hub::unsorted_event(keys, event, prompt);
        if listed == Listed::Options {
            self.wanted = prompt.item;
        }
        listed
    }

    /// Draws the rows, one for each of `what`, `height` high; `empty` is said when there are none (nothing without it).
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        place: &Place,
        prompt: &mut Prompt,
        what: &[K],
        height: f32,
        empty: &str,
        mut row: impl FnMut(&mut Ui, usize, bool) -> Response,
    ) -> Picks<K> {
        prompt.keep_on(&mut self.chosen, |c| what.iter().position(|w| w == c));
        if what.is_empty() && !empty.is_empty() {
            hub::nothing(ui, empty);
        }
        let before = prompt.selected;
        let (mut other, mut middle) = (None, None);
        let picked = list(ui, prompt, place, what.len(), height, |ui, i, lit| {
            let response = row(ui, i, lit);
            if response.secondary_clicked() {
                other = Some(i);
            }
            if response.middle_clicked() {
                middle = Some(i);
            }
            response
        });
        let at = |i: usize| what.get(i).cloned();
        if prompt.selected != before {
            self.chosen = at(prompt.selected);
        }
        let asked = std::mem::take(&mut self.wanted).then_some(prompt.selected).or(other);
        Picks {
            picked: picked.and_then(at),
            wanted: asked.and_then(at),
            middle: middle.and_then(at),
            current: at(prompt.selected),
        }
    }
}

/// A level to show and set: the screen's brightness, a sound's volume.
#[derive(Clone, Copy)]
pub struct Level {
    pub glyph: Glyph,
    /// 0 to 1; without one there is only the button.
    pub level: Option<f32>,
    pub muted: bool,
    /// The button mutes; else it only shows the glyph.
    pub mutes: bool,
}

/// The glyph of a sound's device, muted or not.
pub fn sound_glyph(input: bool, muted: bool) -> Glyph {
    match (input, muted) {
        (false, false) => Glyph::Volume,
        (false, true) => Glyph::Muted,
        (true, false) => Glyph::Mic,
        (true, true) => Glyph::MicOff,
    }
}

impl Level {
    /// The control, `width` wide: its round button, the slider (left out where there is no room for one) and the figure.
    /// Returns what a click or a drag asks for.
    pub fn show(self, ui: &mut Ui, id: Id, width: f32) -> Option<Change> {
        let Self { glyph, level, muted, mutes } = self;
        let mut asked = None;
        ui.allocate_ui_with_layout(vec2(width, 28.0), Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if widgets::round(ui, mutes.then(|| id.with("mute")), glyph, !muted) {
                asked = Some(Change::Mute);
            }
            let Some(level) = level else { return };
            let track = width - 28.0 - FIGURE - 30.0;
            if track >= 60.0
                && let Some(level) = widgets::slider(ui, id, track, level, !muted)
            {
                asked = Some(Change::Level(level));
            }
            let reads = if muted { "Muted".into() } else { format!("{:.0}%", level * 100.0) };
            let color = if muted { widgets::dim(ui) } else { widgets::ink(ui) };
            widgets::column(ui, FIGURE, |ui| {
                widgets::label(ui, reads, 13.0, Weight::Regular, color);
            });
        });
        asked
    }
}

/// The colour of a battery's figures: the error's once it is `low`.
pub(crate) fn battery_color(low: bool, otherwise: egui::Color32) -> egui::Color32 {
    if low { password::ERROR } else { otherwise }
}
