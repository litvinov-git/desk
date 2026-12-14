//! The backend against a mock BlueZ on a bus of its own (`dbus-daemon --session`): nothing here reaches the machine's
//! bus, radios or programs.

use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Stdio},
    sync::atomic::{AtomicBool, Ordering},
};

use zbus::{ObjectServer, blocking::connection::Builder, object_server::SignalEmitter};

use super::*;

/// A bus daemon, stopped when dropped.
struct Bus {
    daemon: Child,
    address: String,
}

impl Bus {
    /// `None` where there is no `dbus-daemon`.
    fn start() -> Option<Self> {
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut address = String::new();
        BufReader::new(daemon.stdout.take()?).read_line(&mut address).ok()?;
        Some(Self { daemon, address: address.trim().to_string() })
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

/// What the mock was asked, in order.
#[derive(Default)]
struct Log {
    lines: Vec<String>,
    /// The path and the client of the registered agent.
    agent: Option<(String, String)>,
}

type Shown = Arc<Mutex<Log>>;

fn note(log: &Shown, line: impl Into<String>) {
    log.lock().unwrap().lines.push(line.into());
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
enum Bad {
    #[zbus(error)]
    ZBus(zbus::Error),
    AuthenticationFailed(String),
}

struct Manager(Shown);

#[zbus::interface(name = "org.bluez.AgentManager1")]
impl Manager {
    fn register_agent(&self, agent: ObjectPath<'_>, capability: String, #[zbus(header)] header: Header<'_>) {
        note(&self.0, format!("RegisterAgent {capability}"));
        let client = header.sender().unwrap().to_string();
        self.0.lock().unwrap().agent = Some((agent.to_string(), client));
    }

    fn request_default_agent(&self, _agent: ObjectPath<'_>) {
        note(&self.0, "RequestDefaultAgent");
    }

    fn unregister_agent(&self, _agent: ObjectPath<'_>) {
        note(&self.0, "UnregisterAgent");
    }
}

struct MockAdapter {
    log: Shown,
    powered: bool,
    discoverable: bool,
}

#[zbus::interface(name = "org.bluez.Adapter1")]
impl MockAdapter {
    #[zbus(property)]
    fn powered(&self) -> bool {
        self.powered
    }

    #[zbus(property)]
    fn set_powered(&mut self, powered: bool) {
        note(&self.log, format!("Powered {powered}"));
        self.powered = powered;
    }

    #[zbus(property)]
    fn discoverable(&self) -> bool {
        self.discoverable
    }

    #[zbus(property)]
    fn set_discoverable(&mut self, discoverable: bool) {
        note(&self.log, format!("Discoverable {discoverable}"));
        self.discoverable = discoverable;
    }

    #[zbus(property)]
    fn pairable(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn set_pairable(&mut self, _pairable: bool) {}

    fn start_discovery(&self) {
        note(&self.log, "StartDiscovery");
    }

    fn stop_discovery(&self) {
        note(&self.log, "StopDiscovery");
    }

    async fn remove_device(&self, device: ObjectPath<'_>, #[zbus(object_server)] server: &ObjectServer) {
        note(&self.log, format!("RemoveDevice {device}"));
        server.remove::<MockDevice, _>(&device).await.unwrap();
    }
}

/// How a mock device pairs.
#[derive(Clone, Copy)]
enum Way {
    Confirm,
    Pin,
    /// Shows a passkey and never finishes, as a keyboard nobody types on.
    Passkey,
}

struct MockDevice {
    log: Shown,
    way: Way,
    name: Option<String>,
    address: String,
    icon: String,
    /// Atomic, as `Pair` must not hold the device for itself: `CancelPairing` comes meanwhile.
    paired: AtomicBool,
    canceled: AtomicBool,
    trusted: bool,
    connected: bool,
}

#[zbus::interface(name = "org.bluez.Device1")]
impl MockDevice {
    #[zbus(property)]
    fn address(&self) -> String {
        self.address.clone()
    }

    #[zbus(property)]
    fn alias(&self) -> String {
        self.name.clone().unwrap_or_else(|| self.address.replace(':', "-"))
    }

    #[zbus(property)]
    fn icon(&self) -> String {
        self.icon.clone()
    }

    #[zbus(property)]
    fn paired(&self) -> bool {
        self.paired.load(Ordering::SeqCst)
    }

    #[zbus(property)]
    fn connected(&self) -> bool {
        self.connected
    }

    #[zbus(property)]
    fn trusted(&self) -> bool {
        self.trusted
    }

    #[zbus(property)]
    fn set_trusted(&mut self, trusted: bool) {
        note(&self.log, format!("Trusted {trusted}"));
        self.trusted = trusted;
    }

    fn cancel_pairing(&self) {
        note(&self.log, "CancelPairing");
        self.canceled.store(true, Ordering::SeqCst);
    }

    async fn pair(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &zbus::Connection,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> Result<(), Bad> {
        note(&self.log, "Pair");
        let (agent, client) = self.log.lock().unwrap().agent.clone().expect("no agent");
        assert_eq!(header.sender().unwrap().as_str(), client, "the agent is the pairing client's");
        let device = ObjectPath::try_from(header.path().unwrap().to_string()).unwrap();
        let failed = |e: zbus::Error| Bad::AuthenticationFailed(e.to_string());
        let ask = Some("org.bluez.Agent1");
        let to = Some(client.as_str());
        match self.way {
            Way::Confirm => {
                let body = (&device, 123456u32);
                bus.call_method(to, agent.as_str(), ask, "RequestConfirmation", &body).await.map_err(failed)?;
            }
            Way::Pin => {
                let reply = bus.call_method(to, agent.as_str(), ask, "RequestPinCode", &(&device,)).await;
                let pin: String = reply.map_err(failed)?.body().deserialize().map_err(failed)?;
                note(&self.log, format!("pin {pin}"));
            }
            Way::Passkey => {
                for entered in [0u16, 2] {
                    let body = (&device, 42u32, entered);
                    bus.call_method(to, agent.as_str(), ask, "DisplayPasskey", &body).await.map_err(failed)?;
                }
                // Waits to be called off, which arrives while this is still being answered.
                for _ in 0..500 {
                    if self.canceled.load(Ordering::SeqCst) {
                        return Err(Bad::AuthenticationFailed("canceled".into()));
                    }
                    async_io_sleep(Duration::from_millis(10)).await;
                }
                return Err(Bad::AuthenticationFailed("never canceled".into()));
            }
        }
        self.paired.store(true, Ordering::SeqCst);
        self.paired_changed(&emitter).await.unwrap();
        Ok(())
    }

    async fn connect(&mut self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        note(&self.log, "Connect");
        self.connected = true;
        self.connected_changed(&emitter).await.unwrap();
    }

    async fn disconnect(&mut self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        note(&self.log, "Disconnect");
        self.connected = false;
        self.connected_changed(&emitter).await.unwrap();
    }
}

/// A sleep that does not hold up the mock's other calls.
async fn async_io_sleep(time: Duration) {
    let (send, wake) = async_channel::bounded::<()>(1);
    std::thread::spawn(move || {
        std::thread::sleep(time);
        drop(send);
    });
    let _ = wake.recv().await;
}

struct Battery(u8);

#[zbus::interface(name = "org.bluez.Battery1")]
impl Battery {
    #[zbus(property)]
    fn percentage(&self) -> u8 {
        self.0
    }
}

const HCI: &str = "/org/bluez/hci0";

fn path(name: &str) -> String {
    format!("{HCI}/{name}")
}

/// The mock on `bus`: an adapter that is on, a saved speaker with a battery that is not connected, a new mouse, keyboard
/// and pad that pair each their way, and one nameless stranger.
fn mock(bus: &Bus, log: &Shown) -> Connection {
    let adapter = MockAdapter { log: log.clone(), powered: true, discoverable: false };
    let server = Builder::address(bus.address.as_str())
        .unwrap()
        .name(BLUEZ)
        .unwrap()
        .serve_at("/", zbus::fdo::ObjectManager)
        .unwrap()
        .serve_at("/org/bluez", Manager(log.clone()))
        .unwrap()
        .serve_at(HCI, adapter)
        .unwrap()
        .build()
        .unwrap();
    let devices = [
        ("speaker", Some("Speaker\u{202e}\n"), "audio-card", true, Way::Confirm),
        ("mouse", Some("Mouse"), "input-mouse", false, Way::Confirm),
        ("phone", Some("Old phone"), "phone", false, Way::Pin),
        ("keys", Some("Keys"), "input-keyboard", false, Way::Passkey),
        ("stranger", None, "", false, Way::Confirm),
    ];
    for (i, (id, name, icon, saved, way)) in devices.into_iter().enumerate() {
        let device = MockDevice {
            log: log.clone(),
            way,
            name: name.map(str::to_string),
            address: format!("00:11:22:33:44:{i:02}"),
            icon: icon.into(),
            paired: AtomicBool::new(saved),
            canceled: AtomicBool::new(false),
            trusted: saved,
            connected: false,
        };
        server.object_server().at(path(id), device).unwrap();
    }
    server.object_server().at(path("speaker"), Battery(70)).unwrap();
    server
}

fn machine(bus: &Bus, dir: &Path) -> Machine {
    Machine {
        bus: Some(bus.address.clone()),
        rfkill: dir.join("rfkill"),
        unblock: dir.join("unblock").to_string_lossy().into_owned(),
        glance: Duration::from_secs(30),
        scan: Duration::from_millis(300),
        visible: Duration::from_secs(30),
        auto: Some(dir.join("auto")),
    }
}

/// A directory for one test's fake switches and program, removed when dropped.
struct Scratch(PathBuf);

impl std::ops::Deref for Scratch {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn scratch(name: &str) -> Scratch {
    let dir = std::env::temp_dir().join(format!("hub-blu-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("rfkill")).unwrap();
    Scratch(dir)
}

/// Events until one for which `wanted` gives something.
fn wait<T>(backend: &Backend, mut wanted: impl FnMut(Event) -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let left = end.saturating_duration_since(Instant::now());
        let event = backend.got.recv_timeout(left).expect("the event did not come");
        if let Some(found) = wanted(event) {
            return found;
        }
    }
}

fn listed(backend: &Backend, mut wanted: impl FnMut(Adapter, bool, &[Device]) -> bool) -> Vec<Device> {
    wait(backend, |e| match e {
        Event::Listed { adapter, scanning, devices } if wanted(adapter, scanning, &devices) => Some(devices),
        _ => None,
    })
}

fn find<'a>(devices: &'a [Device], id: &str) -> Option<&'a Device> {
    devices.iter().find(|d| d.id == path(id))
}

fn asked(backend: &Backend) -> Question {
    wait(backend, |e| match e {
        Event::Ask(q) => Some(q),
        Event::Failed(e) => panic!("{e}"),
        _ => None,
    })
}

fn ended(backend: &Backend) {
    wait(backend, |e| match e {
        Event::Done => Some(()),
        Event::Failed(e) => panic!("{e}"),
        _ => None,
    });
}

fn until(log: &Shown, wanted: &str) {
    for _ in 0..500 {
        if log.lock().unwrap().lines.iter().any(|l| l == wanted) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("no {wanted}: {:?}", log.lock().unwrap().lines);
}

fn count(log: &Shown, wanted: &str) -> usize {
    log.lock().unwrap().lines.iter().filter(|l| *l == wanted).count()
}

#[test]
fn lists_scans_pairs_and_forgets() {
    let Some(bus) = Bus::start() else { return eprintln!("skipped: no dbus-daemon") };
    let (log, dir) = (Shown::default(), scratch("pair"));
    let _mock = mock(&bus, &log);
    let backend = Backend::new(machine(&bus, &dir), || {});

    let devices = listed(&backend, |a, scanning, _| a == Adapter::On && scanning);
    assert_eq!(devices.len(), 4, "the nameless stranger is left out");
    let speaker = find(&devices, "speaker").unwrap();
    assert_eq!((speaker.name.as_str(), speaker.battery, speaker.kind), ("Speaker", Some(70), Kind::Speaker));
    assert!(speaker.saved() && !speaker.connected);
    until(&log, "StartDiscovery");

    // Asked to confirm a number: yes pairs, trusts and connects.
    backend.ask(Act::Pair(path("mouse")));
    let question = asked(&backend);
    assert_eq!((question.name.as_str(), &question.asked), ("Mouse", &Asked::Confirm(123456)));
    backend.ask(Act::Answer { id: question.id, reply: Reply::Yes });
    ended(&backend);
    for line in ["StopDiscovery", "RegisterAgent KeyboardDisplay", "Pair", "Trusted true", "Connect"] {
        until(&log, line);
    }
    assert_eq!(count(&log, "RequestDefaultAgent"), 0);

    // A PIN that is refused: no failure to show, and nothing trusted.
    backend.ask(Act::Pair(path("phone")));
    let question = asked(&backend);
    assert_eq!(question.asked, Asked::Pin);
    backend.ask(Act::Answer { id: question.id, reply: Reply::No });
    ended(&backend);
    assert_eq!(count(&log, "Trusted true"), 1);
    // And one that is typed.
    backend.ask(Act::Pair(path("phone")));
    let question = asked(&backend);
    backend.ask(Act::Answer { id: question.id, reply: Reply::Pin("0000".into()) });
    ended(&backend);
    until(&log, "pin 0000");

    backend.ask(Act::Disconnect(path("mouse")));
    ended(&backend);
    backend.ask(Act::Trust(path("mouse"), false));
    until(&log, "Trusted false");
    backend.ask(Act::Forget(path("mouse")));
    ended(&backend);
    until(&log, &format!("RemoveDevice {}", path("mouse")));
}

#[test]
fn a_shown_passkey_follows_the_typing_and_the_tool_put_away_calls_it_off() {
    let Some(bus) = Bus::start() else { return eprintln!("skipped: no dbus-daemon") };
    let (log, dir) = (Shown::default(), scratch("passkey"));
    let _mock = mock(&bus, &log);
    let backend = Backend::new(machine(&bus, &dir), || {});
    listed(&backend, |a, _, _| a == Adapter::On);

    backend.ask(Act::Pair(path("keys")));
    let first = asked(&backend);
    assert_eq!(first.asked, Asked::Show { code: "000042".into(), typed: Some(0) });
    let second = asked(&backend);
    assert_eq!((second.id, second.asked), (first.id, Asked::Show { code: "000042".into(), typed: Some(2) }));

    // Someone else on the bus is not BlueZ.
    let (agent, client) = log.lock().unwrap().agent.clone().unwrap();
    let other = Builder::address(bus.address.as_str()).unwrap().build().unwrap();
    let body = (ObjectPath::try_from(path("keys")).unwrap(), 1u32);
    let refused = other
        .call_method(Some(client.as_str()), agent.as_str(), Some("org.bluez.Agent1"), "RequestConfirmation", &body)
        .unwrap_err();
    assert!(named(&refused, "Rejected"), "{refused}");

    drop(backend);
    until(&log, "CancelPairing");
    assert_eq!(count(&log, "Trusted true"), 0);
}

#[test]
fn a_soft_block_is_lifted_to_turn_the_adapter_on() {
    use std::os::unix::fs::PermissionsExt;
    let Some(bus) = Bus::start() else { return eprintln!("skipped: no dbus-daemon") };
    let (log, dir) = (Shown::default(), scratch("block"));
    let switch = dir.join("rfkill/rfkill0");
    fs::create_dir_all(&switch).unwrap();
    for (file, value) in [("type", "bluetooth"), ("soft", "1"), ("hard", "0")] {
        fs::write(switch.join(file), format!("{value}\n")).unwrap();
    }
    let program = dir.join("unblock");
    let script = format!("#!/bin/sh\n[ \"$1 $2\" = 'unblock bluetooth' ] && echo 0 > '{}/soft'\n", switch.display());
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let _mock = mock(&bus, &log);

    let backend = Backend::new(machine(&bus, &dir), || {});
    listed(&backend, |a, scanning, _| a == Adapter::Blocked { hard: false } && !scanning);
    backend.ask(Act::Power(true));
    // On, and the scan owed to opening starts.
    listed(&backend, |a, scanning, _| a == Adapter::On && scanning);
    ended(&backend);
    until(&log, "Powered true");
    backend.ask(Act::Power(false));
    listed(&backend, |a, scanning, _| a == Adapter::Off && !scanning);
    ended(&backend);
    until(&log, "StopDiscovery");
}

#[test]
fn a_scan_asked_for_ends_by_itself_and_none_starts_over_playing_sound() {
    let Some(bus) = Bus::start() else { return eprintln!("skipped: no dbus-daemon") };
    let (log, dir) = (Shown::default(), scratch("scan"));
    let server = mock(&bus, &log);
    server.object_server().interface::<_, MockDevice>(path("speaker")).unwrap().get_mut().connected = true;
    let backend = Backend::new(machine(&bus, &dir), || {});
    listed(&backend, |a, scanning, _| a == Adapter::On && !scanning);
    assert_eq!(count(&log, "StartDiscovery"), 0);
    backend.ask(Act::Scan(true));
    listed(&backend, |_, scanning, _| scanning);
    listed(&backend, |_, scanning, _| !scanning);
    until(&log, "StopDiscovery");
}

#[test]
fn without_bluez_it_says_so() {
    let Some(bus) = Bus::start() else { return eprintln!("skipped: no dbus-daemon") };
    let dir = scratch("none");
    let backend = Backend::new(machine(&bus, &dir), || {});
    listed(&backend, |a, scanning, devices| a == Adapter::NoService && !scanning && devices.is_empty());
}

#[test]
fn text_from_a_device_cannot_dress_up() {
    assert_eq!(clean("a\u{202e}b\nc\u{200b}"), "abc");
    assert_eq!(clean(&"x".repeat(300)).len(), NAME);
}

#[test]
fn closing_ends_the_thread_that_listens() {
    let Some(bus) = Bus::start() else { return eprintln!("skipped: no dbus-daemon") };
    let dir = scratch("close");
    let (send, heard) = mpsc::channel();
    let connection = connect(&machine(&bus, &dir), &send).unwrap();
    drop(send);
    connection.close().unwrap();
    // Only the listening thread still held the channel.
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        match heard.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok(_) => {}
            Err(err) => break assert_eq!(err, RecvTimeoutError::Disconnected),
        }
    }
}

/// Calls the registered agent about a device, as BlueZ does when the device is the one that begins; on a thread, as it
/// waits for the user.
fn unbidden(mock: &Connection, log: &Shown, id: &str) -> std::thread::JoinHandle<zbus::Result<()>> {
    let (agent, client) = log.lock().unwrap().agent.clone().unwrap();
    let (mock, device) = (mock.clone(), path(id));
    std::thread::spawn(move || {
        let body = (ObjectPath::try_from(device).unwrap(), 7u32);
        let ask = Some("org.bluez.Agent1");
        mock.call_method(Some(client.as_str()), agent.as_str(), ask, "RequestConfirmation", &body).map(drop)
    })
}

#[test]
fn a_device_that_begins_is_asked_about_only_while_this_machine_can_be_found() {
    let Some(bus) = Bus::start() else { return eprintln!("skipped: no dbus-daemon") };
    let (log, dir) = (Shown::default(), scratch("visible"));
    let mock = mock(&bus, &log);
    let backend = Backend::new(machine(&bus, &dir), || {});
    listed(&backend, |a, _, _| a == Adapter::On);

    let shown = |on| move |e| matches!(e, Event::Visible(v) if v == on).then_some(());
    backend.ask(Act::Visible(true));
    wait(&backend, shown(true));
    for line in ["RegisterAgent KeyboardDisplay", "RequestDefaultAgent", "Discoverable true"] {
        until(&log, line);
    }

    let call = unbidden(&mock, &log, "mouse");
    let question = asked(&backend);
    assert_eq!((question.name.as_str(), &question.asked), ("Mouse", &Asked::Confirm(7)));
    // One question at a time.
    let other = unbidden(&mock, &log, "phone").join().unwrap().unwrap_err();
    assert!(named(&other, "Rejected"), "{other}");
    backend.ask(Act::Answer { id: question.id, reply: Reply::Yes });
    call.join().unwrap().unwrap();
    assert_eq!(count(&log, "Trusted true"), 0, "not before it is paired");

    backend.ask(Act::Visible(false));
    wait(&backend, shown(false));
    for line in ["Discoverable false", "UnregisterAgent"] {
        until(&log, line);
    }
    let late = unbidden(&mock, &log, "phone").join().unwrap().unwrap_err();
    assert!(named(&late, "Rejected"), "{late}");
}

#[test]
fn a_chosen_device_is_connected_by_itself_unless_it_was_disconnected_here() {
    let Some(bus) = Bus::start() else { return eprintln!("skipped: no dbus-daemon") };
    let (log, dir) = (Shown::default(), scratch("auto"));
    let _mock = mock(&bus, &log);
    let machine_ = || machine(&bus, &dir);
    let backend = Backend::new(machine_(), || {});
    listed(&backend, |a, _, _| a == Adapter::On);

    auto::round(&machine_()).unwrap();
    assert_eq!(count(&log, "Connect"), 0, "none is chosen");

    backend.ask(Act::Auto(path("speaker"), true));
    let devices = listed(&backend, |_, _, d| find(d, "speaker").is_some_and(|d| d.auto));
    assert!(!find(&devices, "mouse").unwrap().auto);
    // Chosen but not paired: left alone.
    backend.ask(Act::Auto(path("mouse"), true));
    listed(&backend, |_, _, d| find(d, "mouse").is_some_and(|d| d.auto));
    auto::round(&machine_()).unwrap();
    until(&log, "Connect");
    assert_eq!(count(&log, "Connect"), 1);

    backend.ask(Act::Disconnect(path("speaker")));
    ended(&backend);
    auto::round(&machine_()).unwrap();
    assert_eq!(count(&log, "Connect"), 1, "disconnected here");

    backend.ask(Act::Forget(path("speaker")));
    ended(&backend);
    assert_eq!(auto::chosen(machine_().auto.as_deref()).into_iter().collect::<Vec<_>>(), ["mouse"]);
}
