//! The center's source over `desk-notify`'s control socket (`notif/docs/protocol.md`; `docs/notifications.md` says why it
//! is built so).
//!
//! Three kinds of threads, all blocked in the kernel while nothing happens: the *reader* connects, subscribes, keeps the
//! model and wakes the egui context when an event changed it; the *actor* asks (acts, the pictures, the history) on a
//! connection of its own; both are started by [`Source::wanted`] and ended by it, with no connection while the column
//! is off. [`Source::poll`] only looks at the model.

use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    io,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{ffi::OsStrExt, net::UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use deskkit::notification::{self as card, Act, Event, Notification};
use egui::{ColorImage, Context};
use notif_core::{
    client::{Client, ClientError},
    config::DND_MODE,
    markup,
    wire::{self, Command, ImageData, Info, ModeOp, Snapshot, Target},
};

use super::{
    Source,
    said::{Local, Zone, said},
};

/// What the center says while the daemon is not there.
const OFF: &str = "No notification service";
/// The most that are listed (the active ones and the history together; the daemon keeps 50 of the history by default).
const LISTED: usize = 100;
/// Only the first of them get their pictures, which are asked for one by one and kept small (read from the daemon, or
/// from the file the notification names).
const PICTURES: usize = 24;
/// A picture is shrunk to at most this on a side (the card shows 56 points, so twice that on a dense screen).
const PICTURE_SIDE: usize = 128;
/// How long a request, or its answer, may take before the daemon is taken to hang.
const PATIENCE: Duration = Duration::from_secs(5);
/// The biggest picture file read.
const FILE_BYTES: u64 = 8 << 20;
/// A connection that lasted at least this long was a good one: the pause before the next is short again.
const GOOD: Duration = Duration::from_secs(2);

// ---- The model -----------------------------------------------------------------------------------------------------

/// What the daemon has, as the subscription tells it.
#[derive(Default)]
struct Model {
    connected: bool,
    active: Vec<Info>,
    history: Vec<Info>,
    modes: Vec<String>,
    /// The pictures of the first `PICTURES` of what is listed, small.
    pictures: HashMap<u32, Arc<ColorImage>>,
    /// The pictures asked for, or tried and not had: not asked again until the notification changes.
    asked: HashSet<u32>,
    /// Counts the events taken in: a history that was asked for before the last one is not used.
    version: u64,
}

impl Model {
    fn from_snapshot(snapshot: Snapshot) -> Self {
        Self {
            connected: true,
            active: snapshot.active,
            history: snapshot.history,
            modes: snapshot.modes,
            ..Default::default()
        }
    }

    /// Takes in one event; says whether what is listed may have changed.
    fn apply(&mut self, event: wire::Event) -> bool {
        use wire::Event::*;
        self.version += 1;
        match event {
            Added { notification } => {
                self.remove(notification.id);
                self.active.insert(0, notification);
            }
            Replaced { notification } => {
                self.forget_picture(notification.id);
                match self.active.iter().position(|i| i.id == notification.id) {
                    Some(at) => self.active[at] = notification,
                    None => {
                        self.remove(notification.id);
                        self.active.insert(0, notification);
                    }
                }
            }
            Closed { id, reason } => {
                if let Some(at) = self.active.iter().position(|i| i.id == id) {
                    let mut info = self.active.remove(at);
                    // Kept as the daemon does, unless it was not to be: the history asked for next says.
                    if !info.transient {
                        info.read |=
                            matches!(reason, notif_core::CloseReason::Dismissed | notif_core::CloseReason::Closed);
                        info.visible = false;
                        info.reason = Some(reason);
                        self.history.insert(0, info);
                    }
                }
            }
            Read { ids, all } => {
                for info in self.active.iter_mut().chain(&mut self.history) {
                    info.read |= all || ids.contains(&info.id);
                }
            }
            Mode { modes } => self.modes = modes,
            HistoryCleared => self.history.clear(),
            Forgotten { id } => self.remove(id),
            Invoked { .. } | Shown { .. } | Reloaded | Level(_) => return false,
        }
        true
    }

    fn remove(&mut self, id: u32) {
        self.active.retain(|i| i.id != id);
        self.history.retain(|i| i.id != id);
        self.forget_picture(id);
    }

    fn forget_picture(&mut self, id: u32) {
        self.pictures.remove(&id);
        self.asked.remove(&id);
    }

    /// What the center lists: the active ones and the history by the time they came, newest first, at most `LISTED`.
    fn listed(&self) -> Vec<(&Info, bool)> {
        let mut all: Vec<_> =
            self.active.iter().map(|i| (i, true)).chain(self.history.iter().map(|i| (i, false))).collect();
        // Stable: of two that came in the same second the active one is first.
        all.sort_by_key(|(i, _)| std::cmp::Reverse(i.time));
        all.truncate(LISTED);
        all
    }

    /// The pictures to ask for now; drops the pictures of what is not among the first any more.
    fn pictures_to_ask(&mut self) -> Vec<u32> {
        let top: Vec<(u32, bool)> =
            self.listed().iter().take(PICTURES).map(|(i, _)| (i.id, where_is(i).is_some())).collect();
        let kept = |id: &u32| top.iter().any(|(t, _)| t == id);
        self.pictures.retain(|id, _| kept(id));
        self.asked.retain(kept);
        let wanted: Vec<u32> =
            top.iter().filter(|(id, has)| *has && !self.asked.contains(id)).map(|(id, _)| *id).collect();
        self.asked.extend(&wanted);
        wanted
    }

    fn dnd(&self) -> bool {
        self.modes.iter().any(|m| m == DND_MODE)
    }

    /// The center's list.
    fn event(&self, zone: &dyn Zone) -> Event {
        if !self.connected {
            return Event::Off(OFF.into());
        }
        let items = self.listed().into_iter().map(|(info, active)| notification(info, active, zone, self)).collect();
        Event::Listed { items, dnd: self.dnd() }
    }

    /// What the center has done already, which the next events then confirm.
    fn done(&mut self, act: &Act) {
        let read = |model: &mut Model, id: u64| {
            for info in model.active.iter_mut().chain(&mut model.history).filter(|i| u64::from(i.id) == id) {
                info.read = true;
            }
        };
        match act {
            Act::Open(id) | Act::Read(id) | Act::Invoke { id, .. } => read(self, *id),
            Act::Dismiss(id) => self.remove(u32::try_from(*id).unwrap_or(0)),
            Act::Clear => {
                self.active.clear();
                self.history.clear();
                self.pictures.clear();
                self.asked.clear();
            }
            Act::Dnd(on) => {
                self.modes.retain(|m| m != DND_MODE);
                if *on {
                    self.modes.push(DND_MODE.into());
                }
            }
        }
    }
}

/// A card for an entry of the daemon: its popup grouping (`Info::group`) is not the center's, which lists by day.
fn notification(info: &Info, active: bool, zone: &dyn Zone, model: &Model) -> Notification {
    let (time, group) = said(zone, info.time);
    Notification {
        id: u64::from(info.id),
        app: info.app_name.clone(),
        time,
        title: info.summary.clone(),
        body: markup::plain(&info.body),
        urgency: match info.urgency {
            notif_core::Urgency::Low => card::Urgency::Low,
            notif_core::Urgency::Normal => card::Urgency::Normal,
            notif_core::Urgency::Critical => card::Urgency::Critical,
        },
        image: model.pictures.get(&info.id).map(|pixels| card::Image {
            pixels: pixels.clone(),
            // A message's sender is a face.
            round: info.category.as_deref().is_some_and(|c| c.starts_with("im")),
        }),
        progress: info.value.map(|v| f32::from(v.min(100)) / 100.0),
        expiry: None,
        unread: !info.read,
        group,
        // The default action has no button (the click opens it); a closed one can no longer be invoked.
        actions: match active {
            true => info
                .actions
                .iter()
                .filter(|a| a.key != "default")
                .map(|a| card::Action { id: a.key.clone(), name: a.label.clone() })
                .collect(),
            false => Vec::new(),
        },
    }
}

/// The daemon's picture (RGBA, straight alpha, at most 256 on a side) as a small one.
fn picture(data: &ImageData) -> Option<ColorImage> {
    let bytes = wire::unbase64(&data.rgba)?;
    let (w, h) = (data.width as usize, data.height as usize);
    if w == 0 || h == 0 || w > 256 || h > 256 || bytes.len() != w * h * 4 {
        return None;
    }
    Some(shrunk(w, h, &bytes))
}

/// A picture of an `image-path` hint: a file, not too big, in a format the hub reads (PNG, JPEG).
fn picture_of_file(path: &Path) -> Option<ColorImage> {
    use image::{ImageReader, Limits};
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > FILE_BYTES {
        return None;
    }
    let mut reader = ImageReader::new(std::io::Cursor::new(std::fs::read(path).ok()?)).with_guessed_format().ok()?;
    // What it may unpack to: a small file can be a very large picture.
    let mut limits = Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(8192), Some(8192), Some(256 << 20));
    reader.limits(limits);
    let rgba = reader.decode().ok()?.into_rgba8();
    Some(shrunk(rgba.width() as usize, rgba.height() as usize, rgba.as_raw()))
}

