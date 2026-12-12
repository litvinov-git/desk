//! The compositor's password prompt for grants (`compositor/docs/control.md`).
//!
//! The compositor starts it on a private connection (`WAYLAND_SOCKET`), with the request as its argument, shows its
//! surface alone and gives it the keyboard. It prints `granted` once PAM has accepted the password, and that is the
//! only way to say yes: a crash, a kill, Escape or three wrong passwords end it without.

mod describe;

use std::{
    io::Write,
    panic::AssertUnwindSafe,
    time::{Duration, Instant},
};

use authkit::Entry;
use deskkit::{grant::Content, raster::Raster, text::layout_names, theme::Palette};
use protocol::{PROMPT_GRANTED, PromptRequest};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_compositor, delegate_keyboard, delegate_layer, delegate_output, delegate_registry,
    delegate_seat, delegate_shm,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{
            EventLoop, LoopHandle,
            channel::{self, Sender},
        },
        calloop_wayland_source::WaylandSource,
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keymap, Keysym, Modifiers, RawModifiers},
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{
        Shm, ShmHandler,
        slot::{Buffer, SlotPool},
    },
};
use wayland_client::{
    Connection, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_keyboard, wl_output, wl_seat, wl_shm, wl_surface},
};

/// Wrong passwords before giving up: the system's own lockout starts at three.
const ATTEMPTS: u32 = 3;
/// Keys pressed this soon after the prompt appears were meant for what was there before.
const SETTLE: Duration = Duration::from_millis(500);

/// What the other threads tell the event loop.
enum Message {
    /// PAM's verdict on a password.
    Checked(Result<(), String>),
    /// The desktop's fonts are installed in egui.
    FontsReady,
}

struct App {
    handle: LoopHandle<'static, App>,
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    shm: Shm,
    pool: SlotPool,
    surface: LayerSurface,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    size: Option<(u32, u32)>,
    /// The buffer on screen (it must outlive its use by the compositor).
    buffer: Option<Buffer>,
    /// When it was first drawn.
    shown: Option<Instant>,

    rows: Vec<(String, String)>,
    entry: Entry,
    failures: u32,
    modifiers: Modifiers,
    /// The keyboard's layout names and the active one.
    layouts: Vec<String>,
    layout: usize,
    results: Sender<Message>,

    egui: egui::Context,
    raster: Raster,
    /// Set to leave the event loop with this exit status.
    exit: Option<i32>,
}

fn main() {
    let code = match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("desk-prompt: {err}");
            2
        }
    };
    std::process::exit(code);
}

fn run() -> Result<i32, Box<dyn std::error::Error>> {
    // No other process of the user may read this one's memory or reopen its descriptors.
    // Safety: a flag on this process.
    if unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0) } != 0 {
        return Err("cannot protect the process".into());
    }
    let argument = std::env::args()
        .nth(1)
        .ok_or("started by the compositor, with a request as its argument")?;
    let request: PromptRequest = serde_json::from_str(&argument)?;
    if std::env::var_os("WAYLAND_SOCKET").is_none() {
        return Err("no private connection from the compositor".into());
    }

    let conn = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init(&conn)?;
    let qh = queue.handle();
    let mut event_loop: EventLoop<App> = EventLoop::try_new()?;
    let handle = event_loop.handle();

    let (results, messages) = channel::channel();
    handle.insert_source(messages, |event, _, app| {
        if let channel::Event::Msg(message) = event {
            app.on_message(message);
        }
    })?;

    let compositor = CompositorState::bind(&globals, &qh)?;
    let layer_shell = LayerShell::bind(&globals, &qh)?;
    let surface = compositor.create_surface(&qh);
    let surface =
        layer_shell.create_layer_surface(&qh, surface, Layer::Overlay, Some("desk-prompt"), None);
    surface.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
    surface.set_exclusive_zone(-1);
    surface.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
    surface.commit();

    let shm = Shm::bind(&globals, &qh)?;
    let mut app = App {
        handle: handle.clone(),
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        pool: SlotPool::new(1 << 20, &shm)?,
        shm,
        surface,
        keyboard: None,
        size: None,
        buffer: None,
        shown: None,
        rows: describe::rows(&request),
        entry: Entry::default(),
        failures: 0,
        modifiers: Modifiers::default(),
        layouts: Vec::new(),
        layout: 0,
        results: results.clone(),
        egui: egui::Context::default(),
        raster: Raster::default(),
        exit: None,
    };

    // The portal lookup for the desktop's fonts can take a second, so not on this thread.
    let egui = app.egui.clone();
    std::thread::spawn(move || {
        deskkit::theme::install(&egui, &deskkit::theme::Theme::desk());
        let _ = results.send(Message::FontsReady);
    });

    WaylandSource::new(conn, queue).insert(handle)?;
    while app.exit.is_none() {
        event_loop.dispatch(Duration::from_secs(1), &mut app)?;
    }
    Ok(app.exit.unwrap_or(1))
}

