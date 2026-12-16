//! The windows, between their ptys and their terminals.

use std::{
    collections::HashMap,
    num::NonZeroU32,
    time::{Duration, Instant},
};

use glow::HasContext;
use glutin::{api::egl::surface::Surface, surface::WindowSurface};
use term_core::mouse;
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalSize},
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy},
    keyboard::ModifiersState,
    platform::{startup_notify::WindowExtStartupNotify, wayland::WindowAttributesExtWayland},
    raw_window_handle::{HasDisplayHandle, HasWindowHandle},
    window::{CursorIcon, UserAttentionType, Window, WindowId},
};

use crate::{
    clipboard::Clipboard,
    daemon::{Launch, Request},
    gpu::{self, Gpu},
    helper, keys,
    session::Session,
    settings::{self, Settings},
    spare::{self, Spare},
};

/// Lines per notch of the wheel, unless the program reads the wheel itself: then a notch is one report.
const WHEEL_LINES: f64 = 3.0;
/// Between the lines that come by while a selection is dragged beyond the window.
const PULL: Duration = Duration::from_millis(50);
/// Between two sounds of the bell, however often it is rung.
const BELLS: Duration = Duration::from_millis(200);
/// How long a program may hold the screen still for a frame.
const HOLD: Duration = Duration::from_secs(1);

#[derive(Debug)]
pub enum Wake {
    /// From a view's pty threads.
    Output(u64),
    Ended(u64),
    /// From the server's socket.
    Open(Request),
}

/// One window and what runs in it.
struct View {
    // Dropped in this order: what draws on the window, then the window.
    surface: Surface<WindowSurface>,
    window: Window,
    session: Session,
    modifiers: ModifiersState,
    /// Where the pointer was last, in pixels.
    pointer: (f32, f32),
    /// The left button is held, selecting.
    dragging: bool,
    /// The buttons held that the program was told of.
    told: Vec<mouse::Button>,
    /// The program's hold on the screen, by number, and when it is ended for it.
    hold: Option<(u64, Instant)>,
    /// Scroll not yet amounting to a line.
    scrolled: f64,
    /// Logical pixels added to the font.
    zoom: i32,
    /// The configured size the zoom is from.
    size: f64,
    /// The pointer's shape over the window.
    icon: CursorIcon,
    /// The pointer is over the window.
    inside: bool,
    /// A link waiting for its activation token, to be opened with it.
    opening: Option<String>,
    /// When the bell last sounded.
    rang: Option<Instant>,
}

pub struct App {
    /// The window of a process that is not a server, until it is open.
    first: Option<Launch>,
    server: bool,
    proxy: EventLoopProxy<Wake>,
    gpu: Option<Gpu>,
    /// As the config files last said.
    settings: Settings,
    /// Made with `gpu`, on the same display.
    clipboard: Option<Clipboard>,
    /// The start that click times count from, and when a drag beyond a window next scrolls.
    started: Instant,
    pull: Instant,
    views: HashMap<u64, View>,
    next: u64,
    /// A server's shell in waiting, and what the next one is to be like.
    spare: Option<Spare>,
    plain: Option<Launch>,
    /// The last window's grid, the best guess of the next one's.
    grid: (u16, u16),
    /// And the size of its cells.
    cell: (u32, u32),
    pub error: Option<String>,
}

fn non_zero(size: PhysicalSize<u32>) -> (NonZeroU32, NonZeroU32) {
    let side = |v| NonZeroU32::new(v).unwrap_or(NonZeroU32::MIN);
    (side(size.width), side(size.height))
}

fn grid(size: PhysicalSize<u32>, cell: (u32, u32)) -> (u16, u16) {
    let count = |length: u32, cell: u32| u16::try_from(length / cell).unwrap_or(u16::MAX).max(1);
    (count(size.width, cell.0), count(size.height, cell.1))
}

impl View {
    /// Fits the grid to the window and the cell, telling the terminal and the program.
    fn fit(&mut self, gpu: &mut Gpu) -> Result<(), String> {
        let cell = gpu.renderer(self.window.scale_factor(), self.zoom)?.cell();
        let (cols, rows) = grid(self.window.inner_size(), cell);
        let session = &mut self.session;
        session.term.resize(cols, rows, cell).map_err(|e| e.to_string())?;
        if (session.grid, session.cell) != ((cols, rows), cell) {
            (session.grid, session.cell) = ((cols, rows), cell);
            session.pty.resize(cols, rows, cell);
        }
        self.window.request_redraw();
        Ok(())
    }