/// Shrinks RGBA (straight alpha) by a whole factor to at most `PICTURE_SIDE` on a side, each new pixel the mean of its
/// block, so that a face stays a face.
fn shrunk(w: usize, h: usize, bytes: &[u8]) -> ColorImage {
    let factor = w.max(h).div_ceil(PICTURE_SIDE);
    if factor == 1 {
        return ColorImage::from_rgba_unmultiplied([w, h], bytes);
    }
    let (nw, nh) = ((w / factor).max(1), (h / factor).max(1));
    let mut out = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        for x in 0..nw {
            let (mut sum, mut alpha, mut count) = ([0u32; 3], 0u32, 0u32);
            for (sy, sx) in (0..factor).flat_map(|sy| (0..factor).map(move |sx| (sy, sx))) {
                let (px, py) = ((x * factor + sx).min(w - 1), (y * factor + sy).min(h - 1));
                let at = (py * w + px) * 4;
                let a = u32::from(bytes[at + 3]);
                for c in 0..3 {
                    sum[c] += u32::from(bytes[at + c]) * a;
                }
                alpha += a;
                count += 1;
            }
            // The colours weighted by their alpha, so that a transparent pixel's colour does not bleed in.
            for c in sum {
                out.push(c.checked_div(alpha).unwrap_or(0) as u8);
            }
            out.push((alpha / count) as u8);
        }
    }
    ColorImage::from_rgba_unmultiplied([nw, nh], &out)
}

