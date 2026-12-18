//! The source against the real `desk-notify` on a private session bus (nothing on the user's bus, a runtime directory of
//! its own). It needs the daemon built next to the test (`just hub::check` builds it) and `dbus-daemon`; without them
//! the test says so and passes.

use std::{
    collections::HashMap,
    path::Path,
    process::{Child, Command as Process, Stdio},
    sync::atomic::AtomicI64,
};

use zbus::{
    blocking::{Connection, connection},
    zvariant::{Array, Structure, Value},
};

use super::{
    tests::{COUNT, until},
    *,
};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

struct Rig {
    dir: PathBuf,
    address: String,
    bus: Child,
    daemon: Option<Child>,
    binary: PathBuf,
    client: Connection,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.kill();
        let _ = self.bus.kill();
        let _ = self.bus.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The daemon built beside the test binary (`target/<profile>/desk-notify`, up from wherever the test binary is), or the one
/// `HUB_TEST_DESK_NOTIFY` names.
fn binary() -> Option<PathBuf> {
    let named = std::env::var_os("HUB_TEST_DESK_NOTIFY").map(PathBuf::from);
    // Up from the test binary to the directory that has it: `target/release`.
    let exe = std::env::current_exe().ok()?;
    let beside = exe.ancestors().skip(1).map(|dir| dir.join("desk-notify"));
    named.into_iter().chain(beside).find(|p| p.is_file())
}

impl Rig {
    fn start() -> Option<Rig> {
        let Some(binary) = binary() else {
            eprintln!("skipped: no desk-notify built beside the tests (`cargo build -p desk-notify`)");
            return None;
        };
        let n = COUNT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("hub-real-{}-{n}", std::process::id()));
        std::fs::create_dir_all(dir.join("cfg/desk")).unwrap();
        std::fs::write(dir.join("cfg/desk/notif.toml"), "default-timeout = 0\n").unwrap();
        let socket = dir.join("bus");
        let config = dir.join("bus.conf");
        std::fs::write(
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
        let end = Instant::now() + Duration::from_secs(10);
        while !socket.exists() {
            assert!(Instant::now() < end, "the bus did not start");
            std::thread::sleep(Duration::from_millis(10));
        }
        let address = format!("unix:path={}", socket.display());
        let client = connection::Builder::address(address.as_str()).unwrap().build().unwrap();
        Some(Rig { dir, address, bus, daemon: None, binary, client })
    }

    fn control(&self) -> PathBuf {
        wire::socket_path(&self.dir, "test".as_ref())
    }

    fn spawn(&mut self) {
        let log = std::fs::File::create(self.dir.join("log")).unwrap();
        let child = Process::new(&self.binary)
            .env_clear()
            .env("DBUS_SESSION_BUS_ADDRESS", &self.address)
            .env("XDG_RUNTIME_DIR", &self.dir)
            .env("XDG_CONFIG_HOME", self.dir.join("cfg"))
            .env("HOME", &self.dir)
            .env("WAYLAND_DISPLAY", "test")
            .stdin(Stdio::null())
            .stderr(log)
            .spawn()
            .unwrap();
        self.daemon = Some(child);
    }

    /// Kills the daemon the way a crash does: its socket file stays.
    fn kill(&mut self) {
        if let Some(mut d) = self.daemon.take() {
            let _ = d.kill();
            let _ = d.wait();
        }
    }

