//! The daemon against a private session bus (`dbus-daemon` with a config of its own, nothing on the user's bus), with
//! its own runtime and config directories. Skipped, with a message, where `dbus-daemon` is not installed.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::{Child, Command as Process, Stdio},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

use notif_core::{
    CloseReason,
    client::Client,
    wire::{Command, Event, Info, ModeOp, Snapshot, Target, unbase64},
};
use zbus::{
    blocking::{Connection, MessageIterator, connection},
    zvariant::{Array, Structure, Value},
};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
static COUNT: AtomicUsize = AtomicUsize::new(0);

struct Rig {
    dir: PathBuf,
    address: String,
    bus: Child,
    daemon: Option<Child>,
    client: Connection,
    control: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        if let Some(d) = &mut self.daemon {
            let _ = d.kill();
            let _ = d.wait();
        }
        let _ = self.bus.kill();
        let _ = self.bus.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

impl Rig {
    /// A private bus and the daemon on it, with `config` as its notif.toml; `None` without `dbus-daemon`.
    fn start(config: &str) -> Option<Rig> {
        let mut rig = Rig::bus()?;
        rig.spawn_daemon(config);
        let control = rig.control.clone();
        wait_for("the control socket", || control.exists());
        Some(rig)
    }

    fn bus() -> Option<Rig> {
        let n = COUNT.fetch_add(1, Ordering::SeqCst);
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("n{}-{n}", std::process::id()));
        fs::create_dir_all(dir.join("cfg/desk")).unwrap();
        let socket = dir.join("bus");
        let config = dir.join("bus.conf");
        fs::write(
            &config,
            format!(
                r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig><type>session</type><listen>unix:path={}</listen><auth>EXTERNAL</auth>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy>
</busconfig>"#,
                socket.display()
            ),
        )
        .unwrap();
        let bus = match Process::new("dbus-daemon")
            .arg("--nofork")
            .arg(format!("--config-file={}", config.display()))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(err) => {
                eprintln!("skipped: no dbus-daemon ({err})");
                return None;
            }
        };
        wait_for("the bus", || socket.exists());
        let address = format!("unix:path={}", socket.display());
        let client = connection::Builder::address(address.as_str()).unwrap().build().unwrap();
        let control = dir.join("desk-notify-test.sock");
        Some(Rig { dir, address, bus, daemon: None, client, control })
    }

    fn command(&self) -> Process {
        let mut p = Process::new(env!("CARGO_BIN_EXE_desk-notify"));
        p.env_clear()
            .env("DBUS_SESSION_BUS_ADDRESS", &self.address)
            .env("XDG_RUNTIME_DIR", &self.dir)
            .env("XDG_CONFIG_HOME", self.dir.join("cfg"))
            .env("HOME", &self.dir)
            .env("WAYLAND_DISPLAY", "test")
            .stdin(Stdio::null());
        p
    }

    fn spawn_daemon(&mut self, config: &str) {
        fs::write(self.dir.join("cfg/desk/notif.toml"), config).unwrap();
        let log = fs::File::create(self.dir.join("log")).unwrap();
        self.daemon = Some(self.command().stderr(log).spawn().unwrap());
    }

    fn ctl(&self) -> Client {
        Client::connect(&self.control).unwrap()
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, command: Command) -> T {
        self.ctl().ask_as(command).unwrap()
    }

    fn list(&self) -> Vec<Info> {
        self.ask(Command::List)
    }

    fn history(&self) -> Vec<Info> {
        self.ask(Command::History)
    }

    fn notify(
        &self,
        app: &str,
        replaces: u32,
        summary: &str,
        actions: &[&str],
        hints: HashMap<&str, Value<'_>>,
        timeout: i32,
    ) -> u32 {
        let body = (app, replaces, "", summary, "<b>body</b>", actions.to_vec(), hints, timeout);
        let reply = self.client.call_method(Some(NAME), PATH, Some(NAME), "Notify", &body).unwrap();
        reply.body().deserialize::<u32>().unwrap()
    }

    fn simple(&self, summary: &str) -> u32 {
        self.notify("test", 0, summary, &[], HashMap::new(), -1)
    }

    /// The signals of the interface, as `(name, id, reason or key)`, from a connection of their own.
    fn signals(&self) -> Receiver<(String, u32, String)> {
        let conn = connection::Builder::address(self.address.as_str()).unwrap().build().unwrap();
        let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).interface(NAME).unwrap().build();
        let messages = MessageIterator::for_match_rule(rule, &conn, None).unwrap();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _keep = conn;
            for message in messages {
                let Ok(message) = message else { break };
                let header = message.header();
                let name = header.member().map(|m| m.to_string()).unwrap_or_default();
                let sent = match name.as_str() {
                    "NotificationClosed" => {
                        message.body().deserialize::<(u32, u32)>().map(|(i, r)| (name, i, r.to_string()))
                    }
                    "ActionInvoked" => message.body().deserialize::<(u32, String)>().map(|(i, k)| (name, i, k)),
                    _ => continue,
                };
                if let Ok(sent) = sent {
                    let _ = tx.send(sent);
                }
            }
        });
        // The match rule is registered before this returns.
        rx
    }
}