/// Where a notification's picture is: asked of the daemon (`image-data`), or a file (`image-path`, a path or a `file://`
/// URI; an icon name is not a picture of the notification).
enum Where {
    Daemon,
    File(PathBuf),
}

fn where_is(info: &Info) -> Option<Where> {
    if info.has_image {
        return Some(Where::Daemon);
    }
    let path = info.image_path.as_deref()?;
    let path = path.strip_prefix("file://").unwrap_or(path);
    path.starts_with('/').then(|| Where::File(PathBuf::from(path)))
}

// ---- The session -----------------------------------------------------------------------------------------------------

struct State {
    model: Model,
    /// Something changed since `poll` last looked.
    dirty: bool,
    /// The minute of the last list: the times are written again when it changes.
    minute: i64,
}

/// What the threads of one session share. A session has its own, so that a thread that is still ending after the column
/// was turned off and on again writes where nobody reads.
struct Shared {
    state: Mutex<State>,
    ctx: Context,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Something has changed: `poll` gives the list again, and the frame is asked for.
    fn changed(&self, mut state: MutexGuard<'_, State>) {
        state.dirty = true;
        drop(state);
        self.ctx.request_repaint();
    }
}

/// How a session is ended from outside: a flag, and the two places its reader may be blocked in.
struct Ctl {
    stop: AtomicBool,
    wake: OwnedFd,
    stream: Mutex<Option<UnixStream>>,
}

