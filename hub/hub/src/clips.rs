//! The clipboard's history behind the hub's `clp` (`deskkit::clips`): a thread with a Wayland connection of its own
//! watches the selection through ext-data-control, or wlr-data-control where that is all there is, keeps what is copied,
//! and owns the selection when an entry is taken from the history.
//!
//! - What is marked as a password (`x-kde-passwordManagerHint`) is never read.
//! - The history is in memory and goes with the hub, unless `hub.toml` has `clipboard_save = true`: then it is also in
//!   `$XDG_STATE_HOME/desk/clipboard`, readable by the user alone, and removed again once the key is gone or false.
//! - Nothing here blocks on another program: what it sends and what it is sent go through non-blocking pipes, with a
//!   time limit, and an entry larger than its limit is dropped as it arrives.
//! - What is copied is never logged.

use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Cursor, Read, Write},
    os::{
        fd::{AsFd, AsRawFd, OwnedFd},
        unix::{
            fs::{DirBuilderExt, OpenOptionsExt},
            net::UnixStream,
        },
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    time::{Duration, Instant},
};

use deskkit::clips::{Body, Clip, Event};
use egui::ColorImage;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    backend::ObjectId,
    event_created_child,
    globals::{GlobalList, GlobalListContents, registry_queue_init},
    protocol::{wl_registry::WlRegistry, wl_seat::WlSeat},
};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1},
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_offer_v1::{self, ZwlrDataControlOfferV1},
    zwlr_data_control_source_v1::{self, ZwlrDataControlSourceV1},
};

/// The key of `hub.toml` that keeps the history on disk.
pub const SAVE: &str = "clipboard_save";

/// The key of `hub.toml` that says how much memory the history may hold, in MiB.
pub const SIZE: &str = "clipboard_size";
/// The history's bounds: entries, one text, one picture's file, and all of them together with their thumbnails unless
/// the config says otherwise.
const ENTRIES: usize = 200;
const TEXT_MAX: usize = 1 << 20;
const IMAGE_MAX: usize = 8 << 20;
const TOTAL_MAX: usize = 16 << 20;
/// The largest picture decoded, in pixels (an 8K screen), and its thumbnail.
const PIXELS_MAX: u64 = 36_000_000;
const THUMB: (u32, u32) = (320, 240);
/// How long the owner of the clipboard has to hand it over, and a paster to take more of it.
const GIVEN_IN: Duration = Duration::from_secs(3);
const TAKEN_IN: Duration = Duration::from_secs(10);
/// How long after a change the history is written.
const SAVE_AFTER: Duration = Duration::from_secs(2);

/// Offered with what the hub puts on the clipboard, so that it does not read its own.
const MINE: &str = "application/x-desk-hub-clip";
/// Offered by password managers with a password.
const SECRET: &str = "x-kde-passwordManagerHint";

const TEXTS: [&str; 5] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain", "STRING", "TEXT"];
const IMAGES: [&str; 2] = ["image/png", "image/jpeg"];
const URIS: &str = "text/uri-list";

enum Ask {
    Open,
    Close,
    Take(u64),
    Delete(u64),
    Clear,
}

/// The thread, from the outside. Dropping it ends the thread.
pub struct Watcher {
    ask: Sender<Ask>,
    bell: UnixStream,
    got: Slot,
}

/// The newest event not taken yet. One, not a queue: the hub may be hidden while much is copied, and lists that are
/// never drawn would hold on to what the history has dropped.
type Slot = Arc<Mutex<Option<Event>>>;

impl Watcher {
    /// Starts watching. `wake` is called after each event, and there are events only between `open` and `close`.
    pub fn start(wake: impl Fn() + Send + 'static) -> io::Result<Self> {
        let (ask, asked) = mpsc::channel();
        let got = Slot::default();
        let (bell, rung) = UnixStream::pair()?;
        bell.set_nonblocking(true)?;
        rung.set_nonblocking(true)?;
        let path = file();
        let listener = Listener { tell: got.clone(), wake: Box::new(wake), open: false };
        std::thread::Builder::new().name("clipboard".into()).spawn(move || watch(asked, rung, listener, path))?;
        Ok(Self { ask, bell, got })
    }

    fn send(&self, ask: Ask) {
        if self.ask.send(ask).is_ok() {
            // A full bell is already rung.
            let _ = (&self.bell).write(&[0]);
        }
    }

    /// The history is shown: it is sent, and again whenever it changes.
    pub fn open(&self) {
        self.take_event();
        self.send(Ask::Open);
    }

    pub fn close(&self) {
        self.send(Ask::Close);
    }

