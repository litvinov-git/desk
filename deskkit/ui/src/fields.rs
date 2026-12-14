//! Inline fields: a list of rows, each a name and its value, edited where it stands. A text is typed into its own row (a
//! secret one as dots), a choice is stepped through, a switch flipped; rows that only tell something, headings and
//! buttons sit among them. The highlight, its moves, the scrolling and the pointer are the desktop's (`items::list`).
//!
//! The app builds the rows from what it has each time and gets back what was changed ([`Change`], by the row's place). Only
//! the highlight and the text being typed are kept here.

use crate::{
    hub::{self, At, Pen},
    input::{self, arrow},
    items,
    keys::Keymap,
    nav::{Direction, Nav},
    prompt::Prompt,
    routing::{self, Command},
    theme::{self, oled},
};
use egui::{Event, Key, Rect, Sense, Ui, pos2, vec2};
use fastframe_fonts::Weight;

/// The height of a row at the draft's scale.
pub const ROW: f32 = 32.0;

/// Text that is not to be read back: it is never printed, and its memory is overwritten when it is dropped. (The events
/// it was typed with are egui's and are not.)
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: String) -> Self {
        Self(text)
    }

    /// What it holds, for who has to pass it on.
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        let mut bytes = std::mem::take(&mut self.0).into_bytes();
        bytes.fill(0);
        std::hint::black_box(&bytes);
    }
}

/// What a row holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// Typed in place; `hint` is shown while it is empty.
    Text { text: String, hint: &'static str },
    /// Typed in place as dots. `typed` characters wait to be saved; else `saved` says that one is stored.
    Secret { typed: usize, saved: bool, hint: &'static str },
    /// One of `options`, stepped through with Enter, a click or left and right.
    Choice { options: Vec<String>, at: usize },
    /// On or off.
    Switch(bool),
    /// Only told.
    Info(String),
    /// Something to do: Enter or a click presses it. The text is told beside it.
    Button(String),
    /// The name of the rows under it; the highlight passes it.
    Heading,
}

/// One row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub value: Value,
    /// What it holds will not do: its name says so.
    pub wrong: bool,
}

impl Row {
    pub fn new(name: impl Into<String>, value: Value) -> Self {
        Self { name: name.into(), value, wrong: false }
    }
}

/// What was done to the row at a place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Text(usize, String),
    /// What was typed of a secret; empty to leave it as it was.
    Secret(usize, Secret),
    Choice(usize, usize),
    Switch(usize, bool),
    Press(usize),
}

/// The text being typed into a row.
struct Editing {
    at: usize,
    text: String,
    /// In bytes, at a character's start.
    cursor: usize,
    secret: bool,
}

impl Drop for Editing {
    fn drop(&mut self) {
        if self.secret {
            drop(Secret::new(std::mem::take(&mut self.text)));
        }
    }
}

/// The highlight and the field being typed into.
pub struct Fields {
    pub prompt: Prompt,
    editing: Option<Editing>,
}

impl Default for Fields {
    fn default() -> Self {
        let mut prompt = Prompt::lit();
        prompt.top = true;
        Self { prompt, editing: None }
    }
}

impl Fields {
    /// A field is being typed into: every key is its.
    pub fn typing(&self) -> bool {
        self.editing.is_some()
    }

    /// Drops what is being typed.
    pub fn cancel(&mut self) {
        self.editing = None;
    }