impl Ctl {
    fn new() -> io::Result<Self> {
        // Safety: a new descriptor, owned from here on.
        let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { stop: AtomicBool::new(false), wake: unsafe { OwnedFd::from_raw_fd(fd) }, stream: Mutex::new(None) })
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        let one = 1u64.to_ne_bytes();
        // Safety: writes eight bytes from a live buffer to our own eventfd; it stays readable for good.
        unsafe { libc::write(self.wake.as_raw_fd(), one.as_ptr().cast(), one.len()) };
        if let Some(stream) = self.stream.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    }
}

/// What the actor is asked.
enum Job {
    Act(Act),
    Picture(u32),
    /// The history again, for the model as it was at this `version`.
    History(u64),
}

struct Session {
    shared: Arc<Shared>,
    ctl: Arc<Ctl>,
    jobs: mpsc::Sender<Job>,
}

impl Session {
    fn start(ctx: &Context, path: PathBuf, activate: bool) -> io::Result<Self> {
        let ctl = Arc::new(Ctl::new()?);
        let model = Model::default();
        let shared = Arc::new(Shared { state: Mutex::new(State { model, dirty: false, minute: 0 }), ctx: ctx.clone() });
        let (jobs, asked) = mpsc::channel();
        {
            let (shared, path) = (shared.clone(), path.clone());
            std::thread::Builder::new().name("notifs-asked".into()).spawn(move || actor(&shared, &path, asked))?;
        }
        {
            let (shared, ctl, jobs) = (shared.clone(), ctl.clone(), jobs.clone());
            std::thread::Builder::new()
                .name("notifs".into())
                .spawn(move || reader(&shared, &ctl, &path, &jobs, activate))?;
        }
        Ok(Self { shared, ctl, jobs })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.ctl.stop();
    }
}

/// Watches a directory for the creation of one file, so that a client waits for the daemon's socket without a timer.
struct Appears {
    fd: OwnedFd,
    name: OsString,
}

impl Appears {
    fn new(dir: &Path, name: &std::ffi::OsStr) -> Option<Self> {
        let dir = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
        // Safety: a new descriptor, owned from here on; the path is a C string that outlives the call.
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
        if fd < 0 {
            return None;
        }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let mask = libc::IN_CREATE | libc::IN_MOVED_TO;
        (unsafe { libc::inotify_add_watch(fd.as_raw_fd(), dir.as_ptr(), mask) } >= 0)
            .then(|| Self { fd, name: name.into() })
    }

    /// Takes in what has happened in the directory; says whether the file was made among it.
    fn made(&self) -> bool {
        let mut buffer = [0u8; 4096];
        let mut made = false;
        loop {
            // Safety: reads into a live buffer of the length given.
            let n = unsafe { libc::read(self.fd.as_raw_fd(), buffer.as_mut_ptr().cast(), buffer.len()) };
            if n <= 0 {
                return made;
            }
            let mut at = 0;
            let head = std::mem::size_of::<libc::inotify_event>();
            while at + head <= n as usize {
                // The name's length is the fourth field after the descriptor, the mask and the cookie.
                let len = u32::from_ne_bytes(buffer[at + 12..at + 16].try_into().expect("four bytes")) as usize;
                let name = &buffer[at + head..(at + head + len).min(n as usize)];
                let name = name.split(|&b| b == 0).next().unwrap_or_default();
                made |= name == self.name.as_bytes();
                at += head + len;
            }
        }
    }
}

enum Waited {
    Stopped,
    /// The socket's name was made (or the time was up: the caller tries either way).
    Try,
}

