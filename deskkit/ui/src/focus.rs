//! Which region of the window has the focus. Each frame the app says where its regions are; a Shift + motion key moves
//! the focus to the nearest region in that direction, and the pointer moving over a region takes it. Regions are plain
//! rectangles; the egui glue (pointer, Shift + motion keys) is at the end.

use crate::input::Pressed;
use crate::keys::Keymap;
use crate::nav::Direction;
use egui::{Event, Rect, Ui};

/// A rectangle: left, top, right, bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Area {
    /// The middle of the area.
    fn center(&self) -> (f32, f32) {
        ((self.left + self.right) / 2.0, (self.top + self.bottom) / 2.0)
    }

    /// Whether the point is inside.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        (self.left..=self.right).contains(&x) && (self.top..=self.bottom).contains(&y)
    }
}

/// The regions of this frame, each named by the app's own `R`.
#[derive(Clone, Debug)]
pub struct Regions<R> {
    items: Vec<(R, Area)>,
}

impl<R> Default for Regions<R> {
    fn default() -> Self {
        Self { items: Vec::new() }
    }
}

impl<R: Copy + PartialEq> Regions<R> {
    /// Forgets last frame's regions.
    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Records a region of this frame.
    pub fn add(&mut self, region: R, area: Area) {
        self.items.push((region, area));
    }

    /// The region under a point.
    pub fn under(&self, x: f32, y: f32) -> Option<R> {
        self.items.iter().find(|(_, area)| area.contains(x, y)).map(|(region, _)| *region)
    }

    /// The region nearest to `from` in direction `way`: its middle must lie that way, and regions straight ahead beat
    /// ones off to the side. `None` when there is nothing that way.
    pub fn towards(&self, from: R, way: Direction) -> Option<R> {
        let (fx, fy) = self.items.iter().find(|(r, _)| *r == from)?.1.center();
        let (dx, dy) = way.step();
        self.items
            .iter()
            .filter(|(region, _)| *region != from)
            .filter_map(|(region, area)| {
                let (x, y) = area.center();
                let (along, across) =
                    if dx != 0 { ((x - fx) * dx as f32, y - fy) } else { ((y - fy) * dy as f32, x - fx) };
                (along > 0.0).then_some((along + 2.0 * across.abs(), *region))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, region)| region)
    }
}

/// An egui rectangle as a region's area.
pub fn area(rect: Rect) -> Area {
    Area { left: rect.left(), top: rect.top(), right: rect.right(), bottom: rect.bottom() }
}

/// Whether the pointer moved or clicked this frame: it may then take the focus or the highlight.
pub fn pointed(ui: &Ui) -> bool {
    let used = |e: &Event| matches!(e, Event::PointerMoved(_) | Event::PointerButton { .. });
    ui.input(|i| i.events.iter().any(used))
}

/// Gives the focus to the region the pointer moved into, and draws again when that changed it. Not while `typing` in a
/// search: the letters would turn into keybinds of the other region.
pub fn follow_pointer<R: Copy + PartialEq>(ui: &Ui, pointed: bool, typing: bool, regions: &Regions<R>, focus: &mut R) {
    if let Some(region) = under_pointer(ui, pointed && !typing, regions)
        && region != *focus
    {
        *focus = region;
        ui.ctx().request_repaint();
    }
}

/// The region the pointer moved into this frame, if `pointed` (the pointer did something; config `mouse_focus`).
pub fn under_pointer<R: Copy + PartialEq>(ui: &Ui, pointed: bool, regions: &Regions<R>) -> Option<R> {
    let at = ui.input(|i| i.pointer.latest_pos()).filter(|_| pointed)?;
    regions.under(at.x, at.y)
}

/// Where the focus goes when `event` is a Shift + motion key: the neighbour of `from` that way, if there is one.
pub fn moved<R: Copy + PartialEq>(event: &Event, keys: &Keymap, from: R, regions: &Regions<R>) -> Option<R> {
    let (way, _) = keys.focus().into_iter().find(|(_, bind)| bind.pressed(event))?;
    regions.towards(from, way)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sidebar on the left, a page on the right, a bar under both.
    fn layout() -> Regions<&'static str> {
        let mut regions = Regions::default();
        let area = |left, top, right, bottom| Area { left, top, right, bottom };
        regions.add("side", area(0.0, 0.0, 100.0, 400.0));
        regions.add("page", area(100.0, 0.0, 500.0, 400.0));
        regions.add("bar", area(0.0, 400.0, 500.0, 450.0));
        regions
    }

    #[test]
    fn focus_goes_to_the_neighbour_in_that_direction() {
        let regions = layout();
        assert_eq!(regions.towards("side", Direction::Right), Some("page"));
        assert_eq!(regions.towards("page", Direction::Left), Some("side"));
        assert_eq!(regions.towards("page", Direction::Down), Some("bar"));
        assert_eq!(regions.towards("bar", Direction::Up), Some("page"));
        assert_eq!(regions.towards("side", Direction::Left), None);
        assert_eq!(regions.towards("page", Direction::Up), None);
    }

    #[test]
    fn a_point_is_in_one_region() {
        let regions = layout();
        assert_eq!(regions.under(300.0, 100.0), Some("page"));
        assert_eq!(regions.under(300.0, 800.0), None);
    }
}