    /// A key while the rows have the keys. Returns what it changed, and whether the keybinds list was asked for.
    pub fn event(&mut self, event: &Event, keys: &Keymap, rows: &[Row]) -> (Option<Change>, bool) {
        if self.editing.is_some() {
            return (self.type_into(event, rows), false);
        }
        self.settle(rows, true);
        // Left and right step a choice, with the arrows as with the motion keys.
        for (way, step) in [(Direction::Left, -1), (Direction::Right, 1)] {
            if input::plain(event, arrow(way)) {
                return (self.step_value(rows, step), false);
            }
        }
        match routing::command(keys, event, Some(&self.prompt)) {
            Command::Move(Nav::Enter) => {
                // With no highlight, Enter only brings it back.
                if self.prompt.bring_back() {
                    return (None, false);
                }
                return (self.activate(rows), false);
            }
            Command::Move(Nav::Move(way)) => {
                if self.prompt.bring_back() {
                    return (None, false);
                }
                match way {
                    Direction::Up => self.go(rows, false),
                    Direction::Down => self.go(rows, true),
                    Direction::Left => return (self.step_value(rows, -1), false),
                    Direction::Right => return (self.step_value(rows, 1), false),
                }
            }
            Command::Help => return (None, true),
            Command::Leave => self.prompt.item = false,
            _ => {}
        }
        (None, false)
    }

    /// Moves the highlight a row, past headings; stays where there is none further.
    fn go(&mut self, rows: &[Row], down: bool) {
        let mut at = self.prompt.selected;
        loop {
            at = match if down { at.checked_add(1) } else { at.checked_sub(1) } {
                Some(next) if next < rows.len() => next,
                _ => break,
            };
            if rows[at].value != Value::Heading {
                self.prompt.selected = at;
                break;
            }
        }
        self.prompt.reveal = true;
    }

    /// Keeps the highlight on a row that can have it.
    fn settle(&mut self, rows: &[Row], forward: bool) {
        self.prompt.selected = self.prompt.selected.min(rows.len().saturating_sub(1));
        if rows.get(self.prompt.selected).is_some_and(|r| r.value == Value::Heading) {
            self.go(rows, forward);
            if rows.get(self.prompt.selected).is_some_and(|r| r.value == Value::Heading) {
                self.go(rows, !forward);
            }
        }
    }

    fn step_value(&mut self, rows: &[Row], step: isize) -> Option<Change> {
        if !self.prompt.item {
            self.prompt.item = true;
            return None;
        }
        let at = self.prompt.selected;
        match &rows.get(at)?.value {
            Value::Choice { options, at: current } if !options.is_empty() => {
                let next = (*current as isize + step).rem_euclid(options.len() as isize) as usize;
                Some(Change::Choice(at, next))
            }
            Value::Switch(on) => Some(Change::Switch(at, !on)),
            _ => None,
        }
    }

    /// Enter or a click on the highlighted row.
    fn activate(&mut self, rows: &[Row]) -> Option<Change> {
        let at = self.prompt.selected;
        match &rows.get(at)?.value {
            Value::Text { text, .. } => {
                self.editing = Some(Editing { at, text: text.clone(), cursor: text.len(), secret: false });
                None
            }
            Value::Secret { .. } => {
                // Reserved, so that growing leaves no copies behind for a password of any usual length.
                self.editing = Some(Editing { at, text: String::with_capacity(128), cursor: 0, secret: true });
                None
            }
            Value::Choice { .. } => self.step_value(rows, 1),
            Value::Switch(on) => Some(Change::Switch(at, !on)),
            Value::Button(_) => Some(Change::Press(at)),
            Value::Info(_) | Value::Heading => None,
        }
    }

    /// Ends the typing and says what came of it.
    pub fn commit(&mut self, rows: &[Row]) -> Option<Change> {
        let mut editing = self.editing.take()?;
        let at = editing.at;
        let text = std::mem::take(&mut editing.text);
        match &rows.get(at)?.value {
            Value::Secret { .. } => Some(Change::Secret(at, Secret::new(text))),
            Value::Text { text: old, .. } if *old != text => Some(Change::Text(at, text)),
            _ => None,
        }
    }

