//! The hub's window list behind the screen: the open windows, going to one and closing one, on a thread of its own.
//!
//! Two ways, tried in this order:
//! - the desk compositor's socket (`compositor/docs/ipc.md`): `windows`, `focus-window` and `close-window`, which need
//!   a grant. The compositor gives one to the hub it starts itself (`Config::tools`), and to no other process.
//! - `wlr-foreign-toplevel-management`, which sway, Hyprland, niri and other compositors offer to every client. There
//!   are no workspaces in it.

use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::mpsc::{self, Receiver},
    time::Duration,
};

use protocol::{Command, ErrorCode, Outcome, Reply, Request, WindowInfo};
use smithay_client_toolkit::reexports::{
    calloop::{self, EventLoop},
    calloop_wayland_source::WaylandSource,
    client::{
        Connection, Dispatch, EventQueue, Proxy, QueueHandle, event_created_child,
        globals::{GlobalListContents, registry_queue_init},
        protocol::{wl_registry, wl_seat},
    },
};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1::{self as handle, ZwlrForeignToplevelHandleV1 as Handle},
    zwlr_foreign_toplevel_manager_v1::{self as manager, ZwlrForeignToplevelManagerV1 as Manager},
};

pub use deskkit::windows::{Act, Event, Window};

/// How often the compositor's socket is asked for the list: it does not announce every change.
const EVERY: Duration = Duration::from_secs(1);
/// How soon after a close: the window needs a moment to go.
const SOON: Duration = Duration::from_millis(150);
/// How long the compositor may take to answer.
const WAIT: Duration = Duration::from_secs(2);

/// The thread, from the outside. Dropping it ends the thread once it has done what was asked.
pub struct Picker {
    ask: calloop::channel::Sender<Act>,
    got: Receiver<Event>,
}

impl Picker {
    /// Starts the thread. `wake` is called after each event.
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        Self::with(std::env::var_os("COMPOSITOR_SOCKET").map(PathBuf::from), wake)
    }

    /// `new`, with the compositor's socket at `socket`.
    fn with(socket: Option<PathBuf>, wake: impl Fn() + Send + 'static) -> Self {
        let (ask, asked) = calloop::channel::channel();
        let (send, got) = mpsc::channel();
        std::thread::spawn(move || {
            let emit = |event| {
                if send.send(event).is_ok() {
                    wake();
                }
            };
            if let Err(err) = work(socket, asked, &emit) {
                emit(Event::Failed(err));
            }
        });
        Self { ask, got }
    }

    pub fn ask(&self, act: Act) {
        let _ = self.ask.send(act);
    }

    /// The events that have not been taken, oldest first.
    pub fn take(&self) -> Vec<Event> {
        self.got.try_iter().collect()
    }
}

/// The compositor's socket, connected when first needed and again after it broke.
struct Socket {
    path: PathBuf,
    stream: Option<BufReader<UnixStream>>,
    next: u64,
}

/// Why the socket did not do what was asked.
#[derive(Debug, PartialEq, Eq)]
enum Refused {
    /// The compositor is there and gives this process no access.
    Denied,
    Other(String),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Denied => f.write_str("The compositor shows windows only to the hub it starts itself"),
            Self::Other(why) => f.write_str(why),
        }
    }
}

impl Socket {
    fn new(path: PathBuf) -> Self {
        Self { path, stream: None, next: 0 }
    }

    fn ask(&mut self, command: Command) -> Result<serde_json::Value, Refused> {
        let reply = self.exchange(command).inspect_err(|_| self.stream = None);
        match reply.map_err(|err| Refused::Other(format!("The compositor's socket: {err}")))? {
            Outcome::Ok(value) => Ok(value),
            Outcome::Err(err) if err.code == ErrorCode::Denied => Err(Refused::Denied),
            Outcome::Err(err) => Err(Refused::Other(err.msg)),
        }
    }

