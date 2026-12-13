//! The bar at the bottom of the window: a seekable progress line (the bar's top edge), previous / play-pause / next, the
//! song name and the time. It only draws and reports what was clicked; the app sends the commands.

use crate::text::fmt_time;
use crate::widgets::paint_text;
use egui::{Align, Color32, FontId, Layout, Pos2, Rect, Sense, Shape, Stroke, TextStyle, Ui, pos2, vec2};
use fastframe_ui::Slider;

/// The height of the row of controls.
const ROW_H: f32 = 28.0;
/// The space above and below the row: it keeps the round buttons clear of the progress line and its thumb.
const GAP: i8 = 6;

/// The playbar's own state.
#[derive(Default)]
pub struct State {
    /// Position (seconds) while the user is dragging the progress line.
    drag: Option<f32>,
}

/// What the bar shows.
pub struct Data<'a> {
    /// Playing, not paused: the middle button is a pause button.
    pub playing: bool,
    /// How far into the song, in seconds.
    pub elapsed: f32,
    /// The song's length, in seconds (0 when unknown: the line is disabled).
    pub total: f32,
    /// The song's name, as "Title — Artist".
    pub name: &'a str,
}

/// What the user did to the bar this frame.
#[derive(Default)]
pub struct Out {
    /// The progress line was let go at this many seconds.
    pub seek: Option<f32>,
    /// The previous button was clicked.
    pub prev: bool,
    /// The play/pause button was clicked.
    pub toggle: bool,
    /// The next button was clicked.
    pub next: bool,
    /// The song name was clicked.
    pub name: bool,
}

/// The bar as the bottom panel of the window, without a margin or a separator: its top edge is the progress line.
pub fn panel(ui: &mut Ui, st: &mut State, data: &Data) -> Out {
    let frame = egui::Frame::side_top_panel(ui.style()).inner_margin(egui::Margin::ZERO);
    egui::Panel::bottom("playbar").frame(frame).show_separator_line(false).show(ui, |ui| show(ui, st, data)).inner
}

/// Draws the bar: the progress line on its top edge, the controls and the name and time below.
pub fn show(ui: &mut Ui, st: &mut State, data: &Data) -> Out {
    let mut out = Out::default();
    let total = data.total;
    let pos = st.drag.unwrap_or(data.elapsed);

    // The progress line is the bar's top edge, across the whole width; the controls sit a gap below it.
    ui.spacing_mut().item_spacing.y = 0.0;
    out.seek = progress(ui, st, pos, total);

    egui::Frame::NONE.inner_margin(egui::Margin { left: 8, right: 8, top: GAP, bottom: GAP }).show(ui, |ui| {
        ui.horizontal(|ui| {
            out.prev = icon_button(ui, Icon::Prev).on_hover_text("Previous").clicked();
            let (icon, tip) = if data.playing { (Icon::Pause, "Pause") } else { (Icon::Play, "Play") };
            out.toggle = icon_button(ui, icon).on_hover_text(tip).clicked();
            out.next = icon_button(ui, Icon::Next).on_hover_text("Next").clicked();
            ui.add_space(8.0);

            // The time is measured first: the name gets all the room that is left, however long the time is.
            let time = format!("{} / {}", fmt_time(pos as f64), fmt_time(total as f64));
            // Both texts are body size, like the rest of the app's.
            let font = FontId::proportional(TextStyle::Body.resolve(ui.style()).size);
            let time_w = ui.painter().layout_no_wrap(time.clone(), font.clone(), Color32::WHITE).size().x;
            let name_w = (ui.available_width() - time_w - 2.0 * ui.spacing().item_spacing.x).max(0.0);
            out.name = name(ui, data.name, name_w);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(egui::RichText::new(time).font(font).weak());
            });
        })
    });
    out
}

