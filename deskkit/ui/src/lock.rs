//! The lock screen: the time, the date, the password field, the keyboard layout, Caps Lock and the battery. A full
//! screen, painted with a painter, so it works without a GPU. The strings come ready to show.

use egui::{Align2, FontId, Painter, Pos2, Rect, pos2};

use crate::{battery, password, system::Battery, theme::Palette};

const TIME: f32 = 136.0;
const DATE: f32 = 24.0;
const TEXT: f32 = 17.0;

/// Everything the lock screen shows; it is only drawn again when this changes.
#[derive(Clone, Default, PartialEq)]
pub struct Content {
    pub time: String,
    pub date: String,
    pub battery: Option<Battery>,
    pub layout: String,
    pub caps_lock: bool,
    /// Characters typed so far.
    pub typed: usize,
    pub checking: bool,
    pub message: Option<String>,
}

/// Paints the screen: a column in the middle with the time, the date and the field. Under the field the layout and the
/// battery face each other, with Caps Lock between.
pub fn draw(painter: &Painter, screen: Rect, content: &Content, palette: &Palette) {
    let (text, secondary) = (palette.text, palette.secondary);
    let center = screen.center();
    let at = |y: f32| pos2(center.x, center.y + y);
    let label = |pos: Pos2, anchor, size, color, string: &str| {
        painter.text(pos, anchor, string, FontId::proportional(size), color);
    };

    painter.rect_filled(screen, 0.0, palette.window);
    label(at(-130.0), Align2::CENTER_CENTER, TIME, text, &content.time);
    label(at(-26.0), Align2::CENTER_CENTER, DATE, secondary, &content.date);
    let field = Rect::from_center_size(at(86.0), password::SIZE);
    let typed = password::Field { typed: content.typed, checking: content.checking, failed: content.message.is_some() };
    password::draw(painter, field, typed, palette);

    let below = field.bottom() + 16.0;
    label(pos2(field.left(), below), Align2::LEFT_TOP, TEXT, secondary, &content.layout);
    if content.caps_lock {
        label(pos2(center.x, below), Align2::CENTER_TOP, TEXT, text, "Caps Lock");
    }
    if let Some(battery) = content.battery {
        // Level with the middle of the layout's name.
        let right = pos2(field.right(), below + 10.0);
        battery::draw(painter, right, battery, TEXT, secondary, palette.window);
    }
    if let Some(message) = &content.message {
        label(pos2(center.x, below + 48.0), Align2::CENTER_TOP, TEXT, password::ERROR, message);
    }
}
