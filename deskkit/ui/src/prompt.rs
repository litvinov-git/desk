//! The highlight model every list and grid shares: the search field and the sort list, drawn in place above the items and
//! driven by single keys (the field only while it is in use: [`Prompt::field_shown`]), and the highlighted item with the moves, Enter and the pointer that change it. One highlight
//! serves the keys and the pointer, drawn as hover. A page holds a `Prompt<T>`, where `T` is what its options are asked
//! for (the app's own type for "this item").

use crate::{
    input::{self as keyboard, Pressed},
    widgets::{Entry, field, guide},
};
use crate::{keys::Keymap, nav::Nav, search::fuzzy};
use egui::{Align, Event, Id, Key, Rect, Response, Stroke, Ui, vec2};
use fastframe_ui::{Input, VirtualList};

/// Which prompt is open above the list.
#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    /// Neither: the keys move and act.
    Idle,
    /// The search field is open and takes the typed characters.
    Search,
    /// The sort guide is open and takes one letter.
    Sort,
}

/// The sort letter that inverts (reverses) the current order, on either page.
pub const INVERT: char = 'i';

/// What an event did that its page has to carry out.
pub enum Out {
    /// Nothing: the prompt dealt with it, or it was not for the prompt.
    None,
    /// A letter in the sort list.
    Sort(char),
}

/// The state every page shares: which prompt is open, the search text, the highlighted item and the moves waiting.
pub struct Prompt<T = ()> {
    pub mode: Mode,
    pub query: String,
    /// The search field has just opened and takes the keyboard next frame.
    focus: bool,
    /// The open search field has the keyboard. Esc or a click elsewhere takes it away; the search stays.
    typing: bool,
    /// The search was opened for the field to be seen: by its key, or by the first letter typed. Without it (a search
    /// that is typed into from the start, `type_at_once`) the field stays hidden until it holds something.
    opened: bool,
    /// The highlighted item (while searching, 0 is the best match).
    pub selected: usize,
    /// Whether the page has a highlighted item at all: Esc drops it, a move key or the search brings one back.
    pub item: bool,
    /// The moves not applied yet, as (columns, rows).
    steps: (i32, i32),
    /// Enter was pressed and the page has not played the item yet.
    enter: bool,
    /// The list changed under the highlight (a new search): scroll back to the top.
    pub top: bool,
    /// Scroll the highlight into view this frame.
    pub reveal: bool,
    /// The options key was pressed: the page says which item they are for on its next frame.
    want_options: bool,
    /// The item the options were asked for, to be taken by the app.
    target: Option<T>,
}

impl<T> Default for Prompt<T> {
    /// Nothing open, the highlight on the first item.
    fn default() -> Self {
        Self {
            mode: Mode::Idle,
            query: String::new(),
            focus: false,
            typing: false,
            opened: false,
            selected: 0,
            item: false,
            steps: (0, 0),
            enter: false,
            top: false,
            reveal: false,
            want_options: false,
            target: None,
        }
    }
}

impl<T> Prompt<T> {
    /// A prompt whose page starts with its first item highlighted (the default has no highlight until a key brings one).
    pub fn lit() -> Self {
        Self { item: true, ..Self::default() }
    }

    /// The search field or the sort list takes the typed characters.
    pub fn prompting(&self) -> bool {
        self.mode == Mode::Sort || self.takes_text()
    }

    /// Nothing is open: Escape has only the highlight left to drop.
    pub fn idle(&self) -> bool {
        self.mode == Mode::Idle
    }

    /// The search field has the keyboard.
    pub fn takes_text(&self) -> bool {
        self.mode == Mode::Search && self.typing
    }

    /// A move key brings the highlight back first: gives the page one if it has none and says whether it had none. The
    /// app then decides whether that is all the key does (Enter, in the usual case).
    pub fn bring_back(&mut self) -> bool {
        !std::mem::replace(&mut self.item, true)
    }

    /// The highlight goes with its item when a new list orders them differently: `chosen` is what it was on, and
    /// `position` finds that in the list as it is now. A highlight sent to the top is on nothing in particular.
    pub fn keep_on<K>(&mut self, chosen: &mut Option<K>, position: impl FnOnce(&K) -> Option<usize>) {
        if self.top {
            *chosen = None;
        }
        if let Some(at) = chosen.as_ref().and_then(position)
            && at != self.selected
        {
            (self.selected, self.reveal) = (at, true);
        }
    }

