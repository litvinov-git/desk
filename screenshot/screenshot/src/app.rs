//! The Wayland side: the connection, taking a picture of every monitor with ext-image-copy-capture, and the overlay on
//! which what to take is chosen (`select.rs` decides, `deskkit::capture` draws).

use std::{
    borrow::Cow,
    time::{Duration, Instant},
};

use deskkit::{
    capture::{self, Binds},
    keys::Keymap,
    raster::{self, Raster},
    theme::Palette,
};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_compositor, delegate_keyboard, delegate_layer, delegate_output, delegate_pointer, delegate_registry,
    delegate_seat, delegate_shm,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{EventLoop, LoopHandle},
        calloop_wayland_source::WaylandSource,
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
        },
    },
    shm::{
        Shm, ShmHandler,
        raw::RawPool,
        slot::{Buffer, SlotPool},
    },
};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, WEnum, delegate_noop,
    globals::GlobalList,
    protocol::{wl_buffer, wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
};
use wayland_protocols::ext::{
    image_capture_source::v1::client::{
        ext_image_capture_source_v1::ExtImageCaptureSourceV1,
        ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
    },
    image_copy_capture::v1::client::{
        ext_image_copy_capture_frame_v1::{self, ExtImageCopyCaptureFrameV1},
        ext_image_copy_capture_manager_v1::{ExtImageCopyCaptureManagerV1, Options},
        ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1},
    },
};
use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;

use crate::{
    image::{Image, Rect},
    select::{Monitor, Outcome, Select, Window},
};

type Error = Box<dyn std::error::Error>;

/// A monitor and its picture.
pub struct Shot {
    pub name: String,
    /// Where the monitor is in the compositor's coordinates, and its size there (logical pixels).
    pub position: (i32, i32),
    pub logical: (i32, i32),
    /// As the monitor is seen: turned upright, in the monitor's own pixels.
    pub image: Image,
}

impl Shot {
    /// How many picture pixels there are to a logical one.
    pub fn scale(&self) -> f64 {
        self.image.width as f64 / self.logical.0.max(1) as f64
    }
}

/// One monitor's capture, from the session being set up to the frame being copied.
struct Cap {
    wl_output: wl_output::WlOutput,
    session: Option<ExtImageCopyCaptureSessionV1>,
    size: Option<(u32, u32)>,
    formats: Vec<wl_shm::Format>,
    ready_to_copy: bool,
    stopped: bool,
    frame: Option<ExtImageCopyCaptureFrameV1>,
    /// 0 waiting, 1 copied, 2 failed.
    outcome: u8,
    transform: u32,
    memory: Option<(RawPool, wl_buffer::WlBuffer, wl_shm::Format)>,
}

/// One monitor's overlay.
struct Screen {
    layer: LayerSurface,
    /// The surface's size once configured, in logical pixels.
    size: Option<(u32, u32)>,
    /// Buffer pixels to a logical one.
    scale: u32,
    /// The monitor's picture at the buffer's size, bright, slightly veiled and dimmed, as `Xrgb8888`.
    bright: Vec<u8>,
    veiled: Vec<u8>,
    dim: Vec<u8>,
    pool: SlotPool,
    buffer: Option<Buffer>,
    picture: Image,
    /// What was lit when it was last drawn, and whether the guide was on it.
    drawn: Option<(Option<Rect>, bool, capture::Target)>,
}

/// The overlay while something is being chosen.
struct Overlay {
    screens: Vec<Screen>,
    select: Select,
    egui: egui::Context,
    raster: Raster,
    palette: Palette,
    keys: Keymap,
    binds: Binds,
    modifiers: egui::Modifiers,
    /// Pointer events for egui (the guide's clicks) since the last draw.
    events: Vec<egui::Event>,
    /// Where the guide's bar is, on the lit monitor.
    bar: egui::Rect,
    /// The left button went down on the bar.
    on_bar: bool,
    started: Instant,
    /// The light is still crossing the guide's text, which began at `lit_up` (the first draw).
    shimmering: bool,
    lit_up: Option<Instant>,
    outcome: Outcome,
    dirty: bool,
}

