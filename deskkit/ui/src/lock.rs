//! The lock screen: the time, the date, the password field, the keyboard layout, Caps Lock, the battery and the last
//! error, in the middle of the screen, on black or on a wallpaper the caller has put there. A full screen, painted with a painter, so it works without a GPU. The
//! strings come ready to show. Ported from `deskkit/mockup/free/lock-classic.html`; sizes and places are the ones there.

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, TextFormat, pos2, text::LayoutJob, vec2};
use fastframe_fonts::Weight;

use crate::{
    glyph::Glyph,
    password,
    pen::{At, Pen},
    system::Battery,
    theme::{self, oled},
};

/// The field's size; a narrower screen has a narrower one.
const FIELD: egui::Vec2 = vec2(524.0, 52.0);
/// As many dots as are shown.
const MAX_DOTS: usize = 18;
/// At or below this percentage an unplugged battery is shown as an error.
const LOW: u8 = 15;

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
    /// A picture is behind the screen already, so the black ground is left out.
    pub wallpaper: bool,
}

/// Paints the screen. What is above the field keeps its place whatever is under it.
pub fn draw(painter: &Painter, screen: Rect, content: &Content) {
    let pen = Pen::over(painter, 1.0);
    let centre = screen.center();
    if !content.wallpaper {
        painter.rect_filled(screen, 0.0, oled::GROUND);
    }
    time(painter, pos2(centre.x, centre.y - 120.0), &content.time);
    pen.text(
        pos2(centre.x, centre.y - 29.0),
        At::Center,
        &content.date,
        20.0,
        Weight::Regular,
        // A picture can be as light as the dim grey, dimmed or not.
        if content.wallpaper { oled::INK } else { oled::DIM },
        screen.width(),
    );
    let width = FIELD.x.min(screen.width() - 32.0);
    let field = Rect::from_min_size(pos2(centre.x - width / 2.0, centre.y + 53.0), vec2(width, FIELD.y));
    password_field(&pen, field, content);
    pills(&pen, field, content);
    if let Some(message) = &content.message {
        let font = pen.font(13.0, Weight::Regular);
        let galley = painter.layout(message.clone(), font, password::ERROR, width - 8.0);
        painter.galley(pos2(field.left() + 4.0, field.bottom() + 56.0), galley, password::ERROR);
    }
}

/// The time, large, its figures a little closer than the font sets them.
fn time(painter: &Painter, at: Pos2, time: &str) {
    let format = TextFormat {
        font_id: FontId::new(128.0, theme::weighted(painter.ctx(), Weight::SemiBold)),
        extra_letter_spacing: -5.0,
        color: oled::INK,
        ..Default::default()
    };
    let galley = painter.layout_job(LayoutJob::single_section(time.into(), format));
    painter.galley(Align2::CENTER_CENTER.anchor_size(at, galley.size()).min, galley, oled::INK);
}

/// A lock, a dot for each character typed with the caret after them, "Password" or "Checking…", and the mark of Enter.
fn password_field(pen: &Pen, rect: Rect, content: &Content) {
    let y = rect.center().y;
    let at = |x: f32| pos2(rect.left() + x, y);
    let outline = if content.checking {
        oled::LINE
    } else if content.message.is_some() {
        password::ERROR
    } else if content.typed > 0 {
        oled::ACCENT
    } else {
        oled::LINE
    };
    pen.plate(rect, 10.0, oled::RAISE);
    pen.border(rect, 10.0, outline);
    padlock(pen, at(25.0));
    let caret = |x: f32| {
        let caret = Rect::from_min_size(pos2(rect.left() + x, y - 10.0), vec2(1.5, 20.0));
        pen.painter.rect_filled(caret, 0.0, oled::INK);
    };
    let says = |x: f32, text: &str| {
        pen.text(at(x), At::Left, text, 15.0, Weight::Regular, oled::DIM, rect.width() - x);
    };
    if content.checking {
        says(46.0, "Checking…");
    } else if content.typed == 0 {
        caret(47.0);
        says(60.0, "Password");
    } else {
        let dots = content.typed.min(MAX_DOTS);
        for i in 0..dots {
            pen.painter.circle_filled(at(50.5 + i as f32 * 18.0), 4.5, oled::INK);
        }
        caret(46.0 + dots as f32 * 18.0 + 3.0);
    }
}

