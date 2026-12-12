//! The password field of the lock screen and the grant prompt: a box with a dot for each character typed. It is only
//! given the count, never the password (`authkit` holds that).

use egui::{Align2, Color32, FontId, Painter, Rect, Stroke, StrokeKind, pos2, vec2};

use crate::theme::Palette;

/// The field's size in points.
pub const SIZE: egui::Vec2 = vec2(400.0, 56.0);
/// Errors: a wrong password.
pub const ERROR: Color32 = Color32::from_rgb(0xe5, 0x64, 0x6e);

const DOT: f32 = 10.0;
/// As many as fit the field.
const MAX_DOTS: usize = 18;

/// What the field shows.
#[derive(Clone, Copy, Default)]
pub struct Field {
    /// Characters typed so far.
    pub typed: usize,
    /// The password is being checked.
    pub checking: bool,
    /// The last attempt failed.
    pub failed: bool,
}

/// Paints the field into `rect`.
pub fn draw(painter: &Painter, rect: Rect, field: Field, palette: &Palette) {
    let outline = if field.checking {
        palette.secondary
    } else if field.failed {
        ERROR
    } else {
        palette.outline
    };
    painter.rect(rect, 0.0, palette.surface, Stroke::new(1.0, outline), StrokeKind::Inside);
    let placeholder = if field.checking { Some("Checking…") } else { (field.typed == 0).then_some("Password") };
    if let Some(placeholder) = placeholder {
        let font = FontId::proportional(18.0);
        painter.text(rect.center(), Align2::CENTER_CENTER, placeholder, font, palette.secondary);
        return;
    }
    let dots = field.typed.min(MAX_DOTS);
    let step = DOT * 2.0;
    let left = rect.center().x - (dots - 1) as f32 * step / 2.0;
    for i in 0..dots {
        let center = pos2(left + i as f32 * step, rect.center().y);
        painter.rect_filled(Rect::from_center_size(center, vec2(DOT, DOT)), 0.0, palette.text);
    }
}