    /// Puts an entry on the clipboard.
    pub fn take(&self, id: u64) {
        self.send(Ask::Take(id));
    }

    pub fn delete(&self, id: u64) {
        self.send(Ask::Delete(id));
    }

    pub fn clear(&self) {
        self.send(Ask::Clear);
    }

    /// The newest event, if it has not been taken.
    pub fn take_event(&self) -> Option<Event> {
        self.got.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

/// Who is told of the history.
struct Listener {
    tell: Slot,
    wake: Box<dyn Fn() + Send>,
    open: bool,
}

impl Listener {
    fn tell(&self, event: Event) {
        *self.tell.lock().unwrap_or_else(PoisonError::into_inner) = Some(event);
        (self.wake)();
    }
}

/// Where the history is kept when it is.
fn file() -> Option<PathBuf> {
    let set = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    let base = set.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/state")))?;
    Some(base.join("desk/clipboard"))
}

/// An entry's content, as it is pasted.
#[derive(Clone)]
enum Data {
    Text(Arc<str>),
    Image(Arc<[u8]>),
}

impl Data {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Text(text) => text.as_bytes(),
            Self::Image(bytes) => bytes,
        }
    }
}

struct Entry {
    clip: Clip,
    /// What it is: one of `TEXTS[0]`, `URIS` and `IMAGES`.
    mime: &'static str,
    data: Data,
}

impl Entry {
    /// The memory it holds.
    fn size(&self) -> usize {
        let thumb = match &self.clip.body {
            Body::Image { thumb, .. } => thumb.pixels().len() * 4,
            Body::Text { .. } => 0,
        };
        self.data.bytes().len() + thumb
    }
}

/// The entries, newest first, within the bounds and each content once.
struct History {
    entries: Vec<Entry>,
    last: u64,
    /// The most bytes all entries may hold.
    total: usize,
}

impl Default for History {
    fn default() -> Self {
        Self { entries: Vec::new(), last: 0, total: TOTAL_MAX }
    }
}

impl History {
    /// Puts `bytes` of kind `mime` first. Says whether the history changed: not for what is empty, too large or not a
    /// picture that can be read.
    fn add(&mut self, mime: &'static str, bytes: Vec<u8>) -> bool {
        let image = IMAGES.contains(&mime);
        if bytes.len() > if image { IMAGE_MAX } else { TEXT_MAX } {
            return false;
        }
        if !image && bytes.iter().all(|b| b.is_ascii_whitespace() || *b == 0) {
            return false;
        }
        if let Some(at) = self.entries.iter().position(|e| e.mime == mime && e.data.bytes() == bytes) {
            let entry = self.entries.remove(at);
            self.entries.insert(0, entry);
            return at > 0;
        }
        let id = self.last + 1;
        let (clip, data) = if image {
            let Some((thumb, size)) = thumbnail(mime, &bytes) else { return false };
            (Clip::image(id, Arc::new(thumb), size, bytes.len()), Data::Image(bytes.into()))
        } else {
            let text: Arc<str> = String::from_utf8(bytes)
                .unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned())
                .into();
            (Clip::text(id, text.clone()), Data::Text(text))
        };
        self.last = id;
        self.entries.insert(0, Entry { clip, mime, data });
        self.entries.truncate(ENTRIES);
        self.trim();
        true
    }

    /// Drops the oldest until the rest are within `total`. Says whether any went.
    fn trim(&mut self) -> bool {
        let (before, mut held) = (self.entries.len(), 0);
        let total = self.total;
        self.entries.retain(|e| {
            held += e.size();
            held <= total
        });
        self.entries.len() != before
    }

    fn remove(&mut self, id: u64) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.clip.id != id);
        self.entries.len() != before
    }

    /// Puts an entry first, as it is the clipboard's now.
    fn raise(&mut self, id: u64) -> Option<(&'static str, Data)> {
        let at = self.entries.iter().position(|e| e.clip.id == id)?;
        let entry = self.entries.remove(at);
        let taken = (entry.mime, entry.data.clone());
        self.entries.insert(0, entry);
        Some(taken)
    }

    fn clips(&self) -> Vec<Clip> {
        self.entries.iter().map(|e| e.clip.clone()).collect()
    }

    /// Writes the history to `path`, for the user's eyes alone.
    fn save(&self, path: &Path) -> io::Result<()> {
        let directory = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::DirBuilder::new().recursive(true).mode(0o700).create(directory)?;
        let new = path.with_extension("new");
        let _ = fs::remove_file(&new);
        let out = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&new)?;
        let mut out = io::BufWriter::new(out);
        out.write_all(MAGIC)?;
        for entry in &self.entries {
            for part in [entry.mime.as_bytes(), entry.data.bytes()] {
                out.write_all(&u32::try_from(part.len()).map_err(io::Error::other)?.to_le_bytes())?;
                out.write_all(part)?;
            }
        }
        out.into_inner()?.sync_all()?;
        fs::rename(&new, path)
    }

    /// Adds what `path` holds; a part that is damaged ends it.
    fn load(&mut self, path: &Path) -> io::Result<()> {
        let mut bytes = Vec::new();
        File::open(path)?.take(2 * self.total as u64).read_to_end(&mut bytes)?;
        let mut rest = bytes.strip_prefix(MAGIC).ok_or(io::ErrorKind::InvalidData)?;
        let mut part = || {
            let (length, after) = rest.split_first_chunk::<4>()?;
            let (part, after) = after.split_at_checked(u32::from_le_bytes(*length) as usize)?;
            rest = after;
            Some(part)
        };
        let mut entries = Vec::new();
        while let (Some(mime), Some(data)) = (part(), part()) {
            let known = [TEXTS[0], URIS].into_iter().chain(IMAGES).find(|m| m.as_bytes() == mime);
            entries.extend(known.map(|mime| (mime, data)));
            if entries.len() == ENTRIES {
                break;
            }
        }
        // The oldest first, so that the newest ends up first.
        for (mime, data) in entries.into_iter().rev() {
            self.add(mime, data.to_vec());
        }
        Ok(())
    }
}

