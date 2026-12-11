//! How the lock screen looks: the time, the date, a password field, the
//! keyboard layout and the battery. Square corners and flat colors.

use std::ffi::CStr;

use egui::{
    Align2, Color32, Context, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2,
};

use super::battery::Battery;
use crate::settings::LockStyle;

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

const FIELD_WIDTH: f32 = 400.0;
const FIELD_HEIGHT: f32 = 56.0;
const DOT: f32 = 10.0;
/// As many as fit the field.
const MAX_DOTS: usize = 18;

/// At or below this percentage an unplugged battery is shown as an error.
const LOW_BATTERY: u8 = 15;

/// 0xRRGGBBAA, like all colors in the configuration.
pub fn color(rgba: u32) -> Color32 {
    let [r, g, b, a] = rgba.to_be_bytes();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// A column in the middle of the screen: time, date and the field. Under the
/// field the layout and the battery face each other, with Caps Lock between.
pub fn draw(context: &Context, screen: Rect, content: &Content, style: &LockStyle) {
    let painter = context.layer_painter(egui::LayerId::background());
    let (text, secondary) = (color(style.text), color(style.secondary));
    let center = screen.center();
    let at = |y: f32| pos2(center.x, center.y + y);
    let label = |pos: Pos2, anchor, size, color, string: &str| {
        painter.text(pos, anchor, string, FontId::proportional(size), color);
    };

    painter.rect_filled(screen, 0.0, color(style.background));
    label(
        at(-130.0),
        Align2::CENTER_CENTER,
        136.0,
        text,
        &content.time,
    );
    label(
        at(-26.0),
        Align2::CENTER_CENTER,
        24.0,
        secondary,
        &content.date,
    );
    let field = Rect::from_center_size(at(86.0), vec2(FIELD_WIDTH, FIELD_HEIGHT));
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
            18.0,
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

    let below = field.bottom() + 16.0;
    label(
        pos2(field.left(), below),
        Align2::LEFT_TOP,
        17.0,
        secondary,
        &content.layout,
    );
    if content.caps_lock {
        label(
            pos2(center.x, below),
            Align2::CENTER_TOP,
            17.0,
            text,
            "Caps Lock",
        );
    }
    if let Some(battery) = content.battery {
        // Level with the middle of the layout's name.
        draw_battery(&painter, pos2(field.right(), below + 10.0), battery, style);
    }
    if let Some(message) = &content.message {
        label(
            pos2(center.x, below + 48.0),
            Align2::CENTER_TOP,
            17.0,
            color(style.error),
            message,
        );
    }
}

/// The percentage and a gauge, ending at `right`, with a bolt across the gauge
/// while plugged in.
fn draw_battery(painter: &Painter, right: Pos2, battery: Battery, style: &LockStyle) {
    let low = !battery.plugged && battery.percent <= LOW_BATTERY;
    // As quiet as the layout's name, unless it needs attention.
    let tint = color(if low { style.error } else { style.secondary });

    let gauge = vec2(28.0, 14.0);
    let nub = vec2(2.0, 6.0);
    let body = Rect::from_min_size(right - vec2(gauge.x + nub.x, gauge.y / 2.0), gauge);
    let tip = pos2(body.right(), right.y - nub.y / 2.0);
    painter.rect_filled(Rect::from_min_size(tip, nub), 0.0, tint);
    painter.rect_stroke(body, 0.0, Stroke::new(1.0, tint), StrokeKind::Inside);
    let mut level = body.shrink(3.0);
    level.set_width(level.width() * f32::from(battery.percent) / 100.0);
    painter.rect_filled(level, 0.0, tint);

    if battery.plugged {
        draw_bolt(painter, body.center(), tint, color(style.background));
    }

    painter.text(
        pos2(body.left() - 8.0, right.y),
        Align2::RIGHT_CENTER,
        format!("{}%", battery.percent),
        FontId::proportional(17.0),
        tint,
    );
}

/// A lightning bolt, edged with `edge` to stand out from what is under it.
fn draw_bolt(painter: &Painter, center: Pos2, fill: Color32, edge: Color32) {
    let at = |x: f32, y: f32| center + vec2(x, y);
    let outline = vec![
        at(3.0, -10.0),
        at(-6.0, 1.5),
        at(-1.0, 1.5),
        at(-3.0, 10.0),
        at(6.0, -1.5),
        at(1.0, -1.5),
    ];
    painter.add(Shape::closed_line(outline, Stroke::new(3.0, edge)));
    // egui only fills convex shapes: two triangles that overlap in the middle.
    for half in [
        [at(3.0, -10.0), at(1.5, 1.5), at(-6.0, 1.5)],
        [at(-3.0, 10.0), at(-1.5, -1.5), at(6.0, -1.5)],
    ] {
        painter.add(Shape::convex_polygon(half.to_vec(), fill, Stroke::NONE));
    }
}
