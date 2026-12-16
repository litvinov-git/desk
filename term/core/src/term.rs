//! libghostty's terminal and key encoder.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use ghostty_vt::{
    Event, Terminal, TerminalOptions, focus, key, mouse,
    screen::Screen,
    terminal::{ClipboardLocation, Mode, ScrollViewport},
};

use crate::{
    frame::{Frame, Reader},
    image,
    link::Link,
    look::Look,
    report,
    select::Pointer,
};

const SCROLLBACK_BYTES: usize = 10 * 1024 * 1024;

/// What the fed bytes ask of the caller.
#[derive(Debug, Default)]
pub struct Output {
    /// Answers to the program's queries, to be written back to it.
    pub reply: Vec<u8>,
    /// The new title, if it changed.
    pub title: Option<String>,
    /// What the program put on the clipboards, in order.
    pub copies: Vec<Copy>,
    /// The program rang the bell.
    pub bell: bool,
}

/// Text a program put on a clipboard (OSC 52).
#[derive(Debug, PartialEq, Eq)]
pub struct Copy {
    /// On the primary selection rather than the clipboard.
    pub primary: bool,
    pub text: String,
}

pub struct Term {
    pub(crate) vt: Terminal,
    encoder: key::Encoder,
    pub(crate) mouse: mouse::Encoder,
    /// The last report of a move.
    pub(crate) moved: Vec<u8>,
    pub(crate) pointer: Pointer,
    pub(crate) link: Option<Link>,
    /// Of the last resize, in pixels.
    pub(crate) cell: (u32, u32),
    /// Shared with the terminal's callback, which reads the frame a hold leaves up.
    reader: Rc<RefCell<Reader>>,
    holds: Rc<Cell<u64>>,
    size: (u16, u16),
}

impl Term {
    pub fn new(cols: u16, rows: u16) -> ghostty_vt::error::Result<Self> {
        let mut vt = Terminal::new(TerminalOptions { cols, rows, max_scrollback: SCROLLBACK_BYTES })?;
        image::enable(&mut vt)?;
        let reader = Rc::new(RefCell::new(Reader::new()?));
        let holds = Rc::new(Cell::new(0));
        let (held, count) = (reader.clone(), holds.clone());
        vt.set_render_hold(Some(Box::new(move |vt, begins| {
            if begins {
                // A failure leaves the frame before, which is whole too.
                let _ = held.borrow_mut().read(vt);
                count.set(count.get() + 1);
            }
        })));
        let mut term = Self {
            vt,
            encoder: key::Encoder::new()?,
            mouse: {
                let mut encoder = mouse::Encoder::new()?;
                encoder.set_size(report::geometry((cols, rows), (1, 1)));
                encoder
            },
            moved: Vec::new(),
            pointer: Pointer::new()?,
            link: None,
            cell: (1, 1),
            reader,
            holds,
            size: (cols, rows),
        };
        term.set_look(&Look::default())?;
        Ok(term)
    }

    /// The colours and cursor, from now on and for what is on screen.
    pub fn set_look(&mut self, look: &Look) -> ghostty_vt::error::Result<()> {
        self.vt.set_default_color_palette(None)?;
        let mut palette = self.vt.default_color_palette()?;
        for (entry, color) in palette.0.iter_mut().zip(look.palette) {
            *entry = color.unwrap_or(*entry);
        }
        self.vt
            .set_default_color_palette(Some(palette))?
            .set_default_fg_color(Some(look.foreground))?
            .set_default_bg_color(Some(look.background))?
            .set_default_cursor_color(look.cursor)?
            .set_default_cursor_style(Some(look.cursor_shape))?;
        self.reader.borrow_mut().selection = (look.selection_foreground, look.selection_background);
        Ok(())
    }