impl Overlay {
    fn decide(&mut self, outcome: Outcome) {
        if outcome != Outcome::Choosing {
            self.outcome = outcome;
        }
        self.dirty = true;
    }
}

/// What the overlay starts with.
pub struct Start {
    /// The monitor that has the focus, as an index into the pictures.
    pub active: usize,
    pub windows: Vec<Window>,
    /// Done before the first key, as `region` does.
    pub action: Option<capture::Action>,
    /// With the desktop's look installed.
    pub egui: egui::Context,
    pub palette: Palette,
}

pub struct App {
    registry_state: RegistryState,
    output_state: OutputState,
    seat_state: SeatState,
    compositor_state: CompositorState,
    shm: Shm,
    layer_shell: Option<LayerShell>,
    activation: Option<XdgActivationV1>,
    copy_manager: ExtImageCopyCaptureManagerV1,
    source_manager: ExtOutputImageCaptureSourceManagerV1,
    caps: Vec<Cap>,
    overlay: Option<Overlay>,
    /// For the keyboard's repeat, and the overlay's event loop.
    loop_handle: LoopHandle<'static, App>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,
}

impl App {
    pub fn new(
        globals: &GlobalList,
        qh: &QueueHandle<Self>,
        loop_handle: LoopHandle<'static, App>,
    ) -> Result<Self, Error> {
        let copy_manager =
            globals.bind(qh, 1..=1, ()).map_err(|_| "the compositor has no ext-image-copy-capture-v1")?;
        let source_manager =
            globals.bind(qh, 1..=1, ()).map_err(|_| "the compositor has no ext-image-capture-source-v1 for outputs")?;
        Ok(Self {
            registry_state: RegistryState::new(globals),
            output_state: OutputState::new(globals, qh),
            seat_state: SeatState::new(globals, qh),
            compositor_state: CompositorState::bind(globals, qh)?,
            shm: Shm::bind(globals, qh)?,
            layer_shell: LayerShell::bind(globals, qh).ok(),
            activation: globals.bind(qh, 1..=1, ()).ok(),
            copy_manager,
            source_manager,
            caps: Vec::new(),
            overlay: None,
            loop_handle,
            keyboard: None,
            pointer: None,
        })
    }

    /// Takes a picture of every monitor.
    pub fn capture(&mut self, queue: &mut EventQueue<Self>) -> Result<Vec<Shot>, Error> {
        let qh = queue.handle();
        let outputs: Vec<_> = self.output_state.outputs().collect();
        if outputs.is_empty() {
            return Err("no monitors".into());
        }
        for (index, wl_output) in outputs.into_iter().enumerate() {
            let source = self.source_manager.create_source(&wl_output, &qh, ());
            let session = self.copy_manager.create_session(&source, Options::empty(), &qh, index);
            source.destroy();
            self.caps.push(Cap {
                wl_output,
                session: Some(session),
                size: None,
                formats: Vec::new(),
                ready_to_copy: false,
                stopped: false,
                frame: None,
                outcome: 0,
                transform: 0,
                memory: None,
            });
        }
        while !self.caps.iter().all(|c| c.ready_to_copy) {
            if self.caps.iter().any(|c| c.stopped) {
                return Err("the compositor stopped the capture".into());
            }
            queue.blocking_dispatch(self)?;
        }

        for index in 0..self.caps.len() {
            let cap = &mut self.caps[index];
            let (width, height) = cap.size.ok_or("no buffer size")?;
            let format = [wl_shm::Format::Xrgb8888, wl_shm::Format::Argb8888]
                .into_iter()
                .find(|f| cap.formats.contains(f))
                .ok_or("the compositor offers no shared memory format we can read")?;
            let stride = width as i32 * 4;
            let mut pool = RawPool::new(stride as usize * height as usize, &self.shm)?;
            let buffer = pool.create_buffer(0, width as i32, height as i32, stride, format, (), &qh);
            let frame = cap.session.as_ref().ok_or("no session")?.create_frame(&qh, index);
            frame.attach_buffer(&buffer);
            frame.damage_buffer(0, 0, width as i32, height as i32);
            frame.capture();
            cap.frame = Some(frame);
            cap.memory = Some((pool, buffer, format));
        }
        while self.caps.iter().any(|c| c.outcome == 0) {
            queue.blocking_dispatch(self)?;
        }

        let mut shots = Vec::new();
        for cap in &mut self.caps {
            if cap.outcome != 1 {
                return Err("the compositor could not copy a monitor".into());
            }
            let (width, height) = cap.size.ok_or("no buffer size")?;
            let (pool, buffer, _) = cap.memory.as_mut().ok_or("no buffer")?;
            let image = Image::from_bgrx(width, height, width as usize * 4, pool.mmap()).ok_or("short buffer")?;
            // Rotated monitors are shown turned; flips do not happen.
            let image = image.rotated(cap.transform & 3);
            let info = self.output_state.info(&cap.wl_output);
            let name = info.as_ref().and_then(|i| i.name.clone()).unwrap_or_default();
            let position = info.as_ref().and_then(|i| i.logical_position).unwrap_or((0, 0));
            let logical =
                info.as_ref().and_then(|i| i.logical_size).unwrap_or((image.width as i32, image.height as i32));
            buffer.destroy();
            if let Some(frame) = cap.frame.take() {
                frame.destroy();
            }
            if let Some(session) = cap.session.take() {
                session.destroy();
            }
            shots.push(Shot { name, position, logical, image });
        }
        self.caps.clear();
        queue.roundtrip(self)?;
        Ok(shots)
    }

