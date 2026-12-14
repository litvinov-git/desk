//! The hub's Wi-Fi picker behind the screen: the networks in reach, joining, leaving and forgetting one, through
//! NetworkManager's `nmcli`.
//!
//! All of it takes a while, so it runs on a thread of its own, which does nothing until asked. A password is given to
//! `nmcli --ask` on its standard input, never as an argument, and is not logged.

use std::{
    io::Write,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
};

/// How long `nmcli` may take to bring a connection up or down, in seconds.
const WAIT: &str = "30";
/// The kind of the saved connections that are wireless.
const WIRELESS: &str = "802-11-wireless";

pub use deskkit::networks::{Event, Network};

enum Ask {
    List,
    Connect { ssid: String, password: Option<String> },
    Disconnect(String),
    Forget(String),
}

/// The thread, from the outside. Dropping it ends the thread once it is done with what it is doing.
pub struct Picker {
    ask: Sender<Ask>,
    got: Receiver<Event>,
}

impl Picker {
    /// Starts the thread. `wake` is called after each event.
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let (ask, asked) = mpsc::channel();
        let (send, got) = mpsc::channel();
        std::thread::spawn(move || {
            let emit = |event| {
                if send.send(event).is_ok() {
                    wake();
                }
            };
            while let Ok(ask) = asked.recv() {
                work(ask, &emit);
            }
        });
        Self { ask, got }
    }

    /// Asks for the networks: what is already known at once, then the result of a new scan.
    pub fn list(&self) {
        let _ = self.ask.send(Ask::List);
    }

    /// Joins a network: a saved one as it was saved, unless a `password` is given.
    pub fn connect(&self, ssid: &str, password: Option<String>) {
        let _ = self.ask.send(Ask::Connect { ssid: ssid.to_string(), password });
    }

    /// Leaves a network.
    pub fn disconnect(&self, ssid: &str) {
        let _ = self.ask.send(Ask::Disconnect(ssid.to_string()));
    }

    /// Deletes the saved connections of a network.
    pub fn forget(&self, ssid: &str) {
        let _ = self.ask.send(Ask::Forget(ssid.to_string()));
    }

    /// The events that have not been taken, oldest first.
    pub fn take(&self) -> Vec<Event> {
        self.got.try_iter().collect()
    }
}

fn work(ask: Ask, emit: &impl Fn(Event)) {
    let done = |ssid: &str, result: Result<(), String>| match result {
        Ok(()) => emit(Event::Done(ssid.to_string())),
        Err(error) => emit(Event::Failed(error)),
    };
    match ask {
        Ask::List => {
            for rescan in ["no", "yes"] {
                match list(rescan) {
                    Ok(networks) => emit(Event::Listed { networks, scanning: rescan == "no" }),
                    Err(error) => return emit(Event::Failed(error)),
                }
            }
            return;
        }
        Ask::Connect { ssid, password } => emit(connect(&ssid, password.as_deref())),
        Ask::Disconnect(ssid) => done(&ssid, disconnect(&ssid)),
        Ask::Forget(ssid) => done(&ssid, forget(&ssid)),
    }
    // How things are now.
    if let Ok(networks) = list("no") {
        emit(Event::Listed { networks, scanning: false });
    }
}

/// Runs `nmcli`, giving it `input`; its output, or what it said went wrong.
fn nmcli(args: &[&str], input: Option<&str>) -> Result<String, String> {
    let mut child = Command::new("nmcli")
        .args(args)
        .env("LC_ALL", "C.UTF-8")
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| match err.kind() {
            std::io::ErrorKind::NotFound => "nmcli is not installed".to_string(),
            _ => format!("nmcli: {err}"),
        })?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        // It may have failed before reading: its own message says why.
        let _ = writeln!(stdin, "{input}");
    }
    let output = child.wait_with_output().map_err(|err| format!("nmcli: {err}"))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    Err(error_line(&String::from_utf8_lossy(&output.stderr), input))
}

/// The line of `nmcli`'s complaint to show, with `secret` blotted out should it be in it.
fn error_line(stderr: &str, secret: Option<&str>) -> String {
    let mut lines = stderr.lines().map(str::trim).filter(|l| !l.is_empty());
    let first = lines.clone().next();
    let line = lines.find_map(|l| l.strip_prefix("Error: ")).or(first).unwrap_or("nmcli failed");
    let line = line.trim_end_matches('.');
    match secret.filter(|s| !s.is_empty()) {
        Some(secret) => line.replace(secret, "…"),
        None => line.to_string(),
    }
}

