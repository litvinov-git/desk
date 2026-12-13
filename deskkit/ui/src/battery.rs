//! The battery: its percentage and a gauge, with a bolt across the gauge while plugged in. Drawn with a painter, so it
//! looks the same in every app, the lock screen included.

use crate::{password::ERROR, system::Battery};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

/// At or below this percentage an unplugged battery is shown as an error.
const LOW: u8 = 15;
const GAUGE: egui::Vec2 = vec2(28.0, 14.0);
const NUB: egui::Vec2 = vec2(2.0, 6.0);
/// Between the percentage and the gauge.
const GAP: f32 = 8.0;
pub const GAUGE_WIDTH: f32 = GAUGE.x + NUB.x;

/// The width of the whole indicator with text of `size`.
pub fn width(painter: &Painter, battery: Battery, size: f32) -> f32 {
    let text = painter.layout_no_wrap(label(battery), FontId::proportional(size), Color32::WHITE);
    text.size().x + GAP + GAUGE_WIDTH
}

fn label(battery: Battery) -> String {
    format!("{}%", battery.percent)
}

/// The gauge alone, ending at `right`, `GAUGE_WIDTH` wide. Returns the colour it was drawn in.
pub fn gauge(painter: &Painter, right: Pos2, battery: Battery, quiet: Color32, background: Color32) -> Color32 {
    let low = !battery.plugged && battery.percent <= LOW;
    let tint = if low { ERROR } else { quiet };

    let body = Rect::from_min_size(right - vec2(GAUGE_WIDTH, GAUGE.y / 2.0), GAUGE);
    let tip = pos2(body.right(), right.y - NUB.y / 2.0);
    painter.rect_filled(Rect::from_min_size(tip, NUB), 0.0, tint);
    painter.rect_stroke(body, 0.0, Stroke::new(1.0, tint), StrokeKind::Inside);
    let mut level = body.shrink(3.0);
    level.set_width(level.width() * f32::from(battery.percent) / 100.0);
    painter.rect_filled(level, 0.0, tint);

    if battery.plugged {
        bolt(painter, body.center(), tint, background);
    }
    tint
}

/// The percentage and the gauge, ending at `right`, in the `quiet` colour unless the charge needs attention.
/// `background` is what is under it, to set the bolt off.
pub fn draw(painter: &Painter, right: Pos2, battery: Battery, size: f32, quiet: Color32, background: Color32) {
    let tint = gauge(painter, right, battery, quiet, background);
    let at = pos2(right.x - GAUGE_WIDTH - GAP, right.y);
    painter.text(at, Align2::RIGHT_CENTER, label(battery), FontId::proportional(size), tint);
}

/// A lightning bolt, edged with `edge` to stand out from what is under it.
fn bolt(painter: &Painter, center: Pos2, fill: Color32, edge: Color32) {
    let at = |x: f32, y: f32| center + vec2(x, y);
    let outline = vec![at(3.0, -10.0), at(-6.0, 1.5), at(-1.0, 1.5), at(-3.0, 10.0), at(6.0, -1.5), at(1.0, -1.5)];
    painter.add(Shape::closed_line(outline, Stroke::new(3.0, edge)));
    // egui only fills convex shapes: two triangles that overlap in the middle.
    for half in [[at(3.0, -10.0), at(1.5, 1.5), at(-6.0, 1.5)], [at(-3.0, 10.0), at(-1.5, -1.5), at(6.0, -1.5)]] {
        painter.add(Shape::convex_polygon(half.to_vec(), fill, Stroke::NONE));
    }
}
