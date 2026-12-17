//! What is to be on screen, read off the terminal. It is apart from the painting so that the frame a
//! program left up can be kept while it writes the next one (synchronized output).

use std::ops::Range;

use crate::image::{Images, Placement};
use ghostty_vt::{
    RenderState, Terminal,
    render::{CellIterator, CursorVisualStyle, RowIterator},
    screen::CellWide,
    style::{RgbColor, StyleColor, Underline},
};

const PLACEHOLDER: char = '\u{10EEEE}';

pub(crate) struct Cell {
    pub column: u16,
    pub row: u16,
    /// Two columns across.
    pub wide: bool,
    pub fg: RgbColor,
    pub bg: Option<RgbColor>,
    /// Bit 0 bold, bit 1 italic.
    pub face: usize,
    pub faint: bool,
    pub underline: Underline,
    /// The colour of the underline; none for the text's.
    pub underline_color: Option<RgbColor>,
    pub strikethrough: bool,
    /// Its characters in [`Frame::chars`]; none if there is nothing to see.
    pub text: Range<usize>,
}

pub(crate) struct Cursor {
    pub column: u16,
    pub row: u16,
    pub style: CursorVisualStyle,
    pub color: RgbColor,
}

#[derive(Default)]
pub(crate) struct Frame {
    pub background: RgbColor,
    pub cursor: Option<Cursor>,
    pub cells: Vec<Cell>,
    pub chars: Vec<char>,
    pub images: Vec<Placement>,
}

/// The last frame read, and what reading takes.
pub(crate) struct Reader {
    state: RenderState,
    rows: RowIterator,
    cells: CellIterator,
    images: Images,
    pub frame: Frame,
    /// The colours of selected text and its ground; with neither, the cell's are swapped.
    pub selection: (Option<RgbColor>, Option<RgbColor>),
}

impl Reader {
    pub fn new() -> ghostty_vt::error::Result<Self> {
        Ok(Self {
            state: RenderState::new()?,
            rows: RowIterator::new()?,
            cells: CellIterator::new()?,
            images: Images::new()?,
            frame: Frame::default(),
            selection: (None, None),
        })
    }

    pub fn read(&mut self, vt: &Terminal) -> ghostty_vt::error::Result<()> {
        let snapshot = self.state.update(vt)?;
        let colors = snapshot.colors()?;
        let cursor = snapshot.cursor()?;
        let frame = &mut self.frame;
        frame.background = colors.background;
        frame.cursor = cursor.viewport.filter(|_| cursor.visible).map(|at| Cursor {
            column: at.x - u16::from(at.at_wide_tail),
            row: at.y,
            style: cursor.visual_style,
            color: colors.cursor.unwrap_or(colors.foreground),
        });
        frame.cells.clear();
        frame.chars.clear();

        let mut rows = self.rows.update(&snapshot)?;
        let mut row_index = 0u16;
        while let Some(row) = rows.next() {
            let selected = row.selection()?.map(|s| s.start_x..=s.end_x);
            let mut cells = self.cells.update(row)?;
            let mut column = 0u16;
            while let Some(cell) = cells.next() {
                let at = column;
                column += 1;
                let wide = cell.raw_cell()?.wide()?;
                if matches!(wide, CellWide::SpacerTail | CellWide::SpacerHead) {
                    continue;
                }
                let style = cell.style()?;
                let mut fg = cell.fg_color()?.unwrap_or(colors.foreground);
                let mut bg = cell.bg_color()?;
                if style.inverse {
                    (fg, bg) = (bg.unwrap_or(colors.background), Some(fg));
                }
                if selected.as_ref().is_some_and(|s| s.contains(&at)) {
                    (fg, bg) = match self.selection {
                        // Inverse video, undoing that of the cell.
                        (None, None) => (bg.unwrap_or(colors.background), Some(fg)),
                        (text, ground) => (text.unwrap_or(fg), ground.or(bg)),
                    };
                }
                let start = frame.chars.len();
                if !style.invisible && cell.graphemes_len()? > 0 {
                    let graphemes = cell.graphemes()?;
                    // Stands for a part of a picture, which is not drawn this way here.
                    if graphemes.first() != Some(&PLACEHOLDER) {
                        frame.chars.extend(graphemes.into_iter().filter(|&c| c != ' '));
                    }
                }
                frame.cells.push(Cell {
                    column: at,
                    row: row_index,
                    wide: wide == CellWide::Wide,
                    fg,
                    bg,
                    face: usize::from(style.bold) | usize::from(style.italic) << 1,
                    faint: style.faint,
                    underline: if style.invisible { Underline::None } else { style.underline },
                    underline_color: match style.underline_color {
                        StyleColor::None => None,
                        StyleColor::Rgb(c) => Some(c),
                        StyleColor::Palette(i) => Some(colors.palette[usize::from(i.0)]),
                    },
                    strikethrough: !style.invisible && style.strikethrough,
                    text: start..frame.chars.len(),
                });
            }
            row_index += 1;
        }
        self.images.read(vt, &mut frame.images)
    }
}