    fn type_into(&mut self, event: &Event, rows: &[Row]) -> Option<Change> {
        if input::plain(event, Key::Escape) {
            self.cancel();
            return None;
        }
        if input::plain(event, Key::Enter) {
            return self.commit(rows);
        }
        for (key, down) in [(Key::ArrowUp, false), (Key::ArrowDown, true)] {
            if input::plain(event, key) {
                let change = self.commit(rows);
                self.go(rows, down);
                return change;
            }
        }
        let editing = self.editing.as_mut()?;
        let Editing { text, cursor, .. } = editing;
        let before = |text: &str, at: usize| text[..at].chars().next_back().map_or(0, char::len_utf8);
        let after = |text: &str, at: usize| text[at..].chars().next().map_or(0, char::len_utf8);
        match event {
            Event::Text(typed) | Event::Paste(typed) => {
                let typed: String = typed.chars().filter(|c| !c.is_control()).collect();
                text.insert_str(*cursor, &typed);
                *cursor += typed.len();
            }
            Event::Key { key, pressed: true, modifiers, .. } => {
                let all = modifiers.ctrl || modifiers.command;
                match key {
                    Key::Backspace if all => {
                        text.drain(..*cursor);
                        *cursor = 0;
                    }
                    Key::Backspace => {
                        let n = before(text, *cursor);
                        *cursor -= n;
                        text.drain(*cursor..*cursor + n);
                    }
                    Key::Delete => {
                        let n = after(text, *cursor);
                        text.drain(*cursor..*cursor + n);
                    }
                    Key::ArrowLeft => *cursor -= before(text, *cursor),
                    Key::ArrowRight => *cursor += after(text, *cursor),
                    Key::Home => *cursor = 0,
                    Key::End => *cursor = text.len(),
                    _ => {}
                }
            }
            _ => {}
        }
        None
    }

    /// Draws the rows in `room`, the draft's unit being `unit` points. Returns what a click changed.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        room: Rect,
        unit: f32,
        salt: &str,
        focused: bool,
        pointed: bool,
        rows: &[Row],
    ) -> Option<Change> {
        self.settle(rows, true);
        let size = ROW * unit / theme::metrics(ui.ctx()).row;
        let mut list = hub::list_ui(ui, room, salt);
        let lit = focused && self.prompt.item;
        let typing = self.editing.is_some();
        let editing = &self.editing;
        // The pointer does not take the highlight from a field being typed into.
        let pointed = pointed && !typing;
        let before = self.prompt.selected;
        let picked = items::list(&mut list, &mut self.prompt, lit, pointed, rows.len(), size, |ui, i, lit| {
            let edited = editing.as_ref().filter(|e| e.at == i);
            draw(ui, unit, lit, &rows[i], edited)
        });
        if self.prompt.selected != before && rows.get(self.prompt.selected).is_some_and(|r| r.value == Value::Heading) {
            self.prompt.selected = before;
        }
        // Enter is taken in `event`: what is picked here was clicked.
        let at = picked?;
        ui.ctx().request_repaint();
        if self.editing.as_ref().is_some_and(|e| e.at == at) {
            return None;
        }
        let committed = self.commit(rows);
        self.prompt.selected = at;
        // One change a frame: a click away from a field only keeps what was typed.
        committed.or_else(|| self.activate(rows))
    }
}

