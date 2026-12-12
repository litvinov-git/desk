//! The grant prompt: what is asking for access, what it would get, and the password field. A full screen, drawn like
//! the lock screen. The strings come ready to show: whoever fills them escapes what a process said about itself.

use std::sync::Arc;

use egui::{Align2, Color32, FontId, Galley, Painter, Rect, pos2, vec2};

use crate::{password, theme::Palette};

/// The column's width in points.
const WIDTH: f32 = 560.0;
/// The labels' column, left of the values.
const LABEL: f32 = 110.0;
const TITLE: f32 = 28.0;
const TEXT: f32 = 16.0;
const ROW_GAP: f32 = 12.0;
const SECTION_GAP: f32 = 28.0;
/// Under the field: the line of the layout and Caps Lock, the error, and the hint.
const UNDER: f32 = 104.0;

/// Everything the prompt shows.
#[derive(Clone, Default, PartialEq)]
pub struct Content {
    /// Rows of label and value, in order.
    pub rows: Vec<(String, String)>,
    /// Characters typed so far.
    pub typed: usize,
    pub checking: bool,
    pub message: Option<String>,
    pub layout: String,
    pub caps_lock: bool,
}

/// Paints the prompt into the middle of `screen`.
pub fn draw(painter: &Painter, screen: Rect, content: &Content, palette: &Palette) {
    painter.rect_filled(screen, 0.0, palette.window);

    let wrap = |text: &str, color: Color32, width: f32| -> Arc<Galley> {
        painter.layout(text.to_owned(), FontId::proportional(TEXT), color, width)
    };
    let rows: Vec<_> = content
        .rows
        .iter()
        .map(|(label, value)| {
            let label = wrap(label, palette.secondary, LABEL);
            (label, wrap(value, palette.text, WIDTH - LABEL))
        })
        .collect();
    let height_of = |(label, value): &(Arc<Galley>, Arc<Galley>)| label.size().y.max(value.size().y);
    let rows_height: f32 = rows.iter().map(|row| height_of(row) + ROW_GAP).sum();
    let height = TITLE + SECTION_GAP + rows_height + SECTION_GAP + password::SIZE.y + UNDER;

    let center = screen.center().x;
    let left = center - WIDTH / 2.0;
    let mut y = (screen.center().y - height / 2.0).max(screen.top()).round();
    let label = |pos, anchor, size, color, text: &str| {
        painter.text(pos, anchor, text, FontId::proportional(size), color);
    };

    label(pos2(center, y), Align2::CENTER_TOP, TITLE, palette.text, "Allow access?");
    y += TITLE + SECTION_GAP;
    for row in rows {
        let step = height_of(&row) + ROW_GAP;
        let (name, value) = row;
        painter.galley(pos2(left, y), name, palette.secondary);
        painter.galley(pos2(left + LABEL, y), value, palette.text);
        y += step;
    }
    y += SECTION_GAP;

    let field = Rect::from_min_size(pos2(center - password::SIZE.x / 2.0, y), password::SIZE);
    let state = password::Field { typed: content.typed, checking: content.checking, failed: content.message.is_some() };
    password::draw(painter, field, state, palette);

    let below = field.bottom() + 16.0;
    label(pos2(field.left(), below), Align2::LEFT_TOP, TEXT, palette.secondary, &content.layout);
    if content.caps_lock {
        label(pos2(field.right(), below), Align2::RIGHT_TOP, TEXT, palette.text, "Caps Lock");
    }
    if let Some(message) = &content.message {
        label(pos2(center, below + 32.0), Align2::CENTER_TOP, TEXT, password::ERROR, message);
    }
    let hint = vec2(0.0, 72.0);
    label(pos2(center, below) + hint, Align2::CENTER_TOP, TEXT, palette.secondary, "Enter allows · Esc refuses");
}
