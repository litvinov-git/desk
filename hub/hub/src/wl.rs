//! The Wayland side: a background layer surface on every output, drawn with egui through EGL, and the keyboard and
//! pointer turned into egui input. Everything is drawn when something changed: a key, the pointer, the minute, a
//! reading of the stats.

use std::{
    error::Error,
    ffi::c_void,
    num::NonZeroU32,
    ptr::NonNull,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use egui::{CursorIcon, Event, MouseWheelSource, MouseWheelUnit, PointerButton, RawInput, TouchPhase, pos2, vec2};
use glow::HasContext;
use glutin::{
    config::{Config, ConfigSurfaceTypes, ConfigTemplateBuilder},
    context::{ContextApi, ContextAttributesBuilder, PossiblyCurrentContext},
    display::{Display, DisplayApiPreference},
    prelude::*,
    surface::{Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface},
};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_compositor, delegate_keyboard, delegate_layer, delegate_output, delegate_pointer, delegate_registry,
    delegate_seat, delegate_shm,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{EventLoop, LoopHandle, ping},
        calloop_wayland_source::WaylandSource,
        client::{
            Connection, Proxy, QueueHandle,
            globals::registry_queue_init,
            protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_surface},
        },
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{
            AxisScroll, CursorIcon as Shape, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec, ThemedPointer,
        },
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
        },
    },
    shm::{Shm, ShmHandler},
};

use crate::{input, ui::Hub, zoom};

/// The namespace the compositor knows the hub's surface by (`hub.namespace` in its config).
const NAMESPACE: &str = "hub";
/// How often the clock and the stats are looked at.
const TICK: Duration = Duration::from_secs(1);
/// The shortest time between two frames of an animation (a scroll settling).
const FRAME: Duration = Duration::from_millis(16);

struct Surf {
    layer: LayerSurface,
    output: wl_output::WlOutput,
    /// Logical size and buffer scale.
    size: (u32, u32),
    scale: i32,
    egl: Option<Surface<WindowSurface>>,
    dirty: bool,
    /// A frame callback was asked for and has not come.
    asked: bool,
}

struct Gl {
    context: PossiblyCurrentContext,
    glow: Arc<glow::Context>,
    painter: egui_glow::Painter,
}

struct App {
    /// Keeps the connection (and so the display pointer EGL uses) alive.
    #[allow(dead_code)]
    conn: Connection,
    loop_handle: LoopHandle<'static, App>,
    queue_handle: QueueHandle<App>,
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,

    display: Display,
    config: Config,
    gl: Option<Gl>,

    surfaces: Vec<Surf>,
    /// The surface that gets the input: the last one the keyboard or the pointer was on.
    active: usize,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<ThemedPointer>,
    /// The cursor's shape over the hub.
    cursor: Shape,
    keyboard_focus: bool,
    modifiers: egui::Modifiers,
    pointer_at: egui::Pos2,
    events: Vec<Event>,

    ctx: egui::Context,
    hub: Hub,
    scrolling: fastframe_scroll::Scrolling,
    /// The UI scale of Ctrl +/- as last saved.
    zoom: f32,
    in_pass: Arc<AtomicBool>,
    started: Instant,
    next_tick: Instant,
    repaint_at: Option<Instant>,
}