fn draw(ui: &mut Ui, unit: f32, lit: bool, row: &Row, editing: Option<&Editing>) -> egui::Response {
    let heading = row.value == Value::Heading;
    let sense = if heading { Sense::hover() } else { Sense::click() };
    let (rect, mut response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW * unit), sense);
    let pen = Pen::new(ui, unit);
    let y = rect.center().y;
    let left = rect.left() + 12.0 * unit;
    let right = rect.right() - 12.0 * unit;
    if heading {
        let low = rect.bottom() - 10.0 * unit;
        let name = row.name.to_uppercase();
        let width = pen.text(pos2(left, low), At::Left, &name, 11.0, Weight::SemiBold, oled::DIM, right - left);
        let from = left + width + 10.0 * unit;
        if from < right {
            pen.line(pos2(from, low), pos2(right, low));
        }
        // Not to be highlighted by the pointer.
        return ui.interact(Rect::NOTHING, response.id.with("heading"), Sense::hover());
    }
    if lit || editing.is_some() {
        pen.plate(rect, 8.0, oled::RAISE);
    }
    if !matches!(row.value, Value::Info(_)) {
        response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    let split = rect.left() + (rect.width() * 0.36).min(200.0 * unit);
    let (color, weight) = match &row.value {
        _ if row.wrong => (ui.visuals().error_fg_color, Weight::Regular),
        Value::Button(_) => (oled::INK, Weight::Medium),
        _ => (oled::DIM, Weight::Regular),
    };
    pen.text(pos2(left, y), At::Left, &row.name, 13.0, weight, color, split - left - 8.0 * unit);
    let room = right - split;
    let text = |s: &str, color| {
        pen.text(pos2(split, y), At::Left, s, 14.0, Weight::Regular, color, room);
    };
    if let Some(editing) = editing {
        edit_box(&pen, Rect::from_min_max(pos2(split - 8.0 * unit, rect.top()), rect.max), editing);
        return response;
    }
    match &row.value {
        Value::Text { text: value, hint } if value.is_empty() => text(hint, oled::DIM),
        Value::Text { text: value, .. } => text(value, oled::INK),
        Value::Secret { typed: 0, saved: true, .. } => text("••••••••  saved", oled::DIM),
        Value::Secret { typed: 0, hint, .. } => text(hint, oled::DIM),
        Value::Secret { typed, .. } => text(&"•".repeat((*typed).min(32)), oled::INK),
        Value::Choice { options, at } => {
            let chosen = options.get(*at).map_or("", String::as_str);
            let width =
                pen.text(pos2(split, y), At::Left, chosen, 14.0, Weight::Regular, oled::INK, room - 40.0 * unit);
            if lit {
                let after = pos2(split + width + 12.0 * unit, y);
                pen.text(after, At::Left, "‹ ›", 14.0, Weight::Regular, oled::DIM, room);
            }
        }
        Value::Switch(on) => {
            let track = Rect::from_min_size(pos2(split, y - 8.0 * unit), vec2(30.0, 16.0) * unit);
            switch(&pen, track, *on);
        }
        Value::Info(value) => text(value, oled::SOFT),
        Value::Button(note) => text(note, oled::DIM),
        Value::Heading => {}
    }
    response
}

/// A switch in `track`: filled with its knob at the right when on.
pub(crate) fn switch(pen: &Pen, track: Rect, on: bool) {
    let u = pen.unit;
    if on {
        pen.plate(track, 8.0, oled::INK);
    } else {
        pen.border(track, 8.0, oled::LINE);
    }
    let x = if on { track.right() - 8.0 * u } else { track.left() + 8.0 * u };
    let knob = Rect::from_center_size(pos2(x, track.center().y), vec2(10.0, 10.0) * u);
    pen.plate(knob, 5.0, if on { oled::GROUND } else { oled::DIM });
}