const MAGIC: &[u8] = b"desk clipboard 1\n";

/// A picture made small, and its own size.
fn thumbnail(mime: &str, bytes: &[u8]) -> Option<(ColorImage, [u32; 2])> {
    let format = image::ImageFormat::from_mime_type(mime)?;
    let reader = || {
        let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(PIXELS_MAX * 4);
        reader.limits(limits);
        reader
    };
    let (width, height) = reader().into_dimensions().ok()?;
    if u64::from(width) * u64::from(height) > PIXELS_MAX {
        return None;
    }
    let mut picture = reader().decode().ok()?;
    if width > THUMB.0 || height > THUMB.1 {
        picture = picture.thumbnail(THUMB.0, THUMB.1);
    }
    let small = picture.into_rgba8();
    let size = [small.width() as usize, small.height() as usize];
    Some((ColorImage::from_rgba_unmultiplied(size, &small), [width, height]))
}

/// What to read of an offer, as (the type to ask for, what it is kept as); nothing of a password or of the hub's own.
fn choose(offered: &[String]) -> Option<(&str, &'static str)> {
    if offered.iter().any(|m| m == SECRET || m == MINE) {
        return None;
    }
    let has = |wanted: &str| offered.iter().find(|m| m.eq_ignore_ascii_case(wanted)).map(String::as_str);
    let text = TEXTS.iter().find_map(|m| has(m)).map(|m| (m, TEXTS[0]));
    let image = || IMAGES.into_iter().find_map(|kept| has(kept).map(|m| (m, kept)));
    text.or_else(image).or_else(|| has(URIS).map(|m| (m, URIS)))
}