    fn notify(&self, summary: &str, actions: &[&str], hints: HashMap<&str, Value<'_>>) -> u32 {
        let body = ("real", 0u32, "", summary, "<b>body</b>", actions.to_vec(), hints, -1i32);
        let reply = self.client.call_method(Some(NAME), PATH, Some(NAME), "Notify", &body).unwrap();
        reply.body().deserialize::<u32>().unwrap()
    }
}

fn ids(event: Event) -> Vec<u64> {
    match event {
        Event::Listed { items, .. } => items.iter().map(|n| n.id).collect(),
        Event::Off(_) => Vec::new(),
    }
}

/// The ids listed, in order of the number: the order within a second is the daemon's to say, and a test is quicker.
fn set(event: &Event) -> Vec<u64> {
    let mut ids = ids(event.clone());
    ids.sort_unstable();
    ids
}

fn item(event: &Event, id: u64) -> Option<&Notification> {
    match event {
        Event::Listed { items, .. } => items.iter().find(|n| n.id == id),
        Event::Off(_) => None,
    }
}

#[test]
fn the_center_follows_the_real_daemon() {
    let Some(mut rig) = Rig::start() else { return };
    let now = Arc::new(AtomicI64::new(base::now()));
    let mut source = tests::live(&rig.control(), &now);
    // No daemon yet: no service.
    assert!(matches!(until(&mut source, |_| true), Event::Off(_)));

    rig.spawn();
    until(&mut source, |e| matches!(e, Event::Listed { items, .. } if items.is_empty()));

    let pixels = Array::from(vec![200u8, 30, 30, 255, 30, 200, 30, 255]);
    let image = Structure::from((2i32, 1i32, 8i32, true, 8i32, 4i32, pixels));
    let mut hints = HashMap::new();
    hints.insert("image-data", Value::Structure(image));
    hints.insert("urgency", Value::U8(2));
    let first = u64::from(rig.notify("with actions", &["default", "Open", "reply", "Reply", "mute", "Mute"], hints));
    let second = u64::from(rig.notify("plain", &[], HashMap::new()));
    let third = u64::from(rig.notify("another", &["default", "Open"], HashMap::new()));

    let event = until(&mut source, |e| ids(e.clone()) == [third, second, first]);
    let n = item(&event, first).unwrap();
    assert_eq!((n.app.as_str(), n.body.as_str(), n.unread), ("real", "body", true));
    assert_eq!(n.urgency, card::Urgency::Critical);
    assert_eq!(n.actions.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["reply", "mute"]);
    assert_eq!(n.group, "Today");
    // The picture comes after the list, small, once asked for.
    let event = match n.image {
        Some(_) => event,
        None => until(&mut source, |e| item(e, first).is_some_and(|n| n.image.is_some())),
    };
    assert_eq!(item(&event, first).unwrap().image.as_ref().unwrap().pixels.pixels().len(), 2);

    // Read.
    source.ask(Act::Read(second));
    let event = until(&mut source, |e| item(e, second).is_some_and(|n| !n.unread));
    assert!(item(&event, first).unwrap().unread);

    // An action runs and closes it: it stays listed, read, as history, and offers no more actions.
    source.ask(Act::Invoke { id: first, action: "reply".into() });
    let event = until(&mut source, |e| item(e, first).is_some_and(|n| !n.unread && n.actions.is_empty()));
    assert_eq!(set(&event), [first, second, third]);

    // Open: its default action, which closes it too.
    source.ask(Act::Open(third));
    until(&mut source, |e| item(e, third).is_some_and(|n| !n.unread && n.actions.is_empty()));

    // Dismiss removes it from the list for good, active or closed.
    source.ask(Act::Dismiss(first));
    until(&mut source, |e| set(e) == [second, third]);
    let fourth = u64::from(rig.notify("fourth", &[], HashMap::new()));
    until(&mut source, |e| set(e) == [second, third, fourth]);
    source.ask(Act::Dismiss(fourth));
    let event = until(&mut source, |e| set(e) == [second, third]);
    assert!(item(&event, fourth).is_none());

    // Do not disturb, on and off.
    source.ask(Act::Dnd(true));
    until(&mut source, |e| matches!(e, Event::Listed { dnd: true, .. }));
    source.ask(Act::Dnd(false));
    until(&mut source, |e| matches!(e, Event::Listed { dnd: false, .. }));

    // Clear all.
    let fifth = u64::from(rig.notify("fifth", &[], HashMap::new()));
    until(&mut source, |e| set(e) == [second, third, fifth]);
    source.ask(Act::Clear);
    until(&mut source, |e| ids(e.clone()).is_empty() && matches!(e, Event::Listed { .. }));

    // The daemon dies (its socket stays): no service. A new one is found, with its own, empty list.
    let sixth = u64::from(rig.notify("before the crash", &[], HashMap::new()));
    until(&mut source, |e| ids(e.clone()) == [sixth]);
    rig.kill();
    until(&mut source, |e| matches!(e, Event::Off(_)));
    rig.spawn();
    until(&mut source, |e| matches!(e, Event::Listed { items, .. } if items.is_empty()));
    let seventh = u64::from(rig.notify("after", &[], HashMap::new()));
    until(&mut source, |e| ids(e.clone()) == [seventh]);

    // The column is turned off: the connection goes and nothing is polled; on again, it connects anew.
    source.wanted(false);
    assert!(matches!(until(&mut source, |_| true), Event::Off(_)));
    source.wanted(true);
    until(&mut source, |e| ids(e.clone()) == [seventh]);
}

#[test]
fn the_path_of_a_directory_without_the_daemon_is_not_an_error() {
    // A runtime directory where no daemon has ever run: the source waits quietly.
    let dir = std::env::temp_dir().join(format!("hub-real-empty-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let now = Arc::new(AtomicI64::new(base::now()));
    let mut source = tests::live(&Path::new(&dir).join("desk-notify-none.sock"), &now);
    assert!(matches!(until(&mut source, |_| true), Event::Off(_)));
    std::thread::sleep(Duration::from_millis(200));
    assert!(source.poll().is_none());
    drop(source);
    let _ = std::fs::remove_dir_all(dir);
}