/// The box a text is typed in, with its caret. Text longer than the box runs out at its left.
fn edit_box(pen: &Pen, rect: Rect, editing: &Editing) {
    let u = pen.unit;
    let rect = rect.shrink2(vec2(0.0, 2.0 * u));
    pen.plate(rect, 8.0, oled::GROUND);
    pen.border(rect, 8.0, oled::ACCENT);
    let inner = rect.shrink2(vec2(8.0 * u, 0.0));
    let shown = |s: &str| if editing.secret { "•".repeat(s.chars().count()) } else { s.to_string() };
    let font = pen.font(14.0, Weight::Regular);
    let width = |s: String| pen.painter.layout_no_wrap(s, font.clone(), oled::INK).size().x;
    let caret = width(shown(&editing.text[..editing.cursor]));
    let shift = (caret - inner.width() + 2.0).max(0.0);
    let painter = pen.painter.with_clip_rect(inner.expand(1.0).intersect(pen.painter.clip_rect()));
    let galley = painter.layout_no_wrap(shown(&editing.text), font.clone(), oled::INK);
    let at = pos2(inner.left() - shift, inner.center().y - galley.size().y / 2.0);
    painter.galley(at, galley, oled::INK);
    let x = inner.left() + caret - shift + 0.5;
    painter.line_segment(
        [pos2(x, inner.center().y - 8.0 * u), pos2(x, inner.center().y + 8.0 * u)],
        egui::Stroke::new(1.0, oled::INK),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key) -> Event {
        Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: Default::default() }
    }

    fn rows() -> Vec<Row> {
        vec![
            Row::new("General", Value::Heading),
            Row::new("Name", Value::Text { text: "home".into(), hint: "" }),
            Row::new("Password", Value::Secret { typed: 0, saved: true, hint: "" }),
            Row::new("Address", Value::Heading),
            Row::new("Method", Value::Choice { options: vec!["auto".into(), "manual".into()], at: 0 }),
            Row::new("Hidden", Value::Switch(false)),
        ]
    }

    fn send(fields: &mut Fields, events: impl IntoIterator<Item = Event>) -> Option<Change> {
        let rows = rows();
        let mut change = None;
        for event in events {
            change = fields.event(&event, &Keymap::default(), &rows).0.or(change);
        }
        change
    }

    #[test]
    fn the_highlight_passes_headings_and_stops_at_the_ends() {
        let mut f = Fields::default();
        send(&mut f, []);
        f.settle(&rows(), true);
        assert_eq!(f.prompt.selected, 1);
        let mut at = |key| {
            send(&mut f, [press(key)]);
            f.prompt.selected
        };
        assert_eq!([Key::I, Key::K, Key::K, Key::ArrowDown, Key::K, Key::I].map(&mut at), [1, 2, 4, 5, 5, 4]);
    }

    #[test]
    fn a_text_is_typed_in_its_row_and_taken_with_enter() {
        let mut f = Fields::default();
        send(&mut f, [press(Key::Enter)]);
        assert!(f.typing());
        // Letters that are binds type, and the cursor moves through what is there.
        let typed = [
            Event::Text("jk s".into()),
            press(Key::Home),
            Event::Text("é".into()),
            press(Key::ArrowRight),
            press(Key::Delete),
            press(Key::End),
            press(Key::Backspace),
        ];
        assert_eq!(send(&mut f, typed), None);
        assert_eq!(send(&mut f, [press(Key::Enter)]), Some(Change::Text(1, "éhmejk ".into())));
        assert!(!f.typing());
        // Esc leaves it as it was.
        assert_eq!(send(&mut f, [press(Key::Enter), Event::Text("x".into()), press(Key::Escape)]), None);
        assert!(!f.typing());
    }

    #[test]
    fn a_secret_starts_empty_and_is_never_printed() {
        let mut f = Fields::default();
        send(&mut f, [press(Key::K), press(Key::Enter), Event::Text("hunter22".into())]);
        let change = send(&mut f, [press(Key::ArrowDown)]).unwrap();
        assert_eq!(change, Change::Secret(2, Secret::new("hunter22".into())));
        assert!(!format!("{change:?}").contains("hunter"));
        assert_eq!(f.prompt.selected, 4, "the arrow takes it and goes on");
    }

    #[test]
    fn choices_and_switches_are_stepped() {
        let mut f = Fields::default();
        send(&mut f, [press(Key::K), press(Key::K)]);
        assert_eq!(send(&mut f, [press(Key::Enter)]), Some(Change::Choice(4, 1)));
        assert_eq!(send(&mut f, [press(Key::ArrowLeft)]), Some(Change::Choice(4, 1)));
        assert_eq!(send(&mut f, [press(Key::L)]), Some(Change::Choice(4, 1)));
        send(&mut f, [press(Key::K)]);
        assert_eq!(send(&mut f, [press(Key::Enter)]), Some(Change::Switch(5, true)));
    }
}
