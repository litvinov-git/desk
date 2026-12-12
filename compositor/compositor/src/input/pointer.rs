//! Mouse and touchpad. Relative motion and pointer constraints follow anvil.

use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis as ScrollAxis, AxisSource, ButtonState, Event, InputBackend,
        PointerAxisEvent, PointerButtonEvent, PointerMotionEvent,
    },
    desktop::Window,
    input::pointer::{AxisFrame, ButtonEvent, RelativeMotionEvent},
    utils::{Logical, Point, SERIAL_COUNTER},
    wayland::{
        pointer_constraints::{PointerConstraint, with_pointer_constraint},
        shell::wlr_layer::KeyboardInteractivity,
    },
};

use super::hit::Target;
use crate::{model::layout::Axis, state::State};

const BTN_RIGHT: u32 = 0x111;

impl State {
    pub(super) fn on_relative_motion<B: InputBackend>(&mut self, event: B::PointerMotionEvent) {
        self.cancel_drag("the user moved the mouse");
        self.pointer_used();
        let pointer = self.pointer.clone();
        let from = pointer.current_location();
        let under = self.surface_under(from);

        // A game may have locked or confined the pointer.
        let mut locked = false;
        let mut confined = None;
        if let Some((surface, origin)) = &under {
            with_pointer_constraint(surface, &pointer, |constraint| {
                let Some(constraint) = constraint.filter(|c| c.is_active()) else {
                    return;
                };
                let inside = constraint
                    .region()
                    .is_none_or(|r| r.contains((from - *origin).to_i32_round()));
                if !inside {
                    return;
                }
                match &*constraint {
                    PointerConstraint::Locked(_) => locked = true,
                    PointerConstraint::Confined(c) => {
                        confined = Some((surface.clone(), *origin, c.region().cloned()))
                    }
                }
            });
        }

        pointer.relative_motion(
            self,
            under,
            &RelativeMotionEvent {
                delta: event.delta(),
                delta_unaccel: event.delta_unaccel(),
                time: event.time(),
            },
        );
        if locked {
            pointer.frame(self);
            return;
        }

        let to = self.clamp(from, from + event.delta());
        if let Some((surface, origin, region)) = confined {
            let stays = self.surface_under(to).is_some_and(|(s, _)| s == surface)
                && region.is_none_or(|r| r.contains((to - origin).to_i32_round()));
            if !stays {
                pointer.frame(self);
                return;
            }
        }
        self.on_motion(to);
    }

    /// Sent by the nested backend, tablets and virtual machines; they cover all
    /// monitors.
    pub(super) fn on_absolute_motion<B: InputBackend>(
        &mut self,
        event: B::PointerMotionAbsoluteEvent,
    ) {
        self.cancel_drag("the user moved the mouse");
        self.pointer_used();
        let Some(bounds) = self
            .outputs
            .iter()
            .map(|o| self.output_rect(o))
            .reduce(|a, b| a.merge(b))
        else {
            return;
        };
        let to = event.position_transformed(bounds.size) + bounds.loc.to_f64();
        self.on_motion(self.clamp(self.pointer.current_location(), to));
    }

    /// Keeps the pointer on a monitor.
    fn clamp(&self, from: Point<f64, Logical>, to: Point<f64, Logical>) -> Point<f64, Logical> {
        if self.monitor_at(to).is_some() {
            return to;
        }
        let Some(output) = self
            .monitor_at(from)
            .map(|i| &self.outputs[i])
            .or(self.active_output())
        else {
            return to;
        };
        let rect = self.output_rect(output).to_f64();
        (
            to.x.clamp(rect.loc.x, rect.loc.x + (rect.size.w - 1.0).max(0.0)),
            to.y.clamp(rect.loc.y, rect.loc.y + (rect.size.h - 1.0).max(0.0)),
        )
            .into()
    }

