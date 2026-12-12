//! How the lock screen looks: the time, the date, a password field, the
//! keyboard layout and the battery. Square corners and flat colors.

use std::ffi::CStr;

use deskkit::{battery, password, system::Battery, theme::Palette};
use egui::{Align2, Color32, Context, FontId, Pos2, Rect, pos2};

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

/// The colors of the lock screen: the desktop palette, and a red for errors.
#[derive(Clone)]
pub struct Style {
    pub palette: Palette,
    pub background: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub error: Color32,
}

impl Style {
    pub fn desk() -> Self {
        let palette = Palette::desk();
        Self {
            background: palette.window,
            text: palette.text,
            secondary: palette.secondary,
            error: password::ERROR,
            palette,
        }
    }
}

/// The local time in `strftime` notation.
pub fn local_time(format: &CStr) -> String {
    let mut buffer = [0u8; 64];
    // Safety: the buffer's length is passed along with it.
    let length = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut local = std::mem::zeroed();
        libc::localtime_r(&now, &mut local);
        libc::strftime(buffer.as_mut_ptr().cast(), buffer.len(), format.as_ptr(), &local)
    };
    String::from_utf8_lossy(&buffer[..length]).into_owned()
}

/// A column in the middle of the screen: time, date and the field. Under the
/// field the layout and the battery face each other, with Caps Lock between.
pub fn draw(context: &Context, screen: Rect, content: &Content, style: &Style) {
    let painter = context.layer_painter(egui::LayerId::background());
    let (text, secondary) = (style.text, style.secondary);
    let center = screen.center();
    let at = |y: f32| pos2(center.x, center.y + y);
    let label = |pos: Pos2, anchor, size, color, string: &str| {
        painter.text(pos, anchor, string, FontId::proportional(size), color);
    };

    painter.rect_filled(screen, 0.0, style.background);
    label(at(-130.0), Align2::CENTER_CENTER, 136.0, text, &content.time);
    label(at(-26.0), Align2::CENTER_CENTER, 24.0, secondary, &content.date);
    let field = Rect::from_center_size(at(86.0), password::SIZE);
    let typed = password::Field { typed: content.typed, checking: content.checking, failed: content.message.is_some() };
    password::draw(&painter, field, typed, &style.palette);

    let below = field.bottom() + 16.0;
    label(pos2(field.left(), below), Align2::LEFT_TOP, 17.0, secondary, &content.layout);
    if content.caps_lock {
        label(pos2(center.x, below), Align2::CENTER_TOP, 17.0, text, "Caps Lock");
    }
    if let Some(battery) = content.battery {
        // Level with the middle of the layout's name.
        let right = pos2(field.right(), below + 10.0);
        battery::draw(&painter, right, battery, 17.0, style.secondary, style.background);
    }
    if let Some(message) = &content.message {
        label(pos2(center.x, below + 48.0), Align2::CENTER_TOP, 17.0, style.error, message);
    }
}
