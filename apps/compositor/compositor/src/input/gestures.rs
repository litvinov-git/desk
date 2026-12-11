//! Touchpad gestures are passed to clients (pinch to zoom, swipe to go back).

use smithay::{
    backend::input::{
        Event, GestureBeginEvent, GestureEndEvent, GesturePinchUpdateEvent as PinchUpdate,
        GestureSwipeUpdateEvent as SwipeUpdate, InputBackend, InputEvent,
    },
    input::pointer::{
        GestureHoldBeginEvent, GestureHoldEndEvent, GesturePinchBeginEvent, GesturePinchEndEvent,
        GesturePinchUpdateEvent, GestureSwipeBeginEvent, GestureSwipeEndEvent,
        GestureSwipeUpdateEvent,
    },
    utils::SERIAL_COUNTER,
};

use crate::state::State;

impl State {
    pub(super) fn on_gesture<B: InputBackend>(&mut self, input: InputEvent<B>) {
        let pointer = self.pointer.clone();
        // All begin and all end events have the same fields.
        macro_rules! begin {
            ($method:ident, $kind:ident, $e:ident) => {
                pointer.$method(
                    self,
                    &$kind {
                        serial: SERIAL_COUNTER.next_serial(),
                        time: $e.time(),
                        fingers: $e.fingers(),
                    },
                )
            };
        }
        macro_rules! end {
            ($method:ident, $kind:ident, $e:ident) => {
                pointer.$method(
                    self,
                    &$kind {
                        serial: SERIAL_COUNTER.next_serial(),
                        time: $e.time(),
                        cancelled: $e.cancelled(),
                    },
                )
            };
        }
        match input {
            InputEvent::GestureSwipeBegin { event: e } => {
                begin!(gesture_swipe_begin, GestureSwipeBeginEvent, e)
            }
            InputEvent::GestureSwipeUpdate { event: e } => pointer.gesture_swipe_update(
                self,
                &GestureSwipeUpdateEvent {
                    time: e.time(),
                    delta: e.delta(),
                },
            ),
            InputEvent::GestureSwipeEnd { event: e } => {
                end!(gesture_swipe_end, GestureSwipeEndEvent, e)
            }
            InputEvent::GesturePinchBegin { event: e } => {
                begin!(gesture_pinch_begin, GesturePinchBeginEvent, e)
            }
            InputEvent::GesturePinchUpdate { event: e } => pointer.gesture_pinch_update(
                self,
                &GesturePinchUpdateEvent {
                    time: e.time(),
                    delta: e.delta(),
                    scale: e.scale(),
                    rotation: e.rotation(),
                },
            ),
            InputEvent::GesturePinchEnd { event: e } => {
                end!(gesture_pinch_end, GesturePinchEndEvent, e)
            }
            InputEvent::GestureHoldBegin { event: e } => {
                begin!(gesture_hold_begin, GestureHoldBeginEvent, e)
            }
            InputEvent::GestureHoldEnd { event: e } => {
                end!(gesture_hold_end, GestureHoldEndEvent, e)
            }
            _ => {}
        }
    }
}