/// The types an entry of kind `mime` is pasted as.
fn offered(mime: &'static str) -> Vec<&'static str> {
    let mut types = match mime {
        URIS => vec![URIS, TEXTS[0], "text/plain"],
        m if m == TEXTS[0] => TEXTS.to_vec(),
        image => vec![image],
    };
    types.push(MINE);
    types
}

enum Manager {
    Ext(ExtDataControlManagerV1),
    Wlr(ZwlrDataControlManagerV1),
}

#[derive(Clone, PartialEq)]
enum Offer {
    Ext(ExtDataControlOfferV1),
    Wlr(ZwlrDataControlOfferV1),
}

impl Offer {
    fn id(&self) -> ObjectId {
        match self {
            Self::Ext(o) => o.id(),
            Self::Wlr(o) => o.id(),
        }
    }

    fn receive(&self, mime: &str, into: &impl AsFd) {
        match self {
            Self::Ext(o) => o.receive(mime.into(), into.as_fd()),
            Self::Wlr(o) => o.receive(mime.into(), into.as_fd()),
        }
    }

    fn destroy(&self) {
        match self {
            Self::Ext(o) => o.destroy(),
            Self::Wlr(o) => o.destroy(),
        }
    }
}

enum Source {
    Ext(ExtDataControlSourceV1),
    Wlr(ZwlrDataControlSourceV1),
}

impl Source {
    fn id(&self) -> ObjectId {
        match self {
            Self::Ext(s) => s.id(),
            Self::Wlr(s) => s.id(),
        }
    }

    fn destroy(&self) {
        match self {
            Self::Ext(s) => s.destroy(),
            Self::Wlr(s) => s.destroy(),
        }
    }
}

enum Device {
    Ext(ExtDataControlDeviceV1),
    Wlr(ZwlrDataControlDeviceV1),
}

/// The clipboard on its way here.
struct Incoming {
    pipe: io::PipeReader,
    mime: &'static str,
    bytes: Vec<u8>,
    until: Instant,
}

/// An entry on its way to who pastes it.
struct Outgoing {
    pipe: File,
    data: Data,
    sent: usize,
    until: Instant,
}

struct State {
    history: History,
    manager: Manager,
    device: Device,
    /// The types of the offers not yet told what they are.
    offers: HashMap<ObjectId, Vec<String>>,
    selection: Option<Offer>,
    incoming: Option<Incoming>,
    outgoing: Vec<Outgoing>,
    /// What the hub has on the clipboard: its source and the entry.
    source: Option<(Source, u64)>,
    listener: Listener,
    /// Whether the history is kept on disk; `None` while the config cannot be read, which changes nothing there.
    keep: Option<bool>,
    path: Option<PathBuf>,
    save_at: Option<Instant>,
    /// The compositor took the device back.
    finished: bool,
}

impl State {
    /// A new selection: read, if it is one to keep. What was still being read is given up.
    fn selected(&mut self, offer: Option<Offer>) {
        self.incoming = None;
        if let Some(old) = self.selection.take() {
            old.destroy();
        }
        let Some(offer) = offer else { return };
        let types = self.offers.remove(&offer.id()).unwrap_or_default();
        if let Some((ask, mime)) = choose(&types)
            && let Ok((pipe, into)) = io::pipe()
            && nonblocking(&pipe).is_ok()
        {
            offer.receive(ask, &into);
            self.incoming = Some(Incoming { pipe, mime, bytes: Vec::new(), until: Instant::now() + GIVEN_IN });
        }
        self.selection = Some(offer);
    }

    /// Takes what has arrived; at its end it joins the history.
    fn read(&mut self) {
        let Some(incoming) = &mut self.incoming else { return };
        let limit = if IMAGES.contains(&incoming.mime) { IMAGE_MAX } else { TEXT_MAX };
        let mut chunk = [0; 1 << 16];
        loop {
            match incoming.pipe.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) if incoming.bytes.len() + n <= limit => incoming.bytes.extend_from_slice(&chunk[..n]),
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => return,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                // Too large, or broken off.
                _ => return self.incoming = None,
            }
        }
        if let Some(Incoming { mime, bytes, .. }) = self.incoming.take()
            && self.history.add(mime, bytes)
        {
            self.changed();
        }
    }

    /// Writes what the pipes to pasters have room for, and lets go of those done, gone or too slow.
    fn write(&mut self) {
        let now = Instant::now();
        self.outgoing.retain_mut(|out| {
            loop {
                let rest = &out.data.bytes()[out.sent..];
                if rest.is_empty() {
                    return false;
                }
                match out.pipe.write(rest) {
                    Ok(0) => return false,
                    Ok(n) => (out.sent, out.until) = (out.sent + n, now + TAKEN_IN),
                    Err(err) if err.kind() == io::ErrorKind::WouldBlock => return now < out.until,
                    Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => return false,
                }
            }
        });
    }

    fn paste(&mut self, data: &Data, pipe: OwnedFd) {
        let pipe = File::from(pipe);
        if nonblocking(&pipe).is_ok() && self.outgoing.len() < 32 {
            let until = Instant::now() + TAKEN_IN;
            self.outgoing.push(Outgoing { pipe, data: data.clone(), sent: 0, until });
        }
    }

    /// The hub becomes the clipboard's owner with an entry.
    fn take(&mut self, qh: &QueueHandle<Self>, id: u64) {
        let Some((mime, data)) = self.history.raise(id) else { return };
        let source = match (&self.manager, &self.device) {
            (Manager::Ext(manager), Device::Ext(device)) => {
                let source = manager.create_data_source(qh, data);
                offered(mime).into_iter().for_each(|m| source.offer(m.into()));
                device.set_selection(Some(&source));
                Source::Ext(source)
            }
            (Manager::Wlr(manager), Device::Wlr(device)) => {
                let source = manager.create_data_source(qh, data);
                offered(mime).into_iter().for_each(|m| source.offer(m.into()));
                device.set_selection(Some(&source));
                Source::Wlr(source)
            }
            _ => return,
        };
        if let Some((old, _)) = self.source.replace((source, id)) {
            old.destroy();
        }
        self.changed();
    }

    /// Another program owns the clipboard now.
    fn cancelled(&mut self, id: ObjectId) {
        if self.source.as_ref().is_some_and(|(source, _)| source.id() == id)
            && let Some((source, _)) = self.source.take()
        {
            source.destroy();
        }
    }

    /// What is gone from the history is gone from the clipboard too, where the hub put it there.
    fn drop_source(&mut self) {
        let held = self.source.as_ref().is_some_and(|(_, id)| self.history.entries.iter().all(|e| e.clip.id != *id));
        if held && let Some((source, _)) = self.source.take() {
            source.destroy();
        }
    }

    fn changed(&mut self) {
        if self.listener.open {
            self.listener.tell(Event::Listed(self.history.clips()));
        }
        self.save_at.get_or_insert_with(|| Instant::now() + SAVE_AFTER);
    }

    /// Reads the config's word on the history's size and on keeping it.
    fn configure(&mut self) {
        match crate::paper::WALLPAPER.number(SIZE) {
            Ok(size) => {
                self.history.total = size.map_or(TOTAL_MAX, |mib| (mib as usize).saturating_mul(1 << 20));
                if self.history.trim() {
                    self.changed();
                }
            }
            Err(err) => eprintln!("hub: {err}"),
        }
        match crate::paper::WALLPAPER.switch(SAVE) {
            Ok(keep) => {
                let keep = keep.unwrap_or(false);
                if self.keep != Some(keep) {
                    self.keep = Some(keep);
                    self.save_at = Some(Instant::now());
                }
            }
            Err(err) => eprintln!("hub: {err}"),
        }
    }

    /// Makes the file match the history, or be gone.
    fn save(&mut self) {
        self.save_at = None;
        let Some(path) = &self.path else { return };
        let done = match self.keep {
            Some(true) => self.history.save(path),
            Some(false) => fs::remove_file(path).or_else(|err| match err.kind() {
                io::ErrorKind::NotFound => Ok(()),
                _ => Err(err),
            }),
            None => Ok(()),
        };
        if let Err(err) = done {
            eprintln!("hub: the clipboard's history: {err}");
        }
    }

    fn asked(&mut self, qh: &QueueHandle<Self>, ask: Ask) {
        match ask {
            Ask::Open => {
                self.configure();
                self.listener.open = true;
                self.listener.tell(Event::Listed(self.history.clips()));
            }
            Ask::Close => self.listener.open = false,
            Ask::Take(id) => self.take(qh, id),
            Ask::Delete(id) => {
                if self.history.remove(id) {
                    self.drop_source();
                    self.changed();
                    self.configure();
                    self.save();
                }
            }
            Ask::Clear => {
                self.history.entries.clear();
                self.drop_source();
                self.changed();
                self.configure();
                self.save();
            }
        }
    }
}

