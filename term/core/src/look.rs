//! The colours and cursor the terminal starts with. A program may change them; these are what it goes
//! back to.

pub use ghostty_vt::{style::RgbColor, terminal::CursorStyle};

/// What is not given is libghostty's own, or for the selection the cell's colours swapped.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub foreground: RgbColor,
    pub background: RgbColor,
    pub cursor: Option<RgbColor>,
    pub cursor_shape: CursorStyle,
    pub selection_background: Option<RgbColor>,
    pub selection_foreground: Option<RgbColor>,
    /// The sixteen named colours: black to white, then the light ones.
    pub palette: [Option<RgbColor>; 16],
}

impl Default for Look {
    fn default() -> Self {
        Self {
            foreground: RgbColor { r: 0xd0, g: 0xd0, b: 0xd0 },
            background: RgbColor { r: 0x10, g: 0x10, b: 0x10 },
            cursor: None,
            cursor_shape: CursorStyle::Block,
            selection_background: None,
            selection_foreground: None,
            palette: [None; 16],
        }
    }
}
