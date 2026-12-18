//! The Wayland side: a background layer surface on every output, drawn with egui through EGL, and the keyboard and
//! pointer turned into egui input; and the mini hub's surfaces (`wl/mini.rs`). Everything is drawn when something
//! changed: a key, the pointer, the minute, a reading of the stats.

mod mini;

use std::{
    error::Error,
    ffi::c_void,
    num::NonZeroU32,
    os::unix::net::UnixDatagram,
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
    delegate_compositor, delegate_keyboard, delegate_layer, delegate_output, delegate_pointer, delegate_seat,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{EventLoop, Interest, LoopHandle, Mode, PostAction, generic::Generic, ping},
        calloop_wayland_source::WaylandSource,
        client::{
            Connection, Proxy, QueueHandle, delegate_noop,
            globals::registry_queue_init,
            protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_surface},
        },
        protocols::{
            wp::viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
            xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1,
        },
    },
    registry::RegistryState,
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
    shm::Shm,
};

use crate::{
    input,
    ui::{Hub, Start},
    zoom,
};
use mini::Mini;

/// The namespace the compositor knows the hub's surface by (`hub.namespace` in its config).
const NAMESPACE: &str = "hub";
/// How often the clock and the stats are looked at.
const TICK: Duration = Duration::from_secs(1);
/// The shortest time between two frames of an animation (a scroll settling).
const FRAME: Duration = Duration::from_millis(16);

struct Surf {
    // Before `layer`: it is dropped first, while the wl_surface is still there.
    egl: Option<Surface<WindowSurface>>,
    layer: LayerSurface,
    /// `None` for the mini hub's while the compositor has chosen.
    output: Option<wl_output::WlOutput>,
    /// Logical size and buffer scale.
    size: (u32, u32),
    scale: i32,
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
    events: Vec<Event>,
    mini: Mini,
    viewporter: Option<WpViewporter>,
    activation: Option<XdgActivationV1>,
    /// What to start once the mini hub is off the screen, and when.
    delayed: Option<(Instant, Start)>,

    ctx: egui::Context,
    hub: Hub,
    scrolling: fastframe_scroll::Scrolling,
    /// The UI scale of Ctrl +/- as last saved.
    zoom: f32,
    in_pass: Arc<AtomicBool>,
    /// LLVM's pages were let go (`pages`).
    released: bool,
    started: Instant,
    next_tick: Instant,
    repaint_at: Option<Instant>,
}

/// Whether there is no compositor to connect to (any more).
pub fn compositor_gone() -> bool {
    Connection::connect_to_env().is_err()
}

pub fn run(socket: Option<UnixDatagram>) -> Result<(), Box<dyn Error>> {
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
    let zoom = zoom::load();
    // The hub's and the mini hub's: one each, so that no widget's state is shared between them.
    let context = || {
        let ctx = egui::Context::default();
        let (in_pass, ping) = (in_pass.clone(), ping.clone());
        ctx.set_request_repaint_callback(move |info| {
            if !in_pass.load(Ordering::Relaxed) && info.delay.is_zero() {
                ping.ping();
            }
        });
        deskkit::file::install_watched(&ctx);
        ctx.set_zoom_factor(zoom);
        ctx
    };
    let (ctx, mini_ctx) = (context(), context());
    if let Some(socket) = socket {
        let source = Generic::new(socket, Interest::READ, Mode::Level);
        loop_handle.insert_source(source, |_, socket, app| {
            app.asked(socket);
            Ok(PostAction::Continue)
        })?;
    }

    let now = Instant::now();
    let mut hub = Hub::new(&ctx);
    hub.watch_wallpaper(&ctx);
    hub.use_notifications(Box::new(crate::notifs::Daemon::new()));
    hub.go_live(&ctx);
    crate::blu::keep_connected(crate::blu::Machine::default());
    let mini = Mini::new(mini_ctx);
    let mut app = App {
        mini,
        viewporter: globals.bind(&qh, 1..=1, ()).ok(),
        activation: globals.bind(&qh, 1..=1, ()).ok(),
        delayed: None,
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
        events: Vec::new(),
        ctx,
        hub,
        scrolling: Default::default(),
        zoom,
        in_pass,
        released: false,
        started: now,
        next_tick: now + TICK,
        repaint_at: None,
    };
    // With no output (the screen is off, the lid closed) there is no surface; the hub waits for one.
    loop {
        let now = Instant::now();
        let due = app.repaint_at.map_or(app.next_tick, |t| t.min(app.next_tick));
        let due = app.delayed.as_ref().map_or(due, |d| d.0.min(due));
        event_loop.dispatch(Some(due.saturating_duration_since(now)), &mut app)?;
        app.step();
    }
}

