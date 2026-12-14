//! The lock screen: the time, the date, the password field, the keyboard layout, Caps Lock, the battery and the last
//! error, in the middle of the screen, on black or on a wallpaper the caller has put there. A full screen, painted with a painter, so it works without a GPU. The
//! strings come ready to show. Ported from `deskkit/mockup/free/lock-classic.html`; sizes and places are the ones there.

use egui::{Align2, FontId, Painter, Pos2, Rect, TextFormat, pos2, text::LayoutJob, vec2};
use fastframe_fonts::Weight;

use crate::{
    password,
    system::Battery,
    theme::{self, Palette, oled},
    widgets,
};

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
    let centre = screen.center();
    if !content.wallpaper {
        painter.rect_filled(screen, 0.0, oled::GROUND);
    }
    time(painter, pos2(centre.x, centre.y - 120.0), &content.time);
    // A picture can be as light as the dim grey, dimmed or not.
    let color = if content.wallpaper { oled::INK } else { oled::DIM };
    let at = pos2(centre.x, centre.y - 29.0);
    widgets::text(painter, at, Align2::CENTER_CENTER, &content.date, 20.0, Weight::Regular, color, screen.width());
    let palette = Palette::desk();
    let width = password::SIZE.x.min(screen.width() - 32.0);
    let field = Rect::from_min_size(pos2(centre.x - width / 2.0, centre.y + 53.0), vec2(width, password::SIZE.y));
    let typed = password::Field {
        typed: content.typed,
        checking: content.checking,
        failed: content.message.is_some(),
        ..Default::default()
    };
    password::draw(painter, field, typed, &palette);
    password::under(painter, field, &content.layout, content.caps_lock, content.battery, &palette);
    if let Some(message) = &content.message {
        let font = FontId::new(13.0, theme::weighted(painter.ctx(), Weight::Regular));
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
