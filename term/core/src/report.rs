//! What the pointer does, told to a program that asked for the mouse.

use ghostty_vt::{key, mouse};

use crate::Term;

/// Where a position falls in a grid of `cols` by `rows` cells of `cell` pixels.
pub(crate) fn geometry((cols, rows): (u16, u16), (width, height): (u32, u32)) -> mouse::EncoderSize {
    mouse::EncoderSize {
        screen_width: u32::from(cols) * width,
        screen_height: u32::from(rows) * height,
        cell_width: width,
        cell_height: height,
        padding_top: 0,
        padding_bottom: 0,
        padding_right: 0,
        padding_left: 0,
    }
}

impl Term {
    /// Whether the program has asked for the mouse, so that the pointer is its to read.
    pub fn reports_mouse(&self) -> bool {
        self.vt.is_mouse_tracking().unwrap_or(false)
    }

    /// The bytes that tell the program of a button or a move, with the pointer at `at` (pixels from the
    /// top left). `held` says a button is down, or is just now coming up. Empty if the program did not
    /// ask to hear of it, or the pointer is still in the same cell.
    pub fn mouse(
        &mut self,
        action: mouse::Action,
        button: Option<mouse::Button>,
        at: (f32, f32),
        mods: key::Mods,
        held: bool,
    ) -> Vec<u8> {
        let mut bytes = Vec::new();
        self.report(action, button, at, mods, held, &mut bytes);
        bytes
    }

    pub(crate) fn report(
        &mut self,
        action: mouse::Action,
        button: Option<mouse::Button>,
        (x, y): (f32, f32),
        mods: key::Mods,
        held: bool,
        bytes: &mut Vec<u8>,
    ) {
        let Ok(mut event) = mouse::Event::new() else { return };
        event.set_action(action).set_button(button).set_mods(mods).set_position(mouse::Position { x, y });
        self.mouse.set_options_from_terminal(&self.vt).set_any_button_pressed(held);
        let start = bytes.len();
        let _ = self.mouse.encode_to_vec(&event, bytes);
        // A move that says what the last one said is no news. (The encoder's own memory of the cell
        // is lost each time the terminal's modes are read.)
        if action == mouse::Action::Motion {
            if self.moved == bytes[start..] {
                bytes.truncate(start);
            } else {
                self.moved = bytes[start..].to_vec();
            }
        } else {
            self.moved.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use mouse::{Action, Button};

    use super::*;

    fn term(modes: &[u8]) -> Term {
        let mut term = Term::new(80, 24).unwrap();
        term.resize(80, 24, (10, 20)).unwrap();
        term.feed(modes);
        term
    }

    #[test]
    fn clicks_and_drags_are_reported() {
        let mut term = term(b"\x1b[?1002h\x1b[?1006h");
        let none = key::Mods::empty();
        let left = Some(Button::Left);
        assert_eq!(term.mouse(Action::Press, left, (25.0, 45.0), none, true), b"\x1b[<0;3;3M");
        // A move is told once a cell.
        assert_eq!(term.mouse(Action::Motion, left, (35.0, 45.0), none, true), b"\x1b[<32;4;3M");
        assert_eq!(term.mouse(Action::Motion, left, (36.0, 46.0), none, true), b"");
        assert_eq!(term.mouse(Action::Release, left, (35.0, 45.0), none, true), b"\x1b[<0;4;3m");
        // Without a button, only if every move was asked for.
        assert_eq!(term.mouse(Action::Motion, None, (55.0, 45.0), none, false), b"");
        term.feed(b"\x1b[?1003h");
        assert_eq!(term.mouse(Action::Motion, None, (65.0, 45.0), none, false), b"\x1b[<35;7;3M");
    }

    #[test]
    fn a_button_let_go_outside_the_window_is_still_reported() {
        let mut term = term(b"\x1b[?1002h\x1b[?1006h");
        let (none, left) = (key::Mods::empty(), Some(Button::Left));
        term.mouse(Action::Press, left, (25.0, 45.0), none, true);
        let released = term.mouse(Action::Release, left, (-30.0, 900.0), none, true);
        assert!(released.starts_with(b"\x1b[<0;1;") && released.ends_with(b"m"), "{released:?}");
    }

    #[test]
    fn nothing_is_said_to_a_program_that_did_not_ask() {
        let mut term = term(b"");
        let press = term.mouse(Action::Press, Some(Button::Left), (25.0, 45.0), key::Mods::empty(), true);
        assert!(press.is_empty() && !term.reports_mouse());
    }
}
