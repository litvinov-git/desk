//! What the desktop's Wayland clients spell out alike with smithay-client-toolkit: the handlers that have nothing to do,
//! and the plumbing from a seat to the keys. No UI and no decisions; a client that does something in one of these
//! handlers writes that one itself.
//!
//! These are macros because the handler traits are the toolkit's and the types are the clients': no blanket
//! implementation is allowed. They go by the fields' usual names: `shm`, `registry_state`, `output_state`,
//! `seat_state`.

use smithay_client_toolkit::reexports::{
    calloop::LoopHandle,
    client::protocol::{wl_keyboard::WlKeyboard, wl_pointer::WlPointer},
};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Modifiers};

#[doc(hidden)]
pub use smithay_client_toolkit as sctk;

/// The seat's devices that a client holds.
#[derive(Default)]
pub struct Devices {
    pub keyboard: Option<WlKeyboard>,
    /// Only with `keyboard!(App, pointer)`.
    pub pointer: Option<WlPointer>,
}

/// What a client does with the keyboard; `keyboard!` connects it to the seat.
pub trait Keyboard: Sized + 'static {
    /// The program's name, for what it says on stderr.
    const NAME: &'static str;
    fn devices(&mut self) -> &mut Devices;
    /// The event loop, which repeats a held key.
    fn loop_handle(&self) -> LoopHandle<'static, Self>;
    /// A key pressed, or with `repeat` held.
    fn key(&mut self, event: KeyEvent, repeat: bool);
    /// The modifiers and the number of the layout in use.
    fn modifiers(&mut self, modifiers: Modifiers, layout: u32);
    /// The keyboard's keymap, as xkb writes it.
    fn keymap(&mut self, _keymap: &str) {}
}

/// `CompositorHandler` for a client that draws when its own state changes and takes no notice of the surface's.
#[macro_export]
macro_rules! compositor {
    ($app:ty) => {
        const _: () = {
            use $crate::sctk::reexports::client::{
                Connection, QueueHandle,
                protocol::{wl_output, wl_surface},
            };

            impl $crate::sctk::compositor::CompositorHandler for $app {
                fn scale_factor_changed(
                    &mut self,
                    _: &Connection,
                    _: &QueueHandle<Self>,
                    _: &wl_surface::WlSurface,
                    _: i32,
                ) {
                }
                fn transform_changed(
                    &mut self,
                    _: &Connection,
                    _: &QueueHandle<Self>,
                    _: &wl_surface::WlSurface,
                    _: wl_output::Transform,
                ) {
                }
                fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
                fn surface_enter(
                    &mut self,
                    _: &Connection,
                    _: &QueueHandle<Self>,
                    _: &wl_surface::WlSurface,
                    _: &wl_output::WlOutput,
                ) {
                }
                fn surface_leave(
                    &mut self,
                    _: &Connection,
                    _: &QueueHandle<Self>,
                    _: &wl_surface::WlSurface,
                    _: &wl_output::WlOutput,
                ) {
                }
            }
        };
        $crate::sctk::delegate_compositor!($app);
    };
}

/// `OutputHandler` for a client that does nothing as monitors come and go.
#[macro_export]
macro_rules! outputs {
    ($app:ty) => {
        const _: () = {
            use $crate::sctk::{
                output::{OutputHandler, OutputState},
                reexports::client::{Connection, QueueHandle, protocol::wl_output::WlOutput},
            };

            impl OutputHandler for $app {
                fn output_state(&mut self) -> &mut OutputState {
                    &mut self.output_state
                }
                fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
                fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
                fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
            }
        };
        $crate::sctk::delegate_output!($app);
    };
}

/// `ShmHandler`.
#[macro_export]
macro_rules! shm {
    ($app:ty) => {
        impl $crate::sctk::shm::ShmHandler for $app {
            fn shm_state(&mut self) -> &mut $crate::sctk::shm::Shm {
                &mut self.shm
            }
        }
        $crate::sctk::delegate_shm!($app);
    };
}

/// The registry, with the states that hear of its globals: `registry!(App: OutputState, SeatState)`.
#[macro_export]
macro_rules! registry {
    ($app:ty: $($state:ty),+) => {
        impl $crate::sctk::registry::ProvidesRegistryState for $app {
            fn registry(&mut self) -> &mut $crate::sctk::registry::RegistryState {
                &mut self.registry_state
            }
            $crate::sctk::registry_handlers![$($state),+];
        }
        $crate::sctk::delegate_registry!($app);
    };
}

