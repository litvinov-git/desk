//! Where the pages go: the margins around them and the size and side of the side panel (Now playing in the player) in
//! the split view.

use crate::{grid::SPARE, page::tall_cover, widgets};
use egui::{Frame, Margin, Panel, Pos2, Rect, Stroke, Style, Ui, Vec2, pos2};

/// The space around the pages and between the two of them, in points.
pub(crate) const MARGIN: i8 = 15;

/// The narrowest a side panel gets when it is fitted to its cover: room for the song titles.
const MIN_SIDE_PANEL: f32 = 300.0;

/// Which sides the side panel takes in the split view (config).
#[derive(Clone, Copy, Default)]
pub struct Sides {
    /// On the right of a wide window, not the left.
    pub right: bool,
    /// At the bottom of a tall window, not the top.
    pub bottom: bool,
}

/// Whether the side panel is the left page of a wide window (the top one of a tall one).
pub fn side_first(wide: bool, sides: Sides) -> bool {
    !if wide { sides.right } else { sides.bottom }
}

/// The frame of a page. With the playbar below, a page runs right down to its progress line.
pub fn page(style: &Style, playbar: bool) -> Frame {
    let bottom = if playbar { 0 } else { MARGIN };
    Frame::central_panel(style).inner_margin(Margin { bottom, ..Margin::same(MARGIN) })
}

/// The grid page's frame: the grid leaves a little width unused (`grid::SPARE`), taken out of its right margin.
pub fn grid(style: &Style, playbar: bool) -> Frame {
    let mut frame = page(style, playbar);
    frame.inner_margin.right -= SPARE as i8;
    frame
}

/// The side panel in the split view of `avail` space, and its frame. Where its cover is limited by the other
/// dimension, the panel is no bigger than the cover and its margins, so that the gaps around the cover are even.
/// `full`: the panel keeps its half, as when a list without a cover is shown in it (the keybinds) that needs the width.
pub fn side_panel(style: &Style, avail: Vec2, sides: Sides, full: bool) -> (Panel, Frame) {
    let wide = avail.x > avail.y;
    let size = size(avail, sides, full);
    let panel = match (wide, sides.right, sides.bottom) {
        (true, false, _) => Panel::left("side_panel"),
        (true, true, _) => Panel::right("side_panel"),
        (false, _, false) => Panel::top("side_panel"),
        (false, _, true) => Panel::bottom("side_panel"),
    };
    // The grid's margin alone parts the two pages, so that gap is no wider than the others.
    let mut frame = page(style, true);
    if wide {
        let margin = &mut frame.inner_margin;
        *(if sides.right { &mut margin.left } else { &mut margin.right }) = 0;
    } else if sides.bottom {
        // Against the playbar, the cover keeps its margin.
        frame.inner_margin.bottom = MARGIN;
    }
    (panel.exact_size(size).resizable(false).show_separator_line(false), frame)
}

/// The ends of the line between the two pages of the split view: in the middle of the gap between them, short of the
/// window's edges by the margin. `side` is the side panel's rect, `rest` the other page's.
fn between(side: Rect, rest: Rect, sides: Sides) -> [Pos2; 2] {
    let (margin, half) = (f32::from(MARGIN), f32::from(MARGIN) / 2.0);
    let all = side.union(rest);
    let inner = all.shrink(margin);
    let wide = all.width() > all.height();
    // The gap is kept free by one of the two: by the side panel only where it is at the bottom.
    if wide {
        let x = if sides.right { side.left() - half } else { side.right() + half };
        [pos2(x, inner.top()), pos2(x, inner.bottom())]
    } else {
        let y = if sides.bottom { side.top() + half } else { side.bottom() + half };
        [pos2(inner.left(), y), pos2(inner.right(), y)]
    }
}

/// The thin line between the two pages of the split view. Draw it after both.
pub fn separator(ui: &Ui, side: Rect, rest: Rect, sides: Sides) {
    ui.painter().line_segment(between(side, rest, sides), Stroke::new(1.0, widgets::outline(ui)));
}

/// The panel's width in a wide window, its height in a tall one: half, or less to fit the cover.
fn size(avail: Vec2, sides: Sides, full: bool) -> f32 {
    let margin = f32::from(MARGIN);
    if avail.x > avail.y {
        // Cover on top of the songs: it is limited by the height, so the width follows it.
        let (half, height) = (avail.x / 2.0, avail.y - margin);
        if half - margin <= height && !full {
            (tall_cover(half - margin, height) + margin).max(MIN_SIDE_PANEL).min(half)
        } else {
            half
        }
    } else {
        // Cover beside the songs: it is limited by half the width, so the height follows it.
        let (half, width) = (avail.y / 2.0, avail.x - 2.0 * margin);
        let around = if sides.bottom { 2.0 * margin } else { margin };
        if width > half - margin { half.min(width / 2.0 + around) } else { half }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;
    #[test]
    fn the_line_parts_the_two_pages() {
        let area = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
        let (side, rest) = (area(0.0, 0.0, 400.0, 700.0), area(400.0, 0.0, 1000.0, 700.0));
        assert_eq!(between(side, rest, Sides::default()), [pos2(407.5, 15.0), pos2(407.5, 685.0)]);
    }

    #[test]
    fn the_panel_fits_its_cover() {
        let sides = Sides::default();
        // Wide: narrower than half; the keybinds keep the half.
        assert!(size(vec2(1280.0, 720.0), sides, false) < 640.0);
        assert_eq!(size(vec2(1280.0, 720.0), sides, true), 640.0);
        // Tall: as high as the cover (half the width inside the margins) and its margin.
        assert_eq!(size(vec2(800.0, 1200.0), sides, false), 400.0);
        // Tall and narrow: the cover is on top of the songs, so the half stays.
        assert_eq!(size(vec2(400.0, 1200.0), sides, false), 600.0);
    }
}