impl App {
    fn on_message(&mut self, message: Message) {
        match message {
            Message::Checked(result) => {
                let failed = result.is_err();
                if self.entry.checked(result) {
                    self.granted();
                } else if failed {
                    self.failures += 1;
                    if self.failures >= ATTEMPTS {
                        self.exit = Some(1);
                    }
                }
            }
            Message::FontsReady => {}
        }
        self.redraw();
    }

    /// Says yes. Only ever called once PAM has accepted the password.
    fn granted(&mut self) {
        let mut out = std::io::stdout().lock();
        let said = writeln!(out, "{PROMPT_GRANTED}").and_then(|()| out.flush());
        self.exit = Some(if said.is_ok() { 0 } else { 2 });
    }

    fn redraw(&mut self) {
        let Some(size) = self.size else { return };
        let drawn = std::panic::catch_unwind(AssertUnwindSafe(|| self.draw(size)));
        // A prompt that cannot show what is asked for must not take a password for it.
        if !matches!(drawn, Ok(true)) {
            eprintln!("desk-prompt: failed to draw");
            self.exit = Some(2);
        }
    }

    fn draw(&mut self, (width, height): (u32, u32)) -> bool {
        let content = Content {
            rows: self.rows.clone(),
            typed: self.entry.typed(),
            checking: self.entry.checking(),
            message: self.entry.message().map(String::from),
            layout: self.layouts.get(self.layout).cloned().unwrap_or_default(),
            caps_lock: self.modifiers.caps_lock,
        };
        let stride = width as i32 * 4;
        let format = wl_shm::Format::Xrgb8888;
        let Ok((buffer, canvas)) =
            self.pool
                .create_buffer(width as i32, height as i32, stride, format)
        else {
            return false;
        };
        let scale = (height as f32 / 1080.0).max(1.0);
        let screen = egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width as f32, height as f32) / scale,
        );
        let viewport = egui::ViewportInfo {
            native_pixels_per_point: Some(scale),
            ..Default::default()
        };
        let input = egui::RawInput {
            screen_rect: Some(screen),
            viewports: [(egui::ViewportId::ROOT, viewport)].into_iter().collect(),
            ..Default::default()
        };
        let palette = Palette::desk();
        let context = self.egui.clone();
        let mut output = context.run_ui(input, |_| {
            let painter = context.layer_painter(egui::LayerId::background());
            deskkit::grant::draw(&painter, screen, &content, &palette);
        });
        self.raster.update(&mut output.textures_delta);
        let primitives = context.tessellate(output.shapes, output.pixels_per_point);
        self.raster.paint(
            canvas,
            (width as usize, height as usize),
            output.pixels_per_point,
            palette.window,
            &primitives,
        );

        let wl_surface = self.surface.wl_surface();
        if buffer.attach_to(wl_surface).is_err() {
            return false;
        }
        wl_surface.damage_buffer(0, 0, width as i32, height as i32);
        wl_surface.commit();
        self.buffer = Some(buffer);
        self.shown.get_or_insert_with(Instant::now);
        true
    }

    fn key(&mut self, event: KeyEvent) {
        if self.shown.is_none_or(|shown| shown.elapsed() < SETTLE) {
            return;
        }
        if event.keysym == Keysym::Escape {
            self.exit = Some(1);
            return;
        }
        let shortcut = self.modifiers.logo || self.modifiers.alt;
        if let Some(password) = self.entry.key(event.keysym, self.modifiers.ctrl, shortcut) {
            let results = self.results.clone();
            // Off the event loop, as PAM stalls on a wrong password.
            let spawned = std::thread::Builder::new()
                .name("pam".into())
                .spawn(move || {
                    let _ = results.send(Message::Checked(authkit::check(&password)));
                });
            if let Err(err) = spawned {
                self.entry.checked(Err(format!("cannot check: {err}")));
            }
        }
        self.redraw();
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.exit = Some(1);
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let (width, height) = configure.new_size;
        if width == 0 || height == 0 {
            return;
        }
        self.size = Some((width, height));
        self.redraw();
    }
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.key(event);
    }

    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.key(event);
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        layout: u32,
    ) {
        self.modifiers = modifiers;
        self.layout = layout as usize;
        self.redraw();
    }

    fn update_keymap(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        keymap: Keymap<'_>,
    ) {
        self.layouts = layout_names(&keymap.as_string());
        self.redraw();
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            let keyboard = self.seat_state.get_keyboard_with_repeat(
                qh,
                &seat,
                None,
                self.handle.clone(),
                Box::new(|app, _, event| app.key(event)),
            );
            match keyboard {
                Ok(keyboard) => self.keyboard = Some(keyboard),
                Err(err) => eprintln!("desk-prompt: no keyboard: {err}"),
            }
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard
            && let Some(keyboard) = self.keyboard.take()
        {
            keyboard.release();
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl CompositorHandler for App {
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

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(App);
delegate_output!(App);
delegate_seat!(App);
delegate_keyboard!(App);
delegate_layer!(App);
delegate_shm!(App);
delegate_registry!(App);