fn nonblocking(fd: &impl AsRawFd) -> io::Result<()> {
    let fd = fd.as_raw_fd();
    // Safety: fcntl on a descriptor the caller holds open.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    // Safety: as above.
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Binds the data control of the first seat, the standard one before wlroots'.
fn bind(globals: &GlobalList, qh: &QueueHandle<State>) -> Option<(Manager, Device)> {
    let seat: WlSeat = globals.bind(qh, 1..=1, ()).ok()?;
    if let Ok(manager) = globals.bind::<ExtDataControlManagerV1, _, _>(qh, 1..=1, ()) {
        let device = manager.get_data_device(&seat, qh, ());
        return Some((Manager::Ext(manager), Device::Ext(device)));
    }
    let manager = globals.bind::<ZwlrDataControlManagerV1, _, _>(qh, 1..=2, ()).ok()?;
    let device = manager.get_data_device(&seat, qh, ());
    Some((Manager::Wlr(manager), Device::Wlr(device)))
}

fn connect(listener: Listener) -> Result<(Connection, EventQueue<State>, State), (Listener, &'static str)> {
    let connected = Connection::connect_to_env().ok().and_then(|connection| {
        let (globals, queue) = registry_queue_init::<State>(&connection).ok()?;
        Some((connection, globals, queue))
    });
    let Some((connection, globals, queue)) = connected else {
        return Err((listener, "Not recording: no Wayland connection"));
    };
    let Some((manager, device)) = bind(&globals, &queue.handle()) else {
        return Err((listener, "Not recording: the compositor has no data control"));
    };
    let state = State {
        history: History::default(),
        manager,
        device,
        offers: HashMap::new(),
        selection: None,
        incoming: None,
        outgoing: Vec::new(),
        source: None,
        listener,
        keep: None,
        path: None,
        save_at: None,
        finished: false,
    };
    Ok((connection, queue, state))
}

/// The thread.
fn watch(asked: Receiver<Ask>, rung: UnixStream, listener: Listener, path: Option<PathBuf>) {
    let (listener, why) = match connect(listener) {
        Ok((connection, mut queue, mut state)) => {
            state.path = path;
            state.configure();
            if state.keep == Some(true)
                && let Some(path) = &state.path
                && let Err(err) = state.history.load(path)
                && err.kind() != io::ErrorKind::NotFound
            {
                eprintln!("hub: the clipboard's history: {err}");
            }
            match serve(&connection, &mut queue, &mut state, &asked, &rung) {
                Ok(()) => return,
                Err(err) => eprintln!("hub: the clipboard: {err}"),
            }
            (state.listener, "Not recording: the compositor's data control is gone")
        }
        Err(failed) => failed,
    };
    eprintln!("hub: {why}");
    let mut listener = listener;
    if listener.open {
        listener.tell(Event::Off(why.into()));
    }
    // Still there to say why.
    while let Ok(ask) = asked.recv() {
        listener.open = matches!(ask, Ask::Open);
        if listener.open {
            listener.tell(Event::Off(why.into()));
        }
    }
}

/// Waits on the compositor, the hub and the pipes until the hub lets go (`Ok`) or the compositor does.
fn serve(
    connection: &Connection,
    queue: &mut EventQueue<State>,
    state: &mut State,
    asked: &Receiver<Ask>,
    rung: &UnixStream,
) -> Result<(), Box<dyn std::error::Error>> {
    let qh = queue.handle();
    loop {
        queue.dispatch_pending(state)?;
        loop {
            match asked.try_recv() {
                Ok(ask) => state.asked(&qh, ask),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        if state.finished {
            return Err("the data control device is finished".into());
        }
        let now = Instant::now();
        if state.incoming.as_ref().is_some_and(|i| i.until <= now) {
            state.incoming = None;
        }
        state.write();
        if state.save_at.is_some_and(|at| at <= now) {
            state.configure();
            state.save();
        }
        connection.flush()?;
        let Some(guard) = queue.prepare_read() else { continue };

        let wait = |fd: &dyn AsRawFd, events| libc::pollfd { fd: fd.as_raw_fd(), events, revents: 0 };
        let mut fds = vec![wait(&guard.connection_fd().as_raw_fd(), libc::POLLIN), wait(rung, libc::POLLIN)];
        fds.extend(state.incoming.iter().map(|i| wait(&i.pipe, libc::POLLIN)));
        fds.extend(state.outgoing.iter().map(|o| wait(&o.pipe, libc::POLLOUT)));
        let deadlines = state.incoming.iter().map(|i| i.until).chain(state.outgoing.iter().map(|o| o.until));
        let next = deadlines.chain(state.save_at).min();
        // Rounded up, so that what is waited for is due on waking.
        let timeout =
            next.map_or(-1, |at| at.saturating_duration_since(Instant::now()).as_millis().min(60_000) as i32 + 1);
        // Safety: the pollfds are ours and their descriptors are open while we wait.
        if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) } < 0 {
            let err = io::Error::last_os_error();
            if err.kind() != io::ErrorKind::Interrupted {
                return Err(err.into());
            }
            continue;
        }
        if fds[0].revents != 0 {
            match guard.read() {
                Err(wayland_client::backend::WaylandError::Io(err)) if err.kind() == io::ErrorKind::WouldBlock => {}
                read => drop(read?),
            }
        } else {
            drop(guard);
        }
        let mut bell = [0; 64];
        while matches!((&*rung).read(&mut bell), Ok(1..)) {}
        state.read();
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

wayland_client::delegate_noop!(State: ignore WlSeat);
wayland_client::delegate_noop!(State: ExtDataControlManagerV1);
wayland_client::delegate_noop!(State: ZwlrDataControlManagerV1);

/// The two protocols say the same under two names.
macro_rules! data_control {
    ($variant:ident, $device:ident, $Device:ident, $offer:ident, $Offer:ident, $source:ident, $Source:ident) => {
        impl Dispatch<$Device, ()> for State {
            fn event(
                state: &mut Self,
                _: &$Device,
                event: $device::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                match event {
                    $device::Event::DataOffer { id } => {
                        state.offers.insert(id.id(), Vec::new());
                    }
                    $device::Event::Selection { id } => state.selected(id.map(Offer::$variant)),
                    // Not kept: what is merely marked with the mouse.
                    $device::Event::PrimarySelection { id: Some(offer) } => {
                        state.offers.remove(&offer.id());
                        offer.destroy();
                    }
                    $device::Event::Finished => state.finished = true,
                    _ => {}
                }
            }

            event_created_child!(State, $Device, [
                $device::EVT_DATA_OFFER_OPCODE => ($Offer, ()),
            ]);
        }

        impl Dispatch<$Offer, ()> for State {
            fn event(
                state: &mut Self,
                offer: &$Offer,
                event: $offer::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                if let $offer::Event::Offer { mime_type } = event
                    && let Some(types) = state.offers.get_mut(&offer.id())
                {
                    // However many there are, a password's mark is not missed.
                    if types.len() < 64 || mime_type == SECRET {
                        types.push(mime_type);
                    }
                }
            }
        }

        impl Dispatch<$Source, Data> for State {
            fn event(
                state: &mut Self,
                proxy: &$Source,
                event: $source::Event,
                data: &Data,
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                match event {
                    $source::Event::Send { fd, .. } => state.paste(data, fd),
                    $source::Event::Cancelled => state.cancelled(proxy.id()),
                    _ => {}
                }
            }
        }
    };
}

data_control!(
    Ext,
    ext_data_control_device_v1,
    ExtDataControlDeviceV1,
    ext_data_control_offer_v1,
    ExtDataControlOfferV1,
    ext_data_control_source_v1,
    ExtDataControlSourceV1
);
data_control!(
    Wlr,
    zwlr_data_control_device_v1,
    ZwlrDataControlDeviceV1,
    zwlr_data_control_offer_v1,
    ZwlrDataControlOfferV1,
    zwlr_data_control_source_v1,
    ZwlrDataControlSourceV1
);

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn text(history: &History) -> Vec<&str> {
        history.entries.iter().map(|e| std::str::from_utf8(e.data.bytes()).unwrap()).collect()
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbaImage::new(width, height).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn types(all: &[&str]) -> Vec<String> {
        all.iter().map(|&t| t.into()).collect()
    }

    #[test]
    fn a_password_and_the_hubs_own_are_not_read() {
        assert_eq!(choose(&types(&["text/plain", SECRET])), None);
        assert_eq!(choose(&types(&["text/plain", MINE])), None);
        let rich = types(&["text/html", "STRING", "image/png", "text/plain;charset=utf-8"]);
        assert_eq!(choose(&rich), Some(("text/plain;charset=utf-8", TEXTS[0])));
        assert_eq!(choose(&types(&["text/html", "image/png"])), Some(("image/png", "image/png")));
        assert_eq!(choose(&types(&["text/uri-list"])), Some((URIS, URIS)));
        assert_eq!(choose(&types(&["application/octet-stream"])), None);
    }

    #[test]
    fn each_content_is_once_and_the_bounds_hold() {
        let mut history = History::default();
        for copied in ["one", "two", "one", "  \n"] {
            history.add(TEXTS[0], copied.into());
        }
        assert_eq!(text(&history), ["one", "two"]);
        assert!(!history.add(TEXTS[0], "one".into()), "it is first already");
        assert!(!history.add(TEXTS[0], vec![b'x'; TEXT_MAX + 1]));
        for i in 0..ENTRIES + 5 {
            history.add(TEXTS[0], i.to_string().into_bytes());
        }
        assert_eq!(history.entries.len(), ENTRIES);
        // Large ones push the oldest out by their weight.
        for i in 0..40u8 {
            history.add(TEXTS[0], [vec![b'x'; TEXT_MAX - 1], vec![b'0' + i]].concat());
        }
        assert!(history.entries.iter().map(Entry::size).sum::<usize>() <= TOTAL_MAX);
        assert!(history.entries.len() < ENTRIES);
        // A smaller size from the config drops the oldest at once.
        history.total = 3 << 20;
        assert!(history.trim() && !history.trim());
        assert!(history.entries.iter().map(Entry::size).sum::<usize>() <= 3 << 20);
    }

    #[test]
    fn a_picture_is_kept_with_a_small_one() {
        let mut history = History::default();
        assert!(history.add("image/png", png(1280, 720)));
        assert!(!history.add("image/png", b"not a picture".to_vec()));
        let Body::Image { thumb, size, .. } = &history.entries[0].clip.body else { panic!() };
        assert_eq!((*size, thumb.resolution()), ([1280, 720], [320, 180]));
    }

    #[test]
    fn what_is_saved_is_the_users_alone_and_comes_back() {
        let directory = std::env::temp_dir().join(format!("hub-clips-{}", std::process::id()));
        let path = directory.join("desk/clipboard");
        let mut history = History::default();
        history.add(TEXTS[0], "old".into());
        history.add("image/png", png(2, 2));
        history.add(URIS, "file:///tmp/a".into());
        history.save(&path).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        let mut back = History::default();
        back.load(&path).unwrap();
        let kinds: Vec<_> = back.entries.iter().map(|e| (e.mime, e.data.bytes().to_vec())).collect();
        assert_eq!(kinds, history.entries.iter().map(|e| (e.mime, e.data.bytes().to_vec())).collect::<Vec<_>>());
        // A damaged file gives what is whole.
        let bytes = fs::read(&path).unwrap();
        fs::write(&path, &bytes[..bytes.len() - 2]).unwrap();
        let mut back = History::default();
        back.load(&path).unwrap();
        assert_eq!(back.entries.len(), 2);
        fs::remove_dir_all(directory).unwrap();
    }

    /// Against a compositor with data control and `wl-copy`, `wl-paste`. It writes to that compositor's clipboard, so it
    /// runs only when told that it is a test's own: a headless one with a private `XDG_RUNTIME_DIR` and `HOME`.
    #[test]
    #[ignore = "needs a throwaway compositor: DESK_CLIPBOARD_TEST=1"]
    fn against_a_throwaway_compositor() {
        use std::process::{Command, Stdio};
        assert_eq!(std::env::var("DESK_CLIPBOARD_TEST").as_deref(), Ok("1"), "not on a clipboard in use");
        let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap();
        assert!(!runtime.starts_with("/run/"), "a private XDG_RUNTIME_DIR");

        let copy = |args: &[&str], bytes: &[u8]| {
            let mut child = Command::new("wl-copy").args(args).stdin(Stdio::piped()).spawn().unwrap();
            child.stdin.take().unwrap().write_all(bytes).unwrap();
            assert!(child.wait().unwrap().success());
            std::thread::sleep(Duration::from_millis(300));
        };
        let paste = |args: &[&str]| Command::new("wl-paste").args(args).output().unwrap().stdout;

        copy(&[], b"there before the watcher");
        let watcher = Watcher::start(|| {}).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let listed = || {
            watcher.open();
            std::thread::sleep(Duration::from_millis(300));
            match watcher.take_event() {
                Some(Event::Listed(clips)) => clips,
                other => panic!("{other:?}"),
            }
        };
        let texts = |clips: &[Clip]| -> Vec<String> {
            let text = |c: &Clip| match &c.body {
                Body::Text { text, .. } => text.to_string(),
                Body::Image { size, .. } => format!("image {size:?}"),
            };
            clips.iter().map(text).collect()
        };
        assert_eq!(texts(&listed()), ["there before the watcher"]);

        copy(&[], b"first");
        copy(&["--sensitive"], b"a password");
        copy(&[], b"second");
        copy(&[], b"first");
        copy(&["-t", "image/png"], &png(400, 300));
        copy(&[], &vec![b'x'; TEXT_MAX + 1]);
        let clips = listed();
        assert_eq!(texts(&clips), ["image [400, 300]", "first", "second", "there before the watcher"]);

        // Taken: the hub owns the clipboard and hands it out, also a large picture through a small pipe.
        watcher.take(clips[2].id);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(paste(&["-n"]), b"second");
        assert!(String::from_utf8_lossy(&paste(&["--list-types"])).contains(MINE));
        assert_eq!(texts(&listed())[0], "second");
        watcher.take(clips[0].id);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(paste(&["-t", "image/png"]), png(400, 300));
        let big = vec![b'y'; TEXT_MAX];
        copy(&[], &big);
        let clips = listed();
        watcher.take(clips[0].id);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(paste(&["-n"]), big);

        // An owner that never hands over is given up on, and the next one is read.
        let connection = Connection::connect_to_env().unwrap();
        let (globals, queue) = registry_queue_init::<State>(&connection).unwrap();
        let (manager, device) = bind(&globals, &queue.handle()).unwrap();
        let (Manager::Ext(manager), Device::Ext(device)) = (manager, device) else {
            eprintln!("no ext data control: the slow owner is not tried");
            return;
        };
        let source = manager.create_data_source(&queue.handle(), Data::Text("never".into()));
        source.offer(TEXTS[0].into());
        device.set_selection(Some(&source));
        // Its `send` is never dispatched.
        queue.flush().unwrap();
        std::thread::sleep(Duration::from_millis(500));
        copy(&[], b"after the silent one");
        assert_eq!(texts(&listed())[0], "after the silent one");

        // Deleting what the hub has on the clipboard takes it from the clipboard.
        let clips = listed();
        watcher.take(clips[0].id);
        watcher.delete(clips[0].id);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(paste(&["-n"]), b"");
        watcher.clear();
        assert_eq!(texts(&listed()), [""; 0]);
    }
}
