//! What the cards in the apps' place are made of, so that each tool says only what is its own: the card with its search,
//! the line over the list (what it says, its chips, an item's verbs, a question), the list with its rows and a level's
//! control. The card's frame is `hub`'s.

use egui::{Id, Pos2, Rect, Response, Sense, Ui, pos2, vec2};
use fastframe_fonts::Weight;

use crate::{
    glyph::Glyph,
    hub::{self, At, Doing, Hint, Pen, Place},
    input, items,
    keys::Keymap,
    outputs::Change,
    password,
    pen::KEY_RADIUS,
    prompt::Prompt,
    routing::{self, Over},
    theme::{self, oled},
    widgets,
};

/// Where the line over the list begins, and ends, from the card's sides.
const TEXT: f32 = 29.0;
const END: f32 = 17.0;
/// The room between two chips.
const BETWEEN: f32 = 8.0;
/// A chip's height, its text's size and the room at its sides.
const CHIP: f32 = 26.0;
const CHIP_TEXT: f32 = 12.5;
const CHIP_PAD: f32 = 10.0;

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

impl<'a> Card<'a> {
    pub fn new(salt: &'a str, hint: &'a str) -> Self {
        Self { salt, hint, taken: false, covered: false, head: true, more: &[] }
    }

    /// Draws the card's search and foot. Returns the room for the list, and what the list is doing.
    pub fn show(self, ui: &mut Ui, place: &Place, prompt: &mut Prompt) -> (Rect, Doing) {
        let Place { rect, scale, keys, focused, help, .. } = *place;
        let doing = if self.taken && focused && !help { Doing::Typing } else { Doing::of(prompt, focused, help) };
        let typed = focused && (prompt.takes_text() || self.covered);
        let room = hub::card(ui, rect, scale, doing, typed, self.head, keys, self.more, |ui, room, font| {
            if !self.covered {
                prompt.search_box(ui, self.salt, room, font, self.hint, focused);
            }
        });
        (room, doing)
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
    /// Says it on the line over the list of `card`, cut at `room` points. Returns its width.
    pub fn show(self, ui: &Ui, pen: &Pen, card: Rect, room: f32) -> f32 {
        let (says, color) = match self {
            Self::Quiet(says) => (says, oled::DIM),
            Self::Plain(says) => (says, oled::INK),
            Self::Error(says) => (says, ui.visuals().error_fg_color),
        };
        pen.text(at(pen, card), At::Left, says, 12.0, Weight::Regular, color, room)
    }
}

/// The start of the line over the list.
pub fn at(pen: &Pen, card: Rect) -> Pos2 {
    pos2(card.left() + TEXT * pen.unit, hub::head_line(card, pen.unit))
}

/// How wide that line is.
pub fn width(pen: &Pen, card: Rect) -> f32 {
    card.width() - (TEXT + END) * pen.unit
}

/// A chip's text: the name with `key` underlined in it, or before it.
fn chip_text(pen: &Pen, name: &str, key: Option<&str>, on: bool) -> std::sync::Arc<egui::Galley> {
    let font = pen.font(CHIP_TEXT, if on { Weight::SemiBold } else { Weight::Regular });
    let color = if on { oled::GROUND } else { oled::DIM };
    let Some(key) = key else { return pen.painter.layout_no_wrap(name.into(), font, color) };
    // A letter is written as on its key; a longer name of a key as it is.
    let key = if key.chars().count() == 1 { key.to_uppercase() } else { key.into() };
    let strong = if on { oled::GROUND } else { oled::INK };
    pen.painter.layout_job(widgets::marked(&key, name, font, strong, color, true))
}

/// A chip from `left`, centred on its height: a pill with a name, `key` underlined in it (given only while that key would
/// do something); a key that is not the name's first letter is written before it. The one in use is filled (`on`). It is
/// the one look of a choice, of a button with a name and of a key hint. Returns whether it was clicked, and its width.
pub fn chip(ui: &mut Ui, pen: &Pen, left: Pos2, name: &str, key: Option<&str>, on: bool) -> (bool, f32) {
    let u = pen.unit;
    let text = chip_text(pen, name, key, on);
    let width = text.size().x + 2.0 * CHIP_PAD * u;
    let rect = Rect::from_min_size(pos2(left.x, left.y - CHIP / 2.0 * u), vec2(width, CHIP * u));
    let response = ui.interact(rect, ui.scope_id().with(("chip", name, left.x.to_bits())), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if on {
        pen.plate(rect, KEY_RADIUS, oled::INK);
    } else {
        pen.border(rect, KEY_RADIUS, if response.hovered() { oled::ACCENT } else { oled::LINE });
    }
    pen.painter.galley(pos2(rect.left() + CHIP_PAD * u, left.y - text.size().y / 2.0), text, oled::DIM);
    (response.clicked(), width)
}

/// How wide [`chip`] draws a chip.
pub fn chip_width(pen: &Pen, name: &str, key: Option<&str>, on: bool) -> f32 {
    chip_text(pen, name, key, on).size().x + 2.0 * CHIP_PAD * pen.unit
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

impl<'a, T> Chip<'a, T> {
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
}

/// How wide `chips` will be with the room between them.
pub fn chips_width<T>(pen: &Pen, chips: &[Chip<T>]) -> f32 {
    let width = |c: &Chip<T>| chip_width(pen, c.name, c.key.map(|k| k.to_string()).as_deref(), c.on);
    chips.iter().map(width).sum::<f32>() + BETWEEN * pen.unit * chips.len().saturating_sub(1) as f32
}

/// Chips from `left`, centred on its height. Returns what the one clicked picks.
pub fn chips<T: Copy>(ui: &mut Ui, pen: &Pen, left: Pos2, chips: &[Chip<T>]) -> Option<T> {
    let mut x = left.x;
    let mut picked = None;
    for c in chips {
        let key = c.key.map(|k| k.to_string());
        let (clicked, width) = chip(ui, pen, pos2(x, left.y), c.name, key.as_deref(), c.on);
        x += width + BETWEEN * pen.unit;
        if clicked {
            picked = Some(c.what);
        }
    }
    picked
}

/// [`chips`] that end where the line over the list of `card` does.
pub fn chips_end<T: Copy>(ui: &mut Ui, pen: &Pen, card: Rect, all: &[Chip<T>]) -> Option<T> {
    let left = card.right() - END * pen.unit - chips_width(pen, all);
    chips(ui, pen, pos2(left, hub::head_line(card, pen.unit)), all)
}

/// The line over the list while an item's verbs are open: its name, a muted `detail` after it (may be empty), and the
/// verbs. The name gives way to them.
pub fn verbs<T: Copy>(ui: &mut Ui, pen: &Pen, card: Rect, name: &str, detail: &str, all: &[Chip<T>]) -> Option<T> {
    let u = pen.unit;
    let start = at(pen, card);
    let room = width(pen, card);
    let detail_width = if detail.is_empty() {
        0.0
    } else {
        let font = pen.font(14.0, Weight::Regular);
        pen.painter.layout_no_wrap(detail.into(), font, oled::DIM).size().x + 8.0 * u
    };
    let left = (room - chips_width(pen, all) - detail_width - 16.0 * u).max(room * 0.2);
    let mut x = start.x + pen.text(start, At::Left, name, 14.0, Weight::Medium, oled::INK, left);
    if !detail.is_empty() {
        x += 8.0 * u;
        x += pen.text(pos2(x, start.y), At::Left, detail, 14.0, Weight::Regular, oled::DIM, room);
    }
    chips(ui, pen, pos2(x + 16.0 * u, start.y), all)
}

/// A question on the line over the list, with its two answers at the line's end: `yes`, which does it, then `no`, at the
/// very end, where the chip that asked may have been, so that a second click in place does nothing. Each answer is its
/// name and key. Returns the one clicked.
pub fn confirm(
    ui: &mut Ui,
    pen: &Pen,
    card: Rect,
    question: &str,
    yes: (&str, Option<char>),
    no: (&str, Option<char>),
) -> Option<bool> {
    let all = [Chip::new(true, yes.0).key(yes.1), Chip::new(false, no.0).key(no.1)];
    let room = width(pen, card) - chips_width(pen, &all) - 12.0 * pen.unit;
    pen.text(at(pen, card), At::Left, question, 14.0, Weight::Medium, oled::INK, room);
    chips_end(ui, pen, card, &all)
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

/// The scrolling list of a card in `room`: `len` rows, `height` points high, with the highlight of `prompt`, lit while
/// the card is `focused`. Returns the row picked.
#[allow(clippy::too_many_arguments)]
pub fn list<T>(
    ui: &mut Ui,
    room: Rect,
    salt: &str,
    prompt: &mut Prompt<T>,
    focused: bool,
    pointed: bool,
    len: usize,
    height: f32,
    row: impl FnMut(&mut Ui, usize, bool) -> Response,
) -> Option<usize> {
    let size = height / theme::metrics(ui.ctx()).row;
    let mut area = hub::list_ui(ui, room, salt);
    let lit = focused && prompt.item;
    items::list(&mut area, prompt, lit, pointed, len, size, row)
}

/// A row of such a list, `height` high at the draft's scale: clickable, with a plate behind it while `lit`. Returns where
/// it is, its response and what it is drawn with.
pub fn row(ui: &mut Ui, unit: f32, height: f32, lit: bool) -> (Rect, Response, Pen) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height * unit), Sense::click());
    let pen = Pen::new(ui, unit);
    if lit {
        pen.plate(rect, 8.0, oled::RAISE);
    }
    (rect, response.on_hover_cursor(egui::CursorIcon::PointingHand), pen)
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
    /// The control: its round button at `button`, the slider along `track` (left out where there is no room for one) and
    /// the figure ending at `figure`. Returns what a click or a drag asks for.
    pub fn show(
        self,
        ui: &mut Ui,
        pen: &Pen,
        id: Id,
        button: Pos2,
        track: Option<Rect>,
        figure: Pos2,
    ) -> Option<Change> {
        const BUTTON: f32 = 14.0;
        let Self { glyph, level, muted, mutes } = self;
        let mut asked = None;
        if !mutes {
            pen.round(button, BUTTON, glyph, !muted);
        } else if pen.toggle(ui, id.with("mute"), button, BUTTON, glyph, !muted) {
            asked = Some(Change::Mute);
        }
        let level = level?;
        if let Some(track) = track
            && let Some(level) = pen.slider(ui, id, track, level, !muted, 7.0)
        {
            asked = Some(Change::Level(level));
        }
        let reads = if muted { "Muted".into() } else { format!("{:.0}%", level * 100.0) };
        let color = if muted { oled::DIM } else { oled::INK };
        pen.text(figure, At::Right, &reads, 13.0, Weight::Regular, color, 48.0 * pen.unit);
        asked
    }
}

/// The colour of a battery's figures: the error's once it is `low`.
pub(crate) fn battery_color(low: bool, otherwise: egui::Color32) -> egui::Color32 {
    if low { password::ERROR } else { otherwise }
}