    /// A move that is meant for the highlight: recorded unless the sort list is open, which takes letters only.
    pub fn go(&mut self, nav: Nav) {
        if self.mode != Mode::Sort {
            self.nav(nav);
        }
    }

    /// Records a move or Enter; the page applies them in `frame`.
    pub fn nav(&mut self, nav: Nav) {
        match nav {
            Nav::Move(direction) => {
                let (columns, rows) = direction.step();
                (self.steps.0, self.steps.1) = (self.steps.0 + columns, self.steps.1 + rows);
            }
            Nav::Enter => self.enter = true,
        }
    }

    /// The pointer moving over item `i` highlights it, as a move key would. Only when it moves, so a list scrolled by
    /// the keys under a resting pointer keeps the keys' highlight.
    pub fn point(&mut self, pointed: bool, over: &Response, i: usize) {
        if pointed && over.hovered() && (self.selected, self.item) != (i, true) {
            (self.selected, self.item) = (i, true);
            over.ctx.request_repaint();
        }
    }

    /// Asks for the options of the highlighted item (or, with nothing highlighted, the playing one).
    pub fn ask_options(&mut self) {
        self.want_options = true;
    }

    /// Answers an options request: the highlighted item's when the page has the keyboard, else the playing one's.
    pub fn answer_options(
        &mut self,
        focused: bool,
        highlighted: impl FnOnce() -> Option<T>,
        playing: impl FnOnce() -> Option<T>,
    ) {
        if std::mem::take(&mut self.want_options) {
            self.target = if focused { highlighted() } else { playing() };
        }
    }

    /// The item the options were asked for, once its page has found it.
    pub fn take_target(&mut self) -> Option<T> {
        self.target.take()
    }

    /// The keys that open and close the prompts. Sort letters go back to the page.
    pub fn handle(&mut self, event: &Event, keys: &Keymap) -> Out {
        let pressed = |k: Key| keyboard::plain(event, k);
        match self.mode {
            Mode::Idle if keys.search.pressed(event) => self.open_search(),
            Mode::Search if !self.typing && keys.search.pressed(event) => self.open_search(),
            Mode::Idle if keys.sort.pressed(event) => self.mode = Mode::Sort,
            // Sorting takes over from a search that was left: its matches are in their own order, best first.
            Mode::Search if !self.typing && keys.sort.pressed(event) => {
                self.close_search();
                self.mode = Mode::Sort;
            }
            // The first Escape leaves the field, the second closes the search. With nothing typed, one closes it.
            Mode::Search if pressed(Key::Escape) && self.typing && self.searching() => self.typing = false,
            Mode::Search if pressed(Key::Escape) => self.close_search(),
            Mode::Sort if pressed(Key::Escape) || keys.sort.pressed(event) => self.mode = Mode::Idle,
            // The search takes over from the sort list.
            Mode::Sort if keys.search.pressed(event) => self.open_search(),
            Mode::Sort => return keyboard::typed(event).map_or(Out::None, Out::Sort),
            _ => {}
        }
        Out::None
    }

    /// Opens the search, or goes back to typing in it: its field is shown.
    pub fn open_search(&mut self) {
        (self.mode, self.typing, self.focus, self.opened) = (Mode::Search, true, true, true);
    }

    /// The search is typed into at once, as a launcher's is, but its field is not shown until it takes input: the first
    /// character typed shows it (`search_box`), and so does the search key. Closing the search ends this.
    pub fn type_at_once(&mut self) {
        (self.mode, self.typing, self.focus) = (Mode::Search, true, true);
    }

    /// The search field is to be drawn: it is open and has the keyboard or holds a text. Hidden otherwise (not opened
    /// yet, closed, or left empty), and then it takes no room.
    pub fn field_shown(&self) -> bool {
        self.mode == Mode::Search && (!self.query.is_empty() || self.typing && self.opened)
    }

    /// Stops typing in the search, which stays.
    pub fn leave_field(&mut self) {
        self.typing = false;
    }