fn next(rx: &Receiver<(String, u32, String)>) -> (String, u32, String) {
    rx.recv_timeout(Duration::from_secs(5)).expect("a signal")
}

macro_rules! rig {
    ($config:expr) => {
        match Rig::start($config) {
            Some(rig) => rig,
            None => return,
        }
    };
}

#[test]
fn the_service_answers_the_standard_calls() {
    let rig = rig!("");
    let info = rig.client.call_method(Some(NAME), PATH, Some(NAME), "GetServerInformation", &()).unwrap();
    let (name, vendor, _version, spec): (String, String, String, String) = info.body().deserialize().unwrap();
    assert_eq!((name.as_str(), vendor.as_str(), spec.as_str()), ("desk-notify", "desk", "1.2"));
    let caps = rig.client.call_method(Some(NAME), PATH, Some(NAME), "GetCapabilities", &()).unwrap();
    let caps: Vec<String> = caps.body().deserialize().unwrap();
    for wanted in ["actions", "body", "body-markup", "icon-static", "persistence"] {
        assert!(caps.iter().any(|c| c == wanted), "{wanted}");
    }
    assert_eq!(rig.simple("one"), 1);
    assert_eq!(rig.simple("two"), 2);
    let list = rig.list();
    assert_eq!(
        list.iter().map(|i| (i.id, i.summary.as_str(), i.visible)).collect::<Vec<_>>(),
        [(2, "two", true), (1, "one", true)]
    );
    assert_eq!(list[0].body, "<b>body</b>");
}

#[test]
fn replacing_keeps_the_id_and_sends_no_close() {
    let rig = rig!("");
    let signals = rig.signals();
    let a = rig.simple("first");
    assert_eq!(rig.notify("test", a, "second", &[], HashMap::new(), -1), a);
    let mut hints = HashMap::new();
    hints.insert("x-canonical-private-synchronous", Value::from("volume"));
    let v = rig.notify("osd", 0, "30", &[], hints.clone(), -1);
    assert_eq!(rig.notify("osd", 0, "40", &[], hints, -1), v);
    let list = rig.list();
    assert_eq!(list.iter().map(|i| i.summary.as_str()).collect::<Vec<_>>(), ["40", "second"]);
    assert!(signals.recv_timeout(Duration::from_millis(200)).is_err());
}

#[test]
fn expiry_closes_with_reason_1_and_never_means_never() {
    let rig = rig!("");
    let signals = rig.signals();
    let short = rig.notify("test", 0, "short", &[], HashMap::new(), 300);
    let never = rig.notify("test", 0, "never", &[], HashMap::new(), 0);
    assert_eq!(next(&signals), ("NotificationClosed".into(), short, "1".into()));
    let h = rig.history();
    assert_eq!((h[0].id, h[0].reason), (short, Some(CloseReason::Expired)));
    assert_eq!(rig.list().iter().map(|i| i.id).collect::<Vec<_>>(), [never]);
}