/// Whether there is no compositor to connect to (any more).
pub fn compositor_gone() -> bool {
    Connection::connect_to_env().is_err()
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let conn = Connection::connect_to_env()?;
    let (globals, event_queue) = registry_queue_init(&conn)?;
    let qh = event_queue.handle();
    let compositor = CompositorState::bind(&globals, &qh)?;
    let layer_shell = LayerShell::bind(&globals, &qh).map_err(|_| "the compositor has no wlr-layer-shell")?;

    let shm = Shm::bind(&globals, &qh)?;

    // Safety: the display pointer stays valid as long as `conn` lives, which is as long as the app.
    let display = unsafe {
        let ptr = NonNull::new(conn.backend().display_ptr() as *mut c_void).ok_or("no wl_display")?;
        Display::new(RawDisplayHandle::Wayland(WaylandDisplayHandle::new(ptr)), DisplayApiPreference::Egl)?
    };
    // Safety: the configuration is only used with this display.
    let config = unsafe {
        let template = ConfigTemplateBuilder::new().with_surface_type(ConfigSurfaceTypes::WINDOW);
        display.find_configs(template.build())?.next().ok_or("no EGL configuration")?
    };

    let mut event_loop: EventLoop<App> = EventLoop::try_new()?;
    let loop_handle = event_loop.handle();
    WaylandSource::new(conn.clone(), event_queue).insert(loop_handle.clone())?;

    // Other threads (the theme file watcher) wake the loop through this.
    let (ping, ping_source) = ping::make_ping()?;
    loop_handle.insert_source(ping_source, |_, _, app| app.dirty_all())?;
    let in_pass = Arc::new(AtomicBool::new(false));
    let ctx = egui::Context::default();
    {
        let in_pass = in_pass.clone();
        ctx.set_request_repaint_callback(move |info| {
            if !in_pass.load(Ordering::Relaxed) && info.delay.is_zero() {
                ping.ping();
            }
        });
    }
    deskkit::file::install_watched(&ctx);
    let zoom = zoom::load();
    ctx.set_zoom_factor(zoom);

    let now = Instant::now();
    let mut hub = Hub::new(&ctx);
    hub.watch_wallpaper(&ctx);
    hub.go_live(&ctx);
    let mut app = App {
        conn,
        loop_handle,
        queue_handle: qh.clone(),
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        compositor,
        layer_shell,
        shm,
        display,
        config,
        gl: None,
        surfaces: Vec::new(),
        active: 0,
        keyboard: None,
        pointer: None,
        cursor: Shape::Default,
        keyboard_focus: false,
        modifiers: egui::Modifiers::NONE,
        pointer_at: pos2(0.0, 0.0),
        events: Vec::new(),
        ctx,
        hub,
        scrolling: Default::default(),
        zoom,
        in_pass,
        started: now,
        next_tick: now + TICK,
        repaint_at: None,
    };
    // The outputs and the seat are announced during these.
    event_loop.dispatch(Some(Duration::from_millis(200)), &mut app)?;
    event_loop.dispatch(Some(Duration::from_millis(200)), &mut app)?;
    if app.surfaces.is_empty() {
        return Err("no outputs".into());
    }

    loop {
        let now = Instant::now();
        let due = app.repaint_at.map_or(app.next_tick, |t| t.min(app.next_tick));
        event_loop.dispatch(Some(due.saturating_duration_since(now)), &mut app)?;
        if app.surfaces.is_empty() {
            return Err("every output went away".into());
        }
        app.step();
    }
}

impl App {
    fn dirty_all(&mut self) {
        self.surfaces.iter_mut().for_each(|s| s.dirty = true);
    }

    /// Timers, launches and the drawing of what changed.
    fn step(&mut self) {
        let now = Instant::now();
        if now >= self.next_tick {
            self.next_tick = now + TICK;
            self.tick();
        }
        if self.repaint_at.is_some_and(|t| now >= t) {
            self.repaint_at = None;
            self.dirty_all();
        }
        for index in 0..self.surfaces.len() {
            if std::mem::take(&mut self.surfaces[index].dirty) {
                self.draw(index);
            }
        }
        if let Some(start) = self.hub.take_launch() {
            start.launch();
            self.dirty_all();
        }
    }

    /// Looks at the time. When a reading of the machine is due, asks for a frame callback: it is read only when one comes,
    /// so not while the compositor does not draw the hub (the screen is locked).
    fn tick(&mut self) {
        if self.hub.tick(false) {
            self.dirty_all();
        }
        if !self.hub.sample_due() {
            return;
        }
        for surf in self.surfaces.iter_mut().filter(|s| s.egl.is_some() && !s.asked) {
            surf.asked = true;
            let surface = surf.layer.wl_surface();
            surface.frame(&self.queue_handle, surface.clone());
            surface.commit();
        }
    }

