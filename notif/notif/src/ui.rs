//! The popups: a layer-shell surface on the overlay layer, top centre of the output the compositor picks (the focused
//! one), drawn with deskkit's `notification::stack` on the CPU. See `notif/docs/popup.md`.
//!
//! Everything here lives on a thread of its own that owns the Wayland connection; the daemon only sends it the list
//! ([`WaylandPresenter`]). The surface, its buffer and (after a pause) the egui context exist only while something is
//! shown: at rest the thread sleeps in `poll` with nothing scheduled.

use std::{
    sync::mpsc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use deskkit::{
    notification::{self, LevelCard, Notification, SystemCard, Textures},
    raster::Raster,
    theme::{self, Theme},
};
use egui::{Pos2, Rect, pos2, vec2};
use notif_core::{
    Visible,
    wire::{LevelKind, Ui},
};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_compositor, delegate_layer, delegate_pointer, delegate_seat,
    output::OutputState,
    reexports::{
        calloop::{
            EventLoop,
            channel::{self, Channel, Event as ChannelEvent},
        },
        calloop_wayland_source::WaylandSource,
        client::{
            Connection, QueueHandle,
            globals::registry_queue_init,
            protocol::{wl_output, wl_pointer, wl_seat, wl_surface},
        },
    },
    registry::RegistryState,
    seat::{
        Capability, SeatHandler, SeatState,
        pointer::{CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec, ThemedPointer},
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
        },
    },
    shm::{
        Shm,
        slot::{Buffer, SlotPool},
    },
};

use crate::{
    popup::{Feedback, Presenter},
    view::{self, Click, Frame, Layout, Pictures, SURFACE_WIDTH},
};

/// How long the fonts and the egui context are kept after the last popup went away: a burst of notifications does not
/// pay for them again, and a quiet desktop does not hold them.
const KEEP: Duration = Duration::from_secs(20);

/// How long a card of the system's UI stays after the last one came. A level is read at a glance and is gone soon after
/// the key is let go.
fn stays(ui: &Ui) -> Duration {
    match ui {
        Ui::Level(_) => Duration::from_millis(1200),
    }
}

const NAMESPACE: &str = "desk-notify";

/// What the daemon hands the UI thread.
enum Say {
    /// What is shown, and when it was made.
    List(Visible, Instant),
    Ui(Ui),
}

/// The popups' end of the seam: it hands the list to the UI thread and returns.
pub struct WaylandPresenter {
    tx: channel::Sender<Say>,
}

impl Presenter for WaylandPresenter {
    fn present(&mut self, visible: &Visible) {
        // A UI thread that is gone (the compositor quit) leaves the daemon serving without popups.
        let _ = self.tx.send(Say::List(visible.clone(), Instant::now()));
    }

    fn ui(&mut self, ui: &Ui) {
        let _ = self.tx.send(Say::Ui(*ui));
    }
}

/// The card drawn for what the daemon says.
fn system_card(ui: &Ui) -> SystemCard {
    match ui {
        Ui::Level(level) => {
            let label = match level.kind {
                LevelKind::Volume => "Volume",
                LevelKind::Input => "Microphone",
                LevelKind::Brightness => "Brightness",
            };
            SystemCard::Level(LevelCard {
                label: label.into(),
                level: f32::from(level.percent.min(100)) / 100.0,
                muted: level.muted,
            })
        }
    }
}

/// Connects to the compositor and starts the UI thread. An error says why there can be no popups (no display, no
/// layer shell): the caller then shows them some other way.
pub fn start(feedback: Feedback) -> Result<WaylandPresenter, String> {
    let (tx, rx) = channel::channel();
    let (ready, result) = mpsc::channel();
    std::thread::Builder::new()
        .name("popups".into())
        .spawn(move || match setup(feedback, rx) {
            Ok((mut event_loop, mut app)) => {
                let _ = ready.send(Ok(()));
                while !app.exit {
                    let wait = app.wait();
                    if let Err(err) = event_loop.dispatch(wait, &mut app) {
                        eprintln!("desk-notify: the popups stopped: {err}");
                        break;
                    }
                    app.tick();
                }
            }
            Err(err) => {
                let _ = ready.send(Err(err));
            }
        })
        .map_err(|e| e.to_string())?;
    result.recv().map_err(|_| "the popup thread died".to_string())??;
    Ok(WaylandPresenter { tx })
}

