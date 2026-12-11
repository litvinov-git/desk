//! Shared pieces of the desktop apps, on top of egui and FastFrame.
//!
//! - Look: `theme` (palette, shape, metrics), `file` (a theme file with live reload).
//! - Input and the highlight model: `input` (keys matched against egui events), `prompt` (search, sort and the
//!   highlighted item of a list or grid), `focus` (which region has the focus).
//! - Components: `widgets` (key guide, list rows, inline field), `items` (a list or a grid with the highlight built in),
//!   `grid` (its tiles), `image` (a picture), `page` (a picture with details), `playbar`, `layout` (margins and the side panel).

pub mod file;
pub mod focus;
pub mod grid;
pub mod image;
pub mod input;
pub mod items;
pub mod layout;
pub mod page;
pub mod playbar;
pub mod prompt;
pub mod routing;
pub mod theme;
pub mod widgets;
