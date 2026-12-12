//! The Wayland side: the connection, taking a picture of every monitor with ext-image-copy-capture, and the overlay on
//! which a region is dragged.

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_compositor, delegate_keyboard, delegate_layer, delegate_output, delegate_pointer, delegate_registry,
    delegate_seat, delegate_shm,
    output::{OutputHandler, OutputState},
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

use crate::image::{Image, Rect};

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

/// One monitor's overlay while a region is dragged.
struct Screen {
    layer: LayerSurface,
    size: Option<(u32, u32)>,
    /// The monitor's picture at the overlay's size, bright and dimmed, as `Xrgb8888`.
    bright: Vec<u8>,
    dim: Vec<u8>,
    pool: SlotPool,
    buffer: Option<Buffer>,
    picture: Image,
}

/// Where a drag started and where it is.
struct Drag {
    screen: usize,
    from: (f64, f64),
    to: (f64, f64),
}

#[derive(Default)]
struct Select {
    screens: Vec<Screen>,
    drag: Option<Drag>,
    /// The monitor's index and the region on it in logical pixels, once chosen.
    chosen: Option<(usize, Rect)>,
    cancelled: bool,
    dirty: bool,
}

pub struct App {
    registry_state: RegistryState,
    output_state: OutputState,
    seat_state: SeatState,
    compositor_state: CompositorState,
    shm: Shm,
    layer_shell: Option<LayerShell>,
    copy_manager: ExtImageCopyCaptureManagerV1,
    source_manager: ExtOutputImageCaptureSourceManagerV1,
    caps: Vec<Cap>,
    select: Select,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,
}

impl App {
    pub fn new(globals: &GlobalList, qh: &QueueHandle<Self>) -> Result<Self, Error> {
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
            copy_manager,
            source_manager,
            caps: Vec::new(),
            select: Select::default(),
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

    /// Shows every monitor's picture dimmed, and lets the user drag a region on one of them. The result is the
    /// monitor's index (as in `shots`) and the region in its logical pixels; `None` when it is cancelled.
    pub fn select_region(
        &mut self,
        queue: &mut EventQueue<Self>,
        shots: &[Shot],
    ) -> Result<Option<(usize, Rect)>, Error> {
        let qh = queue.handle();
        if self.layer_shell.is_none() {
            return Err("the compositor has no wlr-layer-shell".into());
        }
        let outputs: Vec<_> = self.output_state.outputs().collect();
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
            self.select.screens.push(Screen {
                layer,
                size: None,
                bright: Vec::new(),
                dim: Vec::new(),
                pool: SlotPool::new(1 << 20, &self.shm)?,
                buffer: None,
                picture: shot.image.clone(),
            });
        }
        while self.select.chosen.is_none() && !self.select.cancelled {
            queue.blocking_dispatch(self)?;
            if std::mem::take(&mut self.select.dirty) {
                self.draw_all();
            }
        }
        let chosen = self.select.chosen.take();
        // Dropping the layer surfaces takes the overlay away.
        self.select.screens.clear();
        queue.roundtrip(self)?;
        Ok(chosen)
    }

    fn draw_all(&mut self) {
        for index in 0..self.select.screens.len() {
            self.draw(index);
        }
    }