    /// Shows every monitor's picture on an overlay and lets the user choose what to take: the monitor's index (as in
    /// `shots`) and the part of it in logical pixels (`None`: all of it); `None` when it is cancelled.
    pub fn choose(
        &mut self,
        conn: &Connection,
        queue: EventQueue<Self>,
        mut event_loop: EventLoop<'static, Self>,
        shots: &[Shot],
        start: Start,
    ) -> Result<Option<(usize, Option<Rect>)>, Error> {
        let qh = queue.handle();
        if self.layer_shell.is_none() {
            return Err("the compositor has no wlr-layer-shell".into());
        }
        let monitors = shots.iter().map(|s| Monitor { position: s.position, size: s.logical }).collect();
        let mut select = Select::new(monitors, start.windows, start.active);
        if let Some(action) = start.action {
            select.act(action);
        }
        let outputs: Vec<_> = self.output_state.outputs().collect();
        let mut screens = Vec::new();
        for shot in shots {
            let wl_output = outputs
                .iter()
                .find(|o| self.output_state.info(o).and_then(|i| i.name).as_deref() == Some(shot.name.as_str()))
                .or(outputs.first())
                .ok_or("no monitors")?
                .clone();
            let layer = self.layer_shell.as_ref().ok_or("no layer shell")?.create_layer_surface(
                &qh,
                self.compositor_state.create_surface(&qh),
                Layer::Overlay,
                Some("desk-screenshot"),
                Some(&wl_output),
            );
            layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
            layer.set_size(0, 0);
            layer.commit();
            screens.push(Screen {
                layer,
                size: None,
                // Whole factors only; a fractional one is left to the compositor to scale.
                scale: if shot.scale().fract() == 0.0 { shot.scale().max(1.0) as u32 } else { 1 },
                bright: Vec::new(),
                veiled: Vec::new(),
                dim: Vec::new(),
                pool: SlotPool::new(1 << 20, &self.shm)?,
                buffer: None,
                picture: shot.image.clone(),
                drawn: None,
            });
        }
        // A compositor that started us with a token holds what is typed until the overlay has the keyboard, for whoever
        // shows it the token. So `w` right after the screenshot key is not lost.
        if let (Some(activation), Some(screen), Ok(token)) =
            (&self.activation, screens.first(), std::env::var("XDG_ACTIVATION_TOKEN"))
        {
            activation.activate(token, screen.layer.wl_surface());
        }
        self.overlay = Some(Overlay {
            screens,
            select,
            egui: start.egui,
            raster: Raster::default(),
            palette: start.palette,
            keys: Keymap::default(),
            binds: Binds::default(),
            modifiers: egui::Modifiers::NONE,
            events: Vec::new(),
            bar: egui::Rect::NOTHING,
            on_bar: false,
            started: Instant::now(),
            shimmering: true,
            lit_up: None,
            outcome: Outcome::Choosing,
            dirty: true,
        });
        WaylandSource::new(conn.clone(), queue).insert(event_loop.handle())?;
        while self.overlay.as_ref().is_some_and(|o| o.outcome == Outcome::Choosing) {
            // Frames are made only while the light crosses the bar; then only on input.
            let shimmering = self.overlay.as_ref().is_some_and(|o| o.shimmering);
            event_loop.dispatch(shimmering.then_some(Duration::from_millis(16)), self)?;
            if let Some(overlay) = &mut self.overlay {
                overlay.dirty |= overlay.shimmering;
            }
            self.draw();
        }
        // Dropping the layer surfaces takes the overlay away.
        let outcome = self.overlay.take().map(|o| o.outcome);
        conn.roundtrip()?;
        Ok(match outcome {
            Some(Outcome::Take(monitor, rect)) => Some((monitor, rect)),
            _ => None,
        })
    }