/// Whether the complaint is about the password.
fn about_password(error: &str) -> bool {
    let error = error.to_lowercase();
    error.contains("secrets were required") || error.contains("802-11-wireless-security.psk")
}

/// The fields of a line of `nmcli -t`: split at `:`, with `\:` and `\\` standing for themselves.
fn fields(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        let Some(field) = fields.last_mut() else { break };
        match c {
            '\\' => field.extend(chars.next()),
            ':' => fields.push(String::new()),
            c => field.push(c),
        }
    }
    fields
}

/// An access point, from `ACTIVE:SIGNAL:SECURITY:SSID`.
struct Point {
    active: bool,
    signal: u8,
    security: String,
    ssid: String,
}

fn points(text: &str) -> Vec<Point> {
    let point = |line: &str| {
        let [active, signal, security, ssid] = <[String; 4]>::try_from(fields(line)).ok()?;
        // A hidden network has no name to show.
        (!ssid.is_empty()).then(|| Point {
            active: active == "yes",
            signal: signal.parse().unwrap_or(0),
            security,
            ssid,
        })
    };
    text.lines().filter_map(point).collect()
}

/// Whether joining takes a password; an open network and an encrypted open one (OWE) do not.
fn secured(security: &str) -> bool {
    security.split_whitespace().any(|s| !matches!(s, "--" | "OWE" | "OWE-TM"))
}

/// The networks of the access points: one for each name, the one in use first, then the strongest.
fn networks(points: Vec<Point>, saved: &[Saved]) -> Vec<Network> {
    let mut networks: Vec<Network> = Vec::new();
    for point in points {
        let at = networks.iter().position(|n| n.ssid == point.ssid).unwrap_or_else(|| {
            networks.push(Network {
                saved: saved.iter().any(|s| s.ssid == point.ssid),
                ssid: point.ssid.clone(),
                signal: 0,
                secured: false,
                active: false,
            });
            networks.len() - 1
        });
        let network = &mut networks[at];
        network.secured |= secured(&point.security);
        // The signal of the one in use, else the best.
        if point.active || !network.active && point.signal > network.signal {
            network.signal = point.signal;
        }
        network.active |= point.active;
    }
    networks.sort_by(|a, b| (b.active, b.signal).cmp(&(a.active, a.signal)).then_with(|| a.ssid.cmp(&b.ssid)));
    networks
}

fn scan(rescan: &str) -> Result<Vec<Point>, String> {
    let args = ["-t", "-f", "ACTIVE,SIGNAL,SECURITY,SSID", "device", "wifi", "list", "--rescan", rescan];
    nmcli(&args, None).map(|text| points(&text))
}

fn list(rescan: &str) -> Result<Vec<Network>, String> {
    Ok(networks(scan(rescan)?, &saved()?))
}

/// A saved wireless connection.
#[derive(Debug, PartialEq)]
struct Saved {
    uuid: String,
    ssid: String,
}

/// The saved wireless connections. Their names need not be the networks', so each is asked for its network.
fn saved() -> Result<Vec<Saved>, String> {
    let all = nmcli(&["-t", "-f", "UUID,TYPE", "connection", "show"], None)?;
    let wireless: Vec<String> = all
        .lines()
        .filter_map(|line| <[String; 2]>::try_from(fields(line)).ok())
        .filter(|[_, kind]| kind == WIRELESS)
        .map(|[uuid, _]| uuid)
        .collect();
    if wireless.is_empty() {
        return Ok(Vec::new());
    }
    let mut args = vec!["-t", "-e", "no", "-f", "connection.uuid,802-11-wireless.ssid", "connection", "show"];
    args.extend(wireless.iter().flat_map(|uuid| ["uuid", uuid]));
    nmcli(&args, None).map(|text| parse_saved(&text))
}

/// `connection.uuid:…` and then `802-11-wireless.ssid:…` for each.
fn parse_saved(text: &str) -> Vec<Saved> {
    let mut saved = Vec::new();
    let mut uuid = None;
    for line in text.lines() {
        match line.split_once(':') {
            Some(("connection.uuid", value)) => uuid = Some(value.to_string()),
            Some(("802-11-wireless.ssid", value)) => {
                saved.extend(uuid.take().map(|uuid| Saved { uuid, ssid: value.to_string() }));
            }
            _ => {}
        }
    }
    saved
}

fn saved_for(ssid: &str) -> Result<Vec<String>, String> {
    Ok(saved()?.into_iter().filter(|s| s.ssid == ssid).map(|s| s.uuid).collect())
}

