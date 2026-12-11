//! How the lock screen looks: the time, the date, a password field and the
//! keyboard layout. Square corners and flat colors.

use std::ffi::CStr;

use egui::{Align2, Color32, Context, FontId, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

use crate::settings::LockStyle;

/// Everything the lock screen shows; it is only drawn again when this changes.
#[derive(Clone, Default, PartialEq)]
pub struct Content {
    pub time: String,
    pub date: String,
    pub layout: String,
    pub caps_lock: bool,
    /// Characters typed so far.
    pub typed: usize,
    pub checking: bool,
    pub message: Option<String>,
}

/// The local time in `strftime` notation.
pub fn local_time(format: &CStr) -> String {
    let mut buffer = [0u8; 64];
    // Safety: the buffer's length is passed along with it.
    let length = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut local = std::mem::zeroed();
        libc::localtime_r(&now, &mut local);
        libc::strftime(
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            format.as_ptr(),
            &local,
        )
    };
    String::from_utf8_lossy(&buffer[..length]).into_owned()
}

const FIELD_WIDTH: f32 = 320.0;
const FIELD_HEIGHT: f32 = 44.0;
const DOT: f32 = 8.0;
/// As many as fit the field.
const MAX_DOTS: usize = 18;

/// 0xRRGGBBAA, like all colors in the configuration.
pub fn color(rgba: u32) -> Color32 {
    let [r, g, b, a] = rgba.to_be_bytes();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

pub fn draw(context: &Context, screen: Rect, content: &Content, style: &LockStyle) {
    let painter = context.layer_painter(egui::LayerId::background());
    let (text, secondary) = (color(style.text), color(style.secondary));
    let center = screen.center();
    let at = |y: f32| pos2(center.x, center.y + y);
    let label = |pos: Pos2, anchor, size, color, string: &str| {
        painter.text(pos, anchor, string, FontId::proportional(size), color);
    };

    painter.rect_filled(screen, 0.0, color(style.background));
    label(at(-120.0), Align2::CENTER_CENTER, 96.0, text, &content.time);
    label(
        at(-52.0),
        Align2::CENTER_CENTER,
        18.0,
        secondary,
        &content.date,
    );

    let field = Rect::from_center_size(at(24.0), vec2(FIELD_WIDTH, FIELD_HEIGHT));
    let outline = if content.checking {
        secondary
    } else if content.message.is_some() {
        color(style.error)
    } else {
        color(style.outline)
    };
    painter.rect(
        field,
        0.0,
        color(style.field),
        Stroke::new(1.0, outline),
        StrokeKind::Inside,
    );
    let placeholder = if content.checking {
        Some("Checking…")
    } else {
        (content.typed == 0).then_some("Password")
    };
    if let Some(placeholder) = placeholder {
        label(
            field.center(),
            Align2::CENTER_CENTER,
            15.0,
            secondary,
            placeholder,
        );
    } else {
        let dots = content.typed.min(MAX_DOTS);
        let step = DOT * 2.0;
        let left = field.center().x - (dots - 1) as f32 * step / 2.0;
        for i in 0..dots {
            let center = pos2(left + i as f32 * step, field.center().y);
            painter.rect_filled(Rect::from_center_size(center, vec2(DOT, DOT)), 0.0, text);
        }
    }

    let below = field.bottom() + 10.0;
    label(
        pos2(field.left(), below),
        Align2::LEFT_TOP,
        14.0,
        secondary,
        &content.layout,
    );
    if content.caps_lock {
        label(
            pos2(field.right(), below),
            Align2::RIGHT_TOP,
            14.0,
            text,
            "Caps Lock",
        );
    }
    if let Some(message) = &content.message {
        label(
            pos2(center.x, below + 32.0),
            Align2::CENTER_TOP,
            14.0,
            color(style.error),
            message,
        );
    }
}
