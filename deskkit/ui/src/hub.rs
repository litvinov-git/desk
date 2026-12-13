//! The pieces of the hub (the launcher): its look (`theme::quiet`, the bundled font), its three columns (the machine,
//! `monitor`; the applications; the processes, `tasks`), the head of the applications and their rows. Ported from
//! `deskkit/mockup/free/filled.html`; the positions are the ones there.
//!
//! Everything is the draft's on a 1920x1080 screen and grows with the screen. The columns do not follow the UI zoom; what
//! is listed in them does.

use crate::{
    keys::Keymap,
    routing, tasks,
    theme::{self, quiet},
    widgets,
};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Rect, Response, Sense, TextureHandle, Ui, UiBuilder, pos2,
    vec2,
};

/// An app's icon on its row, at the draft's scale.
pub const ICON: f32 = 40.0;
/// The draft's screen, and its column, the room between two and at the screen's sides.
const SCREEN: (f32, f32) = (1920.0, 1080.0);
const COLUMN: f32 = 560.0;
const GAP: f32 = 72.0;
const MARGIN: f32 = 48.0;
/// A screen that would draw it smaller than this loses columns instead.
const SMALLEST: f32 = 0.6;
/// Where the apps' list starts and ends, and the height of a row.
const LIST: (f32, f32) = (116.0, 1012.0);
const ROW: f32 = 64.0;

/// Where the hub's columns are on a screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Columns {
    /// The draft's unit on this screen.
    pub scale: f32,
    /// The machine, left out where two columns are all that fit.
    pub machine: Option<Rect>,
    pub apps: Rect,
    /// The processes, left out where only one column fits.
    pub tasks: Option<Rect>,
}

/// The columns of a screen: as many of the three as fit, together in its middle.
pub fn columns(screen: Rect) -> Columns {
    let scale = (screen.width() / SCREEN.0).min(screen.height() / SCREEN.1).max(SMALLEST);
    let wide = |n: f32| (n * COLUMN + (n - 1.0) * GAP + 2.0 * MARGIN) * scale;
    let count = (2..=3).rev().find(|&n| screen.width() + 0.5 >= wide(n as f32)).unwrap_or(1);
    let (gap, margin) = (GAP * scale, MARGIN * scale);
    let room = screen.width() - 2.0 * margin - (count - 1) as f32 * gap;
    let column = (COLUMN * scale).min(room / count as f32).max(0.0);
    let left = screen.center().x - (count as f32 * column + (count - 1) as f32 * gap) / 2.0;
    let at = |i: usize| {
        let x = left + i as f32 * (column + gap);
        Rect::from_min_max(pos2(x, screen.top()), pos2(x + column, screen.bottom()))
    };
    let (machine, apps, tasks) = match count {
        3 => (Some(at(0)), at(1), Some(at(2))),
        2 => (None, at(0), Some(at(1))),
        _ => (None, at(0), None),
    };
    Columns { scale, machine, apps, tasks }
}

/// Gives `ui` the hub's colours and font, and paints the ground it stands on.
pub fn look(ui: &mut Ui) {
    let family = theme::figtree(ui.ctx(), 400);
    let style = ui.style_mut();
    for (name, font) in &mut style.text_styles {
        if *name != egui::TextStyle::Monospace {
            font.family = family.clone();
        }
    }
    let visuals = &mut style.visuals;
    visuals.panel_fill = quiet::GROUND;
    visuals.weak_text_color = Some(quiet::DIM);
    visuals.widgets.noninteractive.fg_stroke.color = quiet::INK;
    visuals.widgets.noninteractive.corner_radius = CornerRadius::ZERO;
    ui.painter().rect_filled(ui.max_rect(), 0.0, quiet::GROUND);
}

/// A child of `ui` in `rect`, its body text `size` points.
pub fn column(ui: &mut Ui, rect: Rect, size: f32) -> Ui {
    salted(ui, rect, size, "column")
}

fn salted(ui: &mut Ui, rect: Rect, size: f32, salt: &str) -> Ui {
    let builder = UiBuilder::new().id_salt(salt).max_rect(rect).layout(Layout::top_down(Align::Min));
    let mut child = ui.new_child(builder);
    let style = child.style_mut();
    let body = style.text_styles.get(&egui::TextStyle::Body).map_or(size, |f| f.size);
    for (name, font) in &mut style.text_styles {
        if *name != egui::TextStyle::Monospace {
            font.size *= size / body;
        }
    }
    child
}

/// The keybinds list, in a column: the keys of a list, those between the columns and on a process, with `sorts` the
/// apps' orders as (letter, name).
pub fn keys(ui: &mut Ui, keys: &Keymap, sorts: &[(char, &str)]) {
    let processes = tasks::SORTS.map(|(_, letter, name)| (letter, name));
    let sorts: Vec<_> = sorts.iter().copied().chain(processes).collect();
    let mut pairs = routing::single_list_help(keys, &sorts);
    let [_, left, _, right] = keys.focus().map(|(_, bind)| bind.label());
    pairs.insert(1, (format!("{left}, {right}"), "Apps, processes".into()));
    let acts = tasks::ACTIONS.map(|(_, letter, name)| (format!("Enter, {}", letter.to_uppercase()), name));
    pairs.extend(acts.map(|(key, name)| (key, format!("Process: {name}"))));
    ui.add_space(32.0);
    let size = egui::TextStyle::Body.resolve(ui.style()).size;
    widgets::list(ui, &pairs, size, true);
}

