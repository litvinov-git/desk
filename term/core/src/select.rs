//! Selecting text with the pointer, and what goes to and from a clipboard. Which clipboard, and how it
//! is reached, is the caller's business.

use std::time::Duration;

use ghostty_vt::{
    fmt::Format,
    paste,
    screen::GridRef,
    selection::{
        FormatOptions,
        gesture::{Behavior, Behaviors, DragEvent, Geometry, Gesture, PressEvent, ReleaseEvent},
    },
    terminal::{Mode, Point, PointCoordinate, ScrollViewport, Terminal},
};

use crate::Term;

/// Presses closer than this in time count as a double or triple click.
const REPEAT: Duration = Duration::from_millis(500);

/// libghostty's account of the button being held.
pub(crate) struct Pointer {
    gesture: Gesture,
    press: PressEvent,
    drag: DragEvent,
    release: ReleaseEvent,
}

impl Pointer {
    pub(crate) fn new() -> ghostty_vt::error::Result<Self> {
        Ok(Self {
            gesture: Gesture::new()?,
            press: PressEvent::new()?,
            drag: DragEvent::new()?,
            release: ReleaseEvent::new()?,
        })
    }
}

/// The cell under a position in pixels, the nearest one if it is outside.
fn under(vt: &Terminal, (x, y): (f32, f32), cell: (u32, u32)) -> ghostty_vt::error::Result<GridRef<'_>> {
    let index = |at: f32, size: u32, count: u16| (at.max(0.0) as u32 / size).min(u32::from(count).saturating_sub(1));
    vt.grid_ref(Point::Viewport(PointCoordinate {
        x: index(x, cell.0, vt.cols()?) as u16,
        y: index(y, cell.1, vt.rows()?),
    }))
}

impl Term {
    /// The button went down at `at` (pixels from the top left), `time` being from any fixed start.
    /// Once selects from here by characters, twice by words, three times by lines.
    pub fn press(&mut self, at: (f32, f32), time: Duration) -> ghostty_vt::error::Result<()> {
        let Pointer { gesture, press, .. } = &mut self.pointer;
        let behaviors = Behaviors::new()
            .with_single_click_behavior(Behavior::Cell)
            .with_double_click_behavior(Behavior::Word)
            .with_triple_click_behavior(Behavior::Line);
        press
            .set_position(at.0.into(), at.1.into())?
            .set_time(time)?
            .set_repeat_interval(REPEAT)?
            .set_repeat_distance(self.cell.0.into())?
            .set_behaviors(&behaviors)?;
        let selection = press.apply(gesture, &self.vt, under(&self.vt, at, self.cell)?)?;
        self.vt.set_selection(selection.as_ref())?;
        Ok(())
    }

    /// The pointer moved with the button held; `block` selects a rectangle.
    pub fn drag(&mut self, at: (f32, f32), block: bool) -> ghostty_vt::error::Result<()> {
        let Pointer { gesture, drag, .. } = &mut self.pointer;
        let geometry = Geometry {
            columns: u32::from(self.vt.cols()?),
            cell_width: self.cell.0,
            padding_left: 0,
            screen_height: u32::from(self.vt.rows()?) * self.cell.1,
        };
        drag.set_position(at.0.into(), at.1.into())?.set_rectangle(block)?;
        let selection = drag.apply(gesture, &self.vt, under(&self.vt, at, self.cell)?, geometry)?;
        self.vt.set_selection(selection.as_ref())?;
        Ok(())
    }

    /// The button went up.
    pub fn release(&mut self) -> ghostty_vt::error::Result<()> {
        let Pointer { gesture, release, .. } = &mut self.pointer;
        release.apply(gesture, &self.vt, None)
    }

    /// Which way a drag at `at` pulls the view: -1 above the grid, 1 below it, 0 on it.
    pub fn pull(&self, at: (f32, f32)) -> isize {
        let height = u32::from(self.vt.rows().unwrap_or(1)) * self.cell.1;
        if at.1 < 0.0 { -1 } else { isize::from(at.1 >= height as f32) }
    }

    /// A step of dragging beyond the grid: the history comes to the pointer.
    pub fn drag_beyond(&mut self, at: (f32, f32), block: bool) -> ghostty_vt::error::Result<()> {
        self.vt.scroll_viewport(ScrollViewport::Delta(self.pull(at)));
        self.drag(at, block)
    }

    pub fn deselect(&mut self) {
        let _ = self.vt.set_selection(None);
    }

    /// The selected text, wrapped lines joined again.
    pub fn selected(&self) -> Option<String> {
        let options = FormatOptions::new().with_emit_format(Format::Plain).with_unwrap(true).with_trim(true);
        let bytes = self.vt.format_selection_alloc(options).ok()??;
        Some(String::from_utf8_lossy(&bytes).into_owned()).filter(|text| !text.is_empty())
    }

    /// The bytes that paste `text` into the program, bracketed if it asked for that. Returns a scrolled
    /// back view to the bottom, as typing does.
    pub fn paste(&mut self, text: &str) -> Vec<u8> {
        let mut data = text.as_bytes().to_vec();
        // Room for the two brackets.
        let mut bytes = vec![0; data.len() + 16];
        let bracketed = self.vt.mode(Mode::BRACKETED_PASTE).unwrap_or(false);
        let written = paste::encode(&mut data, bracketed, &mut bytes).unwrap_or(0);
        bytes.truncate(written);
        if !bytes.is_empty() {
            self.vt.scroll_viewport(ScrollViewport::Bottom);
            let _ = self.vt.set_selection(None);
        }
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term() -> Term {
        let mut term = Term::new(20, 5).unwrap();
        term.resize(20, 5, (10, 20)).unwrap();
        term.feed(b"hello there\r\nsecond line");
        term
    }

    #[test]
    fn dragging_and_clicking_select() {
        let mut term = term();
        let time = Duration::from_secs;
        term.press((1.0, 5.0), time(1)).unwrap();
        assert_eq!(term.selected(), None);
        term.drag((49.0, 5.0), false).unwrap();
        term.release().unwrap();
        assert_eq!(term.selected().as_deref(), Some("hello"));

        // Twice at once: the word. Three times: the line.
        for (click, text) in [(1, None), (2, Some("there")), (3, Some("hello there"))] {
            term.press((75.0, 5.0), time(10) + Duration::from_millis(click * 100)).unwrap();
            assert_eq!(term.selected().as_deref(), text);
            term.release().unwrap();
        }
    }

    #[test]
    fn a_paste_is_bracketed_when_asked_and_cannot_close_the_bracket() {
        let mut term = term();
        assert_eq!(term.paste("a\nb"), b"a\rb");
        term.feed(b"\x1b[?2004h");
        assert_eq!(term.paste("a\nb"), b"\x1b[200~a\nb\x1b[201~");
        assert_eq!(term.paste("\x1b[201~x"), b"\x1b[200~ [201~x\x1b[201~");
    }
}