    fn exchange(&mut self, command: Command) -> std::io::Result<Outcome> {
        if self.stream.is_none() {
            let stream = UnixStream::connect(&self.path)?;
            stream.set_read_timeout(Some(WAIT))?;
            stream.set_write_timeout(Some(WAIT))?;
            self.stream = Some(BufReader::new(stream));
        }
        let stream = self.stream.as_mut().ok_or(std::io::ErrorKind::NotConnected)?;
        self.next += 1;
        stream.get_mut().write_all(&protocol::encode(&Request { id: self.next, command }))?;
        let mut line = String::new();
        if stream.read_line(&mut line)? == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        let reply: Reply = serde_json::from_str(&line)?;
        Ok(reply.outcome)
    }

    fn windows(&mut self) -> Result<Vec<Window>, Refused> {
        let value = self.ask(Command::Windows)?;
        let windows: Vec<WindowInfo> = serde_json::from_value(value).map_err(|err| Refused::Other(err.to_string()))?;
        Ok(windows.into_iter().map(window).collect())
    }

    fn act(&mut self, act: Act) -> Result<(), Refused> {
        let command = match act {
            Act::Focus(window) => Command::FocusWindow { window },
            Act::Close(window) => Command::CloseWindow { window },
        };
        self.ask(command).map(drop)
    }
}

fn window(info: WindowInfo) -> Window {
    Window {
        id: info.id,
        app: info.app_id.unwrap_or_default(),
        title: info.title.unwrap_or_default(),
        workspace: info.workspace,
        focused: info.focused,
    }
}

/// What the thread's loop carries: what was asked, and the other compositors' windows.
#[derive(Default)]
struct Loop {
    asked: Vec<Act>,
    over: bool,
    toplevels: Vec<Toplevel>,
    next: u64,
    /// The toplevels differ from what was last told.
    changed: bool,
    /// The compositor took the manager away.
    finished: bool,
}

fn work(socket: Option<PathBuf>, asked: calloop::channel::Channel<Act>, emit: &impl Fn(Event)) -> Result<(), String> {
    let failed = |err: &dyn std::fmt::Display| format!("Cannot follow the windows: {err}");
    let mut events: EventLoop<Loop> = EventLoop::try_new().map_err(|err| failed(&err))?;
    events
        .handle()
        .insert_source(asked, |event, _, state| match event {
            calloop::channel::Event::Msg(act) => state.asked.push(act),
            calloop::channel::Event::Closed => state.over = true,
        })
        .map_err(|err| failed(&err))?;
    let mut state = Loop::default();

    let mut socket = socket.map(Socket::new);
    let mut refused = None;
    if let Some(compositor) = &mut socket {
        match compositor.windows() {
            Ok(windows) => return by_socket(compositor, windows, &mut events, &mut state, emit),
            Err(err) => refused = Some(err.to_string()),
        }
    }
    // Another compositor, or this one refused: the protocol, if it is offered.
    let Some(wayland) = Wayland::connect(&mut state) else {
        return Err(refused.unwrap_or_else(|| "This compositor does not list its windows".into()));
    };
    by_protocol(wayland, &mut events, &mut state, emit).map_err(|err| failed(&err))
}

fn by_socket(
    socket: &mut Socket,
    first: Vec<Window>,
    events: &mut EventLoop<Loop>,
    state: &mut Loop,
    emit: &impl Fn(Event),
) -> Result<(), String> {
    let mut told = first;
    emit(Event::Listed(told.clone()));
    let mut wait = EVERY;
    // The last complaint, so that it is not told every second.
    let mut complaint = None;
    loop {
        events.dispatch(Some(wait), state).map_err(|err| err.to_string())?;
        wait = EVERY;
        for act in std::mem::take(&mut state.asked) {
            if let Err(err) = socket.act(act) {
                emit(Event::Failed(err.to_string()));
            }
            if matches!(act, Act::Close(_)) {
                wait = SOON;
            }
        }
        if state.over {
            return Ok(());
        }
        match socket.windows() {
            Ok(windows) => {
                if windows != told || complaint.is_some() {
                    complaint = None;
                    told = windows;
                    emit(Event::Listed(told.clone()));
                }
            }
            Err(err) => {
                let err = err.to_string();
                if complaint.as_ref() != Some(&err) {
                    complaint = Some(err.clone());
                    emit(Event::Failed(err));
                }
            }
        }
    }
}