/// The head of the apps' column: the band for `controls` (the search field or the sort guide, while open).
pub fn head<R>(ui: &mut Ui, rect: Rect, scale: f32, controls: impl FnOnce(&mut Ui) -> R) -> R {
    let y = rect.top() + 78.0 * scale;
    let band = Rect::from_min_max(pos2(rect.left() + 18.0 * scale, y - 14.0 * scale), pos2(rect.right(), y + 40.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(band).layout(Layout::top_down(Align::Min)));
    let size = 18.0 * scale;
    child.style_mut().text_styles.values_mut().for_each(|f| f.size = size);
    controls(&mut child)
}

/// The `Ui` of the apps' list in their column, its body text `size` points. It has its own id: a scrolling list keeps
/// its place under its parent's, and the processes' list is beside it.
pub fn list(ui: &mut Ui, rect: Rect, scale: f32, size: f32) -> Ui {
    let bottom = (rect.bottom() - (SCREEN.1 - LIST.1) * scale).max(rect.top() + LIST.0 * scale);
    let room = Rect::from_min_max(pos2(rect.left(), rect.top() + LIST.0 * scale), pos2(rect.right(), bottom));
    let mut list = salted(ui, room, size, "apps");
    list.spacing_mut().item_spacing.y = 0.0;
    list
}

/// The height of a list row where the draft's unit is `unit` points.
pub fn row_height(unit: f32) -> f32 {
    ROW * unit
}

/// One app as a row: its icon (the name's first letter without one), its name and under it what it is; the highlighted
/// one (`lit`) has a plate behind it and the mark of Enter. A click anywhere on the row is the response's click.
pub fn app_row(ui: &mut Ui, unit: f32, lit: bool, name: &str, about: &str, icon: Option<&TextureHandle>) -> Response {
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), row_height(unit)), Sense::click());
    let painter = ui.painter();
    if lit {
        painter.rect_filled(row, 0.0, quiet::PLATE);
    }
    let family = theme::figtree(ui.ctx(), 400);
    let middle = row.center().y;
    let picture =
        Rect::from_min_size(pos2(row.left() + 18.0 * unit, middle - ICON * unit / 2.0), vec2(ICON, ICON) * unit);
    match icon {
        Some(texture) => egui::Image::new(texture).paint_at(ui, picture),
        None => {
            let initial: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
            let font = FontId::new(ICON * 0.75 * unit, family.clone());
            painter.text(picture.center(), Align2::CENTER_CENTER, initial, font, quiet::DIM);
        }
    }
    let left = row.left() + 78.0 * unit;
    let room = (row.right() - 52.0 * unit - left).max(0.0);
    let line = |y: f32, text: &str, size: f32, color: Color32| {
        let mut job =
            egui::text::LayoutJob::simple_singleline(text.into(), FontId::new(size * unit, family.clone()), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
        let galley = painter.layout_job(job);
        painter.galley(pos2(left, y - galley.size().y / 2.0), galley, color);
    };
    if about.is_empty() {
        line(middle, name, 18.0, quiet::INK);
    } else {
        line(middle - 10.0 * unit, name, 18.0, quiet::INK);
        line(middle + 12.0 * unit, about, 14.0, quiet::DIM);
    }
    if lit {
        let at = pos2(row.right() - 20.0 * unit, middle);
        painter.text(at, Align2::RIGHT_CENTER, "↵", FontId::new(18.0 * unit, family), quiet::DIM);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Pos2;

    fn at(w: f32, h: f32) -> Columns {
        columns(Rect::from_min_size(Pos2::ZERO, vec2(w, h)))
    }

    #[test]
    fn a_screen_of_the_drafts_shape_has_its_columns_and_a_narrow_one_fewer() {
        let drafted = at(1920.0, 1080.0);
        assert_eq!(drafted.scale, 1.0);
        let lefts = [drafted.machine, Some(drafted.apps), drafted.tasks].map(|r| r.unwrap().left());
        assert_eq!(lefts, [48.0, 680.0, 1312.0]);
        assert_eq!(at(2560.0, 1440.0).apps.width(), 560.0 * 1440.0 / 1080.0);
        // Wider than the draft: the three stay together in the middle.
        assert_eq!(at(2560.0, 1080.0).apps.center().x, 1280.0);
        let narrow = at(900.0, 600.0);
        assert!(narrow.machine.is_none() && narrow.tasks.is_some());
        assert!(at(500.0, 900.0).tasks.is_none());
    }
}