    /// Underlines the link a click would open, and gives the pointer the shape of what a click would
    /// do: open that link, select, or go to the program that has the mouse.
    fn point(&mut self) {
        let program = self.session.term.reports_mouse() && !self.modifiers.shift_key();
        // Links are opened with Ctrl, and Shift too where the program has the mouse.
        let seeking = self.inside && self.modifiers.control_key() && !program && !self.dragging;
        if self.session.term.hover(seeking.then_some(self.pointer)) {
            self.window.request_redraw();
        }
        let icon = if self.session.term.hovered().is_some() {
            CursorIcon::Pointer
        } else if program {
            CursorIcon::Default
        } else {
            CursorIcon::Text
        };
        if icon != self.icon {
            self.icon = icon;
            self.window.set_cursor(icon);
        }
    }

    /// Does what a key means to the window; `repeat` is a key held down.
    fn command(
        &mut self,
        command: keys::Command,
        repeat: bool,
        gpu: &mut Gpu,
        clipboard: Option<&Clipboard>,
    ) -> Result<(), String> {
        match command {
            keys::Command::Copy => {
                if !repeat && let (Some(clipboard), Some(text)) = (clipboard, self.session.term.selected()) {
                    clipboard.store(false, text);
                }
            }
            keys::Command::Paste | keys::Command::PastePrimary => {
                if !repeat && let Some(clipboard) = clipboard {
                    self.paste(clipboard, matches!(command, keys::Command::PastePrimary));
                }
            }
            keys::Command::PageUp | keys::Command::PageDown => {
                self.session.term.page(matches!(command, keys::Command::PageUp));
                self.point();
                self.window.request_redraw();
            }
            keys::Command::Zoom(step) => {
                self.zoom = gpu::zoomed(self.size, self.zoom, step);
                self.fit(gpu)?;
            }
        }
        Ok(())
    }

    /// Tells the program of the pointer, if it wants to know.
    fn report(&mut self, action: mouse::Action, button: Option<mouse::Button>, held: bool) {
        let mods = keys::mods(self.modifiers);
        let bytes = self.session.term.mouse(action, button, self.pointer, mods, held);
        self.session.pty.write(bytes);
    }

    /// The bell, as kitty has it: a sound, and a window out of focus asks for attention.
    fn ring(&mut self) {
        if self.rang.is_none_or(|at| at.elapsed() >= BELLS) {
            self.rang = Some(Instant::now());
            helper::bell();
        }
        if !self.window.has_focus() {
            self.window.request_user_attention(Some(UserAttentionType::Informational));
        }
    }

    /// Opens a link, once the compositor has given a token that lets what opens it come to the front.
    fn open(&mut self, link: String) {
        if self.window.request_activation_token().is_ok() {
            self.opening = Some(link);
        } else {
            helper::open(&link, None);
        }
    }

    /// The pointer moved: a selection follows it, or the program hears of it.
    fn moved(&mut self) -> Result<(), String> {
        self.point();
        if self.dragging {
            self.window.request_redraw();
            return self.session.term.drag(self.pointer, self.modifiers.alt_key()).map_err(|e| e.to_string());
        }
        let button = self.told.first().copied();
        if button.is_some() || !self.modifiers.shift_key() {
            self.report(mouse::Action::Motion, button, button.is_some());
        }
        Ok(())
    }

    /// A button went down or up. It is the program's if it asked for the mouse, unless Shift is held;
    /// what was the program's going down is the program's coming up.
    fn button(
        &mut self,
        button: MouseButton,
        down: bool,
        time: Duration,
        clipboard: Option<&Clipboard>,
    ) -> Result<(), String> {
        let told = match button {
            MouseButton::Left => mouse::Button::Left,
            MouseButton::Middle => mouse::Button::Middle,
            MouseButton::Right => mouse::Button::Right,
            _ => return Ok(()),
        };
        self.window.request_redraw();
        self.point();
        if down
            && button == MouseButton::Left
            && let Some(link) = self.session.term.hovered().map(str::to_owned)
        {
            self.open(link);
        } else if down && !self.modifiers.shift_key() && self.session.term.reports_mouse() {
            self.told.push(told);
            self.session.term.deselect();
            self.report(mouse::Action::Press, Some(told), true);
        } else if !down && let Some(at) = self.told.iter().position(|&b| b == told) {
            self.told.remove(at);
            self.report(mouse::Action::Release, Some(told), true);
        } else if button == MouseButton::Left && down {
            self.dragging = true;
            return self.session.term.press(self.pointer, time).map_err(|e| e.to_string());
        } else if button == MouseButton::Left && self.dragging {
            self.dragging = false;
            let released = self.session.term.release().map_err(|e| e.to_string());
            if let (Some(clipboard), Some(text)) = (clipboard, self.session.term.selected()) {
                clipboard.store(true, text);
            }
            return released;
        } else if button == MouseButton::Middle
            && down
            && let Some(clipboard) = clipboard
        {
            self.paste(clipboard, true);
        }
        Ok(())
    }