    /// Draws the monitors whose picture changed.
    fn draw(&mut self) {
        let Some(overlay) = &mut self.overlay else { return };
        if !std::mem::take(&mut overlay.dirty) || overlay.outcome != Outcome::Choosing {
            return;
        }
        let guide_on = overlay.select.lit_monitor();
        let mut clicked = None;
        for index in 0..overlay.screens.len() {
            let lit = overlay.select.lit(index);
            let guide = index == guide_on;
            let screen = &mut overlay.screens[index];
            let Some((width, height)) = screen.size else { continue };
            let wanted = (lit, guide, overlay.select.target());
            let unchanged = screen.drawn == Some(wanted);
            if unchanged && !(guide && (!overlay.events.is_empty() || overlay.shimmering)) {
                continue;
            }
            let s = screen.scale as i32;
            let (w, h) = (width as i32 * s, height as i32 * s);
            let Ok((buffer, canvas)) = screen.pool.create_buffer(w, h, w * 4, wl_shm::Format::Xrgb8888) else {
                continue;
            };
            canvas[..screen.dim.len()].copy_from_slice(&screen.dim);
            // All of a screen that would be taken stays slightly veiled, to show that the overlay is up.
            let shown = match overlay.select.target() {
                capture::Target::Screen => &screen.veiled,
                capture::Target::Window | capture::Target::Region => &screen.bright,
            };
            if let Some(r) = lit.and_then(|r| Rect::new(r.x * s, r.y * s, r.w * s, r.h * s).clipped(w, h)) {
                for y in r.y..r.y + r.h {
                    let at = ((y * w + r.x) * 4) as usize;
                    let len = (r.w * 4) as usize;
                    canvas[at..at + len].copy_from_slice(&shown[at..at + len]);
                }
            }

            let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width as f32, height as f32));
            let lit = lit.map(|r| {
                egui::Rect::from_min_size(egui::pos2(r.x as f32, r.y as f32), egui::vec2(r.w as f32, r.h as f32))
            });
            let entries = if guide {
                capture::entries(&overlay.binds, overlay.select.has_windows(), overlay.select.target())
            } else {
                Vec::new()
            };
            let shown: Vec<_> = entries.iter().map(|(entry, _)| entry.clone()).collect();
            let viewport = egui::ViewportInfo { native_pixels_per_point: Some(s as f32), ..Default::default() };
            let input = egui::RawInput {
                screen_rect: Some(area),
                viewports: std::iter::once((egui::ViewportId::ROOT, viewport)).collect(),
                time: Some(overlay.started.elapsed().as_secs_f64()),
                events: if guide { std::mem::take(&mut overlay.events) } else { Vec::new() },
                ..Default::default()
            };
            // A light-only frame changes nothing but the bar.
            let only_light = unchanged && input.events.is_empty();
            let shimmer = (guide && overlay.shimmering).then(|| {
                let since = overlay.lit_up.get_or_insert_with(Instant::now).elapsed();
                since.as_secs_f32() / capture::SHIMMER
            });
            // The last frame is one without the light.
            overlay.shimmering &= shimmer.is_none_or(|progress| progress < 1.0);
            let bar = capture::Bar {
                avoid: overlay.select.target() == capture::Target::Region,
                shimmer: shimmer.filter(|_| overlay.shimmering),
            };
            let palette = &overlay.palette;
            let mut drawn = None;
            let mut output = overlay.egui.run_ui(input, |ui| {
                // Only the lit monitor has anything to draw over its picture.
                if guide {
                    drawn = Some(capture::draw(ui, area, lit, &shown, palette, bar));
                }
            });
            overlay.raster.update(&mut output.textures_delta);
            let primitives = overlay.egui.tessellate(output.shapes, output.pixels_per_point);
            overlay.raster.draw(canvas, (w as usize, h as usize), output.pixels_per_point, &primitives);
            if let Some(drawn) = drawn {
                overlay.bar = drawn.bar;
                clicked = drawn.clicked.map(|i| entries[i].1);
            }

