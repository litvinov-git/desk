//! The desktop's lock screen, a client of ext-session-lock-v1.
//!
//! The compositor starts it when the screen is to be locked. It asks for the lock, puts a surface on every monitor,
//! and asks for the session back only after PAM has accepted the user's password. Whatever else happens (a crash, a
//! kill, a refused lock) the session is never unlocked: the compositor keeps it locked and starts this program again.
//! See `lock/CLAUDE.md` and `lock/docs/`.
//!
//! The wallpaper is set in a config. `desk-lock wallpaper` prepares it once, in a process of its own; locking only reads
//! the result (the `wallpaper` crate).

use std::{panic::AssertUnwindSafe, time::Duration};

use authkit::Entry;
use deskkit::{
    lock::{self, Content},
    raster::Raster,
    system::{self, Battery},
    text::layout_names,
    theme::oled,
};
use smithay_client_toolkit::{
    compositor::CompositorState,
    delegate_output, delegate_session_lock,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{
            EventLoop, LoopHandle,
            channel::{self, Sender},
            timer::{TimeoutAction, Timer},
        },
        calloop_wayland_source::WaylandSource,
    },
    registry::RegistryState,
    seat::{
        SeatState,
        keyboard::{KeyEvent, Modifiers},
    },
    session_lock::{
        SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface, SessionLockSurfaceConfigure,
    },
    shm::{
        Shm,
        slot::{Buffer, SlotPool},
    },
};
use wallpaper::Wallpaper;
use wayland_client::{Connection, QueueHandle, globals::registry_queue_init, protocol::wl_output};
use wlkit::{Devices, Keyboard};

/// What the other threads tell the event loop.
enum Message {
    /// PAM's verdict on a password.
    Checked(Result<(), String>),
    /// The desktop's fonts are installed in egui, and the wallpaper is read, if there is one.
    Ready(Option<Wallpaper>),
    /// The wallpaper has been prepared anew.
    Wallpaper(Option<Wallpaper>),
}

/// One monitor's lock surface.
struct Screen {
    surface: SessionLockSurface,
    output: wl_output::WlOutput,
    size: Option<(u32, u32)>,
    /// What was last painted, and the buffer holding it (it must outlive its use by the compositor).
    drawn: Option<(Content, (u32, u32))>,
    buffer: Option<Buffer>,
}

struct App {
    handle: LoopHandle<'static, App>,
    conn: Connection,
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    compositor_state: CompositorState,
    shm: Shm,
    pool: SlotPool,
    session_lock_state: SessionLockState,
    lock: Option<SessionLock>,
    screens: Vec<Screen>,
    input: Devices,

    entry: Entry,
    battery: Option<Battery>,
    modifiers: Modifiers,
    /// The keyboard's layout names and the active one.
    layouts: Vec<String>,
    layout: usize,
    results: Sender<Message>,

    egui: egui::Context,
    raster: Raster,
    /// Whether the words are drawn yet: not before the desktop's font is there, or has been waited for long enough.
    words: bool,
    wallpaper: Option<Wallpaper>,
    /// Set to leave the event loop with this exit status.
    exit: Option<i32>,
}

const WALLPAPER: wallpaper::App = wallpaper::App { name: "lock", scaled: false, others: &[] };
const USAGE: &str = "usage: desk-lock              lock the session
       desk-lock wallpaper    prepare the wallpaper now (locking also does, when the config has changed)
The wallpaper, its blur and dimming are set in ~/.config/desk/theme.toml, and ~/.config/desk/lock.toml overrides them:
    wallpaper = \"~/Pictures/picture.jpg\"
    blur = 24
    dim = 50";

/// `desk-lock wallpaper`: locks nothing.
fn prepare(rest: &[String]) -> i32 {
    if !rest.is_empty() {
        eprintln!("{USAGE}");
        return 2;
    }
    match WALLPAPER.apply() {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("desk-lock: {err}");
            1
        }
    }
}

fn main() {
    // Only these two ask for something else: whatever other arguments there are, the session is locked.
    let arguments: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    match arguments.first().map(String::as_str) {
        Some("wallpaper") => std::process::exit(prepare(&arguments[1..])),
        Some("-h" | "--help") => return println!("{USAGE}"),
        _ => {}
    }
    let code = match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("desk-lock: {err}");
            1
        }
    };
    std::process::exit(code);
}

