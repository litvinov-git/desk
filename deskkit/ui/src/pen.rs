//! What the hub's and the lock's look is drawn with: text at a weight, plates and borders with round corners, a card's title, bars, glyphs, key pills and caps, in the colours of `theme::oled`. Positions are on the screen, sizes are the
//! drafts' and grow by the pen's `unit`.

use egui::{Color32, CornerRadius, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, pos2, text::LayoutJob, vec2};
use fastframe_fonts::Weight;

use crate::{
    glyph::{self, Glyph},
    theme::{self, oled},
    widgets,
};

/// The corners of key pills and caps.
const KEY_RADIUS: f32 = 6.0;

/// Which end of a line of text its position is.
#[derive(Clone, Copy, PartialEq)]
pub enum At {
    Left,
    Center,
    Right,
}

/// The drawing tool. Positions are on the screen, sizes are the draft's and grow by `unit`.
#[derive(Clone)]
pub struct Pen {
    pub painter: Painter,
    pub unit: f32,
    pub(crate) ctx: egui::Context,
}

impl Pen {
    pub fn new(ui: &Ui, unit: f32) -> Self {
        Self::over(ui.painter(), unit)
    }

    /// For a screen with no `Ui`, only a painter.
    pub fn over(painter: &Painter, unit: f32) -> Self {
        Self { painter: painter.clone(), unit, ctx: painter.ctx().clone() }
    }

    pub fn font(&self, size: f32, weight: Weight) -> FontId {
        FontId::new(size * self.unit, theme::weighted(&self.ctx, weight))
    }

    /// One line of text centred on `at`'s height, cut with "…" at `room` points. Returns its width.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&self, at: Pos2, side: At, s: &str, size: f32, weight: Weight, color: Color32, room: f32) -> f32 {
        let mut job = LayoutJob::simple_singleline(s.into(), self.font(size, weight), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
        let galley = self.painter.layout_job(job);
        let width = galley.size().x;
        let left = match side {
            At::Left => at.x,
            At::Center => at.x - width / 2.0,
            At::Right => at.x - width,
        };
        self.painter.galley(pos2(left, at.y - galley.size().y / 2.0), galley, color);
        width
    }

    pub fn radius(&self, radius: f32) -> CornerRadius {
        CornerRadius::same((radius * self.unit).round().clamp(0.0, 255.0) as u8)
    }

    /// A filled rectangle with round corners.
    pub fn plate(&self, rect: Rect, radius: f32, fill: Color32) {
        self.painter.rect_filled(rect, self.radius(radius), fill);
    }

    pub fn border(&self, rect: Rect, radius: f32, color: Color32) {
        let stroke = Stroke::new(1.0, color);
        self.painter.rect_stroke(rect, self.radius(radius), stroke, StrokeKind::Inside);
    }

    /// A card's title in capitals at its top left, `beside` at its top right. The title is bright while the card has the
    /// keys (`focused`).
    pub fn title(&self, card: Rect, title: &str, beside: &str, focused: bool) {
        let ink = if focused { oled::INK } else { oled::DIM };
        let y = card.top() + 23.0 * self.unit;
        let (left, right) = (card.left() + 21.0 * self.unit, card.right() - 21.0 * self.unit);
        let room = card.width() - 42.0 * self.unit;
        self.text(pos2(left, y), At::Left, &title.to_uppercase(), 12.0, Weight::SemiBold, ink, room);
        self.text(pos2(right, y), At::Right, beside, 12.0, Weight::Medium, oled::DIM, room * 0.7);
    }

    pub fn glyph(&self, glyph: Glyph, centre: Pos2, size: f32, color: Color32) {
        glyph::paint(&self.painter, glyph, centre, size * self.unit, color);
    }

    /// A bar with round ends, `fraction` of it lit.
    pub fn bar(&self, rect: Rect, fraction: f32) {
        let radius = rect.height() / 2.0 / self.unit;
        self.plate(rect, radius, oled::RAISE);
        let lit = rect.width() * fraction.clamp(0.0, 1.0);
        if lit >= 1.0 {
            self.plate(Rect::from_min_size(rect.min, vec2(lit.max(rect.height()), rect.height())), radius, oled::INK);
        }
    }

    pub fn line(&self, from: Pos2, to: Pos2) {
        self.painter.line_segment([from, to], Stroke::new(1.0, oled::LINE));
    }

    /// Down and up arrows with what moves each way, ending at `right`.
    pub fn traffic(&self, right: Pos2, down: &str, up: &str, size: f32, color: Color32) {
        let mut x = right.x;
        for (mark, text) in [(Glyph::Up, up), (Glyph::Down, down)] {
            x -= self.text(pos2(x, right.y), At::Right, text, size, Weight::Medium, color, x) + 9.0 * self.unit;
            self.glyph(mark, pos2(x, right.y), size, color);
            x -= 14.0 * self.unit;
        }
    }

    pub(crate) fn cap_width(&self, key: &str) -> f32 {
        let galley = self.painter.layout_no_wrap(key.into(), self.font(11.0, Weight::Medium), oled::SOFT);
        (galley.size().x + 12.0 * self.unit).max(20.0 * self.unit)
    }

    /// A name with its key underlined in it (`widgets::marked`), laid out to be drawn.
    pub(crate) fn marked(&self, key: &str, name: &str, size: f32, weight: Weight) -> std::sync::Arc<egui::Galley> {
        let font = self.font(size, weight);
        self.painter.layout_job(widgets::marked(key, name, font, oled::INK, oled::DIM, true))
    }

    pub(crate) fn pill_width(&self, key: &str, name: &str) -> f32 {
        self.marked(key, name, 12.5, Weight::Regular).size().x + 20.0 * self.unit
    }

    /// A key hint from `left`, centred on its height: a pill with the name of what the key does, the key underlined in
    /// it. Returns its width.
    pub fn pill(&self, left: Pos2, key: &str, name: &str) -> f32 {
        let text = self.marked(key, name, 12.5, Weight::Regular);
        let width = text.size().x + 20.0 * self.unit;
        let rect = Rect::from_min_size(pos2(left.x, left.y - 13.0 * self.unit), vec2(width, 26.0 * self.unit));
        self.border(rect, KEY_RADIUS, oled::LINE);
        let at = pos2(rect.left() + 10.0 * self.unit, left.y - text.size().y / 2.0);
        self.painter.galley(at, text, oled::DIM);
        width
    }

    /// A key cap from `left`, centred on its height. Returns its width.
    pub fn cap(&self, left: Pos2, key: &str) -> f32 {
        let width = self.cap_width(key);
        let rect = Rect::from_min_size(pos2(left.x, left.y - 10.0 * self.unit), vec2(width, 20.0 * self.unit));
        self.border(rect, KEY_RADIUS, oled::EDGE);
        self.text(rect.center(), At::Center, key, 11.0, Weight::Medium, oled::SOFT, width);
        width
    }

    /// A key cap that ends at `right`.
    pub fn cap_to(&self, right: Pos2, key: &str) -> f32 {
        let width = self.cap_width(key);
        self.cap(right - vec2(width, 0.0), key)
    }
}
