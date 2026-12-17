//! The terminal without its window or its shell: libghostty's state, fed with bytes, and its drawing
//! with `glow`. Who produces the bytes (a pty here, a multiplexer later) and who owns the GL context
//! is the caller's business.

mod boxes;
mod discover;
mod font;
mod frame;
mod image;
mod link;
mod look;
mod render;
mod report;
mod runs;
mod select;
mod term;
mod underline;

pub use ghostty_vt::{key, mouse};
pub use look::{CursorStyle, Look, RgbColor};
pub use render::Renderer;
pub use term::{Copy, Output, Term};