/// Blocks until the session is stopped, the socket is made or `timeout` passes (none: no time limit).
fn wait(ctl: &Ctl, appears: Option<&Appears>, timeout: Option<Duration>) -> Waited {
    let end = timeout.map(|t| Instant::now() + t);
    loop {
        if ctl.stopped() {
            return Waited::Stopped;
        }
        let mut fds = [
            libc::pollfd { fd: ctl.wake.as_raw_fd(), events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: appears.map_or(-1, |a| a.fd.as_raw_fd()), events: libc::POLLIN, revents: 0 },
        ];
        let ms = end
            .map_or(-1, |end| end.saturating_duration_since(Instant::now()).as_millis().min(i32::MAX as u128) as i32);
        // Safety: two valid pollfd structs.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), 2, ms) };
        if ready < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return Waited::Try;
        }
        if fds[0].revents != 0 {
            return Waited::Stopped;
        }
        if fds[1].revents != 0 && appears.is_some_and(Appears::made) {
            return Waited::Try;
        }
        if ready == 0 {
            return Waited::Try;
        }
    }
}

/// Connects and subscribes: the snapshot, and the events to read.
fn connect(path: &Path) -> Result<(Snapshot, notif_core::client::Events), ClientError> {
    let client = Client::connect(path)?;
    client.set_timeout(Some(PATIENCE))?;
    let (snapshot, events) = client.subscribe()?;
    events.set_timeout(None)?;
    Ok((snapshot, events))
}

/// Keeps the model while the session lasts, reconnecting when the daemon goes and comes.
///
/// While there is no daemon it waits in `poll(2)` for the socket's name to be made (inotify on the runtime directory),
/// which costs nothing until then. Two cases have a timer: a socket that is there but refuses, which is a daemon that has
/// bound it and not yet listened (a few tries, 50 ms doubling) or a dead one's leftover (then the wait is for a new
/// file); and a connection that ended at once again and again, which waits 1 s doubling up to 30 s, so that a daemon
/// that drops the center cannot be hammered.
fn reader(shared: &Arc<Shared>, ctl: &Ctl, path: &Path, jobs: &mpsc::Sender<Job>, mut activate: bool) {
    let appears = path.parent().zip(path.file_name()).and_then(|(dir, name)| Appears::new(dir, name));
    let (mut refused, mut pause) = (0u32, Duration::from_secs(1));
    // Whether the center was told, since it last had a connection, that there is none: not before a first try failed.
    let mut told = false;
    while !ctl.stopped() {
        let began = Instant::now();
        match connect(path) {
            Ok((snapshot, events)) => {
                refused = 0;
                told = true;
                follow(shared, ctl, jobs, snapshot, events);
                // Gone: nothing is kept of it.
                let mut state = shared.lock();
                state.model = Model::default();
                shared.changed(state);
                if began.elapsed() >= GOOD {
                    pause = Duration::from_secs(1);
                } else {
                    if matches!(wait(ctl, None, Some(pause)), Waited::Stopped) {
                        return;
                    }
                    pause = (pause * 2).min(Duration::from_secs(30));
                }
            }
            Err(_) => {
                // Nothing starts the daemon with the session, only the first notification does (D-Bus activation):
                // ask the bus once. Its socket appearing is what the wait below is for.
                if std::mem::take(&mut activate) && !path.exists() {
                    start_service();
                }
                if !std::mem::replace(&mut told, true) {
                    let state = shared.lock();
                    shared.changed(state);
                }
                let timeout = match (&appears, path.exists()) {
                    // No watch: look again now and then, ever more rarely.
                    (None, _) => {
                        let t = pause.max(Duration::from_secs(2));
                        pause = (pause * 2).min(Duration::from_secs(60));
                        Some(t)
                    }
                    (Some(_), true) if refused < 6 => Some(Duration::from_millis(50 << refused)),
                    (Some(_), _) => None,
                };
                refused += 1;
                match wait(ctl, appears.as_ref(), timeout) {
                    Waited::Stopped => return,
                    Waited::Try if timeout.is_none() => refused = 0,
                    Waited::Try => {}
                }
            }
        }
    }
}

