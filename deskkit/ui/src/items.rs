//! A list or a grid of items with the highlight model built in: the page gives the item count and draws one item, and
//! gets back the item that was picked (Enter on the highlight, or a click). The highlight, the moves, the scrolling and the
//! pointer are `Prompt`'s, so every list and grid of every app behaves the same.

use crate::{grid, prompt::Prompt, widgets::rows};
use egui::{Response, Ui};

/// A scrolling list of `len` rows of text `size`. `row(ui, i, lit)` draws row `i` (`lit`: it has the highlight) and
/// returns its response. Returns the position of the row that was picked.
pub fn list<T>(
    ui: &mut Ui,
    prompt: &mut Prompt<T>,
    focused: bool,
    pointed: bool,
    len: usize,
    size: f32,
    mut row: impl FnMut(&mut Ui, usize, bool) -> Response,
) -> Option<usize> {
    let frame = prompt.frame(len, 1);
    let mut picked = (frame.enter && len > 0).then_some(frame.selected);
    let lit = prompt.highlighted(focused);
    frame.scroll(rows(ui, len, size)).show(ui, |ui, i| {
        let response = row(ui, i, lit == Some(i));
        prompt.point(pointed, &response, i);
        if response.clicked() {
            picked = Some(i);
        }
    });
    finish(ui, picked)
}

/// A grid of `len` tiles (`opts` size them). `tile(ui, i, fit, lit)` draws tile `i` (see `grid::cell`) and returns its
/// response. Returns the position of the tile that was picked.
pub fn grid<T>(
    ui: &mut Ui,
    prompt: &mut Prompt<T>,
    focused: bool,
    pointed: bool,
    len: usize,
    opts: &grid::Opts,
    mut tile: impl FnMut(&mut Ui, usize, &grid::Fit, bool) -> Response,
) -> Option<usize> {
    let fit = grid::fit(ui, opts);
    let frame = prompt.frame(len, fit.cols);
    let mut picked = (frame.enter && len > 0).then_some(frame.selected);
    let lit = prompt.highlighted(focused);
    frame.scroll(grid::list(len, &fit)).show(ui, |ui, i| {
        let response = tile(ui, i, &fit, lit == Some(i));
        prompt.point(pointed, &response, i);
        if response.clicked() {
            picked = Some(i);
        }
    });
    finish(ui, picked)
}

/// A pick changes what the page shows (a search closes), so ask for another frame.
fn finish(ui: &Ui, picked: Option<usize>) -> Option<usize> {
    if picked.is_some() {
        ui.ctx().request_repaint();
    }
    picked
}