    fn paste(&mut self, clipboard: &Clipboard, primary: bool) {
        if let Some(text) = clipboard.load(primary) {
            let bytes = self.session.term.paste(&text);
            self.session.pty.write(bytes);
            self.window.request_redraw();
        }
    }

    /// Takes the waiting output; whether some is left.
    fn read(&mut self, clipboard: Option<&Clipboard>) -> bool {
        let read = self.session.read();
        let held = self.session.term.held();
        if held != self.hold.map(|(number, _)| number) {
            self.hold = held.map(|number| (number, Instant::now() + HOLD));
        }
        if std::mem::take(&mut self.session.bell) {
            self.ring();
        }
        for copy in self.session.copies.drain(..) {
            if let Some(clipboard) = clipboard {
                clipboard.store(copy.primary, copy.text);
            }
        }
        if read.any {
            self.point();
            if let Some(title) = &self.session.title {
                self.window.set_title(title);
            }
            self.window.request_redraw();
        }
        read.more
    }

    fn draw(&mut self, gpu: &mut Gpu) -> Result<(), String> {
        gpu.draw_on(&self.surface)?;
        let size = self.window.inner_size();
        // SAFETY: the one context of this thread is current.
        unsafe { gpu.gl.viewport(0, 0, size.width as i32, size.height as i32) };
        gpu.draw(self.window.scale_factor(), self.zoom, &mut self.session.term, (size.width, size.height))?;
        self.window.pre_present_notify();
        gpu.present(&self.surface)
    }
}

impl App {
    pub fn new(first: Option<Launch>, proxy: EventLoopProxy<Wake>) -> Self {
        let server = first.is_none();
        Self {
            first,
            server,
            proxy,
            gpu: None,
            settings: settings::load(),
            clipboard: None,
            started: Instant::now(),
            pull: Instant::now(),
            views: HashMap::new(),
            next: 0,
            spare: None,
            plain: server.then(spare::first),
            grid: (80, 24),
            cell: (0, 0),
            error: None,
        }
    }

    fn gpu(&mut self, events: &ActiveEventLoop) -> Result<&mut Gpu, String> {
        if self.gpu.is_none() {
            let display = events.display_handle().map_err(|e| e.to_string())?.as_raw();
            // SAFETY: the event loop's display lives until the loop ends, and `exiting` drops this then.
            self.gpu = Some(unsafe { Gpu::new(display, &self.settings) }?);
            // SAFETY: as above; `exiting` drops this too.
            self.clipboard = unsafe { Clipboard::new(display) };
        }
        self.gpu.as_mut().ok_or_else(|| "no GL".into())
    }

    /// Starts a program that wakes the loop under a number of its own.
    fn start(&mut self, launch: &Launch) -> Result<(u64, Session), String> {
        let id = self.next;
        self.next += 1;
        let proxy = self.proxy.clone();
        let session = Session::start(launch, self.grid, self.cell, move |ended| {
            let _ = proxy.send_event(if ended { Wake::Ended(id) } else { Wake::Output(id) });
        })
        .map_err(|e| format!("cannot start the program: {e}"))?;
        let mut session = session;
        session.term.set_look(&self.settings.look).map_err(|e| e.to_string())?;
        Ok((id, session))
    }

    /// A new spare, in place of any there is.
    fn renew_spare(&mut self) {
        if let Some(old) = self.spare.take() {
            old.session.pty.discard();
        }
        let Some(launch) = self.plain.clone() else { return };
        // Before the shell reads them: a change in between makes it stale, never wrongly fresh.
        let stamp = spare::stamp(&launch);
        match self.start(&launch) {
            Ok((id, session)) => self.spare = Some(Spare::new(id, session, launch, stamp)),
            Err(error) => eprintln!("desk-term: the spare: {error}"),
        }
    }