    fn draw(&mut self, index: usize) {
        let drag = self.select.drag.as_ref().filter(|d| d.screen == index);
        let screen = &mut self.select.screens[index];
        let Some((width, height)) = screen.size else { return };
        let (w, h) = (width as i32, height as i32);
        let Ok((buffer, canvas)) = screen.pool.create_buffer(w, h, w * 4, wl_shm::Format::Xrgb8888) else { return };
        canvas.copy_from_slice(&screen.dim);
        if let Some(drag) = drag {
            let region = region_of(drag.from, drag.to, w, h);
            if let Some(r) = region {
                for y in r.y..r.y + r.h {
                    let at = ((y * w + r.x) * 4) as usize;
                    let len = (r.w * 4) as usize;
                    canvas[at..at + len].copy_from_slice(&screen.bright[at..at + len]);
                }
                // A one pixel frame around it.
                let paint = |canvas: &mut [u8], x: i32, y: i32| {
                    if x >= 0 && y >= 0 && x < w && y < h {
                        canvas[((y * w + x) * 4) as usize..][..4].copy_from_slice(&[0xe4, 0xe4, 0xe4, 0xff].map(|v| v));
                    }
                };
                for x in r.x - 1..=r.x + r.w {
                    paint(canvas, x, r.y - 1);
                    paint(canvas, x, r.y + r.h);
                }
                for y in r.y - 1..=r.y + r.h {
                    paint(canvas, r.x - 1, y);
                    paint(canvas, r.x + r.w, y);
                }
            }
        }
        let surface = screen.layer.wl_surface();
        if buffer.attach_to(surface).is_ok() {
            surface.damage_buffer(0, 0, w, h);
            surface.commit();
            screen.buffer = Some(buffer);
        }
    }

    fn screen_of(&self, surface: &wl_surface::WlSurface) -> Option<usize> {
        self.select.screens.iter().position(|s| s.layer.wl_surface() == surface)
    }

    fn pointer_event(&mut self, event: &PointerEvent) {
        let Some(index) = self.screen_of(&event.surface) else { return };
        match event.kind {
            PointerEventKind::Press { button: 0x110, .. } => {
                self.select.drag = Some(Drag { screen: index, from: event.position, to: event.position });
                self.select.dirty = true;
            }
            PointerEventKind::Press { button: 0x111, .. } => self.select.cancelled = true,
            PointerEventKind::Motion { .. } => {
                if let Some(drag) = self.select.drag.as_mut().filter(|d| d.screen == index) {
                    drag.to = event.position;
                    self.select.dirty = true;
                }
            }
            PointerEventKind::Release { button: 0x110, .. } => {
                let Some(drag) = self.select.drag.take() else { return };
                let Some((w, h)) = self.select.screens[drag.screen].size else { return };
                // A click is not a region.
                if let Some(rect) =
                    region_of(drag.from, event.position, w as i32, h as i32).filter(|r| r.w >= 2 && r.h >= 2)
                {
                    self.select.chosen = Some((drag.screen, rect));
                }
                self.select.dirty = true;
            }
            _ => {}
        }
    }
}

/// The rectangle between two points, kept inside `w` by `h`.
fn region_of(from: (f64, f64), to: (f64, f64), w: i32, h: i32) -> Option<Rect> {
    let (x0, x1) = (from.0.min(to.0).floor() as i32, from.0.max(to.0).ceil() as i32);
    let (y0, y1) = (from.1.min(to.1).floor() as i32, from.1.max(to.1).ceil() as i32);
    Rect::new(x0, y0, x1 - x0, y1 - y0).clipped(w, h)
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
        self.select.cancelled = true;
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
        if width == 0 || height == 0 {
            return;
        }
        if let Some(screen) = self.select.screens.iter_mut().find(|s| s.layer.wl_surface() == layer.wl_surface()) {
            if screen.size != Some((width, height)) {
                let scaled = screen.picture.scaled(width, height);
                screen.bright = Vec::with_capacity(scaled.rgb.len() / 3 * 4);
                screen.dim = Vec::with_capacity(screen.bright.capacity());
                for pixel in scaled.rgb.as_chunks::<3>().0 {
                    screen.bright.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 0xff]);
                    let dim = |v: u8| (v as u16 * 2 / 5) as u8;
                    screen.dim.extend_from_slice(&[dim(pixel[2]), dim(pixel[1]), dim(pixel[0]), 0xff]);
                }
                screen.size = Some((width, height));
            }
            self.select.dirty = true;
        }
        self.draw_all();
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
        if event.keysym == Keysym::Escape || event.keysym == Keysym::q {
            self.select.cancelled = true;
        }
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
        _: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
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
                self.keyboard = self.seat_state.get_keyboard(qh, &seat, None).ok()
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
delegate_noop!(App: ignore wl_buffer::WlBuffer);
