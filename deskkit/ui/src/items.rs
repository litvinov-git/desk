//! A list or a grid of items with the highlight model built in: the page gives the item count and draws one item, and
//! gets back the item that was picked (Enter on the highlight, or a click). The highlight, the moves, the scrolling and the
//! pointer are `Prompt`'s, so every list and grid of every app behaves the same.

use crate::{grid, prompt::Prompt, widgets::rows};
use egui::{Response, Ui};
use fastframe_ui::VirtualList;

/// A scrolling list of `len` rows of text `size`. `row(ui, i, lit)` draws row `i` (`lit`: it has the highlight) and
/// returns its response. Returns the position of the row that was picked.
pub fn list<T>(
    ui: &mut Ui,
    prompt: &mut Prompt<T>,
    focused: bool,
    pointed: bool,
    len: usize,
    size: f32,
    row: impl FnMut(&mut Ui, usize, bool) -> Response,
) -> Option<usize> {
    scrolled(ui, prompt, focused, pointed, len, rows(ui, len, size), row)
}

/// [`list`] whose rows are as high as what they hold (a row not drawn yet counts as `estimate` points). Returns the
/// position of the row that was picked.
pub fn list_measured<T>(
    ui: &mut Ui,
    prompt: &mut Prompt<T>,
    focused: bool,
    pointed: bool,
    len: usize,
    estimate: f32,
    row: impl FnMut(&mut Ui, usize, bool) -> Response,
) -> Option<usize> {
    let rows = VirtualList::new(len).measured(estimate).scrollable(|s| s.auto_shrink(false));
    scrolled(ui, prompt, focused, pointed, len, rows, row)
}

fn scrolled<T>(
    ui: &mut Ui,
    prompt: &mut Prompt<T>,
    focused: bool,
    pointed: bool,
    len: usize,
    rows: VirtualList<'_>,
    mut row: impl FnMut(&mut Ui, usize, bool) -> Response,
) -> Option<usize> {
    let frame = prompt.frame(len, 1);
    let mut picked = (frame.enter && len > 0).then_some(frame.selected);
    let lit = prompt.highlighted(focused);
    frame.scroll(rows).show(ui, |ui, i| {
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
