//! The field of every secret (the lock screen's password, the grant prompt's, a network's, a pairing PIN) and the pills
//! under it: the keyboard layout, Caps Lock and the battery. It is only given what it shows: of a password the count,
//! never the text (`authkit` holds that). Painted, so that a screen without a `Ui` can have it.

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use fastframe_fonts::Weight;

use crate::{
    glyph::{self, Glyph},
    system::Battery,
    theme::Palette,
    widgets,
};

/// The field's size in points; where there is less room it is narrower or lower.
pub const SIZE: egui::Vec2 = vec2(524.0, 52.0);
/// Errors: a wrong password.
pub const ERROR: Color32 = Color32::from_rgb(0xe5, 0x64, 0x6e);
/// As many dots as are shown.
const MAX_DOTS: usize = 18;
const RADIUS: f32 = 10.0;
/// The height of the pills under the field, and the room above them.
const PILL: f32 = 32.0;
const BELOW: f32 = 12.0;

/// What the field shows.
#[derive(Clone, Copy, Default)]
pub struct Field<'a> {
    /// Characters typed so far.
    pub typed: usize,
    /// The password is being checked.
    pub checking: bool,
    /// The last attempt failed.
    pub failed: bool,
    /// What is typed, where it is no secret from who sees the screen (a PIN to compare): written out, not as dots.
    pub shown: Option<&'a str>,
    /// What an empty field says; "Password" without one.
    pub hint: Option<&'a str>,
}

/// The colour of the border of a field being typed into.
fn accent(palette: &Palette) -> Color32 {
    palette.secondary.gamma_multiply(0.87)
}

fn plate(painter: &Painter, rect: Rect, radius: f32, fill: Color32, line: Color32) {
    painter.rect(rect, radius, fill, Stroke::new(1.0, line), StrokeKind::Inside);
}

/// Paints the field into `rect`: a padlock, then a dot for each character typed with the caret after them, or "Checking…".
pub fn draw(painter: &Painter, rect: Rect, field: Field, palette: &Palette) {
    let y = rect.center().y;
    let at = |x: f32| pos2(rect.left() + x, y);
    let typed = field.shown.map_or(field.typed, |s| s.chars().count());
    let outline = if field.checking {
        palette.outline
    } else if field.failed {
        ERROR
    } else if typed > 0 {
        accent(palette)
    } else {
        palette.outline
    };
    plate(painter, rect, RADIUS, palette.surface, outline);
    glyph::paint(painter, Glyph::Lock, at(25.0), 18.0, palette.secondary);
    let caret = |x: f32| {
        let caret = Rect::from_min_size(pos2(rect.left() + x, y - 10.0), vec2(1.5, 20.0));
        painter.rect_filled(caret, 0.0, palette.text);
    };
    let says = |x: f32, text: &str, size: f32, color: Color32| {
        widgets::text(painter, at(x), Align2::LEFT_CENTER, text, size, Weight::Regular, color, rect.width() - x - 8.0)
    };
    if field.checking {
        says(46.0, "Checking…", 15.0, palette.secondary);
    } else if typed == 0 {
        caret(47.0);
        says(60.0, field.hint.unwrap_or("Password"), 15.0, palette.secondary);
    } else if let Some(shown) = field.shown {
        let width = says(46.0, shown, 18.0, palette.text);
        caret(46.0 + width + 3.0);
    } else {
        let dots = typed.min(MAX_DOTS);
        for i in 0..dots {
            painter.circle_filled(at(50.5 + i as f32 * 18.0), 4.5, palette.text);
        }
        caret(46.0 + dots as f32 * 18.0 + 3.0);
    }
}

/// How much room [`under`] takes below a field.
pub const UNDER: f32 = BELOW + PILL;

/// Under `field`: the keyboard layout (left out if empty) and Caps Lock at its left, the battery at its right.
pub fn under(
    painter: &Painter,
    field: Rect,
    layout: &str,
    caps_lock: bool,
    battery: Option<Battery>,
    palette: &Palette,
) {
    let top = field.bottom() + BELOW;
    let pill = |left: f32, width: f32| Rect::from_min_size(pos2(left, top), vec2(width, PILL));
    let measure = |text: &str, weight| {
        let font = FontId::new(13.0, crate::theme::weighted(painter.ctx(), weight));
        painter.layout_no_wrap(text.into(), font, palette.text).size().x
    };
    let words = |at: Pos2, side, text: &str, weight, color, room| {
        widgets::text(painter, at, side, text, 13.0, weight, color, room);
    };
    // A plate with a glyph and words.
    let marked = |rect: Rect, glyph, text: &str, color: Color32, line: Color32| {
        plate(painter, rect, PILL / 2.0, palette.surface, line);
        glyph::paint(painter, glyph, pos2(rect.left() + 22.0, rect.center().y), 18.0, color);
        let at = pos2(rect.left() + 39.0, rect.center().y);
        words(at, Align2::LEFT_CENTER, text, Weight::Regular, color, rect.width() - 52.0);
    };
    let mut right = field.right();
    if let Some(battery) = battery {
        let reads = battery.says(None);
        let width = measure(&reads, Weight::Regular) + 52.0;
        let (color, line) = if battery.low() { (ERROR, ERROR) } else { (palette.text, palette.outline) };
        marked(pill(right - width, width), Glyph::Battery(battery.percent), &reads, color, line);
        right -= width + 8.0;
    }
    let caps = measure("Caps Lock", Weight::SemiBold) + 28.0;
    let mut left = field.left();
    if !layout.is_empty() {
        // A long layout name gives way to what is beside it.
        let room = right - left - if caps_lock { caps + 8.0 } else { 0.0 };
        let width = (measure(layout, Weight::Regular) + 52.0).min(room.max(52.0));
        marked(pill(left, width), Glyph::Keyboard, layout, palette.text, palette.outline);
        left += width + 8.0;
    }
    if caps_lock {
        let rect = pill(left, caps);
        painter.rect_filled(rect, PILL / 2.0, palette.text);
        words(rect.center(), Align2::CENTER_CENTER, "Caps Lock", Weight::SemiBold, palette.window, caps);
    }
}