fn setup(feedback: Feedback, rx: Channel<Say>) -> Result<(EventLoop<'static, App>, App), String> {
    let conn = Connection::connect_to_env().map_err(|e| format!("no Wayland display: {e}"))?;
    let (globals, queue) = registry_queue_init(&conn).map_err(|e| e.to_string())?;
    let qh = queue.handle();
    let event_loop: EventLoop<App> = EventLoop::try_new().map_err(|e| e.to_string())?;
    event_loop
        .handle()
        .insert_source(rx, |event, _, app| match event {
            ChannelEvent::Msg(Say::List(visible, at)) => app.got(&visible, at),
            ChannelEvent::Msg(Say::Ui(ui)) => app.got_ui(&ui),
            ChannelEvent::Closed => {}
        })
        .map_err(|e| e.to_string())?;
    let app = App {
        conn: conn.clone(),
        qh: qh.clone(),
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        compositor: CompositorState::bind(&globals, &qh).map_err(|e| format!("no wl_compositor: {e}"))?,
        layer_shell: LayerShell::bind(&globals, &qh).map_err(|e| format!("the compositor has no layer shell: {e}"))?,
        shm: Shm::bind(&globals, &qh).map_err(|e| format!("no wl_shm: {e}"))?,
        feedback,
        pointer: None,
        pictures: Pictures::default(),
        frame: None,
        card: None,
        gfx: None,
        popup: None,
        layout: Layout::default(),
        at: None,
        pressed: None,
        drawn: None,
        keep_until: None,
        wake_at: None,
        exit: false,
    };
    WaylandSource::new(conn, queue).insert(event_loop.handle()).map_err(|e| e.to_string())?;
    Ok((event_loop, app))
}

/// egui, its CPU rasteriser and the pictures' textures: made when a popup is first needed, dropped after [`KEEP`].
struct Gfx {
    ctx: egui::Context,
    raster: Raster,
    textures: Textures,
}

impl Gfx {
    fn new() -> Gfx {
        let ctx = egui::Context::default();
        theme::install(&ctx, &Theme::desk());
        Gfx { ctx, raster: Raster::default(), textures: Textures::default() }
    }

    /// One egui pass over a screen of `size` points at `scale`; the textures it asks for are taken in.
    fn pass(
        &mut self,
        scale: f32,
        size: egui::Vec2,
        mut run: impl FnMut(&mut egui::Ui, &mut Textures),
    ) -> egui::FullOutput {
        let viewport = egui::ViewportInfo { native_pixels_per_point: Some(scale), ..Default::default() };
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            viewports: [(egui::ViewportId::ROOT, viewport)].into_iter().collect(),
            ..Default::default()
        };
        let textures = &mut self.textures;
        let mut output = self.ctx.run_ui(input, |ui| run(ui, textures));
        self.raster.update(&mut output.textures_delta);
        output
    }

    /// Where the cards go and how high they are; a card of the system's UI, if there is one, is above them.
    fn measure(&mut self, scale: f32, shown: &[Notification], more: usize, card: Option<&SystemCard>) -> Layout {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(SURFACE_WIDTH, view::MOST_HEIGHT));
        let mut layout = Layout::default();
        self.pass(scale, area.size(), |ui, _| {
            let (height, below) = view::stack_area(ui, area, shown, more, card);
            let rects = notification::stack_rects(ui, below, shown);
            layout = Layout { height, rects: rects.into_iter().map(|(id, r)| (id as u32, r)).collect() };
        });
        layout
    }

    /// The stack on `canvas`, `size` points at `scale`, transparent where nothing is.
    fn paint(
        &mut self,
        canvas: &mut [u8],
        size: (u32, u32),
        scale: f32,
        shown: &[Notification],
        more: usize,
        card: Option<&SystemCard>,
    ) {
        let points = vec2(size.0 as f32, size.1 as f32);
        let area = Rect::from_min_size(Pos2::ZERO, points);
        let output = self.pass(scale, points, |ui, textures| {
            if let Some(card) = card {
                notification::system(ui, area, card);
            }
            let below = view::below_card(area, card);
            notification::stack(ui, below, shown, more, textures);
        });
        self.textures.retain(|id| shown.iter().any(|n| n.id == id));
        let primitives = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        canvas.fill(0);
        let px = ((size.0 as f32 * scale) as usize, (size.1 as f32 * scale) as usize);
        self.raster.draw_argb(canvas, px, scale, &primitives);
    }
}