/// `SeatHandler` and `KeyboardHandler` for a [`Keyboard`]; with `pointer` the seat's pointer is taken too, and the client
/// writes its `PointerHandler`.
#[macro_export]
macro_rules! keyboard {
    ($app:ty) => {
        $crate::keyboard!(@ $app, |_app, _qh, _seat, _capability| {});
    };
    ($app:ty, pointer) => {
        $crate::keyboard!(@ $app, |app, qh, seat, capability| {
            if capability == Capability::Pointer && $crate::Keyboard::devices(app).pointer.is_none() {
                let pointer = app.seat_state.get_pointer(qh, &seat).ok();
                $crate::Keyboard::devices(app).pointer = pointer;
            }
        });
        $crate::sctk::delegate_pointer!($app);
    };
    (@ $app:ty, |$this:ident, $queue:ident, $on:ident, $new:ident| $point:block) => {
        const _: () = {
            use $crate::sctk::{
                reexports::client::{
                    Connection, QueueHandle,
                    protocol::{wl_keyboard::WlKeyboard, wl_seat::WlSeat, wl_surface::WlSurface},
                },
                seat::{
                    Capability, SeatHandler, SeatState,
                    keyboard::{KeyEvent, KeyboardHandler, Keymap, Keysym, Modifiers, RawModifiers},
                },
            };

            impl SeatHandler for $app {
                fn seat_state(&mut self) -> &mut SeatState {
                    &mut self.seat_state
                }

                fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}

                fn new_capability(
                    &mut self,
                    _: &Connection,
                    qh: &QueueHandle<Self>,
                    seat: WlSeat,
                    capability: Capability,
                ) {
                    if capability == Capability::Keyboard && $crate::Keyboard::devices(self).keyboard.is_none() {
                        let handle = $crate::Keyboard::loop_handle(self);
                        let repeat = Box::new(|app: &mut $app, _: &WlKeyboard, event: KeyEvent| {
                            $crate::Keyboard::key(app, event, true)
                        });
                        match self.seat_state.get_keyboard_with_repeat(qh, &seat, None, handle, repeat) {
                            Ok(keyboard) => $crate::Keyboard::devices(self).keyboard = Some(keyboard),
                            Err(err) => {
                                eprintln!("{}: no keyboard: {err}", <$app as $crate::Keyboard>::NAME)
                            }
                        }
                    }
                    let ($this, $queue, $on, $new) = (self, qh, seat, capability);
                    $point
                }

                fn remove_capability(
                    &mut self,
                    _: &Connection,
                    _: &QueueHandle<Self>,
                    _: WlSeat,
                    capability: Capability,
                ) {
                    let devices = $crate::Keyboard::devices(self);
                    if capability == Capability::Keyboard
                        && let Some(keyboard) = devices.keyboard.take()
                    {
                        keyboard.release();
                    }
                    if capability == Capability::Pointer
                        && let Some(pointer) = devices.pointer.take()
                    {
                        pointer.release();
                    }
                }

                fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
            }

            impl KeyboardHandler for $app {
                fn enter(
                    &mut self,
                    _: &Connection,
                    _: &QueueHandle<Self>,
                    _: &WlKeyboard,
                    _: &WlSurface,
                    _: u32,
                    _: &[u32],
                    _: &[Keysym],
                ) {
                }

                fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: &WlSurface, _: u32) {}

                fn press_key(
                    &mut self,
                    _: &Connection,
                    _: &QueueHandle<Self>,
                    _: &WlKeyboard,
                    _: u32,
                    event: KeyEvent,
                ) {
                    $crate::Keyboard::key(self, event, false);
                }

                fn repeat_key(
                    &mut self,
                    _: &Connection,
                    _: &QueueHandle<Self>,
                    _: &WlKeyboard,
                    _: u32,
                    event: KeyEvent,
                ) {
                    $crate::Keyboard::key(self, event, true);
                }

                fn release_key(
                    &mut self,
                    _: &Connection,
                    _: &QueueHandle<Self>,
                    _: &WlKeyboard,
                    _: u32,
                    _: KeyEvent,
                ) {
                }

                fn update_modifiers(
                    &mut self,
                    _: &Connection,
                    _: &QueueHandle<Self>,
                    _: &WlKeyboard,
                    _: u32,
                    modifiers: Modifiers,
                    _: RawModifiers,
                    layout: u32,
                ) {
                    $crate::Keyboard::modifiers(self, modifiers, layout);
                }

                fn update_keymap(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, keymap: Keymap<'_>) {
                    $crate::Keyboard::keymap(self, &keymap.as_string());
                }
            }
        };
        $crate::sctk::delegate_seat!($app);
        $crate::sctk::delegate_keyboard!($app);
    };
}