impl App {
    fn dirty_all(&mut self) {
        self.surfaces.iter_mut().for_each(|s| s.dirty = true);
        self.mini.dirty();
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
        self.step_mini(now);
    }

    /// Looks at the time. When a reading of the machine is due, asks for a frame callback: it is read only when one comes,
    /// so not while the compositor does not draw the hub (the screen is locked).
    fn tick(&mut self) {
        if self.hub.tick(false) {
            self.dirty_all();
        }
        self.tick_mini();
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
        let (size, scale) = (surf.size, surf.scale.max(1));
        if surf.egl.is_none() || size.0 == 0 || size.1 == 0 {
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

        let events = if index == self.active { std::mem::take(&mut self.events) } else { Vec::new() };
        let frame = Frame {
            size,
            scale,
            events,
            focused: self.keyboard_focus,
            time: self.started.elapsed().as_secs_f64(),
            max_texture_side: gl.painter.max_texture_side(),
        };
        let ctx = self.ctx.clone();
        let zoom = ctx.zoom_factor();
        self.in_pass.store(true, Ordering::Relaxed);
        let mut output = frame.run(&ctx, &mut self.hub, &mut self.scrolling);
        self.in_pass.store(false, Ordering::Relaxed);
        let clear = deskkit::theme::oled::GROUND.to_normalized_gamma_f32();
        let primitives = ctx.tessellate(std::mem::take(&mut output.shapes), output.pixels_per_point);
        // Safety: the context is current on this thread.
        unsafe { clear_to(&gl.glow, clear) };
        let px = [size.0 * scale as u32, size.1 * scale as u32];
        gl.painter.paint_and_update_textures(px, output.pixels_per_point, &primitives, &mut output.textures_delta);
        if let Err(err) = egl.swap_buffers(&gl.context) {
            eprintln!("hub: swap failed: {err}");
        }
        self.after_pass(&ctx, zoom, &output);
        // Once, after the first picture: the drivers have started by then.
        if !std::mem::replace(&mut self.released, true) {
            crate::pages::release_llvm();
        }
        if index == self.active {
            self.cursor_of(&output);
        }
        // A list new on screen was drawn without what it lists: that is read now.
        if self.hub.due() {
            let _ = self.conn.flush();
        }
        if self.hub.refresh() {
            self.repaint_at = Some(Instant::now());
        }
    }

    /// What a pass asked for besides what it drew: another pass, and a zoom for both contexts.
    fn after_pass(&mut self, ctx: &egui::Context, zoom: f32, output: &egui::FullOutput) {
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
            self.ctx.set_zoom_factor(now);
            self.mini.ctx.set_zoom_factor(now);
            zoom::save(now);
            self.mini_zoomed();
        }
    }

    fn cursor_of(&mut self, output: &egui::FullOutput) {
        self.set_cursor(match output.platform_output.cursor_icon {
            CursorIcon::PointingHand => Shape::Pointer,
            CursorIcon::Text => Shape::Text,
            _ => Shape::Default,
        });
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
        self.init_gl_for(false, index)
    }