/// The surface while something is shown.
struct Popup {
    layer: LayerSurface,
    pool: SlotPool,
    buffer: Option<Buffer>,
    /// The size asked for, in points; `configured` once the compositor has agreed to a size.
    size: (u32, u32),
    configured: bool,
    scale: i32,
}

/// What a picture was made of: when the next differs from it, a new one is drawn.
type Signature = (Vec<(u32, u64, u32, String)>, Option<SystemCard>, (u32, u32), i32);

struct App {
    conn: Connection,
    qh: QueueHandle<App>,
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    feedback: Feedback,
    pointer: Option<ThemedPointer>,
    pictures: Pictures,
    /// What the daemon last said is shown (empty: nothing).
    frame: Option<Frame>,
    /// The system UI's card shown, and until when: not a notification, so the daemon keeps nothing of it.
    card: Option<(SystemCard, Instant)>,
    gfx: Option<Gfx>,
    popup: Option<Popup>,
    layout: Layout,
    /// The pointer over the surface, in points.
    at: Option<Pos2>,
    /// A button pressed on a card: released on the same card it is a click.
    pressed: Option<(u32, u32)>,
    drawn: Option<Signature>,
    /// Until when the context is kept with nothing shown.
    keep_until: Option<Instant>,
    /// When the picture next changes (the line of a popup that expires, a "time").
    wake_at: Option<Instant>,
    exit: bool,
}

