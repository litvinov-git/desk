//! What the mini hub needs from outside itself: the command that shows it (`hub mini [pane]`, a datagram to the
//! running hub's own socket), the monitor to show it on and the network in use. The surface is `wl/mini.rs`, what is on
//! it `ui.rs` and `deskkit::mini`.

use std::{
    env, fs, io,
    os::unix::{fs::PermissionsExt, net::UnixDatagram},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use deskkit::mini::Connection;
use protocol::{
    Command, Event, EventKind, Monitor, Outcome, Reply, card_message, card_socket,
    client::{self, Client},
};

use crate::{menu::Pane, status};

/// What `hub mini` asks: the pane to show, else the applications; and the activation token it was started with, by
/// which the compositor knows whose surface to type what it held to.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Ask {
    pub pane: Option<Pane>,
    pub token: Option<String>,
}

/// The panes by name. What leaves the hub (the screenshot, the lock, the power) cannot be asked for from outside.
const PANES: [(&str, Pane); 10] = [
    ("apps", Pane::Apps),
    ("menu", Pane::Menu),
    ("top", Pane::Top),
    ("net", Pane::Net),
    ("blu", Pane::Blu),
    ("aud", Pane::Aud),
    ("clp", Pane::Clp),
    ("wrk", Pane::Wrk),
    ("pic", Pane::Pic),
    ("mus", Pane::Mus),
];

/// The longest command taken.
pub const LONGEST: usize = 512;

pub fn pane(name: &str) -> Option<Pane> {
    PANES.iter().find(|p| p.0 == name).map(|p| p.1)
}

pub fn parse(bytes: &[u8]) -> Option<Ask> {
    let text = std::str::from_utf8(bytes).ok()?;
    let (command, token) = text.split_once('\n').unwrap_or((text, ""));
    let mut words = command.split_whitespace();
    if words.next()? != "mini" {
        return None;
    }
    let pane = match words.next() {
        Some(name) => Some(pane(name)?),
        None => None,
    };
    let token = (!token.is_empty()).then(|| token.to_string());
    words.next().is_none().then_some(Ask { pane, token })
}

/// The socket of this display's hub, in the runtime directory only.
fn path() -> io::Result<PathBuf> {
    let dir = env::var_os("XDG_RUNTIME_DIR").ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR is not set"))?;
    Ok(card_socket(Path::new(&dir), &env::var_os("WAYLAND_DISPLAY").unwrap_or_default()))
}

/// The running hub's end of the socket. Only the hub holding the single-instance lock may call this: it replaces what a
/// dead one left.
pub fn listen() -> io::Result<UnixDatagram> {
    let path = path()?;
    match fs::remove_file(&path) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
        _ => {}
    }
    let socket = UnixDatagram::bind(&path)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    socket.set_nonblocking(true)?;
    Ok(socket)
}

/// Tells the running hub.
pub fn send(pane: Option<&str>) -> io::Result<()> {
    let token = env::var("XDG_ACTIVATION_TOKEN").ok();
    let message = card_message(pane, token.as_deref());
    UnixDatagram::unbound()?.send_to(message.as_bytes(), path()?).map(drop)
}

/// The name of the monitor that has the focus, asked of this desktop's compositor; `None` under another one.
pub fn focused_monitor() -> Option<String> {
    let monitors: Vec<Monitor> = client::ask(Command::Monitors, Duration::from_millis(300))?;
    monitors.into_iter().find(|m| m.active).map(|m| m.name)
}

/// What a line from the compositor says of the lock, if it does; `asked` is the number of the request that asked.
fn lock_said(line: &str, asked: u64) -> Option<bool> {
    if let Ok(event) = serde_json::from_str::<Event>(line) {
        return match event {
            Event::Lock { locked } => Some(locked),
            _ => None,
        };
    }
    let reply = serde_json::from_str::<Reply>(line).ok()?;
    let Outcome::Ok(value) = reply.outcome else { return None };
    (reply.id == asked).then(|| value.as_bool()).flatten()
}