/// A window of another compositor.
struct Toplevel {
    id: u64,
    handle: Handle,
    /// As it was last announced whole.
    shown: Option<Window>,
    title: String,
    app: String,
    activated: bool,
}

/// A connection of its own to the compositor.
struct Wayland {
    connection: Connection,
    queue: EventQueue<Loop>,
    manager: Manager,
    seat: Option<wl_seat::WlSeat>,
}

impl Wayland {
    /// `None` where there is no compositor or it does not offer the protocol.
    fn connect(state: &mut Loop) -> Option<Self> {
        let connection = Connection::connect_to_env().ok()?;
        let (globals, mut queue) = registry_queue_init::<Loop>(&connection).ok()?;
        let qh = queue.handle();
        let manager: Manager = globals.bind(&qh, 1..=3, ()).ok()?;
        let seat = globals.bind(&qh, 1..=1, ()).ok();
        // One round for the windows, one for what they say.
        queue.roundtrip(state).ok()?;
        queue.roundtrip(state).ok()?;
        Some(Self { connection, queue, manager, seat })
    }
}

fn by_protocol(
    wayland: Wayland,
    events: &mut EventLoop<Loop>,
    state: &mut Loop,
    emit: &impl Fn(Event),
) -> Result<(), String> {
    let Wayland { connection, queue, manager, seat } = wayland;
    WaylandSource::new(connection.clone(), queue).insert(events.handle()).map_err(|err| err.to_string())?;
    state.changed = true;
    loop {
        if std::mem::take(&mut state.changed) {
            emit(Event::Listed(state.toplevels.iter().filter_map(|t| t.shown.clone()).collect()));
        }
        for act in std::mem::take(&mut state.asked) {
            let (Act::Focus(id) | Act::Close(id)) = act;
            let Some(toplevel) = state.toplevels.iter().find(|t| t.id == id) else { continue };
            match (act, &seat) {
                (Act::Focus(_), Some(seat)) => toplevel.handle.activate(seat),
                (Act::Focus(_), None) => emit(Event::Failed("There is no seat to go to a window with".into())),
                (Act::Close(_), _) => toplevel.handle.close(),
            }
        }
        connection.flush().map_err(|err| err.to_string())?;
        if state.over || state.finished {
            manager.stop();
            let _ = connection.flush();
            return Ok(());
        }
        events.dispatch(None, state).map_err(|err| err.to_string())?;
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Loop {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for Loop {
    fn event(_: &mut Self, _: &wl_seat::WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<Manager, ()> for Loop {
    fn event(state: &mut Self, _: &Manager, event: manager::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            manager::Event::Toplevel { toplevel } => {
                state.next += 1;
                state.toplevels.push(Toplevel {
                    id: state.next,
                    handle: toplevel,
                    shown: None,
                    title: String::new(),
                    app: String::new(),
                    activated: false,
                });
            }
            manager::Event::Finished => state.finished = true,
            _ => {}
        }
    }

    event_created_child!(Loop, Manager, [manager::EVT_TOPLEVEL_OPCODE => (Handle, ())]);
}

impl Dispatch<Handle, ()> for Loop {
    fn event(state: &mut Self, handle: &Handle, event: handle::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        let Some(at) = state.toplevels.iter().position(|t| t.handle.id() == handle.id()) else { return };
        let toplevel = &mut state.toplevels[at];
        match event {
            handle::Event::Title { title } => toplevel.title = title,
            handle::Event::AppId { app_id } => toplevel.app = app_id,
            // An array of 32 bit states in the machine's byte order.
            handle::Event::State { state: states } => {
                toplevel.activated =
                    states.as_chunks::<4>().0.iter().any(|&s| u32::from_ne_bytes(s) == handle::State::Activated as u32);
            }
            handle::Event::Done => {
                toplevel.shown = Some(Window {
                    id: toplevel.id,
                    app: toplevel.app.clone(),
                    title: toplevel.title.clone(),
                    workspace: String::new(),
                    focused: toplevel.activated,
                });
                state.changed = true;
            }
            handle::Event::Closed => {
                state.toplevels.remove(at).handle.destroy();
                state.changed = true;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{os::unix::net::UnixListener, time::Instant};

    use super::*;

    /// A stand-in for the compositor's socket: answers `windows` with `list`, and notes what else is asked.
    fn compositor(path: PathBuf, denied: bool) -> Receiver<Command> {
        let listener = UnixListener::bind(path).unwrap();
        let (tell, told) = mpsc::channel();
        std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut out = stream.try_clone().unwrap();
            for line in BufReader::new(stream).lines() {
                let request: Request = serde_json::from_str(&line.unwrap()).unwrap();
                let window = WindowInfo {
                    id: 5,
                    app_id: Some("foot".into()),
                    title: None,
                    workspace: "S".into(),
                    focused: true,
                    shown: true,
                    geometry: None,
                };
                let reply = match &request.command {
                    _ if denied => Reply::err(request.id, ErrorCode::Denied, "no grant"),
                    Command::Windows => Reply::ok(request.id, &vec![window]),
                    other => {
                        let _ = tell.send(other.clone());
                        Reply::done(request.id)
                    }
                };
                if out.write_all(&protocol::encode(&reply)).is_err() {
                    break;
                }
            }
        });
        told
    }

    fn scratch(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("hub-{name}-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn the_sockets_windows_are_listed_and_what_is_asked_is_sent_even_as_the_list_is_put_away() {
        let path = scratch("windows");
        let asked = compositor(path.clone(), false);
        let picker = Picker::with(Some(path.clone()), || {});
        let start = Instant::now();
        let listed = loop {
            if let Some(event) = picker.take().pop() {
                break event;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "no list");
            std::thread::sleep(Duration::from_millis(10));
        };
        let window = Window { id: 5, app: "foot".into(), title: String::new(), workspace: "S".into(), focused: true };
        assert_eq!(listed, Event::Listed(vec![window]));
        picker.ask(Act::Focus(5));
        drop(picker);
        assert_eq!(asked.recv_timeout(Duration::from_secs(10)), Ok(Command::FocusWindow { window: 5 }));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_refusal_is_told_from_a_broken_socket() {
        let path = scratch("denied");
        let _asked = compositor(path.clone(), true);
        assert_eq!(Socket::new(path.clone()).windows(), Err(Refused::Denied));
        assert!(matches!(Socket::new(scratch("nothing")).windows(), Err(Refused::Other(_))));
        std::fs::remove_file(path).unwrap();
    }

    /// Against a compositor with the wlr protocol and at least two windows of its own, which it closes one of. Only in
    /// a throwaway one (a headless sway with a private `XDG_RUNTIME_DIR`):
    /// `WAYLAND_DISPLAY=… cargo test -p hub --release wlr -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a throwaway compositor"]
    fn the_wlr_protocol_lists_goes_to_and_closes_windows() {
        let picker = Picker::with(None, || {});
        let start = Instant::now();
        let until = |done: &dyn Fn(&[Window]) -> bool| loop {
            for event in picker.take() {
                match event {
                    Event::Listed(windows) => {
                        eprintln!("{windows:?}");
                        if done(&windows) {
                            return windows;
                        }
                    }
                    Event::Failed(err) => panic!("{err}"),
                }
            }
            assert!(start.elapsed() < Duration::from_secs(20), "it did not happen");
            std::thread::sleep(Duration::from_millis(20));
        };
        let windows = until(&|w| w.len() >= 2);
        let other = windows.iter().find(|w| !w.focused).expect("a window without the focus").id;
        picker.ask(Act::Focus(other));
        until(&|w| w.iter().any(|w| w.id == other && w.focused));
        picker.ask(Act::Close(other));
        until(&|w| w.iter().all(|w| w.id != other));
    }
}