/// The seek bar: FastFrame's slider, drawn so that its bar is the playbar's top edge.
fn progress(ui: &mut Ui, st: &mut State, pos: f32, total: f32) -> Option<f32> {
    // FastFrame's slider is taller than its bar, so draw it starting higher: the bar itself then sits on the top edge.
    let metrics = fastframe_ui::tokens(ui.ctx()).shape.metrics.slider;
    let lift = (metrics.track - metrics.bar) / 2.0;
    let width = ui.available_width();
    let origin = ui.cursor().min;
    // Only the bar itself is kept in the layout; the rest of the slider overlaps what is above and below.
    ui.allocate_space(vec2(width, metrics.bar));
    let area = Rect::from_min_size(origin - vec2(0.0, lift), vec2(width, metrics.track));
    // A child that reserves no room in the bar, so the overlap does not make the bar taller. It is drawn on top of the
    // pages (their layer comes later), so the thumb is not cut off where it rises above the edge.
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("seek"));
    let mut child = ui.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(area));
    // Clipped to where the thumb shows, so the slider takes no more of the buttons' clicks than it has to.
    let reach = (metrics.thumb - metrics.bar) / 2.0;
    child.set_clip_rect(area.with_max_y(origin.y + metrics.bar + reach));
    // Click or drag to seek; the seek is sent once the pointer is let go.
    let mut value = pos.min(total);
    let slider = Slider::new(&mut value, 0.0..=total.max(1.0))
        .length(width)
        .thumb_on_hover(true)
        .disabled(total <= 0.0)
        .label("Position");
    let resp = child.add(slider);
    if resp.changed() {
        st.drag = Some(value);
    }
    if Slider::committed(&resp) { st.drag.take() } else { None }
}

/// A click target `w` wide with the name truncated to fit.
fn name(ui: &mut Ui, text: &str, w: f32) -> bool {
    let resp = ui.allocate_response(vec2(w, ROW_H), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let color = if resp.hovered() { ui.visuals().strong_text_color() } else { ui.visuals().text_color() };
    let size = TextStyle::Body.resolve(ui.style()).size;
    paint_text(ui, resp.rect.shrink2(vec2(8.0, 0.0)), text, size, color);
    resp.clicked()
}

/// The icons of the three buttons.
#[derive(Clone, Copy)]
enum Icon {
    /// Back to the previous song.
    Prev,
    Play,
    Pause,
    Next,
}

/// A round icon button drawn with shapes, so it needs no icon font. Play and pause are filled: the one mostly meant.
fn icon_button(ui: &mut Ui, icon: Icon) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ROW_H, ROW_H), Sense::click());
    let v = ui.visuals();
    let (fill, fg) = match (matches!(icon, Icon::Play | Icon::Pause), resp.hovered()) {
        (true, false) => (v.text_color(), v.panel_fill),
        (true, true) => (v.strong_text_color(), v.panel_fill),
        (false, false) => (v.widgets.active.bg_fill, v.text_color()),
        (false, true) => (v.widgets.hovered.bg_fill, v.strong_text_color()),
    };
    ui.painter().circle_filled(rect.center(), rect.height() / 2.0, fill);
    paint_icon(ui, rect, icon, fg);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Draws an icon with plain shapes, so no icon font is needed.
fn paint_icon(ui: &Ui, rect: Rect, icon: Icon, color: Color32) {
    let (c, h) = (rect.center(), rect.height() * 0.2); // h: half the icon height
    let tri = |tip: Pos2, base_x: f32| {
        Shape::convex_polygon(vec![pos2(base_x, c.y - h), tip, pos2(base_x, c.y + h)], color, Stroke::NONE)
    };
    let bar =
        |x: f32, w: f32| Shape::rect_filled(Rect::from_min_max(pos2(x, c.y - h), pos2(x + w, c.y + h)), 0.0, color);
    let shapes = match icon {
        Icon::Play => vec![tri(pos2(c.x + h, c.y), c.x - h * 0.8)],
        Icon::Pause => vec![bar(c.x - h * 0.8, h * 0.6), bar(c.x + h * 0.2, h * 0.6)],
        Icon::Prev => vec![bar(c.x - h, h * 0.3), tri(pos2(c.x - h * 0.6, c.y), c.x + h)],
        Icon::Next => vec![bar(c.x + h * 0.7, h * 0.3), tri(pos2(c.x + h * 0.6, c.y), c.x - h)],
    };
    ui.painter().extend(shapes);
}
