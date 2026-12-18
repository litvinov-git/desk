//! Shared pieces of the desktop apps, on top of egui and FastFrame.
//!
//! - Look: `theme` (palette, shape, metrics), `file` (a theme file with live reload).
//! - Input and the highlight model: `keys` (configured keybinds as data), `nav` (directions), `input` (keys matched against
//!   egui events), `prompt` (search, sort and the highlighted item of a list or grid), `focus` (which region has the
//!   focus), `search` (fuzzy matching), `text` (small formatting helpers).
//! - Components: `widgets` (the one set: pill, rows, text, bar, slider, round button, core bars, key guide, inline field), `items` (a list or a grid with the highlight built in),
//!   `fields` (name and value rows edited in place), `grid` (its tiles), `image` (a picture), `page` (a picture with details), `playbar`, `hub` (the launcher's look, app rows and three columns), `monitor` (the machine's panel), `tasks` (the processes, to search, sort and kill), `actions`, `networks`, `outputs`, `clips`, `windows`, `pictures`, `notification` (the popups, and the center that lists them) (what the hub's Space menu puts in the apps' place), `glyph` (its line drawings), `layout` (margins and the side panel).
//! - The machine: `system` (processor, memory, disk, network, battery and process readings).
//! - `card`: what the cards of the hub's tools share (search, head line, chips, verbs, rows, levels).
//! - Screens drawn without a GPU: `password` (the field), `lock` (the lock screen), `grant` (the grant prompt), `capture` (the screenshot
//!   overlay), `raster` (egui painted on the CPU).

pub mod actions;
pub mod bluetooth;
pub mod capture;
pub mod card;
pub mod clips;
pub mod fields;
pub mod file;
pub mod focus;
pub mod glyph;
pub mod grant;
pub mod grid;
pub mod hub;
pub mod image;
pub mod input;
pub mod items;
pub mod keys;
pub mod layout;
pub mod lock;
pub mod mini;
pub mod monitor;
pub mod nav;
pub mod networks;
pub mod notification;
pub mod outputs;
pub mod page;
pub mod password;
pub mod pictures;
pub mod playbar;
pub mod prompt;
pub mod raster;
pub mod routing;
pub mod search;
pub mod system;
pub mod tasks;
pub mod text;
pub mod theme;
pub mod widgets;
pub mod windows;