    /// The same from the mini hub's card or the hub's surface `index`.
    fn init_gl_for(&mut self, card: bool, index: usize) -> bool {
        let surf = if card { self.mini.surface() } else { self.surfaces.get(index) };
        let Some(egl) = surf.and_then(|s| s.egl.as_ref()) else { return false };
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

    fn resize(&mut self, index: usize) {
        resize(&self.display, &self.config, self.gl.as_ref(), &mut self.surfaces[index]);
    }

    fn index_of(&self, surface: &wl_surface::WlSurface) -> Option<usize> {
        self.surfaces.iter().position(|s| s.layer.wl_surface() == surface)
    }

    fn key(&mut self, event: KeyEvent, pressed: bool, repeat: bool) {
        let events = input::key_events(&event, pressed, repeat, self.modifiers);
        if self.mini.focused {
            self.mini.events.extend(events);
            self.mini.dirty();
        } else {
            self.events.extend(events);
            self.mark_active();
        }
    }

    /// Some surfaces are gone. With none left, no event will say that the keyboard left.
    fn surfaces_removed(&mut self) {
        self.active = self.active.min(self.surfaces.len().saturating_sub(1));
        if self.surfaces.is_empty() {
            self.keyboard_focus = false;
            self.events.clear();
        }
    }

    fn mark_active(&mut self) {
        if let Some(surf) = self.surfaces.get_mut(self.active) {
            surf.dirty = true;
        }
    }
}

/// One surface's input and size for a pass of egui.
struct Frame {
    size: (u32, u32),
    scale: i32,
    /// In the surface's logical pixels.
    events: Vec<Event>,
    focused: bool,
    time: f64,
    max_texture_side: usize,
}

impl Frame {
    fn run(self, ctx: &egui::Context, hub: &mut Hub, scrolling: &mut fastframe_scroll::Scrolling) -> egui::FullOutput {
        // The output's scale is the native one; egui's zoom (Ctrl +/-) is on top of it, so a point is `zoom` logical
        // pixels of the surface.
        let zoom = ctx.zoom_factor();
        let mut events = self.events;
        zoom::to_points(&mut events, zoom);
        let size = vec2(self.size.0 as f32, self.size.1 as f32) / zoom;
        let mut input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), size)),
            time: Some(self.time),
            focused: self.focused,
            events,
            // egui takes textures to be 2048 wide at most unless told; a wallpaper can be wider.
            max_texture_side: Some(self.max_texture_side),
            ..Default::default()
        };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(self.scale as f32);
        deskkit::input::drop_tab(&mut input);
        ctx.run_ui(input, |ui| {
            // First thing in the frame, before any scroll area reads the input.
            scrolling.set_touchpad_scale(hub.touchpad);
            scrolling.apply(ui.ctx());
            // The pages bring their own margins and fill.
            hub.show(ui);
        })
    }
}

/// # Safety
/// The context of `glow` is current on this thread.
unsafe fn clear_to(glow: &glow::Context, [r, g, b, a]: [f32; 4]) {
    unsafe {
        glow.clear_color(r, g, b, a);
        glow.clear(glow::COLOR_BUFFER_BIT);
    }
}

/// Gives a surface its EGL surface, or resizes it.
fn resize(display: &Display, config: &Config, gl: Option<&Gl>, surf: &mut Surf) {
    let scale = surf.scale.max(1) as u32;
    let (Some(w), Some(h)) = (NonZeroU32::new(surf.size.0 * scale), NonZeroU32::new(surf.size.1 * scale)) else {
        return;
    };
    surf.layer.wl_surface().set_buffer_scale(scale as i32);
    if let (Some(egl), Some(gl)) = (&surf.egl, gl) {
        egl.resize(&gl.context, w, h);
    } else if surf.egl.is_none() {
        let Some(ptr) = NonNull::new(surf.layer.wl_surface().id().as_ptr() as *mut c_void) else { return };
        let raw = RawWindowHandle::Wayland(WaylandWindowHandle::new(ptr));
        let attrs = SurfaceAttributesBuilder::<WindowSurface>::new().build(raw, w, h);
        // Safety: the window handle is the live wl_surface of this layer surface.
        match unsafe { display.create_window_surface(config, &attrs) } {
            Ok(egl) => surf.egl = Some(egl),
            Err(err) => eprintln!("hub: no EGL surface: {err}"),
        }
    }
    surf.dirty = true;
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
        self.mini_scale(surface, factor);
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
        if self.mini_frame(surface) {
            return;
        }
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
        let output = Some(output);
        self.surfaces.push(Surf { layer, output, size: (0, 0), scale: 1, egl: None, dirty: false, asked: false });
        // Mapped as soon as there is an output, and unseen until asked for.
        if self.mini.surface().is_none() {
            self.create_mini(None, false);
        }
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.surfaces.retain(|s| s.output.as_ref() != Some(&output));
        self.surfaces_removed();
        self.mini_output_gone(&output);
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        self.surfaces.retain(|s| s.layer != *layer);
        self.surfaces_removed();
        self.mini_closed(layer);
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        if self.mini_configure(layer, configure.new_size) {
            return;
        }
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
        if self.mini_enter(surface) {
            return;
        }
        if let Some(i) = self.index_of(surface) {
            self.active = i;
            self.keyboard_focus = true;
            // Given back by the mini hub, the hub is as it was.
            if !self.mini.gives_back() {
                self.hub.shown();
            }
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
        if self.mini_leave(surface) {
            return;
        }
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
            if self.mini_pointer(event) {
                continue;
            }
            let Some(i) = self.index_of(&event.surface) else { continue };
            self.active = i;
            if matches!(event.kind, PointerEventKind::Enter { .. }) {
                self.hub.pointer_entered();
                self.show_cursor();
            }
            self.events.extend(pointer_event(event, self.modifiers));
            self.mark_active();
        }
    }
}