            let surface = screen.layer.wl_surface();
            surface.set_buffer_scale(s);
            if buffer.attach_to(surface).is_ok() {
                let bar = overlay.bar;
                if only_light && bar.is_positive() {
                    let px = |v: f32| (v * s as f32).ceil() as i32;
                    surface.damage_buffer(0, px(bar.top()) - s, w, px(bar.height()) + 2 * s);
                } else {
                    surface.damage_buffer(0, 0, w, h);
                }
                surface.commit();
                screen.buffer = Some(buffer);
                screen.drawn = Some(wanted);
            }
        }
        if let Some(action) = clicked {
            let outcome = overlay.select.act(action);
            overlay.decide(outcome);
            self.draw();
        }
    }

    fn key(&mut self, event: &KeyEvent, repeat: bool) {
        let Some(overlay) = &mut self.overlay else { return };
        let key = (event.keysym.raw(), event.keysym.key_char(), event.raw_code);
        let Some(event) = deskkit::input::key_event(key, true, repeat, overlay.modifiers) else { return };
        let outcome = overlay.select.key(&event, &overlay.keys, &overlay.binds);
        overlay.decide(outcome);
    }

    fn pointer_event(&mut self, event: &PointerEvent) {
        let Some(overlay) = &mut self.overlay else { return };
        let Some(index) = overlay.screens.iter().position(|s| s.layer.wl_surface() == &event.surface) else {
            return;
        };
        let at = event.position;
        let pos = egui::pos2(at.0 as f32, at.1 as f32);
        let over_bar = index == overlay.select.lit_monitor() && overlay.bar.contains(pos);
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        match event.kind {
            PointerEventKind::Press { button: 0x110, .. } if over_bar => {
                overlay.on_bar = true;
                overlay.events.extend([egui::Event::PointerMoved(pos), button(true)]);
                overlay.dirty = true;
            }
            PointerEventKind::Press { button: 0x110, .. } => {
                overlay.select.press(index, at);
                overlay.dirty = true;
            }
            PointerEventKind::Press { button: 0x111, .. } => {
                let outcome = overlay.select.act(capture::Action::Back);
                overlay.decide(outcome);
            }
            PointerEventKind::Motion { .. } => {
                // Over the guide the pointer lights nothing, so its entries act on what was lit; a drag goes on.
                if !overlay.on_bar && (!over_bar || overlay.select.dragging()) {
                    overlay.select.pointer_moved(index, at);
                    overlay.dirty = true;
                }
            }
            PointerEventKind::Release { button: 0x110, .. } => {
                if std::mem::take(&mut overlay.on_bar) {
                    overlay.events.push(button(false));
                    overlay.dirty = true;
                } else {
                    // Shift keeps a dragged region, to adjust it.
                    let outcome = overlay.select.release(at, overlay.modifiers.shift);
                    overlay.decide(outcome);
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureSessionV1, usize> for App {
    fn event(
        app: &mut Self,
        _: &ExtImageCopyCaptureSessionV1,
        event: ext_image_copy_capture_session_v1::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(cap) = app.caps.get_mut(*index) else { return };
        match event {
            ext_image_copy_capture_session_v1::Event::BufferSize { width, height } => cap.size = Some((width, height)),
            ext_image_copy_capture_session_v1::Event::ShmFormat { format: WEnum::Value(format) } => {
                cap.formats.push(format)
            }
            ext_image_copy_capture_session_v1::Event::Done => cap.ready_to_copy = true,
            ext_image_copy_capture_session_v1::Event::Stopped => cap.stopped = true,
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, usize> for App {
    fn event(
        app: &mut Self,
        _: &ExtImageCopyCaptureFrameV1,
        event: ext_image_copy_capture_frame_v1::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(cap) = app.caps.get_mut(*index) else { return };
        match event {
            ext_image_copy_capture_frame_v1::Event::Transform { transform: WEnum::Value(transform) } => {
                cap.transform = transform.into()
            }
            ext_image_copy_capture_frame_v1::Event::Ready => cap.outcome = 1,
            ext_image_copy_capture_frame_v1::Event::Failed { .. } => cap.outcome = 2,
            _ => {}
        }
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        if let Some(overlay) = &mut self.overlay {
            overlay.decide(Outcome::Cancel);
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let (width, height) = configure.new_size;
        let Some(overlay) = &mut self.overlay else { return };
        if width == 0 || height == 0 {
            return;
        }
        let (dim, veil) = (capture::dim(&overlay.palette), capture::veil(&overlay.palette));
        let Some(screen) = overlay.screens.iter_mut().find(|s| s.layer.wl_surface() == layer.wl_surface()) else {
            return;
        };
        if screen.size != Some((width, height)) {
            let (w, h) = (width * screen.scale, height * screen.scale);
            // Usually the picture is the buffer's size already.
            let scaled = if (screen.picture.width, screen.picture.height) == (w, h) {
                Cow::Borrowed(&screen.picture)
            } else {
                Cow::Owned(screen.picture.scaled(w, h))
            };
            screen.bright = Vec::with_capacity(scaled.rgb.len() / 3 * 4);
            for pixel in scaled.rgb.as_chunks::<3>().0 {
                screen.bright.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 0xff]);
            }
            screen.veiled = screen.bright.clone();
            raster::shade(&mut screen.veiled, veil);
            screen.dim = screen.bright.clone();
            raster::shade(&mut screen.dim, dim);
            screen.size = Some((width, height));
        }
        screen.drawn = None;
        overlay.dirty = true;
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
        self.key(&event, false);
    }

    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, _: KeyEvent) {}

    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, _: KeyEvent) {
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        m: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        if let Some(overlay) = &mut self.overlay {
            overlay.modifiers =
                egui::Modifiers { alt: m.alt, ctrl: m.ctrl, shift: m.shift, mac_cmd: false, command: m.ctrl };
        }
    }
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            self.pointer_event(event);
        }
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
        match capability {
            Capability::Keyboard if self.keyboard.is_none() => {
                let repeat =
                    Box::new(|app: &mut App, _: &wl_keyboard::WlKeyboard, event: KeyEvent| app.key(&event, true));
                let handle = self.loop_handle.clone();
                match self.seat_state.get_keyboard_with_repeat(qh, &seat, None, handle, repeat) {
                    Ok(keyboard) => self.keyboard = Some(keyboard),
                    Err(err) => eprintln!("desk-screenshot: no keyboard: {err}"),
                }
            }
            Capability::Pointer if self.pointer.is_none() => self.pointer = self.seat_state.get_pointer(qh, &seat).ok(),
            _ => {}
        }
    }

    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, capability: Capability) {
        match capability {
            Capability::Keyboard => self.keyboard = None,
            Capability::Pointer => self.pointer = None,
            _ => {}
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
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: i32) {}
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
delegate_pointer!(App);
delegate_layer!(App);
delegate_shm!(App);
delegate_registry!(App);
delegate_noop!(App: ExtImageCopyCaptureManagerV1);
delegate_noop!(App: ExtOutputImageCaptureSourceManagerV1);
delegate_noop!(App: ExtImageCaptureSourceV1);
delegate_noop!(App: XdgActivationV1);
delegate_noop!(App: ignore wl_buffer::WlBuffer);
