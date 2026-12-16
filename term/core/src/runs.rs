//! The text of a frame cut into the runs a font may shape as one, so that it can join `->` into a
//! ligature. A run is neighbouring cells of one look, all from one face.

use ghostty_vt::{render::CursorVisualStyle, style::RgbColor};

use crate::{
    boxes,
    frame::{Cell, Frame},
};

#[derive(Debug, PartialEq)]
pub(crate) struct Run {
    pub row: u16,
    pub column: u16,
    /// Two columns across; such a cell is a run of its own.
    pub wide: bool,
    /// The face to shape with, or none for a character that is drawn alone.
    pub face: Option<usize>,
    /// The cells' style (bit 0 bold, bit 1 italic).
    pub style: usize,
    pub fg: RgbColor,
    pub faint: bool,
    /// One character to a cell, if there is a face.
    pub text: String,
}

impl Run {
    /// Whether `next` goes on where this one ends, looking the same.
    fn takes(&self, next: &Run) -> bool {
        self.face.is_some()
            && self.face == next.face
            && (self.row, self.style, self.fg, self.faint) == (next.row, next.style, next.fg, next.faint)
            && usize::from(self.column) + self.text.chars().count() == usize::from(next.column)
    }
}

/// The colour of a cell's text and lines: under a block cursor, that of its background.
pub(crate) fn foreground(frame: &Frame, cell: &Cell) -> RgbColor {
    match &frame.cursor {
        Some(c) if (c.column, c.row) == (cell.column, cell.row) => match c.style {
            CursorVisualStyle::Bar | CursorVisualStyle::Underline | CursorVisualStyle::BlockHollow => cell.fg,
            _ => cell.bg.unwrap_or(frame.background),
        },
        _ => cell.fg,
    }
}

/// `face_of` says which face has a character in a style, if the family has it at all.
pub(crate) fn cut(frame: &Frame, mut face_of: impl FnMut(char, usize) -> Option<usize>) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for cell in &frame.cells {
        let chars = &frame.chars[cell.text.clone()];
        // Nothing is joined under the cursor, so that what is being edited shows as it is.
        let cursor = frame.cursor.as_ref().is_some_and(|c| (c.column, c.row) == (cell.column, cell.row));
        let joins = chars.len() == 1 && !cell.wide && !cursor && !boxes::covers(chars[0]);
        for &c in chars {
            let next = Run {
                row: cell.row,
                column: cell.column,
                wide: cell.wide,
                face: if joins { face_of(c, cell.face) } else { None },
                style: cell.face,
                fg: foreground(frame, cell),
                faint: cell.faint,
                text: c.to_string(),
            };
            match runs.last_mut() {
                Some(run) if run.takes(&next) => run.text.push(c),
                _ => runs.push(next),
            }
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Term;

    fn texts(bytes: &str) -> Vec<String> {
        let mut term = Term::new(20, 2).unwrap();
        term.feed(bytes.as_bytes());
        cut(&term.frame().unwrap(), |_, _| Some(0)).into_iter().map(|run| run.text).collect()
    }

    #[test]
    fn neighbours_of_one_look_are_one_run() {
        assert_eq!(texts("a->b != c\r"), ["a", "->b", "!=", "c"], "the cursor's cell is alone");
    }

    #[test]
    fn a_change_of_look_ends_a_run() {
        assert_eq!(texts("-\x1b[31m>\x1b[0;1m=\x1b[0m\r\n"), ["-", ">", "="]);
    }

    #[test]
    fn lines_and_wide_characters_are_drawn_alone() {
        assert_eq!(texts("\x1b[?25l──世界ab"), ["─", "─", "世", "界", "ab"]);
    }
}