    /// Takes the program's output.
    pub fn feed(&mut self, bytes: &[u8]) -> Output {
        self.vt.vt_write(bytes);
        let mut out = Output::default();
        for event in self.vt.events() {
            match event {
                Event::PtyWrite(bytes) => out.reply.extend(bytes),
                Event::TitleChanged(title) => out.title = Some(title),
                Event::Bell => out.bell = true,
                Event::ClipboardWrite(write) => {
                    let text = write.contents.into_iter().find(|c| c.mime.starts_with("text/"));
                    if let Some(text) = text.and_then(|c| String::from_utf8(c.data).ok()) {
                        out.copies.push(Copy { primary: write.location != ClipboardLocation::Standard, text });
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// The cell size is in pixels, for the programs that ask.
    pub fn resize(&mut self, cols: u16, rows: u16, cell: (u32, u32)) -> ghostty_vt::error::Result<()> {
        self.cell = (cell.0.max(1), cell.1.max(1));
        self.mouse.set_size(report::geometry((cols, rows), self.cell));
        // A frame held for another size would not fit.
        if self.size != (cols, rows) {
            self.size = (cols, rows);
            self.end_hold();
        }
        self.vt.resize(cols, rows, cell.0, cell.1)
    }

    /// The bytes a key event sends to the program, empty if it sends none. Typing returns a scrolled
    /// back view to the bottom.
    pub fn key(&mut self, event: &key::Event) -> Vec<u8> {
        let mut bytes = Vec::new();
        self.encoder.set_options_from_terminal(&self.vt);
        if self.encoder.encode_to_vec(event, &mut bytes).is_ok() && !bytes.is_empty() {
            self.vt.scroll_viewport(ScrollViewport::Bottom);
            let _ = self.vt.set_selection(None);
        }
        bytes
    }

    /// While the program writes a frame it wants shown all at once (mode 2026), the number of that
    /// hold; the screen shows what was there when it began. A program may never end it: the caller is
    /// to, with [`Term::end_hold`], after a second or so.
    pub fn held(&self) -> Option<u64> {
        self.vt.mode(Mode::SYNC_OUTPUT).unwrap_or(false).then(|| self.holds.get())
    }

    pub fn end_hold(&mut self) {
        let _ = self.vt.set_mode(Mode::SYNC_OUTPUT, false);
    }

    /// What is to be on screen now.
    pub(crate) fn frame(&mut self) -> ghostty_vt::error::Result<std::cell::Ref<'_, Frame>> {
        if self.held().is_none() {
            self.reader.borrow_mut().read(&self.vt)?;
        }
        Ok(std::cell::Ref::map(self.reader.borrow(), |reader| &reader.frame))
    }

    /// The bytes that tell the program the window got or lost the keyboard, empty if it did not ask.
    pub fn focus(&self, gained: bool) -> Vec<u8> {
        let event = if gained { focus::Event::Gained } else { focus::Event::Lost };
        let mut bytes = [0; 8];
        match event.encode(&mut bytes) {
            Ok(length) if self.vt.mode(Mode::FOCUS_EVENT).unwrap_or(false) => bytes[..length].to_vec(),
            _ => Vec::new(),
        }
    }

    /// Whether there is a history to page through: the alternate screen has none.
    pub fn has_history(&self) -> bool {
        self.vt.active_screen().is_ok_and(|s| s != Screen::Alternate)
    }

    /// Moves the view a screenful through the history, up being towards the older.
    pub fn page(&mut self, up: bool) {
        let rows = isize::try_from(self.size.1).unwrap_or(isize::MAX);
        self.vt.scroll_viewport(ScrollViewport::Delta(if up { -rows } else { rows }));
    }

    /// Turns the wheel by steps, up being negative, with the pointer at `at` (pixels from the top left).
    /// The bytes are for the program: mouse reports if it asked for the mouse, arrows on the alternate
    /// screen. Empty if the view scrolled through its history instead, as it always does with Shift.
    pub fn wheel(&mut self, steps: isize, at: (f32, f32), mods: key::Mods) -> Vec<u8> {
        let mut bytes = Vec::new();
        let shift = mods.contains(key::Mods::SHIFT);
        if !shift && self.reports_mouse() {
            self.report_wheel(steps, at, mods, &mut bytes);
        } else if !shift
            && self.vt.active_screen().is_ok_and(|s| s == Screen::Alternate)
            && self.vt.mode(Mode::ALT_SCROLL).unwrap_or(false)
        {
            self.arrows(steps, &mut bytes);
        } else {
            self.vt.scroll_viewport(ScrollViewport::Delta(steps));
        }
        bytes
    }

    /// One press of the wheel's button per step.
    fn report_wheel(&mut self, steps: isize, at: (f32, f32), mods: key::Mods, bytes: &mut Vec<u8>) {
        let button = if steps < 0 { mouse::Button::Four } else { mouse::Button::Five };
        for _ in 0..steps.unsigned_abs() {
            self.report(mouse::Action::Press, Some(button), at, mods, false, bytes);
        }
    }

    /// One arrow key per step.
    fn arrows(&mut self, steps: isize, bytes: &mut Vec<u8>) {
        let Ok(mut event) = key::Event::new() else { return };
        let arrow = if steps < 0 { key::Key::ArrowUp } else { key::Key::ArrowDown };
        event.set_action(key::Action::Press).set_key(arrow);
        self.encoder.set_options_from_terminal(&self.vt);
        for _ in 0..steps.unsigned_abs() {
            let _ = self.encoder.encode_to_vec(&event, bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use ghostty_vt::style::RgbColor;

    use super::*;

    fn arrow_up(term: &mut Term) -> Vec<u8> {
        let mut event = key::Event::new().unwrap();
        event.set_action(key::Action::Press).set_key(key::Key::ArrowUp);
        term.key(&event)
    }

    #[test]
    fn answers_a_query_and_reports_the_title() {
        let mut term = Term::new(80, 24).unwrap();
        let out = term.feed(b"\x1b]2;hi\x07ab\x1b[6n");
        assert_eq!(out.title.as_deref(), Some("hi"));
        assert_eq!(out.reply, b"\x1b[1;3R");
    }

    #[test]
    fn the_wheel_goes_where_the_program_wants_it() {
        let mut term = Term::new(80, 24).unwrap();
        term.resize(80, 24, (10, 20)).unwrap();
        let none = key::Mods::empty();
        // The history: nothing is sent.
        assert!(term.wheel(-1, (0.0, 0.0), none).is_empty());
        // The alternate screen: arrows.
        term.feed(b"\x1b[?1049h");
        assert_eq!(term.wheel(-2, (0.0, 0.0), none), b"\x1b[A\x1b[A");
        assert_eq!(term.wheel(1, (0.0, 0.0), none), b"\x1b[B");
        assert!(term.wheel(-1, (0.0, 0.0), key::Mods::SHIFT).is_empty());
        // The mouse asked for, in SGR form: the wheel's buttons at the pointer's cell.
        term.feed(b"\x1b[?1000h\x1b[?1006h");
        assert_eq!(term.wheel(-1, (25.0, 45.0), none), b"\x1b[<64;3;3M");
        assert_eq!(term.wheel(1, (25.0, 45.0), none), b"\x1b[<65;3;3M");
    }

    #[test]
    fn a_held_frame_stays_until_the_program_is_done() {
        let shown = |term: &mut Term| term.frame().unwrap().chars.iter().collect::<String>();
        let mut term = Term::new(80, 24).unwrap();
        // The hold begins in the middle of what was read: what came before it shows.
        term.feed(b"a\x1b[?2026hb");
        assert_eq!(shown(&mut term), "a");
        let first = term.held();
        assert!(first.is_some());
        // One ends and the next begins at once: another hold, with the finished frame.
        term.feed(b"c\x1b[?2026l\x1b[?2026hd");
        assert_eq!(shown(&mut term), "abc");
        assert_ne!(term.held(), first);
        term.end_hold();
        assert_eq!(term.held(), None);
        assert_eq!(shown(&mut term), "abcd");
    }

    #[test]
    fn focus_is_reported_to_a_program_that_asks() {
        let mut term = Term::new(80, 24).unwrap();
        assert!(term.focus(true).is_empty());
        term.feed(b"\x1b[?1004h");
        assert_eq!(term.focus(true), b"\x1b[I");
        assert_eq!(term.focus(false), b"\x1b[O");
    }

    #[test]
    fn a_page_is_a_screenful_of_history() {
        let shown = |term: &mut Term| term.frame().unwrap().chars.iter().collect::<String>();
        let mut term = Term::new(80, 2).unwrap();
        term.feed(b"a\r\nb\r\nc\r\nd\r\ne");
        assert_eq!(shown(&mut term), "de");
        term.page(true);
        assert_eq!(shown(&mut term), "bc");
        term.page(false);
        assert_eq!(shown(&mut term), "de");
        term.feed(b"\x1b[?1049h");
        assert!(!term.has_history());
    }

    #[test]
    fn a_bell_is_heard_but_not_the_one_that_ends_a_title() {
        let mut term = Term::new(80, 24).unwrap();
        assert!(!term.feed(b"\x1b]2;hi\x07").bell);
        assert!(term.feed(b"\x07").bell);
    }

    #[test]
    fn the_look_colours_text_and_selection() {
        let red = RgbColor { r: 1, g: 2, b: 3 };
        let under = RgbColor { r: 4, g: 5, b: 6 };
        let mut look = Look { selection_background: Some(under), ..Look::default() };
        look.palette[1] = Some(red);
        let mut term = Term::new(20, 2).unwrap();
        term.resize(20, 2, (10, 20)).unwrap();
        term.set_look(&look).unwrap();
        term.feed(b"\x1b[31ma\x1b[0mb");
        term.press((11.0, 5.0), std::time::Duration::from_secs(1)).unwrap();
        term.drag((19.0, 5.0), false).unwrap();
        let frame = term.frame().unwrap();
        assert_eq!(frame.cells[0].fg, red);
        assert_eq!((frame.cells[1].fg, frame.cells[1].bg), (look.foreground, Some(under)));
    }

    #[test]
    fn a_program_can_copy() {
        let mut term = Term::new(80, 24).unwrap();
        let out = term.feed(b"\x1b]52;c;aGk=\x07");
        assert_eq!(out.copies, [Copy { primary: false, text: "hi".into() }]);
    }

    #[test]
    fn keys_follow_the_terminal_modes() {
        let mut term = Term::new(80, 24).unwrap();
        assert_eq!(arrow_up(&mut term), b"\x1b[A");
        term.feed(b"\x1b[?1h");
        assert_eq!(arrow_up(&mut term), b"\x1bOA");
    }
}