/// A pointer's event as egui's.
fn pointer_event(event: &PointerEvent, modifiers: egui::Modifiers) -> Option<Event> {
    let at = pos2(event.position.0 as f32, event.position.1 as f32);
    match event.kind {
        PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => Some(Event::PointerMoved(at)),
        PointerEventKind::Leave { .. } => Some(Event::PointerGone),
        PointerEventKind::Press { button, .. } | PointerEventKind::Release { button, .. } => {
            let pressed = matches!(event.kind, PointerEventKind::Press { .. });
            // linux/input-event-codes.h: BTN_LEFT, BTN_RIGHT, BTN_MIDDLE.
            let button = match button {
                0x110 => PointerButton::Primary,
                0x111 => PointerButton::Secondary,
                0x112 => PointerButton::Middle,
                _ => return None,
            };
            Some(Event::PointerButton { pos: at, button, pressed, modifiers })
        }
        PointerEventKind::Axis { horizontal, vertical, .. } => wheel(horizontal, vertical, modifiers),
    }
}

/// A scroll as egui's event: a wheel's notches as lines, a touchpad's distance as points (`touchpad_speed` scales it, in `fastframe_scroll`). The fingers lifting
/// is an event of its own (phase `End`), which `fastframe_scroll` needs to glide on from the right moment
/// instead of guessing the lift from a pause.
fn wheel(horizontal: AxisScroll, vertical: AxisScroll, modifiers: egui::Modifiers) -> Option<Event> {
    let notches = |axis: AxisScroll| axis.value120 as f32 / 120.0 + axis.discrete as f32;
    let (unit, delta, source) = if notches(horizontal) != 0.0 || notches(vertical) != 0.0 {
        (MouseWheelUnit::Line, vec2(notches(horizontal), notches(vertical)), MouseWheelSource::Wheel)
    } else {
        let points = vec2(horizontal.absolute as f32, vertical.absolute as f32);
        (MouseWheelUnit::Point, points, MouseWheelSource::Trackpad)
    };
    // Wayland counts towards the end, egui the way the content moves.
    let delta = -delta;
    if delta == vec2(0.0, 0.0) {
        let lifted = horizontal.stop || vertical.stop;
        return lifted.then_some(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta,
            phase: TouchPhase::End,
            source: MouseWheelSource::Trackpad,
            modifiers,
        });
    }
    Some(Event::MouseWheel { unit, delta, phase: TouchPhase::Move, source, modifiers })
}

delegate_compositor!(App);
delegate_output!(App);
delegate_seat!(App);
delegate_keyboard!(App);
delegate_pointer!(App);
delegate_layer!(App);
wlkit::shm!(App);
wlkit::registry!(App: OutputState, SeatState);
delegate_noop!(App: WpViewporter);
delegate_noop!(App: ignore WpViewport);
delegate_noop!(App: ignore XdgActivationV1);