    pub(crate) fn on_motion(&mut self, location: Point<f64, Logical>) {
        if let Some((window, last)) = self.input.drag.clone() {
            let delta = (location - last).to_i32_round::<i32>();
            if delta.x != 0 || delta.y != 0 {
                self.input.drag = Some((window.clone(), last + delta.to_f64()));
                self.resize_split(&window, Axis::X, delta.x);
                self.resize_split(&window, Axis::Y, delta.y);
            }
        }

        // Focus follows the mouse: moving over a window focuses it. A pointer
        // that rests leaves focus to the keyboard.
        if self.input.drag.is_none() && !self.pointer.is_grabbed() {
            if let Some(monitor) = self.monitor_at(location) {
                self.focus_monitor(monitor);
            }
            if let Some(window) = self.window_under(location)
                && (self.focused_window().as_ref() != Some(&window) || self.layer_focus.is_some())
            {
                self.focus_window(&window);
            }
        }

        self.move_pointer(location);
        self.activate_constraint();
    }

    /// Turns on a lock or confinement once the pointer is over its surface.
    pub fn activate_constraint(&mut self) {
        let pointer = self.pointer.clone();
        let location = pointer.current_location();
        let Some((surface, origin)) = self.surface_under(location) else {
            return;
        };
        with_pointer_constraint(&surface, &pointer, |constraint| {
            if let Some(constraint) = constraint.filter(|c| !c.is_active())
                && constraint
                    .region()
                    .is_none_or(|r| r.contains((location - origin).to_i32_round()))
            {
                constraint.activate();
            }
        });
    }

    pub(super) fn on_button<B: InputBackend>(&mut self, event: B::PointerButtonEvent) {
        self.cancel_drag("the user clicked");
        self.pointer_used();
        let pointer = self.pointer.clone();
        let button = event.button_code();
        let pressed = event.state() == ButtonState::Pressed;
        let location = pointer.current_location();
        self.cancel_super_tap();
        if pressed {
            self.input.buttons.insert(button);
        } else {
            self.input.buttons.remove(&button);
        }

        if !pressed && button == BTN_RIGHT && self.input.drag.take().is_some() {
            return;
        }
        if pressed
            && !pointer.is_grabbed()
            && let Some(window) = self.click_focus(location)
            && button == BTN_RIGHT
            && self.keyboard.modifier_state().logo
        {
            self.input.drag = Some((window, location));
            return;
        }

        pointer.button(
            self,
            &ButtonEvent {
                button,
                state: event.state(),
                serial: SERIAL_COUNTER.next_serial(),
                time: event.time(),
            },
        );
        pointer.frame(self);
    }

    /// What a press gives the keyboard to; the window it landed on.
    pub(crate) fn click_focus(&mut self, location: Point<f64, Logical>) -> Option<Window> {
        match self.hit(location)?.target {
            Target::Window(window) => {
                self.focus_window(&window);
                Some(window)
            }
            Target::Layer(layer) => {
                let interactivity = layer.cached_state().keyboard_interactivity;
                if interactivity != KeyboardInteractivity::None {
                    self.layer_focus = Some(layer.wl_surface().clone());
                    self.refresh_focus();
                }
                None
            }
            Target::Modal => None,
        }
    }

    pub(super) fn on_axis<B: InputBackend>(&mut self, event: B::PointerAxisEvent) {
        self.cancel_drag("the user scrolled");
        self.pointer_used();
        let pointer = self.pointer.clone();
        self.cancel_super_tap();
        let mut frame = AxisFrame::new(event.time()).source(event.source());
        for axis in [ScrollAxis::Horizontal, ScrollAxis::Vertical] {
            let discrete = event.amount_v120(axis);
            let amount = event
                .amount(axis)
                .unwrap_or_else(|| discrete.unwrap_or(0.0) * 15.0 / 120.0);
            if amount != 0.0 {
                frame = frame
                    .relative_direction(axis, event.relative_direction(axis))
                    .value(axis, amount);
                if let Some(discrete) = discrete {
                    frame = frame.v120(axis, discrete as i32);
                }
            }
            if event.source() == AxisSource::Finger && event.amount(axis) == Some(0.0) {
                frame = frame.stop(axis);
            }
        }
        pointer.axis(self, frame);
        pointer.frame(self);
    }
}