    /// Closes the search and shows everything again from the top.
    pub fn close_search(&mut self) {
        self.query.clear();
        (self.mode, self.typing, self.opened) = (Mode::Idle, false, false);
        self.selected = 0;
        self.top = true;
    }

    /// A sort letter was used: the list closes and the highlight starts from the top.
    pub fn done_sorting(&mut self) {
        self.mode = Mode::Idle;
        self.selected = 0;
        self.top = true;
    }

    /// Keeps `typing` and the field's keyboard focus in step. A page without the focus lets go of the keyboard and
    /// takes it back later; on the focused page a click into or out of the field decides.
    fn follow(&mut self, field: &Response, focused: bool) {
        // Not `has_focus()`, which is also false while the window is in the background: asking for the keyboard again
        // then would redraw without end.
        let has_keyboard = field.ctx.memory(|memory| memory.has_focus(field.id));
        if !focused {
            if has_keyboard {
                field.surrender_focus();
            }
        } else if field.gained_focus() {
            self.typing = true;
        } else if field.lost_focus() {
            self.typing = false;
        } else if self.typing && !has_keyboard {
            self.focus = true;
            field.ctx.request_repaint();
        }
    }

    /// The search field or the sort guide, whichever is open, above the list; nothing, and no room, while neither is
    /// (`field_shown`). Returns the letter of the sort entry that was clicked, so a click does what its key does.
    pub fn controls(&mut self, ui: &mut Ui, salt: &str, sorts: &[Entry], focused: bool) -> Option<char> {
        match self.mode {
            Mode::Idle => None,
            Mode::Search => {
                let id = Id::unique(("search", salt));
                if !self.field_shown() {
                    // A search typed into at once takes its first letter before it is seen.
                    if self.typing {
                        let font = egui::TextStyle::Body.resolve(ui.style());
                        let room = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 0.0));
                        self.search_box(ui, salt, room, font, "", focused);
                        if self.field_shown() {
                            ui.ctx().request_repaint();
                        }
                    }
                    return None;
                }
                let shown = field(ui, Input::search(&mut self.query).clear_on_escape(false), id, &mut self.focus);
                self.follow(&shown, focused);
                if shown.changed() {
                    self.selected = 0;
                    self.top = true;
                }
                ui.add_space(4.0);
                None
            }
            Mode::Sort => {
                let chosen = guide(ui, sorts, true);
                ui.add_space(4.0);
                chosen.and_then(|n| sorts[n].0.chars().next())
            }
        }
    }

    /// The search as a box in `rect`, with `hint` in it while empty: `controls`' field for a page that draws its own box
    /// around it. Nothing is drawn while the field is not shown (`field_shown`), but a search that is typed into takes
    /// the keyboard all the same, unseen, so that its first letter reaches it; the page draws its plate when this has
    /// returned and the field is shown. Returns whether it is.
    pub fn search_box(
        &mut self,
        ui: &mut Ui,
        salt: &str,
        rect: Rect,
        font: egui::FontId,
        hint: &str,
        focused: bool,
    ) -> bool {
        // Text on its way to the field: it is shown from this frame on, before its first letter is drawn.
        let coming = || ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Text(t) if !t.is_empty())));
        if self.mode == Mode::Search && self.typing && focused && !self.opened && coming() {
            self.opened = true;
        }
        if !self.query.is_empty() {
            self.opened = true;
        }
        let seen = self.field_shown();
        if !seen && !(self.mode == Mode::Search && self.typing) {
            return false;
        }
        let id = Id::unique(("search", salt));
        let hint =
            egui::RichText::new(if seen { hint } else { "" }).font(font.clone()).color(ui.visuals().weak_text_color());
        let edit = egui::TextEdit::singleline(&mut self.query)
            .id(id)
            .font(font)
            .hint_text(hint)
            .frame(egui::Frame::NONE)
            .align(egui::Align2::LEFT_CENTER)
            .desired_width(rect.width());
        let shown = if seen {
            ui.put(rect, edit)
        } else {
            // Without a cursor, in a corner of the card where nothing is.
            ui.scope(|ui| {
                ui.visuals_mut().text_cursor.stroke = Stroke::NONE;
                ui.put(Rect::from_min_size(rect.min, vec2(rect.width(), 1.0)), edit)
            })
            .inner
        };
        // Not after the search was closed again before its box was drawn, and not while another region has the keys:
        // the request waits, or the field there would lose the keyboard.
        if focused && std::mem::take(&mut self.focus) && self.takes_text() {
            shown.request_focus();
        }
        if shown.gained_focus() {
            (self.mode, self.typing) = (Mode::Search, true);
        }
        if self.mode == Mode::Search {
            self.follow(&shown, focused);
        }
        // A field that is left lets go of the keyboard.
        if !self.takes_text() && shown.has_focus() && !shown.gained_focus() {
            shown.surrender_focus();
        }
        if shown.changed() {
            self.selected = 0;
            self.top = true;
        }
        if !self.query.is_empty() {
            self.opened = true;
        }
        self.field_shown()
    }

    /// There is a search text to filter by.
    pub fn searching(&self) -> bool {
        !self.query.trim().is_empty()
    }

    /// The indices of the items the search matches, best first; `None` while there is nothing to search for.
    pub fn matches<S: AsRef<str>>(&self, items: impl Iterator<Item = S>) -> Option<Vec<usize>> {
        self.searching().then(|| fuzzy(items, &self.query))
    }

    /// The item to mark: the highlighted one, if the page shows its highlight (`focused`) and is not being sorted.
    pub fn highlighted(&self, focused: bool) -> Option<usize> {
        (focused && self.mode != Mode::Sort).then_some(self.selected)
    }

    /// Applies the moves that came in since the last frame to a list of `len` items in rows of `cols`.
    /// Returns whether the highlight must be scrolled into view.
    fn step(&mut self, len: usize, cols: usize) -> bool {
        let steps = std::mem::take(&mut self.steps);
        let moved = steps != (0, 0) && len > 0;
        if moved {
            let step = steps.0 as i64 + steps.1 as i64 * cols as i64;
            self.selected = (self.selected as i64 + step).clamp(0, len as i64 - 1) as usize;
        }
        self.selected = self.selected.min(len.saturating_sub(1));
        moved || std::mem::take(&mut self.reveal) || self.top
    }

    /// The keyboard's asks of a list of `len` items in rows of `cols` for this frame: the highlight after the moves,
    /// whether Enter was pressed, and where to scroll.
    pub fn frame(&mut self, len: usize, cols: usize) -> Frame {
        let reveal = self.step(len, cols);
        Frame {
            selected: self.selected,
            enter: std::mem::take(&mut self.enter),
            top: std::mem::take(&mut self.top),
            reveal,
        }
    }

    /// An item was played (Enter or a click): a search closes (and the page stops drawing this frame). Returns whether it did.
    pub fn close_after_play(&mut self) -> bool {
        let searching = self.mode == Mode::Search;
        if searching {
            self.close_search();
        }
        searching
    }
}