#[test]
fn a_ui_card_is_not_a_notification() {
    let rig = rig!("");
    let level = notif_core::wire::Level { kind: notif_core::wire::LevelKind::Volume, percent: 40, muted: false };
    let _: serde_json::Value = rig.ask(Command::Ui(notif_core::wire::Ui::Level(level)));
    assert!(rig.list().is_empty());
    assert!(rig.history().is_empty());
}

#[test]
fn dismissing_and_closing_say_why() {
    let rig = rig!("");
    let signals = rig.signals();
    let a = rig.simple("a");
    let b = rig.simple("b");
    let c = rig.simple("c");
    let closed: Vec<u32> = rig.ask(Command::Dismiss { target: Target::Id(a) });
    assert_eq!(closed, [a]);
    assert_eq!(next(&signals), ("NotificationClosed".into(), a, "2".into()));
    rig.client.call_method(Some(NAME), PATH, Some(NAME), "CloseNotification", &(b,)).unwrap();
    assert_eq!(next(&signals), ("NotificationClosed".into(), b, "3".into()));
    let error = rig.client.call_method(Some(NAME), PATH, Some(NAME), "CloseNotification", &(b,));
    assert!(error.is_err());
    let _: Vec<u32> = rig.ask(Command::Dismiss { target: Target::Latest });
    assert_eq!(next(&signals), ("NotificationClosed".into(), c, "2".into()));
    assert!(rig.list().is_empty());
    assert_eq!(rig.history().len(), 3);
    let unread: serde_json::Value = rig.ask(Command::ClearHistory);
    assert!(unread.is_null());
    assert!(rig.history().is_empty());
}

#[test]
fn actions_are_invoked_with_the_signal_then_dismissed() {
    let rig = rig!("");
    let signals = rig.signals();
    let id = rig.notify("test", 0, "act", &["default", "Open", "reply", "Reply"], HashMap::new(), -1);
    let info = &rig.list()[0];
    assert_eq!(info.actions.len(), 2);
    let _: u32 = rig.ask(Command::Invoke { notification: None, action: None });
    assert_eq!(next(&signals), ("ActionInvoked".into(), id, "default".into()));
    assert_eq!(next(&signals), ("NotificationClosed".into(), id, "2".into()));
    let again = rig.ctl().ask(Command::Invoke { notification: Some(id), action: None });
    assert!(again.is_err());
}

#[test]
fn rules_and_urgency() {
    let rig = rig!(
        r#"
        default-timeout = 400
        [[rule]]
        match = { urgency = "critical" }
        default-timeout = 0
        [[rule]]
        match = { app-name = "spam" }
        ignore = true
        [[rule]]
        match = { app-name = "tmp" }
        history = false
        "#
    );
    let spam = rig.notify("spam", 0, "buy", &[], HashMap::new(), -1);
    assert!(spam > 0);
    assert!(rig.list().is_empty());
    let mut critical = HashMap::new();
    critical.insert("urgency", Value::from(2u8));
    let crit = rig.notify("test", 0, "crit", &[], critical, -1);
    let tmp = rig.notify("tmp", 0, "tmp", &[], HashMap::new(), -1);
    let normal = rig.simple("normal");
    wait_for("the expiry", || rig.list().iter().all(|i| i.id == crit));
    let history: Vec<u32> = rig.history().iter().map(|i| i.id).collect();
    assert_eq!(history, [normal]);
    assert!(!history.contains(&tmp));
    assert_eq!(rig.list()[0].urgency, notif_core::Urgency::Critical);
}

#[test]
fn do_not_disturb_hides_without_losing() {
    let rig = rig!("");
    let modes: Vec<String> = rig.ask(Command::Mode { op: ModeOp::Toggle("do-not-disturb".into()) });
    assert_eq!(modes, ["default", "do-not-disturb"]);
    let a = rig.simple("quiet");
    let list = rig.list();
    assert_eq!((list[0].id, list[0].visible, list[0].read), (a, false, false));
    let _: Vec<String> = rig.ask(Command::Mode { op: ModeOp::Remove("do-not-disturb".into()) });
    assert!(rig.list()[0].visible);
    let all: usize = rig.ask(Command::MarkRead { notification: None });
    assert_eq!(all, 1);
    assert!(rig.list()[0].read);
}

