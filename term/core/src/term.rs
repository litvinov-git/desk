//! libghostty's terminal and key encoder.

use ghostty_vt::{
    Event, RenderState, Terminal, TerminalOptions, key,
    render::{CellIterator, RowIterator},
    style::RgbColor,
    terminal::ScrollViewport,
};

const SCROLLBACK_BYTES: usize = 10 * 1024 * 1024;
const FOREGROUND: RgbColor = RgbColor { r: 0xd0, g: 0xd0, b: 0xd0 };
const BACKGROUND: RgbColor = RgbColor { r: 0x10, g: 0x10, b: 0x10 };

/// What the fed bytes ask of the caller.
#[derive(Debug, Default)]
pub struct Output {
    /// Answers to the program's queries, to be written back to it.
    pub reply: Vec<u8>,
    /// The new title, if it changed.
    pub title: Option<String>,
}

pub struct Term {
    pub(crate) vt: Terminal,
    encoder: key::Encoder,
    pub(crate) state: RenderState,
    pub(crate) rows: RowIterator,
    pub(crate) cells: CellIterator,
}

impl Term {
    pub fn new(cols: u16, rows: u16) -> ghostty_vt::error::Result<Self> {
        let mut vt = Terminal::new(TerminalOptions { cols, rows, max_scrollback: SCROLLBACK_BYTES })?;
        vt.set_default_fg_color(Some(FOREGROUND))?.set_default_bg_color(Some(BACKGROUND))?;
        Ok(Self {
            vt,
            encoder: key::Encoder::new()?,
            state: RenderState::new()?,
            rows: RowIterator::new()?,
            cells: CellIterator::new()?,
        })
    }

    /// Takes the program's output.
    pub fn feed(&mut self, bytes: &[u8]) -> Output {
        self.vt.vt_write(bytes);
        let mut out = Output::default();
        for event in self.vt.events() {
            match event {
                Event::PtyWrite(bytes) => out.reply.extend(bytes),
                Event::TitleChanged(title) => out.title = Some(title),
                _ => {}
            }
        }
        out
    }

    /// The cell size is in pixels, for the programs that ask.
    pub fn resize(&mut self, cols: u16, rows: u16, cell: (u32, u32)) -> ghostty_vt::error::Result<()> {
        self.vt.resize(cols, rows, cell.0, cell.1)
    }

    /// The bytes a key event sends to the program, empty if it sends none. Typing returns a scrolled
    /// back view to the bottom.
    pub fn key(&mut self, event: &key::Event) -> Vec<u8> {
        let mut bytes = Vec::new();
        self.encoder.set_options_from_terminal(&self.vt);
        if self.encoder.encode_to_vec(event, &mut bytes).is_ok() && !bytes.is_empty() {
            self.vt.scroll_viewport(ScrollViewport::Bottom);
        }
        bytes
    }

    /// Scrolls the view by lines, up being negative.
    pub fn scroll(&mut self, lines: isize) {
        self.vt.scroll_viewport(ScrollViewport::Delta(lines));
    }
}

#[cfg(test)]
mod tests {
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
    fn keys_follow_the_terminal_modes() {
        let mut term = Term::new(80, 24).unwrap();
        assert_eq!(arrow_up(&mut term), b"\x1b[A");
        term.feed(b"\x1b[?1h");
        assert_eq!(arrow_up(&mut term), b"\x1bOA");
    }
}
