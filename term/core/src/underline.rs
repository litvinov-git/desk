//! Underlines as kitty draws them (its `decorations.c`, default `thin-sparse` curl, and the underline
//! exclusion of `fonts.c`): each style is a bitmap of one cell in whole pixels, repeated along the text, with
//! the font giving the position and the thickness. Where a glyph of the cell reaches into the underline (a
//! descender) the underline leaves a gap around it.

use ghostty_vt::style::{RgbColor, Underline};

use crate::font::Metrics;

/// The shape of a style, which is the index of its pattern.
pub(crate) fn slot(style: Underline) -> usize {
    match style {
        Underline::Double => 1,
        Underline::Dotted => 2,
        Underline::Dashed => 3,
        Underline::Curly => 4,
        _ => 0,
    }
}

/// An underline over one cell: coverage per pixel, and the rows it spans.
pub(crate) struct Pattern {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    /// The first row that has anything, and how many rows it takes: what a glyph is tested against.
    pub top: u32,
    rows: u32,
}

/// The patterns of all styles for a cell, by `slot`.
pub(crate) fn patterns(m: &Metrics) -> Vec<Pattern> {
    [Underline::Single, Underline::Double, Underline::Dotted, Underline::Dashed, Underline::Curly]
        .into_iter()
        .map(|style| Pattern::new(style, m))
        .collect()
}

impl Pattern {
    fn new(style: Underline, m: &Metrics) -> Self {
        let (w, h) = (m.width as u32, m.height as u32);
        let thickness = m.stroke as u32;
        let position = m.underline.max(0.0) as u32;
        let mut pattern = Self { width: w, height: h, pixels: vec![0; (w * h) as usize], top: 0, rows: 0 };
        // A straight underline: its thickness, centred on the font's position, kept in the cell.
        let top = position.saturating_sub(thickness / 2);
        let rows = thickness.min(h.saturating_sub(top));
        match style {
            Underline::Double => {
                let (h, t, p) = (h as i32, thickness as i32, position as i32);
                let a = (if p > t { p - t } else { 0 }).min(h - 1);
                let b = p.min(h - 1);
                let (mut top, mut bottom) = (a.min(b), a.max(b));
                let deficit = 2 - (bottom - top);
                if deficit > 0 {
                    if bottom + deficit < h {
                        bottom += deficit;
                    } else if bottom < h - 1 {
                        bottom += 1;
                        if deficit > 1 {
                            top -= deficit - 1;
                        }
                    } else {
                        top -= deficit;
                    }
                }
                let (top, bottom) = (top.clamp(0, h - 1) as u32, bottom.clamp(0, h - 1) as u32);
                pattern.fill(top, 1, 0, w);
                pattern.fill(bottom, 1, 0, w);
                (pattern.top, pattern.rows) = (top, bottom + 1 - top);
            }
            Underline::Dotted => {
                let dots = (w / (2 * thickness.max(1))).max(1);
                // The dots are `size` wide, the gaps between them share the rest of the cell.
                let size = (w / (2 * dots)).max(1);
                let mut gaps = vec![size; dots as usize];
                for i in 0..w.saturating_sub(2 * dots * size) {
                    gaps[i as usize % dots as usize] += 1;
                }
                gaps[0] /= 2;
                let mut start = 0;
                for (j, gap) in gaps.iter().enumerate() {
                    start += gap;
                    pattern.fill(top, rows, j as u32 * size + start, size);
                }
                (pattern.top, pattern.rows) = (top, rows);
            }
            Underline::Dashed => {
                let quarter = w / 4;
                let dash = w - 3 * quarter;
                pattern.fill(top, rows, 0, dash);
                pattern.fill(top, rows, 3 * quarter, dash);
                (pattern.top, pattern.rows) = (top, rows);
            }
            Underline::Curly => pattern.curl(position, thickness),
            _ => {
                pattern.fill(top, rows, 0, w);
                (pattern.top, pattern.rows) = (top, rows);
            }
        }
        pattern
    }

    fn fill(&mut self, top: u32, rows: u32, from: u32, len: u32) {
        for row in top..(top + rows).min(self.height) {
            for column in from..(from + len).min(self.width) {
                self.pixels[(row * self.width + column) as usize] = 255;
            }
        }
    }

    /// A cosine, one wave to the cell, drawn with Wu's antialiasing.
    fn curl(&mut self, position: u32, thickness: u32) {
        let (w, h) = (self.width, self.height);
        if w < 2 {
            return;
        }
        let max_y = h - 1;
        let xfactor = std::f64::consts::TAU / f64::from(w - 1);
        let half = thickness / 2 + thickness % 2;
        let mut position = position.min(h.saturating_sub(half));
        let thickness = thickness.min(h.saturating_sub(position + 1)).max(1);
        let max_height = h - position.saturating_sub(thickness / 2);
        let half_height = (max_height / 4).max(1);
        let thickness = thickness - if thickness < 3 { 1 } else { 2 };
        position += half_height * 2;
        if position + half_height > max_y {
            position = max_y.saturating_sub(half_height);
        }
        let add = |pixels: &mut [u8], column: u32, row: i32, value: u8| {
            let row = (row + position as i32).clamp(0, max_y as i32) as u32;
            let at = &mut pixels[(row * w + column) as usize];
            *at = at.saturating_add(value);
        };
        for column in 0..w {
            let curve = f64::from(half_height) * (f64::from(column) * xfactor).cos();
            let (upper, lower) = ((curve - f64::from(thickness)).floor() as i32, curve.ceil() as i32);
            let lower_share = (255.0 * (curve - curve.floor()).abs()) as u8;
            add(&mut self.pixels, column, upper, 255 - lower_share);
            add(&mut self.pixels, column, lower, lower_share);
            for t in 1..=thickness as i32 {
                add(&mut self.pixels, column, upper + t, 255);
            }
        }
        let used = |row: u32| self.pixels[(row * w) as usize..((row + 1) * w) as usize].iter().any(|&v| v > 0);
        if let Some(first) = (0..h).find(|&row| used(row)) {
            let last = (0..h).rev().find(|&row| used(row)).unwrap_or(first);
            (self.top, self.rows) = (first, last + 1 - first);
        }
    }
}