/// Whether the session is locked, followed for as long as the process runs: this desktop's compositor says when that
/// changes, so nothing is asked over and over. Under another compositor it is taken to be unlocked.
pub fn watch_lock() -> Arc<AtomicBool> {
    let locked = Arc::new(AtomicBool::new(false));
    let Some(path) = client::socket() else { return locked };
    let said = locked.clone();
    thread::spawn(move || {
        let Ok(mut compositor) = Client::connect(&path, None) else { return };
        // Subscribed first, so that no change falls between the answer and the events.
        let subscribed = compositor.send(Command::Subscribe { events: vec![EventKind::Lock] });
        let asked = subscribed.and_then(|_| compositor.send(Command::Locked));
        if let Ok(asked) = asked {
            while let Ok(line) = compositor.line() {
                if let Some(now) = lock_said(&line, asked) {
                    said.store(now, Ordering::Relaxed);
                }
            }
        }
        // Nobody left to say: the figures are not held back for good.
        said.store(false, Ordering::Relaxed);
    });
    locked
}

/// The interface of the default route with the lowest metric, from `/proc/net/route`.
fn default_route(table: &str) -> Option<&str> {
    let routes = table.lines().skip(1).filter_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let (name, destination, mask) = (*fields.first()?, *fields.get(1)?, *fields.get(7)?);
        let metric: u32 = fields.get(6)?.parse().ok()?;
        (destination == "00000000" && mask == "00000000").then_some((metric, name))
    });
    routes.min().map(|r| r.1)
}

/// The network the machine is on: what the default route goes through (Wi-Fi by its network's name, else the cable or
/// the tunnel by the interface's), and without such a route the Wi-Fi network it has joined.
pub fn connection() -> Connection {
    let table = fs::read_to_string("/proc/net/route").unwrap_or_default();
    let wifi = status::wifi::read().filter(|w| w.on);
    let wireless = |name: &str| PathBuf::from(format!("/sys/class/net/{name}/wireless")).exists();
    let route = default_route(&table);
    if let Some(name) = route.filter(|name| !wireless(name)) {
        let physical = PathBuf::from(format!("/sys/class/net/{name}/device")).exists();
        let detail = if physical { "Wired" } else { "Tunnel" };
        return Connection { name: name.to_string(), detail: detail.into() };
    }
    let Some(wifi) = wifi else { return Connection::default() };
    let Some(network) = wifi.network else { return Connection::default() };
    let detail = match wifi.signal {
        Some(signal) => format!("Wi-Fi · −{} dBm", signal.unsigned_abs()),
        None => "Wi-Fi".into(),
    };
    Connection { name: network, detail }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_read_back_and_nothing_that_leaves_the_hub_is_taken() {
        let ask = |pane, token| parse(card_message(pane, token).as_bytes());
        assert_eq!(ask(None, None), Some(Ask::default()));
        let asked = Ask { pane: Some(Pane::Net), token: Some("abc".into()) };
        assert_eq!(ask(Some("net"), Some("abc")), Some(asked));
        for bad in ["mini shut", "mini reboot", "mini lock", "mini net net", "quit", ""] {
            assert_eq!(parse(bad.as_bytes()), None, "{bad}");
        }
        assert_eq!(parse(b"\xff"), None);
    }

    #[test]
    fn the_lock_is_heard_from_the_answer_and_from_events() {
        assert_eq!(lock_said(r#"{"id":2,"ok":true}"#, 2), Some(true));
        assert_eq!(lock_said(r#"{"event":"lock","locked":false}"#, 2), Some(false));
        for other in [r#"{"id":1,"ok":null}"#, r#"{"event":"monitor-added","name":"x"}"#, "nonsense"] {
            assert_eq!(lock_said(other, 2), None, "{other}");
        }
    }

    #[test]
    fn the_default_route_with_the_lowest_metric_is_the_network() {
        let table = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT
wlan0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0
eth0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0
eth0\t0001A8C0\t00000000\t0001\t0\t0\t10\t00FFFFFF\t0\t0\t0";
        assert_eq!(default_route(table), Some("eth0"));
        assert_eq!(default_route("Iface\tDestination\n"), None);
    }
}