fn run() -> Result<i32, Box<dyn std::error::Error>> {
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

    let shm = Shm::bind(&globals, &qh)?;
    let mut app = App {
        handle: handle.clone(),
        conn: conn.clone(),
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        compositor_state: CompositorState::bind(&globals, &qh)?,
        pool: SlotPool::new(1 << 20, &shm)?,
        shm,
        session_lock_state: SessionLockState::new(&globals, &qh),
        lock: None,
        screens: Vec::new(),
        input: Devices::default(),
        entry: Entry::default(),
        battery: system::battery(),
        modifiers: Modifiers::default(),
        layouts: Vec::new(),
        layout: 0,
        results: results.clone(),
        egui: egui::Context::default(),
        raster: Raster::default(),
        words: false,
        wallpaper: None,
        exit: None,
    };

    // The lock is asked for before anything else, so that the session is held as early as possible.
    app.lock = Some(app.session_lock_state.lock(&qh).map_err(|err| format!("no ext-session-lock: {err}"))?);

    // The portal lookup for the desktop's fonts can take a second, so not on this thread. The screen is black until it
    // is done, rather than showing another font first; after a second the timer below gives up on it.
    let (egui, fonts_done) = (app.egui.clone(), results.clone());
    std::thread::spawn(move || {
        // What is prepared is read first, so that it appears together with the words. A config with a mistake in it
        // leaves it as it is.
        let directory = WALLPAPER.directory();
        let wanted = !matches!(WALLPAPER.config(), Ok(None));
        let prepared = directory.as_deref().filter(|_| wanted).and_then(Wallpaper::load);
        deskkit::theme::install(&egui, &deskkit::theme::Theme::desk());
        let _ = fonts_done.send(Message::Ready(prepared));
        // Only then is the picture looked at.
        match WALLPAPER.refresh(&mut None) {
            Ok(true) => {
                let _ = fonts_done.send(Message::Wallpaper(directory.as_deref().and_then(Wallpaper::load)));
            }
            Ok(false) => {}
            Err(err) => eprintln!("desk-lock: {err}"),
        }
    });

    // The clock and the battery.
    handle.insert_source(Timer::from_duration(Duration::from_secs(1)), |_, _, app| {
        app.battery = system::battery();
        app.show_words();
        app.redraw();
        TimeoutAction::ToDuration(Duration::from_secs(1))
    })?;

    WaylandSource::new(conn, queue).insert(handle)?;
    // Nothing is shown until the first configure, and the lock itself may be answered at any time.
    while app.exit.is_none() {
        event_loop.dispatch(Duration::from_secs(1), &mut app)?;
    }
    Ok(app.exit.unwrap_or(1))
}

impl App {
    fn on_message(&mut self, message: Message) {
        match message {
            Message::Checked(result) => {
                if self.entry.checked(result) {
                    self.unlock();
                }
                self.redraw();
            }
            Message::Wallpaper(wallpaper) => {
                self.wallpaper = wallpaper;
                for screen in &mut self.screens {
                    screen.drawn = None;
                }
                self.redraw();
            }
            Message::Ready(wallpaper) => {
                self.wallpaper = wallpaper;
                // Also when the words are already up in egui's own font.
                self.words = false;
                self.show_words();
                self.redraw();
            }
        }
    }

    /// Has every monitor painted again with the words on it, if they are not there yet.
    fn show_words(&mut self) {
        if !std::mem::replace(&mut self.words, true) {
            for screen in &mut self.screens {
                screen.drawn = None;
            }
        }
    }

    /// Gives the session back. Only ever called once PAM has accepted the password.
    fn unlock(&mut self) {
        if let Some(lock) = self.lock.take() {
            lock.unlock();
            // The compositor has to have the request before this process is gone.
            if self.conn.roundtrip().is_err() {
                eprintln!("desk-lock: the compositor did not answer the unlock");
            }
        }
        self.exit = Some(0);
    }

    fn content(&self) -> Content {
        Content {
            time: base::local_time(c"%H:%M"),
            date: base::local_time(c"%A, %-d %B"),
            battery: self.battery,
            layout: self.layouts.get(self.layout).cloned().unwrap_or_default(),
            caps_lock: self.modifiers.caps_lock,
            typed: self.entry.typed(),
            checking: self.entry.checking(),
            message: self.entry.message().map(String::from),
            wallpaper: self.wallpaper.is_some(),
        }
    }