/// Asks the session bus to start the notification service (`org.freedesktop.Notifications`, which the daemon's service
/// file names), as a first notification would. Nothing is waited for, and nothing is said if there is no `dbus-send` or
/// no bus: the center then says what it says without a daemon.
fn start_service() {
    use std::process::{Command, Stdio};
    let _ = Command::new("dbus-send")
        .args([
            "--session",
            "--dest=org.freedesktop.DBus",
            "--type=method_call",
            "--reply-timeout=5000",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus.StartServiceByName",
            "string:org.freedesktop.Notifications",
            "uint32:0",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|mut child| std::thread::spawn(move || child.wait()));
}

/// One connection's life: the snapshot taken in, then every event, until the daemon goes or the session is stopped.
fn follow(
    shared: &Shared,
    ctl: &Ctl,
    jobs: &mpsc::Sender<Job>,
    snapshot: Snapshot,
    events: notif_core::client::Events,
) {
    *ctl.stream.lock().unwrap_or_else(|e| e.into_inner()) = events.stream().ok();
    if ctl.stopped() {
        return;
    }
    {
        let mut state = shared.lock();
        state.model = Model::from_snapshot(snapshot);
        ask_pictures(&mut state.model, jobs);
        shared.changed(state);
    }
    for event in events {
        let Ok(event) = event else { break };
        if ctl.stopped() {
            break;
        }
        let mut state = shared.lock();
        let closed = matches!(event, wire::Event::Closed { .. });
        if !state.model.apply(event) {
            continue;
        }
        ask_pictures(&mut state.model, jobs);
        if closed {
            let _ = jobs.send(Job::History(state.model.version));
        }
        shared.changed(state);
    }
    *ctl.stream.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn ask_pictures(model: &mut Model, jobs: &mpsc::Sender<Job>) {
    for id in model.pictures_to_ask() {
        let _ = jobs.send(Job::Picture(id));
    }
}

/// Does what is asked, on a connection of its own, made when first needed and again after it broke. It ends when the
/// session's last sender is gone.
fn actor(shared: &Shared, path: &Path, asked: mpsc::Receiver<Job>) {
    let mut client: Option<Client> = None;
    for job in asked {
        if client.is_none() {
            client = Client::connect(path).ok().filter(|c| c.set_timeout(Some(PATIENCE)).is_ok());
        }
        let Some(connection) = client.as_mut() else {
            // Nobody to ask: what the center showed done is not, and the list says so.
            if matches!(job, Job::Act(_)) {
                let state = shared.lock();
                shared.changed(state);
            }
            continue;
        };
        match carry_out(shared, connection, &job) {
            Err(ClientError::Io(_) | ClientError::Protocol(_)) => client = None,
            Err(ClientError::Refused(_)) | Ok(()) => {}
        }
    }
}

fn carry_out(shared: &Shared, client: &mut Client, job: &Job) -> Result<(), ClientError> {
    match job {
        Job::Act(act) => {
            let result = act_on(client, act);
            if result.is_err() {
                // Refused or broken: the next list is the truth.
                let state = shared.lock();
                shared.changed(state);
            }
            result
        }
        Job::Picture(id) => {
            let at = {
                let state = shared.lock();
                state.model.listed().iter().find(|(i, _)| i.id == *id).and_then(|(i, _)| where_is(i))
            };
            let pixels = match at {
                None => return Ok(()),
                Some(Where::Daemon) => picture(&client.ask_as(Command::Image { notification: *id })?),
                Some(Where::File(path)) => picture_of_file(&path),
            };
            if let Some(pixels) = pixels {
                let mut state = shared.lock();
                let model = &mut state.model;
                // Only if it is still there and still wants it.
                if model.asked.contains(id) && model.listed().iter().any(|(i, _)| i.id == *id) {
                    model.pictures.insert(*id, Arc::new(pixels));
                    shared.changed(state);
                }
            }
            Ok(())
        }
        Job::History(version) => {
            let history: Vec<Info> = client.ask_as(Command::History)?;
            let mut state = shared.lock();
            if state.model.version == *version && state.model.history != history {
                state.model.history = history;
                shared.changed(state);
            }
            Ok(())
        }
    }
}

fn act_on(client: &mut Client, act: &Act) -> Result<(), ClientError> {
    let id = |id: &u64| u32::try_from(*id).map_err(|_| ClientError::Refused("no such notification".into()));
    match act {
        // Its default action, which is what a click on the notification does; without one, it is read.
        Act::Open(n) => match client.ask(Command::Invoke { notification: Some(id(n)?), action: None }) {
            Err(ClientError::Refused(_)) => client.ask(Command::MarkRead { notification: Some(id(n)?) }).map(drop),
            other => other.map(drop),
        },
        Act::Invoke { id: n, action } => {
            client.ask(Command::Invoke { notification: Some(id(n)?), action: Some(action.clone()) }).map(drop)
        }
        Act::Dismiss(n) => client.ask(Command::Forget { notification: id(n)? }).map(drop),
        Act::Read(n) => client.ask(Command::MarkRead { notification: Some(id(n)?) }).map(drop),
        Act::Clear => {
            client.ask(Command::Dismiss { target: Target::All })?;
            client.ask(Command::ClearHistory).map(drop)
        }
        Act::Dnd(on) => {
            let op = if *on { ModeOp::Add(DND_MODE.into()) } else { ModeOp::Remove(DND_MODE.into()) };
            client.ask(Command::Mode { op }).map(drop)
        }
    }
}

// ---- The source ------------------------------------------------------------------------------------------------------

/// The source over the daemon. Nothing runs until the hub is live and the column is wanted.
pub struct Daemon {
    /// The control socket; none without a runtime directory.
    path: Option<PathBuf>,
    zone: Box<dyn Zone>,
    ctx: Option<Context>,
    wanted: bool,
    session: Option<Session>,
    /// Whether to ask the bus to start the daemon when it is not there (not in tests).
    activate: bool,
    /// The "no service" has been said (without a session there is nothing else to say).
    told: bool,
}

impl Daemon {
    /// The daemon of this session's display.
    pub fn new() -> Self {
        let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|d| d.is_absolute());
        let display = std::env::var_os("WAYLAND_DISPLAY").unwrap_or_default();
        let mut daemon = Self::at(dir.map(|dir| wire::socket_path(&dir, &display)), Box::new(Local));
        daemon.activate = true;
        daemon
    }

    fn at(path: Option<PathBuf>, zone: Box<dyn Zone>) -> Self {
        Self { path, zone, ctx: None, wanted: false, session: None, activate: false, told: false }
    }

    /// Starts or ends the session as the hub's state asks.
    fn settle(&mut self) {
        let live = self.ctx.is_some() && self.wanted;
        if !live {
            // Its threads end by themselves; nothing is kept.
            self.session = None;
        } else if self.session.is_none() {
            self.session =
                self.path.clone().and_then(|path| Session::start(self.ctx.as_ref()?, path, self.activate).ok());
        }
    }
}

impl Source for Daemon {
    fn go_live(&mut self, ctx: &Context) {
        self.ctx = Some(ctx.clone());
        self.settle();
    }

    fn wanted(&mut self, on: bool) {
        self.wanted = on;
        self.told = false;
        self.settle();
    }

    fn poll(&mut self) -> Option<Event> {
        let Some(session) = &self.session else {
            return (!std::mem::replace(&mut self.told, true)).then(|| Event::Off(OFF.into()));
        };
        let minute = self.zone.now().div_euclid(60);
        let mut state = session.shared.lock();
        // The times are written again when the minute changes, which the hub redraws for anyway.
        let due = state.model.connected && state.minute != minute;
        if !state.dirty && !due {
            return None;
        }
        (state.dirty, state.minute) = (false, minute);
        Some(state.model.event(self.zone.as_ref()))
    }

    fn ask(&mut self, act: Act) {
        let Some(session) = &self.session else { return };
        session.shared.lock().model.done(&act);
        let _ = session.jobs.send(Job::Act(act));
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod real;
