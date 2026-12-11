//! Which region has the focus, in egui terms: the regions are recorded as rectangles each frame, the pointer moving over
//! one takes the focus and a Shift + motion key moves it to the neighbour (`deskkit_core::focus`).

use crate::input::Pressed;
pub use deskkit_core::focus::{Area, Regions};
use deskkit_core::keys::Keymap;
use egui::{Event, Rect, Ui};

/// An egui rectangle as a region's area.
pub fn area(rect: Rect) -> Area {
    Area { left: rect.left(), top: rect.top(), right: rect.right(), bottom: rect.bottom() }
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