#[test]
fn the_subscribe_stream_tells_everything() {
    let rig = rig!("");
    let (snapshot, mut events) = rig.ctl().subscribe().unwrap();
    assert_eq!(snapshot, Snapshot { active: vec![], history: vec![], modes: vec!["default".into()] });
    // Events are read on a thread, so that a missing one fails the test and does not hang it.
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        while let Some(Ok(event)) = events.next() {
            if tx.send(event).is_err() {
                break;
            }
        }
    });
    let next = |what: &str| -> Event {
        loop {
            let event = rx.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| panic!("no event: {what}"));
            // The list of what is shown is checked in its own test.
            if !matches!(event, Event::Shown { .. }) {
                return event;
            }
        }
    };
    let a = rig.simple("one");
    assert!(
        matches!(next("added"), Event::Added { notification } if notification.id == a && notification.summary == "one")
    );
    rig.notify("test", a, "two", &[], HashMap::new(), -1);
    assert!(matches!(next("replaced"), Event::Replaced { notification } if notification.summary == "two"));
    let _: Vec<String> = rig.ask(Command::Mode { op: ModeOp::Add("work".into()) });
    assert_eq!(next("mode"), Event::Mode { modes: vec!["default".into(), "work".into()] });
    let _: Vec<u32> = rig.ask(Command::Dismiss { target: Target::All });
    assert_eq!(next("closed"), Event::Closed { id: a, reason: CloseReason::Dismissed });
    let n: usize = rig.ask(Command::MarkRead { notification: None });
    assert_eq!(n, 0);
    let _: u32 = rig.ask(Command::Restore { notification: None });
    assert!(matches!(next("restored"), Event::Added { notification } if notification.id == a));
    let _: serde_json::Value = rig.ask(Command::Reload);
    assert_eq!(next("reload"), Event::Reloaded);
    let _: serde_json::Value = rig.ask(Command::ClearHistory);
    // The history was already empty: no event, and the next one is the next change.
    let b = rig.simple("three");
    assert!(matches!(next("added"), Event::Added { notification } if notification.id == b));
}

#[test]
fn shown_events_follow_max_visible() {
    let rig = rig!("max-visible = 1");
    let (_, mut events) = rig.ctl().subscribe().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        while let Some(Ok(event)) = events.next() {
            let _ = tx.send(event);
        }
    });
    let a = rig.simple("a");
    let b = rig.simple("b");
    let mut shown = Vec::new();
    while shown.len() < 2 {
        if let Event::Shown { ids, waiting } = rx.recv_timeout(Duration::from_secs(5)).unwrap() {
            shown.push((ids, waiting));
        }
    }
    assert_eq!(shown, [(vec![a], 0), (vec![b], 1)]);
}

#[test]
fn a_reload_with_a_broken_file_keeps_the_old_one() {
    let rig = rig!("max-visible = 1");
    fs::write(rig.dir.join("cfg/desk/notif.toml"), "max-visible = [").unwrap();
    let refused = rig.ctl().ask(Command::Reload);
    assert!(refused.is_err());
    rig.simple("a");
    rig.simple("b");
    assert_eq!(rig.list().iter().filter(|i| i.visible).count(), 1);
    fs::write(rig.dir.join("cfg/desk/notif.toml"), "max-visible = 2").unwrap();
    let _: serde_json::Value = rig.ask(Command::Reload);
    assert_eq!(rig.list().iter().filter(|i| i.visible).count(), 2);
}

#[test]
fn images_arrive_decoded() {
    let rig = rig!("");
    let pixels = Array::from(vec![10u8, 20, 30, 255, 40, 50, 60, 128]);
    let image = Structure::from((2i32, 1i32, 8i32, true, 8i32, 4i32, pixels));
    let mut hints = HashMap::new();
    hints.insert("image-data", Value::Structure(image));
    let id = rig.notify("test", 0, "pic", &[], hints, -1);
    assert!(rig.list()[0].has_image);
    let data: notif_core::wire::ImageData = rig.ask(Command::Image { notification: id });
    assert_eq!((data.width, data.height), (2, 1));
    assert_eq!(unbase64(&data.rgba).unwrap(), [10, 20, 30, 255, 40, 50, 60, 128]);
    assert!(rig.ctl().ask(Command::Image { notification: id + 1 }).is_err());
}