/// What the keyboard asks of a list this frame (see `Prompt::frame`).
pub struct Frame {
    /// The highlighted item, after this frame's moves.
    pub selected: usize,
    /// Play it.
    pub enter: bool,
    /// Scroll back to the first item.
    top: bool,
    /// Scroll the highlighted item into view.
    reveal: bool,
}

impl Frame {
    /// The list, scrolled where the keyboard asks: to the top after a new search, to the highlight after a move.
    pub fn scroll<'a>(&self, list: VirtualList<'a>) -> VirtualList<'a> {
        if self.top {
            list.scroll_to(0, Some(Align::Min))
        } else if self.reveal {
            list.scroll_to(self.selected, None)
        } else {
            list
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One frame as the app runs it: the keys first, then the field.
    fn frame(ctx: &egui::Context, prompt: &mut Prompt, events: Vec<Event>, focused: bool, window: bool) {
        let input = egui::RawInput { events, focused: window, ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| {
            for event in ui.input(|i| i.events.clone()) {
                prompt.handle(&event, &Keymap::default());
            }
            prompt.controls(ui, "test", &[], focused);
        });
        output.textures_delta.clear();
    }

    /// A key going down, and the text it types.
    fn press(key: Key, text: &str) -> Vec<Event> {
        let modifiers = egui::Modifiers::NONE;
        let down = Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers };
        let up = Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers };
        let typed = (!text.is_empty()).then(|| Event::Text(text.into()));
        [Some(down), typed, Some(up)].into_iter().flatten().collect()
    }

    #[test]
    fn the_field_is_shown_only_while_it_is_in_use() {
        let (ctx, mut prompt) = (egui::Context::default(), Prompt::default());
        let run = |prompt: &mut Prompt, events| frame(&ctx, prompt, events, true, true);
        assert!(!prompt.field_shown());
        // Typed into at once: it takes the letters, hidden, and shows with the first.
        prompt.type_at_once();
        run(&mut prompt, Vec::new());
        run(&mut prompt, Vec::new());
        assert!(prompt.takes_text() && !prompt.field_shown());
        run(&mut prompt, press(Key::A, "a"));
        assert!((prompt.query.as_str(), prompt.field_shown()) == ("a", true));
        // Left, it stays while it holds a text; closed, it is gone.
        run(&mut prompt, press(Key::Escape, ""));
        assert!(!prompt.takes_text() && prompt.field_shown());
        run(&mut prompt, press(Key::Escape, ""));
        assert!(prompt.idle() && !prompt.field_shown());
        // Its key opens it empty, and shown.
        run(&mut prompt, press(Key::F, "f"));
        assert!(prompt.field_shown() && prompt.query.is_empty());
        // Left empty, with nothing in it and nothing typed, it is hidden again.
        prompt.leave_field();
        assert!(!prompt.field_shown());
    }

    #[test]
    fn escape_leaves_the_field_and_then_closes_the_search() {
        // The window in front, and in the background.
        for window in [true, false] {
            two_steps(window);
        }
    }

    fn two_steps(window: bool) {
        let (ctx, mut prompt) = (egui::Context::default(), Prompt::default());
        let send = |prompt: &mut Prompt, events, focused| {
            frame(&ctx, prompt, events, focused, window);
            frame(&ctx, prompt, Vec::new(), focused, window);
            assert!(!prompt.focus, "asks for the keyboard frame after frame");
        };
        send(&mut prompt, press(Key::F, "f"), true);
        send(&mut prompt, press(Key::A, "a"), true);
        assert!(prompt.takes_text());
        assert_eq!(prompt.query, "a");
        // Another page has the keyboard for a while: nothing types here, and typing resumes after.
        send(&mut prompt, Vec::new(), false);
        send(&mut prompt, press(Key::B, "b"), false);
        send(&mut prompt, Vec::new(), true);
        send(&mut prompt, press(Key::C, "c"), true);
        assert_eq!(prompt.query, "ac");
        send(&mut prompt, press(Key::Escape, ""), true);
        assert_eq!((prompt.takes_text(), prompt.idle(), prompt.query.as_str()), (false, false, "ac"));
        send(&mut prompt, press(Key::D, "d"), true);
        assert_eq!(prompt.query, "ac");
        // The search key goes back into the field without typing itself.
        send(&mut prompt, press(Key::F, "f"), true);
        send(&mut prompt, press(Key::E, "e"), true);
        assert_eq!(prompt.query, "ace");
        send(&mut prompt, press(Key::Escape, ""), true);
        send(&mut prompt, press(Key::Escape, ""), true);
        assert!(prompt.idle() && prompt.query.is_empty());
        // With nothing typed, one Escape closes the search.
        send(&mut prompt, press(Key::F, "f"), true);
        send(&mut prompt, press(Key::Escape, ""), true);
        assert!(prompt.idle());
        // The sort key closes a search that was left and opens the sort list; pressed again, it closes the list.
        send(&mut prompt, press(Key::F, "f"), true);
        send(&mut prompt, press(Key::A, "a"), true);
        send(&mut prompt, press(Key::Escape, ""), true);
        send(&mut prompt, press(Key::S, "s"), true);
        assert!(prompt.mode == Mode::Sort && prompt.query.is_empty());
        send(&mut prompt, press(Key::S, "s"), true);
        assert!(prompt.idle());
        // The search key goes from the sort list straight to the search, without typing itself.
        send(&mut prompt, press(Key::S, "s"), true);
        send(&mut prompt, press(Key::F, "f"), true);
        assert!(prompt.takes_text() && prompt.query.is_empty());
    }
}