    fn open(&mut self, events: &ActiveEventLoop, launch: &Launch) -> Result<(), String> {
        let text = |e: &dyn std::fmt::Display| e.to_string();
        self.reload()?;
        // The program first: it starts up while the window is made, if it has not already.
        let (id, mut session) = match self.spare.take_if(|spare| spare.serves(launch)) {
            Some(spare) => (spare.id, spare.session),
            None => self.start(launch)?,
        };
        // The spare was started with what the files said then.
        session.term.set_look(&self.settings.look).map_err(|e| text(&e))?;
        let size = self.settings.size;

        let gpu = self.gpu(events)?;
        let attributes = Window::default_attributes()
            .with_title("desk-term")
            .with_name("desk-term", "desk-term")
            .with_inner_size(LogicalSize::new(800.0, 500.0));
        let window = events.create_window(attributes).map_err(|e| text(&e))?;
        let handle = window.window_handle().map_err(|e| text(&e))?.as_raw();
        let (width, height) = non_zero(window.inner_size());
        // SAFETY: the view holds the window and drops the surface first.
        let surface = unsafe { gpu.surface(handle, width, height) }?;
        let mut view = View {
            surface,
            window,
            session,
            modifiers: ModifiersState::empty(),
            pointer: (0.0, 0.0),
            dragging: false,
            told: Vec::new(),
            hold: None,
            scrolled: 0.0,
            zoom: 0,
            size,
            icon: CursorIcon::Default,
            inside: false,
            opening: None,
            rang: None,
        };
        view.fit(gpu)?;
        view.point();
        if let Some(title) = &view.session.title {
            view.window.set_title(title);
        }
        (self.grid, self.cell) = (view.session.grid, view.session.cell);
        self.views.insert(id, view);

        if self.server {
            let plain = spare::is_plain(launch);
            if plain {
                self.plain = Some(launch.clone());
            }
            if self.spare.as_ref().is_none_or(|spare| spare.stale() || (plain && !spare.serves(launch))) {
                self.renew_spare();
            }
        }
        Ok(())
    }

    fn close(&mut self, events: &ActiveEventLoop, id: u64) {
        if let Some(gpu) = &self.gpu
            && let Err(error) = gpu.release()
        {
            eprintln!("desk-term: {error}");
        }
        self.views.remove(&id);
        self.tidy();
        if self.views.is_empty() && !self.server {
            events.exit();
        }
    }

    /// Reads the config again, as each new window does, and gives every window what changed.
    fn reload(&mut self) -> Result<(), String> {
        let settings = settings::load();
        if settings == self.settings {
            return Ok(());
        }
        self.settings = settings;
        let Some(gpu) = &mut self.gpu else { return Ok(()) };
        gpu.set_font(&self.settings);
        for view in self.views.values_mut() {
            view.size = self.settings.size;
            view.session.term.set_look(&self.settings.look).map_err(|e| e.to_string())?;
            view.fit(gpu)?;
        }
        Ok(())
    }

    /// Lets go of the glyphs of font sizes that no window has now.
    fn tidy(&mut self) {
        if let Some(gpu) = &mut self.gpu {
            let size = |view: &View| gpu.font_size(view.window.scale_factor(), view.zoom);
            let used: Vec<f32> = self.views.values().map(size).collect();
            gpu.keep(&used);
        }
    }

    /// An error of one window ends it; without a server, the process too.
    fn fail(&mut self, events: &ActiveEventLoop, id: u64, error: String) {
        if self.server {
            eprintln!("desk-term: {error}");
        } else {
            self.error = Some(error);
        }
        self.close(events, id);
    }
}