/// Hands the memory that was freed back to the system: the allocator keeps most of it otherwise, and the fonts and the
/// pictures of a popup are megabytes.
fn give_back() {
    // Safety: `malloc_trim` only releases free memory.
    unsafe { libc::malloc_trim(0) };
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl App {
    /// How long the loop may sleep: until something is due, else for ever.
    fn wait(&self) -> Option<Duration> {
        let card = self.card.as_ref().map(|(_, until)| *until);
        let due = [self.wake_at, self.keep_until, card].into_iter().flatten().min()?;
        Some(due.saturating_duration_since(Instant::now()))
    }

    /// After every wake-up: what was due.
    fn tick(&mut self) {
        let now = Instant::now();
        if self.keep_until.is_some_and(|t| t <= now) {
            self.keep_until = None;
            if self.frame.is_none() && self.card.is_none() {
                self.gfx = None;
                give_back();
            }
        }
        if self.card.as_ref().is_some_and(|(_, until)| *until <= now) {
            self.card = None;
            self.layout = Layout::default();
            if self.frame.is_some() {
                self.show();
            } else {
                self.hide();
            }
        }
        if self.wake_at.is_some_and(|t| t <= now) {
            self.wake_at = None;
            self.show();
        }
    }

    /// The daemon's list.
    fn got(&mut self, visible: &Visible, at: Instant) {
        if visible.items.is_empty() {
            self.frame = None;
            self.layout = Layout::default();
            if self.card.is_some() {
                self.show();
            } else {
                self.hide();
            }
            return;
        }
        let cards = self.pictures.cards(&visible.items);
        self.frame = Some(Frame { cards, waiting: visible.waiting, clock: visible.now, at });
        self.keep_until = None;
        self.layout = Layout::default();
        self.show();
    }

    /// A card of the system's UI to show for a moment, in place of the one shown.
    fn got_ui(&mut self, ui: &Ui) {
        self.card = Some((system_card(ui), Instant::now() + stays(ui)));
        self.keep_until = None;
        self.layout = Layout::default();
        self.show();
    }

    /// Takes the surface and everything that only it needed away; the context stays for [`KEEP`].
    fn hide(&mut self) {
        self.popup = None;
        self.drawn = None;
        self.wake_at = None;
        self.at = None;
        self.pressed = None;
        self.layout = Layout::default();
        self.pictures = Pictures::default();
        self.keep_until = Some(Instant::now() + KEEP);
        give_back();
        let _ = self.conn.flush();
    }

    fn scale_guess(&self) -> i32 {
        self.output_state
            .outputs()
            .filter_map(|o| self.output_state.info(&o))
            .map(|i| i.scale_factor)
            .max()
            .unwrap_or(1)
            .max(1)
    }

    /// Brings the surface and its picture up to date with what is to be shown.
    fn show(&mut self) {
        if self.frame.is_none() && self.card.is_none() {
            return;
        }
        let frame =
            self.frame.clone().unwrap_or_else(|| Frame { cards: Vec::new(), waiting: 0, clock: 0, at: Instant::now() });
        let scale = self.popup.as_ref().map_or_else(|| self.scale_guess(), |p| p.scale);
        let gfx = self.gfx.get_or_insert_with(Gfx::new);
        let clock = frame.clock + frame.at.elapsed().as_millis() as u64;
        let unix = unix_now();
        let notifications = view::at(&frame.cards, clock, unix);
        if self.layout.height <= 0.0 {
            self.layout = gfx.measure(scale as f32, &notifications, frame.waiting, self.card.as_ref().map(|(c, _)| c));
            self.place();
        }
        self.draw(&frame, &notifications, clock);
        let pixels = notification::WIDTH * scale as f32;
        self.wake_at = view::next_change(&frame.cards, clock, unix, pixels).map(|d| Instant::now() + d);
    }

    /// Makes the surface, or asks for the size the layout now needs, and sets the input region to the cards.
    fn place(&mut self) {
        let height = self.layout.height.max(1.0) as u32;
        let scale = self.scale_guess();
        let popup = match &mut self.popup {
            Some(p) => p,
            None => {
                let surface = self.compositor.create_surface(&self.qh);
                // No output given: the compositor puts it on the focused one.
                let layer =
                    self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Overlay, Some(NAMESPACE), None);
                layer.set_anchor(Anchor::TOP);
                layer.set_exclusive_zone(0);
                layer.set_keyboard_interactivity(KeyboardInteractivity::None);
                layer.set_size(SURFACE_WIDTH as u32, height);
                layer.wl_surface().set_buffer_scale(scale);
                let Ok(pool) = SlotPool::new(4096, &self.shm) else {
                    eprintln!("desk-notify: no shared memory for the popups");
                    return;
                };
                self.popup = Some(Popup {
                    layer,
                    pool,
                    buffer: None,
                    size: (SURFACE_WIDTH as u32, height),
                    configured: false,
                    scale,
                });
                self.popup.as_mut().expect("just made")
            }
        };
        if popup.size.1 != height {
            popup.size.1 = height;
            popup.configured = false;
            popup.layer.set_size(SURFACE_WIDTH as u32, height);
        }
        if let Ok(region) = Region::new(&self.compositor) {
            for (x, y, w, h) in self.layout.region() {
                region.add(x, y, w, h);
            }
            popup.layer.wl_surface().set_input_region(Some(region.wl_region()));
        }
        // Without a buffer for a new size, the commit asks for a configure; with one it is the first, or the same.
        popup.layer.commit();
        // The size changed: what was drawn at the old one is stale until the compositor agrees to the new.
        self.drawn = None;
        let _ = self.conn.flush();
    }

    /// Paints the surface if what it would show differs from what it shows.
    fn draw(&mut self, frame: &Frame, notifications: &[Notification], _clock: u64) {
        let (Some(popup), Some(gfx)) = (self.popup.as_mut(), self.gfx.as_mut()) else { return };
        if !popup.configured {
            return;
        }
        let scale = popup.scale;
        let signature: Signature = (
            notifications
                .iter()
                .zip(&frame.cards)
                .map(|(n, c)| {
                    let line = n.expiry.map_or(0, |e| (e * notification::WIDTH * scale as f32).round() as u32);
                    (c.id, c.rev, line, n.time.clone())
                })
                .collect(),
            self.card.as_ref().map(|(card, _)| card.clone()),
            popup.size,
            scale,
        );
        if self.drawn.as_ref() == Some(&signature) {
            return;
        }
        let (w, h) = (popup.size.0 as usize * scale as usize, popup.size.1 as usize * scale as usize);
        let Ok((buffer, canvas)) = popup.pool.create_buffer(
            w as i32,
            h as i32,
            w as i32 * 4,
            wayland_client::protocol::wl_shm::Format::Argb8888,
        ) else {
            eprintln!("desk-notify: cannot make a buffer for the popups");
            return;
        };
        let card = self.card.as_ref().map(|(card, _)| card);
        gfx.paint(canvas, popup.size, scale as f32, notifications, frame.waiting, card);
        let surface = popup.layer.wl_surface();
        surface.set_buffer_scale(scale);
        if buffer.attach_to(surface).is_err() {
            return;
        }
        surface.damage_buffer(0, 0, w as i32, h as i32);
        surface.commit();
        popup.buffer = Some(buffer);
        self.drawn = Some(signature);
        let _ = self.conn.flush();
    }

    fn is_ours(&self, surface: &wl_surface::WlSurface) -> bool {
        self.popup.as_ref().is_some_and(|p| p.layer.wl_surface() == surface)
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
        if let Some(popup) = self.popup.as_mut().filter(|p| p.layer.wl_surface() == surface)
            && popup.scale != factor.max(1)
        {
            popup.scale = factor.max(1);
            self.drawn = None;
            self.show();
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

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        // No output to show on, or the compositor took it back: the next list tries again.
        self.popup = None;
        self.drawn = None;
        self.wake_at = None;
        self.layout = Layout::default();
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let Some(popup) = self.popup.as_mut().filter(|p| p.layer == *layer) else { return };
        let (w, h) = configure.new_size;
        if w != 0 && h != 0 {
            popup.size = (w, h);
        }
        popup.configured = true;
        self.drawn = None;
        self.show();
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
        if capability == Capability::Pointer && self.pointer.is_none() {
            let surface = self.compositor.create_surface(qh);
            self.pointer =
                self.seat_state.get_pointer_with_theme(qh, &seat, self.shm.wl_shm(), surface, ThemeSpec::System).ok();
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, capability: Capability) {
        if capability == Capability::Pointer {
            self.pointer = None;
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        conn: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            if !self.is_ours(&event.surface) {
                continue;
            }
            let at = pos2(event.position.0 as f32, event.position.1 as f32);
            match event.kind {
                PointerEventKind::Enter { .. } => {
                    self.at = Some(at);
                    // Only the cards take the pointer (the input region), and a card is clicked.
                    if let Some(pointer) = &self.pointer {
                        let _ = pointer.set_cursor(conn, CursorIcon::Pointer);
                    }
                }
                PointerEventKind::Motion { .. } => self.at = Some(at),
                PointerEventKind::Leave { .. } => {
                    self.at = None;
                    self.pressed = None;
                }
                PointerEventKind::Press { button, .. } => {
                    self.at = Some(at);
                    self.pressed = self.layout.card_at(at).map(|id| (button, id));
                }
                PointerEventKind::Release { button, .. } => {
                    self.at = Some(at);
                    let over = self.layout.card_at(at);
                    if let (Some((was, id)), Some(now)) = (self.pressed.take(), over)
                        && was == button
                        && id == now
                    {
                        match view::click(button) {
                            Some(Click::Open) => self.feedback.clicked(id),
                            Some(Click::Dismiss) => self.feedback.dismissed(id),
                            None => {}
                        }
                    }
                }
                PointerEventKind::Axis { .. } => {}
            }
        }
    }
}

wlkit::outputs!(App);
wlkit::shm!(App);
wlkit::registry!(App: OutputState, SeatState);
delegate_compositor!(App);
delegate_layer!(App);
delegate_seat!(App);
delegate_pointer!(App);