fn connect(ssid: &str, password: Option<&str>) -> Event {
    let ask_password = |rejected| Event::Password { ssid: ssid.to_string(), rejected };
    let saved = match saved_for(ssid) {
        Ok(saved) => saved,
        Err(error) => return Event::Failed(error),
    };
    let mut args = vec!["--wait", WAIT];
    if password.is_some() {
        args.push("--ask");
    }
    if let Some(uuid) = saved.first() {
        args.extend(["connection", "up", "uuid", uuid]);
    } else {
        let security: Vec<String> = match scan("no") {
            Ok(points) => points.into_iter().filter(|p| p.ssid == ssid).map(|p| p.security).collect(),
            Err(error) => return Event::Failed(error),
        };
        if security.iter().any(|s| s.contains("802.1X")) {
            return Event::Failed(format!("{ssid} needs a connection set up for it (802.1X)"));
        }
        if password.is_none() && security.iter().any(|s| secured(s)) {
            return ask_password(false);
        }
        args.extend(["device", "wifi", "connect", ssid]);
    }
    let Err(error) = nmcli(&args, password) else { return Event::Done(ssid.to_string()) };
    // A first try that failed leaves a connection behind, wrong password and all: the next is to start afresh.
    if saved.is_empty() {
        let _ = forget(ssid);
    }
    if about_password(&error) { ask_password(true) } else { Event::Failed(error) }
}

fn disconnect(ssid: &str) -> Result<(), String> {
    let active = nmcli(&["-t", "-f", "UUID,TYPE", "connection", "show", "--active"], None)?;
    let mine = saved_for(ssid)?;
    let uuid = active
        .lines()
        .filter_map(|line| fields(line).into_iter().next())
        .find(|uuid| mine.contains(uuid))
        .ok_or_else(|| format!("not connected to {ssid}"))?;
    nmcli(&["--wait", WAIT, "connection", "down", "uuid", &uuid], None).map(drop)
}

fn forget(ssid: &str) -> Result<(), String> {
    let mine = saved_for(ssid)?;
    if mine.is_empty() {
        return Err(format!("{ssid} is not saved"));
    }
    let mut args = vec!["connection", "delete"];
    args.extend(mine.iter().flat_map(|uuid| ["uuid", uuid]));
    nmcli(&args, None).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colons_and_backslashes_in_a_name_are_read() {
        assert_eq!(fields(r"yes:70:WPA2:a\:b\\c"), ["yes", "70", "WPA2", r"a:b\c"]);
        assert_eq!(fields("no:5::"), ["no", "5", "", ""]);
    }

    #[test]
    fn a_name_is_one_network_and_the_one_in_use_is_first() {
        let text = "no:90:WPA2:strong\nno:80:WPA2 WPA3:home\nyes:40:WPA2:home\nno:60::cafe\nno:99:WPA2:\nbroken\n\
                    no:30:OWE:owe\nno:70::cafe\n";
        let saved = [Saved { uuid: "1".into(), ssid: "home".into() }];
        let got = networks(points(text), &saved);
        let shown: Vec<_> = got.iter().map(|n| (n.ssid.as_str(), n.signal, n.secured, n.saved, n.active)).collect();
        assert_eq!(
            shown,
            [
                ("home", 40, true, true, true),
                ("strong", 90, true, false, false),
                ("cafe", 70, false, false, false),
                ("owe", 30, false, false, false),
            ]
        );
    }

    #[test]
    fn saved_connections_give_their_networks() {
        let text = "connection.uuid:a\n802-11-wireless.ssid:Home: 5G\n\nconnection.uuid:b\n802-11-wireless.ssid:cafe\n";
        let got = parse_saved(text);
        let saved = |uuid: &str, ssid: &str| Saved { uuid: uuid.into(), ssid: ssid.into() };
        assert_eq!(got, [saved("a", "Home: 5G"), saved("b", "cafe")]);
    }

    #[test]
    fn a_complaint_is_one_line_without_the_password() {
        let stderr =
            "Warning: x\nError: Connection activation failed: Secrets were required, but not provided.\nHint: y\n";
        let line = error_line(stderr, None);
        assert_eq!(line, "Connection activation failed: Secrets were required, but not provided");
        assert!(about_password(&line));
        assert_eq!(error_line("Error: bad hunter22 here.", Some("hunter22")), "bad … here");
        assert_eq!(error_line("\n", None), "nmcli failed");
        assert!(!about_password("NetworkManager is not running"));
    }
}