    /// Paints every monitor whose picture is out of date.
    fn redraw(&mut self) {
        let content = self.content();
        for index in 0..self.screens.len() {
            let Some(size) = self.screens[index].size else { continue };
            if self.screens[index].drawn.as_ref().is_some_and(|(c, s)| *c == content && *s == size) {
                continue;
            }
            // A failure to draw must not take the lock down with it: the surface keeps what it showed.
            let drawn = std::panic::catch_unwind(AssertUnwindSafe(|| self.draw(index, size, &content)));
            match drawn {
                Ok(true) => self.screens[index].drawn = Some((content.clone(), size)),
                _ => eprintln!("desk-lock: failed to draw a monitor"),
            }
        }
    }

    fn draw(&mut self, index: usize, (width, height): (u32, u32), content: &Content) -> bool {
        let stride = width as i32 * 4;
        let Ok((buffer, canvas)) = self.pool.create_buffer(width as i32, height as i32, stride, wl_shm_format()) else {
            return false;
        };
        let bytes = width as usize * height as usize * 4;
        let ground = match (&mut self.wallpaper, canvas.get_mut(..bytes)) {
            (Some(wallpaper), Some(under)) => {
                under.copy_from_slice(wallpaper.at((width, height)));
                None
            }
            _ => Some(oled::GROUND),
        };
        let words = self.words;
        self.raster.frame(&self.egui, canvas, (width, height), ground, |painter, screen| {
            if words {
                lock::draw(painter, screen, content);
            }
        });

        let target = &mut self.screens[index];
        let wl_surface = target.surface.wl_surface();
        if buffer.attach_to(wl_surface).is_err() {
            return false;
        }
        wl_surface.damage_buffer(0, 0, width as i32, height as i32);
        wl_surface.commit();
        target.buffer = Some(buffer);
        true
    }

    fn add_screen(&mut self, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        let Some(lock) = &self.lock else { return };
        if self.screens.iter().any(|s| s.output == output) {
            return;
        }
        let surface = self.compositor_state.create_surface(qh);
        let surface = lock.create_lock_surface(surface, &output, qh);
        self.screens.push(Screen { surface, output, size: None, drawn: None, buffer: None });
    }

    fn press(&mut self, event: KeyEvent) {
        if self.lock.is_none() {
            return;
        }
        let shortcut = self.modifiers.logo || self.modifiers.alt;
        if let Some(password) = self.entry.key(event.keysym, self.modifiers.ctrl, shortcut) {
            let results = self.results.clone();
            let done = move |verdict| {
                let _ = results.send(Message::Checked(verdict));
            };
            if let Err(err) = authkit::check_aside(password, done) {
                self.entry.checked(Err(format!("cannot check: {err}")));
            }
        }
        self.redraw();
    }
}

fn wl_shm_format() -> wayland_client::protocol::wl_shm::Format {
    wayland_client::protocol::wl_shm::Format::Xrgb8888
}

impl Keyboard for App {
    const NAME: &'static str = "desk-lock";

    fn devices(&mut self) -> &mut Devices {
        &mut self.input
    }

    fn loop_handle(&self) -> LoopHandle<'static, Self> {
        self.handle.clone()
    }

    fn key(&mut self, event: KeyEvent, _repeat: bool) {
        self.press(event);
    }

    fn modifiers(&mut self, modifiers: Modifiers, layout: u32) {
        self.modifiers = modifiers;
        self.layout = layout as usize;
        self.redraw();
    }

    fn keymap(&mut self, keymap: &str) {
        self.layouts = layout_names(keymap);
        self.redraw();
    }
}

impl SessionLockHandler for App {
    fn locked(&mut self, _conn: &Connection, qh: &QueueHandle<Self>, _lock: SessionLock) {
        // Surfaces for the monitors that appeared before the lock was confirmed were made when they were announced.
        let outputs: Vec<_> = self.output_state.outputs().collect();
        for output in outputs {
            self.add_screen(qh, output);
        }
    }

    fn finished(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _lock: SessionLock) {
        // The compositor refused the lock (another one is held) or ended it. Nothing is unlocked from here.
        eprintln!("desk-lock: the session lock is not ours");
        self.lock = None;
        self.exit = Some(1);
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        surface: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _serial: u32,
    ) {
        let (width, height) = configure.new_size;
        if width == 0 || height == 0 {
            return;
        }
        if let Some(screen) = self.screens.iter_mut().find(|s| s.surface.wl_surface() == surface.wl_surface()) {
            screen.size = Some((width, height));
            screen.drawn = None;
        }
        self.redraw();
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.add_screen(qh, output);
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.screens.retain(|s| s.output != output);
    }
}

delegate_output!(App);
delegate_session_lock!(App);
wlkit::compositor!(App);
wlkit::shm!(App);
wlkit::registry!(App: OutputState, SeatState);
wlkit::keyboard!(App);