impl ApplicationHandler<Wake> for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if let Some(launch) = self.first.take() {
            if let Err(error) = self.open(events, &launch) {
                self.error = Some(error);
                events.exit();
            }
        } else if self.server {
            // Ready for the first window: the GL context, the font and the shaders.
            let warm = self.gpu(events).and_then(|gpu| gpu.renderer(1.0, 0).map(|_| ()));
            match warm {
                Ok(()) => self.renew_spare(),
                Err(error) => {
                    self.error = Some(error);
                    events.exit();
                }
            }
        }
    }

    fn user_event(&mut self, events: &ActiveEventLoop, wake: Wake) {
        match wake {
            Wake::Open(request) => match self.open(events, &request.launch) {
                Ok(()) => request.answer(Ok(())),
                Err(error) => {
                    eprintln!("desk-term: {error}");
                    request.answer(Err(&error));
                }
            },
            Wake::Output(id) => {
                let more = match &mut self.spare {
                    Some(spare) if spare.id == id => spare.session.read().more,
                    _ => self.views.get_mut(&id).is_some_and(|view| view.read(self.clipboard.as_ref())),
                };
                if more {
                    let _ = self.proxy.send_event(Wake::Output(id));
                }
            }
            Wake::Ended(id) => {
                if self.views.contains_key(&id) {
                    self.close(events, id);
                }
                // A spare that ended by itself is not replaced now, lest one that cannot start loop.
                if self.spare.take_if(|spare| spare.id == id).is_none() && self.spare.as_ref().is_some_and(Spare::stale)
                {
                    // The shell that just ended has written its history.
                    self.renew_spare();
                }
            }
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, window: WindowId, event: WindowEvent) {
        let Some(gpu) = &mut self.gpu else { return };
        let Some((&id, view)) = self.views.iter_mut().find(|(_, v)| v.window.id() == window) else { return };
        let zoom = view.zoom;
        let result = match event {
            WindowEvent::CloseRequested => {
                self.close(events, id);
                return;
            }
            WindowEvent::Resized(size) => {
                let (width, height) = non_zero(size);
                gpu.resize(&view.surface, width, height);
                view.fit(gpu)
            }
            WindowEvent::ScaleFactorChanged { .. } => view.fit(gpu),
            WindowEvent::ModifiersChanged(modifiers) => {
                view.modifiers = modifiers.state();
                view.point();
                Ok(())
            }
            WindowEvent::Focused(focused) => {
                let bytes = view.session.term.focus(focused);
                view.session.pty.write(bytes);
                Ok(())
            }
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => {
                // The paging keys are the program's where there is no history.
                let command = keys::command(&event, view.modifiers).filter(|command| {
                    !matches!(command, keys::Command::PageUp | keys::Command::PageDown)
                        || view.session.term.has_history()
                });
                if let Some(command) = command {
                    if event.state == ElementState::Pressed {
                        view.command(command, event.repeat, gpu, self.clipboard.as_ref())
                    } else {
                        Ok(())
                    }
                } else {
                    if let Some(event) = keys::event(&event, view.modifiers) {
                        let bytes = view.session.term.key(&event);
                        if !bytes.is_empty() {
                            view.session.pty.write(bytes);
                            view.window.request_redraw();
                        }
                    }
                    Ok(())
                }
            }
            WindowEvent::ActivationTokenDone { token, .. } => {
                if let Some(link) = view.opening.take() {
                    helper::open(&link, Some(&token.into_raw()));
                }
                Ok(())
            }
            WindowEvent::CursorLeft { .. } => {
                view.inside = false;
                view.point();
                Ok(())
            }
            WindowEvent::CursorMoved { position, .. } => {
                view.inside = true;
                view.pointer = (position.x as f32, position.y as f32);
                view.moved()
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let down = state == ElementState::Pressed;
                view.button(button, down, self.started.elapsed(), self.clipboard.as_ref())
            }
            WindowEvent::MouseWheel { delta, .. } => {
                view.scrolled += match delta {
                    MouseScrollDelta::LineDelta(_, y) => {
                        f64::from(y) * if view.session.term.reports_mouse() { 1.0 } else { WHEEL_LINES }
                    }
                    MouseScrollDelta::PixelDelta(p) => match gpu.renderer(view.window.scale_factor(), view.zoom) {
                        Ok(renderer) => p.y / f64::from(renderer.cell().1),
                        Err(_) => 0.0,
                    },
                };
                let lines = view.scrolled.trunc();
                view.scrolled -= lines;
                if lines != 0.0 {
                    let bytes = view.session.term.wheel(-lines as isize, view.pointer, keys::mods(view.modifiers));
                    view.session.pty.write(bytes);
                    view.window.request_redraw();
                    view.point();
                }
                Ok(())
            }
            WindowEvent::RedrawRequested => view.draw(gpu),
            _ => Ok(()),
        };
        let zoomed = view.zoom != zoom;
        if let Err(error) = result {
            self.fail(events, id, error);
        } else if zoomed {
            self.tidy();
        }
    }

    /// Does what is due by the clock, and sleeps until the next of it.
    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        let now = Instant::now();
        let mut next: Option<Instant> = None;
        let mut wake = |at: Instant| next = Some(next.map_or(at, |next| next.min(at)));
        for view in self.views.values_mut() {
            if let Some((_, end)) = view.hold {
                if now >= end {
                    view.hold = None;
                    view.session.term.end_hold();
                    view.window.request_redraw();
                } else {
                    wake(end);
                }
            }
            if view.dragging && view.session.term.pull(view.pointer) != 0 {
                if now >= self.pull {
                    if let Err(error) = view.session.term.drag_beyond(view.pointer, view.modifiers.alt_key()) {
                        eprintln!("desk-term: {error}");
                    }
                    view.window.request_redraw();
                    self.pull = now + PULL;
                }
                wake(self.pull);
            }
        }
        events.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        // Before the display goes.
        self.clipboard = None;
        if let Some(gpu) = &self.gpu {
            let _ = gpu.release();
        }
        self.views.clear();
        self.spare = None;
        self.gpu = None;
    }
}