#[test]
fn garbage_on_the_socket_does_not_hurt() {
    use std::io::{Read, Write};
    let rig = rig!("");
    let mut stream = std::os::unix::net::UnixStream::connect(&rig.control).unwrap();
    stream.write_all(b"not json\n{\"id\":4,\"cmd\":\"nope\"}\n").unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let mut buf = [0u8; 512];
    let n = stream.read(&mut buf).unwrap();
    let text = String::from_utf8_lossy(&buf[..n]).to_string();
    assert!(text.contains("bad-json"), "{text}");
    let mut long = std::os::unix::net::UnixStream::connect(&rig.control).unwrap();
    let _ = long.write_all(&vec![b'x'; 200_000]);
    assert_eq!(rig.simple("still works"), 1);
    let mode = fs::metadata(&rig.control).unwrap();
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(mode.permissions().mode() & 0o777, 0o600);
}

#[test]
fn another_owner_of_the_name_is_not_replaced_and_a_second_daemon_is_refused() {
    let Some(mut rig) = Rig::bus() else { return };
    // Somebody else's daemon.
    let other = connection::Builder::address(rig.address.as_str()).unwrap().name(NAME).unwrap().build().unwrap();
    fs::write(rig.dir.join("cfg/desk/notif.toml"), "").unwrap();
    let out = rig.command().stderr(Stdio::piped()).output().unwrap();
    assert!(!out.status.success());
    let message = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(message.contains("owned by another notification daemon"), "{message}");
    assert!(!rig.control.exists());
    drop(other);
    // Free now: it starts, and a second one is refused while the first runs.
    rig.spawn_daemon("");
    let control = rig.control.clone();
    wait_for("the socket", || control.exists());
    let second = rig.command().stderr(Stdio::piped()).output().unwrap();
    assert!(!second.status.success());
    assert!(rig.ctl().ask(Command::Ping).is_ok());
}

#[test]
fn a_bad_config_stops_the_start_with_a_message() {
    let Some(rig) = Rig::bus() else { return };
    fs::write(rig.dir.join("cfg/desk/notif.toml"), "colour = 1").unwrap();
    let out = rig.command().stderr(Stdio::piped()).output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("notif.toml"));
}

#[test]
fn notify_send_works_when_it_is_there() {
    let rig = rig!("");
    let sent = Process::new("notify-send")
        .env("DBUS_SESSION_BUS_ADDRESS", &rig.address)
        .args(["-a", "sender", "-u", "critical", "-c", "mail", "Hello", "a <i>body</i>"])
        .status();
    let Ok(status) = sent else {
        eprintln!("skipped: no notify-send");
        return;
    };
    assert!(status.success());
    let list = rig.list();
    assert_eq!((list[0].app_name.as_str(), list[0].summary.as_str()), ("sender", "Hello"));
    assert_eq!(list[0].urgency, notif_core::Urgency::Critical);
    assert_eq!(list[0].category.as_deref(), Some("mail"));
}

#[test]
fn it_sleeps_when_idle() {
    let rig = rig!("");
    rig.simple("x");
    let pid = rig.daemon.as_ref().unwrap().id();
    let ticks = |pid: u32| -> u64 {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
        let after = &stat[stat.rfind(')').unwrap() + 2..];
        let f: Vec<&str> = after.split(' ').collect();
        f[11].parse::<u64>().unwrap() + f[12].parse::<u64>().unwrap()
    };
    thread::sleep(Duration::from_millis(300));
    let before = ticks(pid);
    thread::sleep(Duration::from_millis(1500));
    // The notification expires at 5 s: nothing happens in between, so no CPU is used (at 100 ticks a second).
    assert!(ticks(pid) - before <= 1, "idle daemon used {} ticks", ticks(pid) - before);
}