    fn draw(&mut self, index: usize) {
        let Some(surf) = self.surfaces.get(index) else { return };
        let (w, h) = surf.size;
        let scale = surf.scale.max(1);
        if surf.egl.is_none() || w == 0 || h == 0 {
            return;
        }
        if self.gl.is_none() && !self.init_gl(index) {
            return;
        }
        let (Some(gl), Some(egl)) = (self.gl.as_mut(), self.surfaces[index].egl.as_ref()) else { return };
        if gl.context.make_current(egl).is_err() {
            return;
        }
        let _ = egl.set_swap_interval(&gl.context, SwapInterval::DontWait);

        let ctx = self.ctx.clone();
        // The output's scale is the native one; egui's zoom (Ctrl +/-) is on top of it, so a point is `zoom` logical
        // pixels of the surface.
        let zoom = ctx.zoom_factor();
        let mut events = if index == self.active { std::mem::take(&mut self.events) } else { Vec::new() };
        zoom::to_points(&mut events, zoom);
        let mut input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(w as f32, h as f32) / zoom)),
            time: Some(self.started.elapsed().as_secs_f64()),
            focused: self.keyboard_focus,
            events,
            // egui takes textures to be 2048 wide at most unless told; a wallpaper can be wider.
            max_texture_side: Some(gl.painter.max_texture_side()),
            ..Default::default()
        };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale as f32);
        deskkit::input::drop_tab(&mut input);
        self.in_pass.store(true, Ordering::Relaxed);
        let (hub, scrolling) = (&mut self.hub, &mut self.scrolling);
        let mut output = ctx.run_ui(input, |ui| {
            // First thing in the frame, before any scroll area reads the input.
            scrolling.apply(ui.ctx());
            // The pages bring their own margins and fill.
            hub.show(ui);
        });
        self.in_pass.store(false, Ordering::Relaxed);

        let delay = output.viewport_output.get(&egui::ViewportId::ROOT).map(|v| v.repaint_delay);
        if let Some(delay) = delay.filter(|d| *d < Duration::from_secs(5)) {
            let at = Instant::now() + delay.max(FRAME);
            self.repaint_at = Some(self.repaint_at.map_or(at, |t| t.min(at)));
        }
        // A new zoom takes effect in the pass after the key: every surface is drawn again with it.
        let now = ctx.zoom_factor();
        if (now - zoom).abs() > 1e-3 {
            self.repaint_at = Some(Instant::now());
        }
        if (now - self.zoom).abs() > 1e-3 {
            self.zoom = now;
            zoom::save(now);
        }
        let [r, g, b, a] = deskkit::theme::oled::GROUND.to_normalized_gamma_f32();
        let primitives = ctx.tessellate(std::mem::take(&mut output.shapes), output.pixels_per_point);
        // Safety: the context is current on this thread.
        unsafe {
            gl.glow.clear_color(r, g, b, a);
            gl.glow.clear(glow::COLOR_BUFFER_BIT);
        }
        let px = [w * scale as u32, h * scale as u32];
        gl.painter.paint_and_update_textures(px, output.pixels_per_point, &primitives, &mut output.textures_delta);
        if let Err(err) = egl.swap_buffers(&gl.context) {
            eprintln!("hub: swap failed: {err}");
        }
        if index == self.active {
            self.set_cursor(match output.platform_output.cursor_icon {
                CursorIcon::PointingHand => Shape::Pointer,
                CursorIcon::Text => Shape::Text,
                _ => Shape::Default,
            });
        }
    }

    fn set_cursor(&mut self, shape: Shape) {
        if std::mem::replace(&mut self.cursor, shape) != shape {
            self.show_cursor();
        }
    }

    /// Tells the compositor the cursor's shape; needed again each time the pointer comes back.
    fn show_cursor(&self) {
        if let Some(pointer) = &self.pointer
            && let Err(err) = pointer.set_cursor(&self.conn, self.cursor)
        {
            eprintln!("hub: no cursor: {err}");
        }
    }

    /// Makes the GL context and egui's painter, once the first surface has a size.
    fn init_gl(&mut self, index: usize) -> bool {
        let Some(egl) = self.surfaces[index].egl.as_ref() else { return false };
        let attrs = ContextAttributesBuilder::new().with_context_api(ContextApi::Gles(None)).build(None);
        let made = unsafe { self.display.create_context(&self.config, &attrs) }
            .map_err(|e| e.to_string())
            .and_then(|c| c.make_current(egl).map_err(|e| e.to_string()));
        let context = match made {
            Ok(context) => context,
            Err(err) => {
                eprintln!("hub: no GL context: {err}");
                return false;
            }
        };
        let display = &self.display;
        // Safety: the loader is asked for names of the display's own functions.
        let glow = Arc::new(unsafe { glow::Context::from_loader_function_cstr(|name| display.get_proc_address(name)) });
        match egui_glow::Painter::new(glow.clone(), "", None, false) {
            Ok(painter) => {
                self.gl = Some(Gl { context, glow, painter });
                true
            }
            Err(err) => {
                eprintln!("hub: painter: {err}");
                false
            }
        }
    }

    /// Gives a surface its EGL surface, or resizes it.
    fn resize(&mut self, index: usize) {
        let surf = &mut self.surfaces[index];
        let scale = surf.scale.max(1) as u32;
        let (Some(w), Some(h)) = (NonZeroU32::new(surf.size.0 * scale), NonZeroU32::new(surf.size.1 * scale)) else {
            return;
        };
        surf.layer.wl_surface().set_buffer_scale(scale as i32);
        if let (Some(egl), Some(gl)) = (&surf.egl, &self.gl) {
            egl.resize(&gl.context, w, h);
        } else if surf.egl.is_none() {
            let Some(ptr) = NonNull::new(surf.layer.wl_surface().id().as_ptr() as *mut c_void) else { return };
            let raw = RawWindowHandle::Wayland(WaylandWindowHandle::new(ptr));
            let attrs = SurfaceAttributesBuilder::<WindowSurface>::new().build(raw, w, h);
            // Safety: the window handle is the live wl_surface of this layer surface.
            match unsafe { self.display.create_window_surface(&self.config, &attrs) } {
                Ok(egl) => surf.egl = Some(egl),
                Err(err) => eprintln!("hub: no EGL surface: {err}"),
            }
        }
        surf.dirty = true;
    }

    fn index_of(&self, surface: &wl_surface::WlSurface) -> Option<usize> {
        self.surfaces.iter().position(|s| s.layer.wl_surface() == surface)
    }

    fn key(&mut self, event: KeyEvent, pressed: bool, repeat: bool) {
        self.events.extend(input::key_events(&event, pressed, repeat, self.modifiers));
        self.mark_active();
    }

    fn mark_active(&mut self) {
        if let Some(surf) = self.surfaces.get_mut(self.active) {
            surf.dirty = true;
        }
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        factor: i32,
    ) {
        if let Some(i) = self.index_of(surface) {
            self.surfaces[i].scale = factor.max(1);
            self.resize(i);
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    /// The compositor is showing the surface: the machine is read, if a reading is due.
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, _: u32) {
        let Some(i) = self.index_of(surface) else { return };
        self.surfaces[i].asked = false;
        if self.hub.tick(true) {
            self.dirty_all();
        }
    }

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

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        let surface = self.compositor.create_surface(qh);
        let layer =
            self.layer_shell.create_layer_surface(qh, surface, Layer::Background, Some(NAMESPACE), Some(&output));
        layer.set_anchor(Anchor::all());
        // Under panels' reserved areas too: the whole output.
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
        layer.set_size(0, 0);
        layer.commit();
        self.surfaces.push(Surf { layer, output, size: (0, 0), scale: 1, egl: None, dirty: false, asked: false });
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.surfaces.retain(|s| s.output != output);
        self.active = self.active.min(self.surfaces.len().saturating_sub(1));
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        self.surfaces.retain(|s| s.layer != *layer);
        self.active = self.active.min(self.surfaces.len().saturating_sub(1));
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let Some(i) = self.surfaces.iter().position(|s| s.layer == *layer) else { return };
        self.surfaces[i].size =
            if configure.new_size.0 == 0 || configure.new_size.1 == 0 { (1280, 720) } else { configure.new_size };
        self.resize(i);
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
            let repeat =
                Box::new(|app: &mut App, _: &wl_keyboard::WlKeyboard, event: KeyEvent| app.key(event, true, true));
            match self.seat_state.get_keyboard_with_repeat(qh, &seat, None, self.loop_handle.clone(), repeat) {
                Ok(keyboard) => self.keyboard = Some(keyboard),
                Err(err) => eprintln!("hub: no keyboard: {err}"),
            }
        }
        if capability == Capability::Pointer && self.pointer.is_none() {
            let surface = self.compositor.create_surface(qh);
            let shm = self.shm.wl_shm();
            self.pointer = self.seat_state.get_pointer_with_theme(qh, &seat, shm, surface, ThemeSpec::System).ok();
        }
    }

    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, capability: Capability) {
        if capability == Capability::Keyboard
            && let Some(keyboard) = self.keyboard.take()
        {
            keyboard.release();
        }
        if capability == Capability::Pointer {
            // Dropping it releases the pointer.
            self.pointer = None;
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
        if let Some(i) = self.index_of(surface) {
            self.active = i;
            self.keyboard_focus = true;
            self.hub.shown();
            self.events.push(Event::WindowFocused(true));
            self.mark_active();
        }
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if self.index_of(surface).is_some() {
            self.keyboard_focus = false;
            self.events.push(Event::WindowFocused(false));
            self.mark_active();
        }
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.key(event, true, false);
    }

    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.key(event, true, true);
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.key(event, false, false);
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.modifiers = input::modifiers(&modifiers);
        self.events.push(Event::ModifiersChanged(self.modifiers));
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
            let Some(i) = self.index_of(&event.surface) else { continue };
            self.active = i;
            let at = pos2(event.position.0 as f32, event.position.1 as f32);
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if matches!(event.kind, PointerEventKind::Enter { .. }) {
                        self.hub.pointer_entered();
                        self.show_cursor();
                    }
                    self.pointer_at = at;
                    self.events.push(Event::PointerMoved(at));
                }
                PointerEventKind::Leave { .. } => self.events.push(Event::PointerGone),
                PointerEventKind::Press { button, .. } | PointerEventKind::Release { button, .. } => {
                    let pressed = matches!(event.kind, PointerEventKind::Press { .. });
                    // linux/input-event-codes.h: BTN_LEFT, BTN_RIGHT, BTN_MIDDLE.
                    let button = match button {
                        0x110 => PointerButton::Primary,
                        0x111 => PointerButton::Secondary,
                        0x112 => PointerButton::Middle,
                        _ => continue,
                    };
                    self.pointer_at = at;
                    self.events.push(Event::PointerButton { pos: at, button, pressed, modifiers: self.modifiers });
                }
                PointerEventKind::Axis { horizontal, vertical, .. } => {
                    self.events.extend(wheel(horizontal, vertical, self.modifiers));
                }
            }
            self.mark_active();
        }
    }
}

/// A scroll as egui's event: a wheel's notches as lines, a touchpad's distance as points.
fn wheel(horizontal: AxisScroll, vertical: AxisScroll, modifiers: egui::Modifiers) -> Option<Event> {
    let notches = |axis: AxisScroll| axis.value120 as f32 / 120.0 + axis.discrete as f32;
    let (unit, delta) = if notches(horizontal) != 0.0 || notches(vertical) != 0.0 {
        (MouseWheelUnit::Line, vec2(notches(horizontal), notches(vertical)))
    } else {
        (MouseWheelUnit::Point, vec2(horizontal.absolute as f32, vertical.absolute as f32))
    };
    // Wayland counts towards the end, egui the way the content moves.
    let (delta, phase, source) = (-delta, TouchPhase::Move, MouseWheelSource::Unknown);
    (delta != vec2(0.0, 0.0)).then_some(Event::MouseWheel { unit, delta, phase, source, modifiers })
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
