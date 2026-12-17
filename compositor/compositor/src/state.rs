//! The compositor state and its construction. Behaviour lives in `wm`, `input`,
//! `render` and `handlers`.

use std::{collections::HashMap, ffi::OsString, process::Child, sync::Arc, time::Instant};

use smithay::{
    desktop::{PopupGrab, PopupManager, Window},
    input::{Seat, keyboard::KeyboardHandle, pointer::PointerHandle},
    output::Output,
    reexports::{
        calloop::{
            Interest, LoopHandle, LoopSignal, Mode as CalloopMode, PostAction, generic::Generic,
        },
        wayland_server::{
            Display, DisplayHandle,
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::wl_surface::WlSurface,
        },
    },
    utils::{Clock, Monotonic},
    wayland::{
        compositor::CompositorClientState, shell::xdg::ToplevelSurface,
        socket::ListeningSocketSource,
    },
};

use crate::{
    api::Event,
    backend::Backend,
    handlers::{Protocols, lock::Lock},
    input::{InputState, devices::xkb_config},
    ipc::Ipc,
    model::workspaces::Workspaces,
    render::{Corners, capture::Captures, cursor::Cursor, paper::Paper},
    settings::{Config, Look},
    wm::arrange::Placed,
};

pub struct State {
    pub config: &'static Config,
    /// The look: the configuration's, with `compositor.toml` over it (`user.rs`).
    pub look: Look,
    pub display_handle: DisplayHandle,
    pub loop_handle: LoopHandle<'static, State>,
    pub loop_signal: LoopSignal,
    pub clock: Clock<Monotonic>,
    pub socket_name: OsString,
    pub x_display: Option<String>,
    pub xwayland: Option<Child>,

    pub protocols: Protocols,
    pub seat: Seat<State>,
    pub keyboard: KeyboardHandle<State>,
    pub pointer: PointerHandle<State>,
    /// `None` only while the backend is borrowed together with the state.
    pub backend: Option<Backend>,

    pub workspaces: Workspaces<Window>,
    /// Monitors, in the order of `workspaces.shown`.
    pub outputs: Vec<Output>,
    /// Which workspace a monitor showed when it went away, by name.
    pub remembered_outputs: HashMap<String, usize>,
    /// Quarter turns asked for, by monitor name.
    pub rotations: HashMap<String, u8>,
    /// Waiting for the configuration's hook.
    pub events: Vec<Event>,
    /// Tiled windows of each monitor, kept up to date by `arrange`.
    pub tiled: Vec<Vec<Placed>>,
    /// Toplevels that have nothing to show yet.
    pub pending: Vec<ToplevelSurface>,
    pub launched: HashMap<usize, Instant>,

    pub popups: PopupManager,
    /// The menu holding keyboard and pointer, and the surface it belongs to.
    pub popup_grab: Option<(WlSurface, PopupGrab<State>)>,
    /// Layer surface that took focus by being clicked.
    pub layer_focus: Option<WlSurface>,
    /// The monitor whose windows are hidden to show the hub.
    pub hub_monitor: Option<usize>,

    pub lock: Lock,
    /// The lock client this compositor started (`handlers/lock.rs`).
    pub lock_client: Option<Child>,
    pub ipc: Ipc,
    pub cursor: Cursor,
    pub captures: Captures,
    pub paper: Paper,
    /// The shaders for rounded corners, once tried.
    pub corners: Option<Option<Corners>>,
    pub input: InputState,
    pub needs_redraw: bool,
}

#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _: ClientId) {}
    fn disconnected(&self, _: ClientId, _: DisconnectReason) {}
}

impl State {
    pub fn new(
        config: &'static Config,
        display: Display<State>,
        loop_handle: LoopHandle<'static, State>,
        loop_signal: LoopSignal,
        backend: Backend,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let display_handle = display.handle();
        let mut protocols = Protocols::new(&display_handle);

        let mut seat = protocols.seat.new_wl_seat(&display_handle, "seat0");
        let xkb = xkb_config(&config.keyboard.keymap);
        let keyboard = seat.add_keyboard(
            xkb,
            config.keyboard.repeat_delay,
            config.keyboard.repeat_rate,
        )?;
        let pointer = seat.add_pointer();

        let socket = ListeningSocketSource::new_auto()?;
        let socket_name = socket.socket_name().to_os_string();
        loop_handle.insert_source(socket, |stream, _, state| {
            if let Err(err) = state
                .display_handle
                .insert_client(stream, Arc::new(ClientState::default()))
            {
                tracing::warn!(?err, "failed to add client");
            }
        })?;
        loop_handle.insert_source(
            Generic::new(display, Interest::READ, CalloopMode::Level),
            |_, display, state| {
                // Safety: the display is never dropped while the source is registered.
                unsafe { display.get_mut().dispatch_clients(state)? };
                Ok(PostAction::Continue)
            },
        )?;

        Ok(Self {
            workspaces: Workspaces::new(config.workspaces.iter().map(|ws| (ws.name, ws.mode))),
            cursor: Cursor::new(config.cursor.size),
            input: InputState::new(config),
            look: Look::of(config),
            config,
            display_handle,
            loop_handle,
            loop_signal,
            clock: Clock::new(),
            socket_name,
            x_display: None,
            xwayland: None,
            protocols,
            seat,
            keyboard,
            pointer,
            backend: Some(backend),
            outputs: Vec::new(),
            remembered_outputs: HashMap::new(),
            rotations: HashMap::new(),
            events: Vec::new(),
            tiled: Vec::new(),
            pending: Vec::new(),
            launched: HashMap::new(),
            popups: PopupManager::default(),
            popup_grab: None,
            layer_focus: None,
            hub_monitor: None,
            lock: Lock::default(),
            lock_client: None,
            ipc: Ipc::default(),
            captures: Captures::default(),
            paper: Paper::default(),
            corners: None,
            needs_redraw: true,
        })
    }

    /// Lends out the backend and the state side by side.
    pub fn with_backend<T>(&mut self, f: impl FnOnce(&mut Self, &mut Backend) -> T) -> Option<T> {
        let mut backend = self.backend.take()?;
        let result = f(self, &mut backend);
        self.backend = Some(backend);
        Some(result)
    }

    /// Brings everything derived up to date; run after each batch of events.
    pub fn refresh(&mut self) {
        self.dispatch_events();
        self.ipc_publish();
        self.popups.cleanup();
        self.refresh_focus();
        self.refresh_pointer();
        self.type_held_keys();
        self.follow_wallpaper();
    }

    fn follow_wallpaper(&mut self) {
        let monitors = self.outputs.iter().map(|output| {
            let size = self.output_rect(output).size;
            (size.w.max(0) as u32, size.h.max(0) as u32)
        });
        let monitors = monitors.collect();
        // Leaving the hub looks again too: `pic` in it may have set another one.
        self.paper
            .follow(monitors, &self.workspaces.shown, self.hub_monitor);
    }
}