fn padlock(pen: &Pen, centre: Pos2) {
    pen.glyph(Glyph::Lock, centre, 18.0, oled::DIM);
}

/// Under the field: the keyboard layout and Caps Lock at its left, the battery at its right.
fn pills(pen: &Pen, field: Rect, content: &Content) {
    let top = field.bottom() + 12.0;
    let pill = |left: f32, width: f32| Rect::from_min_size(pos2(left, top), vec2(width, 32.0));
    let measure =
        |text: &str, weight| pen.painter.layout_no_wrap(text.into(), pen.font(13.0, weight), oled::INK).size().x;
    // A plate with a glyph and words.
    let marked = |rect: Rect, glyph, text: &str, color: Color32, border: Color32| {
        pen.plate(rect, 16.0, oled::RAISE);
        pen.border(rect, 16.0, border);
        pen.glyph(glyph, pos2(rect.left() + 22.0, rect.center().y), 18.0, color);
        let at = pos2(rect.left() + 39.0, rect.center().y);
        pen.text(at, At::Left, text, 13.0, Weight::Regular, color, rect.width() - 52.0);
    };
    let mut right = field.right();
    if let Some(battery) = content.battery {
        let low = !battery.plugged && battery.percent <= LOW;
        let reads = match battery.plugged {
            true => format!("{}% · plugged in", battery.percent),
            false => format!("{}%", battery.percent),
        };
        let width = measure(&reads, Weight::Regular) + 52.0;
        let (color, border) = if low { (password::ERROR, password::ERROR) } else { (oled::INK, oled::LINE) };
        marked(pill(right - width, width), Glyph::Battery(battery.percent), &reads, color, border);
        right -= width + 8.0;
    }
    let caps = measure("Caps Lock", Weight::SemiBold) + 28.0;
    let mut left = field.left();
    if !content.layout.is_empty() {
        // A long layout name gives way to what is beside it.
        let room = right - left - if content.caps_lock { caps + 8.0 } else { 0.0 };
        let width = (measure(&content.layout, Weight::Regular) + 52.0).min(room.max(52.0));
        marked(pill(left, width), Glyph::Keyboard, &content.layout, oled::INK, oled::LINE);
        left += width + 8.0;
    }
    if content.caps_lock {
        let rect = pill(left, caps);
        pen.plate(rect, 16.0, oled::INK);
        pen.text(rect.center(), At::Center, "Caps Lock", 13.0, Weight::SemiBold, oled::GROUND, caps);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame of `content` on a screen of this size; the texts drawn and where.
    fn drawn(size: egui::Vec2, content: &Content) -> Vec<(String, Pos2)> {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| draw(ui.painter(), screen, content));
        output.textures_delta.clear();
        output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((t.galley.text().to_string(), t.pos)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn it_says_what_is_going_on_and_the_time_stays_put() {
        let size = vec2(1920.0, 1080.0);
        let idle = Content { time: "14:07".into(), ..Default::default() };
        let has = |texts: &[(String, Pos2)], text: &str| texts.iter().any(|t| t.0 == text);
        let first = drawn(size, &idle);
        assert!(has(&first, "Password") && !has(&first, "Caps Lock"));
        let busy = Content { typed: 40, checking: true, ..idle.clone() };
        assert!(has(&drawn(size, &busy), "Checking…"));
        let failed = Content {
            caps_lock: true,
            layout: "A layout with a name far too long for the room that there is under the field".into(),
            battery: Some(Battery { percent: 8, plugged: false }),
            message: Some("The account is locked due to 3 failed logins.\n(10 minutes left to unlock)".into()),
            ..idle.clone()
        };
        let texts = drawn(size, &failed);
        assert!(has(&texts, "Caps Lock") && has(&texts, "8%"));
        assert_eq!(first[0], texts[0]);
        // Screens no monitor has draw something too.
        for size in [vec2(320.0, 200.0), vec2(40.0, 40.0), vec2(0.0, 0.0)] {
            drawn(size, &failed);
        }
    }
}
