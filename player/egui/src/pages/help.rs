//! The keybinds, as a pane that takes Now playing's place like the options do, laid out the same way.

use super::text_size;
use crate::config::Keys;
use deskkit::widgets::list;
use egui::Ui;

/// Draws the keybinds over the whole `ui`: the actions, each with its key at the right.
pub fn show(ui: &mut Ui, k: &Keys, np_scale: f32) {
    let rows: Vec<_> = k.guide().into_iter().map(|(key, what)| (key, what.to_string())).collect();
    let size = text_size(ui, np_scale);
    list(ui, &rows, size, true);
}