/// An underlined stretch of one or two cells of a row, and the pixels the glyphs drew in it.
pub(crate) struct Span {
    pub x: f32,
    pub y: f32,
    pub cells: u32,
    pub shape: usize,
    pub color: RgbColor,
    /// Per pixel of the stretch, row by row: whether a glyph covers it.
    pub ink: Vec<bool>,
}

impl Span {
    pub fn new(m: &Metrics, [x, y]: [f32; 2], cells: u32, shape: usize, color: RgbColor) -> Self {
        let ink = vec![false; (cells * m.width as u32 * m.height as u32) as usize];
        Self { x, y, cells, shape, color, ink }
    }

    /// The underline as rectangles `[x, y, width, height]` with their coverage, with the gaps for glyphs.
    pub fn paint(&self, pattern: &Pattern, m: &Metrics, mut emit: impl FnMut([f32; 4], f32)) {
        let (w, h) = (pattern.width, pattern.height);
        for cell in 0..self.cells {
            let excluded = self.exclusion(pattern, cell, (m.stroke as u32).max(1));
            for row in pattern.top..(pattern.top + pattern.rows).min(h) {
                let line = &pattern.pixels[(row * w) as usize..((row + 1) * w) as usize];
                let mut column = 0;
                while column < w as usize {
                    let value = line[column];
                    if value == 0 || excluded[column] {
                        column += 1;
                        continue;
                    }
                    let start = column;
                    while column < w as usize && line[column] == value && !excluded[column] {
                        column += 1;
                    }
                    let rect =
                        [self.x + (cell * w) as f32 + start as f32, self.y + row as f32, (column - start) as f32, 1.0];
                    emit(rect, f32::from(value) / 255.0);
                }
            }
        }
    }

    /// The columns of a cell where the underline stays out: every column near one where a glyph reaches into
    /// the underline's rows, by `thickness` to either side. A glyph that only grazes the upper half of the
    /// underline is not taken as a descender.
    fn exclusion(&self, pattern: &Pattern, cell: u32, thickness: u32) -> Vec<bool> {
        let (w, h) = (pattern.width, pattern.height);
        let stride = self.cells * w;
        let inked = |x: u32, y: u32| self.ink[(y * stride + cell * w + x) as usize];
        let mut excluded = vec![false; w as usize];
        let (top, bottom) = (pattern.top, (pattern.top + pattern.rows).min(h));
        let mut max_overlap = 0;
        for x in 0..w {
            let mut y = top;
            while y < bottom && !excluded[x as usize] {
                if inked(x, y) {
                    while y + 1 < bottom && inked(x, y + 1) {
                        y += 1;
                    }
                    max_overlap = max_overlap.max(y - top + 1);
                    for dx in x.saturating_sub(thickness)..(x + thickness).min(w) {
                        excluded[dx as usize] = true;
                    }
                    break;
                }
                y += 1;
            }
        }
        if pattern.rows > 1 && max_overlap <= pattern.rows / 2 {
            excluded.fill(false);
        }
        excluded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metrics() -> Metrics {
        Metrics { width: 10.0, height: 20.0, baseline: 15.0, underline: 17.0, strikeout: 9.0, stroke: 1.0 }
    }

    /// The columns of the cell that the underline covers.
    fn covered(span: &Span, pattern: &Pattern, m: &Metrics) -> Vec<bool> {
        let mut columns = vec![false; m.width as usize];
        span.paint(pattern, m, |[x, _, w, _], _| (x as usize..(x + w) as usize).for_each(|c| columns[c] = true));
        columns
    }

    #[test]
    fn a_descender_leaves_a_gap_in_the_underline() {
        let m = metrics();
        let patterns = patterns(&m);
        let single = &patterns[slot(Underline::Single)];
        let mut span = Span::new(&m, [0.0, 0.0], 1, slot(Underline::Single), RgbColor::default());
        assert!(covered(&span, single, &m).iter().all(|&c| c), "nothing in the way");
        // A stem through the underline's row at column 5.
        for y in 10..20 {
            span.ink[y * 10 + 5] = true;
        }
        let columns = covered(&span, single, &m);
        assert!(!columns[5] && !columns[4], "the gap: {columns:?}");
        assert!(columns[0] && columns[9] && columns[6], "the rest stays: {columns:?}");
    }

    #[test]
    fn a_glyph_above_the_underline_changes_nothing() {
        let m = metrics();
        let patterns = patterns(&m);
        let mut span = Span::new(&m, [0.0, 0.0], 1, slot(Underline::Single), RgbColor::default());
        for y in 2..16 {
            span.ink[y * 10 + 5] = true;
        }
        assert!(covered(&span, &patterns[0], &m).iter().all(|&c| c));
    }

    #[test]
    fn every_style_has_pixels_inside_the_cell() {
        let m = metrics();
        for pattern in patterns(&m) {
            assert!(pattern.pixels.iter().any(|&v| v > 0));
            assert!(pattern.top + pattern.rows <= pattern.height);
            assert!(pattern.pixels[..(pattern.top * pattern.width) as usize].iter().all(|&v| v == 0));
        }
    }
}
