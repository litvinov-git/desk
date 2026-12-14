//! A stand-in NetworkManager on a bus of its own (a `dbus-daemon` the test starts), with a few networks, one Wi-Fi and
//! one wired device and the saved connections. It behaves as the real one does where the tool depends on it: secrets
//! are not among the settings, an update without them drops them, and a wrong password leaves the device asking.

use std::{
    collections::HashMap,
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, MutexGuard},
};

use zbus::{
    blocking::{Connection, connection},
    fdo, interface,
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value},
};

use super::{
    nm::{ROOT, SERVICE, SETTINGS, security},
    settings::{Dict, EAP, SECURITY, WIFI, bytes, owned, set, text},
};

/// The password every secured network of the stand-in takes.
pub const RIGHT: &str = "correcthorse";
const SLOTS: usize = 8;

/// The networks in reach: name, security flags, strength. `slow` never finishes connecting; `quick` refuses any password
/// at once, as NetworkManager does when no one can be asked for another.
pub const POINTS: [(&str, u32, u8); 6] = [
    ("home", security::PSK, 80),
    ("cafe", 0, 60),
    ("lab", security::PSK, 50),
    ("uni", security::EAP, 40),
    ("slow", 0, 20),
    ("quick", security::PSK, 10),
];

#[derive(Default)]
pub struct Saved {
    pub settings: Dict,
    pub secrets: Dict,
}

struct Active {
    connection: usize,
    state: u32,
}

#[derive(Default)]
pub struct World {
    pub connections: Vec<Option<Saved>>,
    active: Vec<Active>,
    wireless: bool,
    device_state: u32,
    device_reason: u32,
    device_active: Option<usize>,
    /// The access point in use.
    point: Option<usize>,
    scans: i64,
}

impl World {
    pub fn saved(&self) -> impl Iterator<Item = &Saved> {
        self.connections.iter().flatten()
    }

    pub fn find(&self, id: &str) -> Option<&Saved> {
        self.saved().find(|s| text(&s.settings, "connection", "id").as_deref() == Some(id))
    }

    pub fn wireless(&self) -> bool {
        self.wireless
    }

    /// Takes settings in as NetworkManager does: the secrets apart, and only the ones given.
    pub fn split(&mut self, at: usize, mut settings: Dict) {
        let mut secrets = Dict::new();
        for (setting, key) in [
            (SECURITY, "psk"),
            (SECURITY, "wep-key0"),
            (EAP, "password"),
            (EAP, "private-key-password"),
            ("vpn", "secrets"),
            ("wireguard", "private-key"),
        ] {
            if let Some(value) = settings.get_mut(setting).and_then(|s| s.remove(key)) {
                secrets.entry(setting.to_string()).or_default().insert(key.to_string(), value);
            }
        }
        if text(&settings, "connection", "uuid").is_none() {
            set(&mut settings, "connection", "uuid", format!("uuid-{at}"));
        }
        self.connections[at] = Some(Saved { settings, secrets });
    }

    fn add(&mut self, settings: Dict) -> fdo::Result<usize> {
        let at = self.connections.iter().position(Option::is_none);
        let at = at.ok_or_else(|| fdo::Error::LimitsExceeded("too many".into()))?;
        self.split(at, settings);
        Ok(at)
    }

    fn activate(&mut self, connection: usize) -> fdo::Result<usize> {
        let saved = self.connections.get(connection).and_then(Option::as_ref);
        let saved = saved.ok_or_else(|| fdo::Error::UnknownObject("no such connection".into()))?;
        let ssid = bytes(&saved.settings, WIFI, "ssid").map(|b| String::from_utf8_lossy(&b).into_owned());
        let point = POINTS.iter().position(|p| Some(p.0) == ssid.as_deref());
        let needs = point.is_some_and(|p| POINTS[p].1 != 0);
        let password = text(&saved.secrets, SECURITY, "psk").or_else(|| text(&saved.secrets, EAP, "password"));
        let (state, device, reason) = if ssid.as_deref() == Some("quick") {
            (4, 30, 0)
        } else if ssid.as_deref() == Some("slow") {
            (1, 50, 0)
        } else if needs && password.as_deref() != Some(RIGHT) {
            (1, 60, 7)
        } else {
            (2, 100, 0)
        };
        for old in &mut self.active {
            old.state = 4;
        }
        let at = self.active.len();
        self.active.push(Active { connection, state });
        (self.device_state, self.device_reason, self.device_active, self.point) = (device, reason, Some(at), point);
        Ok(at)
    }

    fn deactivate(&mut self, at: usize) {
        if let Some(active) = self.active.get_mut(at) {
            active.state = 4;
        }
        if self.device_active == Some(at) {
            (self.device_state, self.device_active, self.point) = (30, None, None);
        }
    }

    fn actives(&self) -> Vec<OwnedObjectPath> {
        let live = self.active.iter().enumerate().filter(|a| a.1.state != 4);
        live.map(|(i, _)| active_path(i)).collect()
    }
}

type Shared = Arc<Mutex<World>>;

fn path(text: impl Into<String>) -> OwnedObjectPath {
    OwnedObjectPath::try_from(text.into()).expect("an object path")
}

fn connection_path(at: usize) -> OwnedObjectPath {
    path(format!("{SETTINGS}/{at}"))
}

fn active_path(at: usize) -> OwnedObjectPath {
    path(format!("{ROOT}/ActiveConnection/{at}"))
}

fn device_path(at: usize) -> OwnedObjectPath {
    path(format!("{ROOT}/Devices/{at}"))
}

fn point_path(at: usize) -> OwnedObjectPath {
    path(format!("{ROOT}/AccessPoint/{at}"))
}

fn none() -> OwnedObjectPath {
    path("/")
}

/// The number an object's path ends in.
fn index(path: &ObjectPath<'_>) -> fdo::Result<usize> {
    let last = path.as_str().rsplit('/').next().and_then(|n| n.parse().ok());
    last.ok_or_else(|| fdo::Error::InvalidArgs("no such object".into()))
}

struct Manager(Shared);

impl Manager {
    /// What `quick` says on its way down.
    async fn refuse(&self, bus: &zbus::Connection, active: usize) -> fdo::Result<()> {
        let quick = {
            let world = self.0.lock().unwrap();
            let connection = world.active[active].connection;
            let saved = world.connections[connection].as_ref().unwrap();
            bytes(&saved.settings, WIFI, "ssid").as_deref() == Some(b"quick")
        };
        if quick {
            let device = "org.freedesktop.NetworkManager.Device";
            bus.emit_signal(None::<()>, device_path(1), device, "StateChanged", &(120u32, 60u32, 7u32)).await?;
        }
        Ok(())
    }
}

#[interface(name = "org.freedesktop.NetworkManager")]
impl Manager {
    fn get_devices(&self) -> Vec<OwnedObjectPath> {
        vec![device_path(1), device_path(2)]
    }

    async fn activate_connection(
        &self,
        connection: ObjectPath<'_>,
        _device: ObjectPath<'_>,
        _object: ObjectPath<'_>,
        #[zbus(connection)] bus: &zbus::Connection,
    ) -> fdo::Result<OwnedObjectPath> {
        let at = index(&connection)?;
        let active = self.0.lock().unwrap().activate(at)?;
        self.refuse(bus, active).await?;
        Ok(active_path(active))
    }

    async fn add_and_activate_connection(
        &self,
        mut settings: Dict,
        _device: ObjectPath<'_>,
        object: ObjectPath<'_>,
        #[zbus(connection)] bus: &zbus::Connection,
    ) -> fdo::Result<(OwnedObjectPath, OwnedObjectPath)> {
        // NetworkManager fills in what the access point says.
        let point = POINTS[index(&object)?];
        set(&mut settings, "connection", "id", point.0.to_string());
        set(&mut settings, "connection", "type", WIFI.to_string());
        set(&mut settings, WIFI, "ssid", point.0.as_bytes().to_vec());
        let (at, active) = {
            let mut world = self.0.lock().unwrap();
            let at = world.add(settings)?;
            (at, world.activate(at)?)
        };
        self.refuse(bus, active).await?;
        Ok((connection_path(at), active_path(active)))
    }

    fn deactivate_connection(&self, active: ObjectPath<'_>) -> fdo::Result<()> {
        self.0.lock().unwrap().deactivate(index(&active)?);
        Ok(())
    }

    fn enable(&self, _on: bool) {}

    #[zbus(property)]
    fn wireless_enabled(&self) -> bool {
        self.0.lock().unwrap().wireless
    }

    #[zbus(property)]
    fn set_wireless_enabled(&self, on: bool) {
        self.0.lock().unwrap().wireless = on;
    }

    #[zbus(property)]
    fn wireless_hardware_enabled(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn networking_enabled(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn connectivity(&self) -> u32 {
        4
    }

    #[zbus(property)]
    fn active_connections(&self) -> Vec<OwnedObjectPath> {
        self.0.lock().unwrap().actives()
    }
}

struct Settings(Shared);

#[interface(name = "org.freedesktop.NetworkManager.Settings")]
impl Settings {
    fn list_connections(&self) -> Vec<OwnedObjectPath> {
        let world = self.0.lock().unwrap();
        let there = world.connections.iter().enumerate().filter(|c| c.1.is_some());
        there.map(|(i, _)| connection_path(i)).collect()
    }

    fn add_connection(&self, settings: Dict) -> fdo::Result<OwnedObjectPath> {
        self.0.lock().unwrap().add(settings).map(connection_path)
    }
}

struct One(Shared, usize);

impl One {
    fn saved(&self) -> fdo::Result<MutexGuard<'_, World>> {
        let world = self.0.lock().unwrap();
        match world.connections[self.1] {
            Some(_) => Ok(world),
            None => Err(fdo::Error::UnknownObject("deleted".into())),
        }
    }
}

fn copy(dict: &Dict) -> Dict {
    let entry = |(k, v): (&String, &OwnedValue)| (k.clone(), v.try_clone().unwrap());
    dict.iter().map(|(name, s)| (name.clone(), s.iter().map(entry).collect())).collect()
}

#[interface(name = "org.freedesktop.NetworkManager.Settings.Connection")]
impl One {
    fn get_settings(&self) -> fdo::Result<Dict> {
        Ok(copy(&self.saved()?.connections[self.1].as_ref().unwrap().settings))
    }

    fn get_secrets(&self, setting: String) -> fdo::Result<Dict> {
        let world = self.saved()?;
        let mut secrets = copy(&world.connections[self.1].as_ref().unwrap().secrets);
        secrets.retain(|name, _| *name == setting);
        Ok(secrets)
    }

    fn update(&self, settings: Dict) -> fdo::Result<()> {
        self.saved()?.split(self.1, settings);
        Ok(())
    }

    fn delete(&self) -> fdo::Result<()> {
        self.saved()?.connections[self.1] = None;
        Ok(())
    }
}

struct Device(Shared, usize);

impl Device {
    fn wifi<T>(&self, of_wifi: impl FnOnce(&World) -> T, of_wired: T) -> T {
        if self.1 == 1 { of_wifi(&self.0.lock().unwrap()) } else { of_wired }
    }
}

#[interface(name = "org.freedesktop.NetworkManager.Device")]
impl Device {
    fn disconnect(&self) {
        let mut world = self.0.lock().unwrap();
        if let Some(at) = world.device_active {
            world.deactivate(at);
        }
    }

    #[zbus(property)]
    fn interface(&self) -> String {
        if self.1 == 1 { "wlan0".into() } else { "enp1s0".into() }
    }

    #[zbus(property)]
    fn device_type(&self) -> u32 {
        if self.1 == 1 { 2 } else { 1 }
    }

    #[zbus(property)]
    fn state(&self) -> u32 {
        self.wifi(|w| w.device_state, 20)
    }

    #[zbus(property)]
    fn state_reason(&self) -> (u32, u32) {
        self.wifi(|w| (w.device_state, w.device_reason), (20, 0))
    }

    #[zbus(property)]
    fn hw_address(&self) -> String {
        "02:00:00:00:00:01".into()
    }

    #[zbus(property)]
    fn active_connection(&self) -> OwnedObjectPath {
        self.wifi(|w| w.device_active.map_or_else(none, active_path), none())
    }

    #[zbus(property)]
    fn ip4_config(&self) -> OwnedObjectPath {
        let up = self.wifi(|w| w.device_state == 100, false);
        if up { path(format!("{ROOT}/IP4Config/1")) } else { none() }
    }

    #[zbus(property)]
    fn ip6_config(&self) -> OwnedObjectPath {
        none()
    }
}

struct Wireless(Shared);

#[interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
impl Wireless {
    fn get_all_access_points(&self) -> Vec<OwnedObjectPath> {
        if self.0.lock().unwrap().wireless { (0..POINTS.len()).map(point_path).collect() } else { Vec::new() }
    }

    fn request_scan(&self, _options: HashMap<String, OwnedValue>) {
        self.0.lock().unwrap().scans += 1;
    }

    #[zbus(property)]
    fn last_scan(&self) -> i64 {
        self.0.lock().unwrap().scans
    }

    #[zbus(property)]
    fn active_access_point(&self) -> OwnedObjectPath {
        let world = self.0.lock().unwrap();
        world.point.filter(|_| world.device_state == 100).map_or_else(none, point_path)
    }
}

struct Point(usize);

#[interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
impl Point {
    #[zbus(property)]
    fn ssid(&self) -> Vec<u8> {
        POINTS[self.0].0.as_bytes().to_vec()
    }

    #[zbus(property)]
    fn strength(&self) -> u8 {
        POINTS[self.0].2
    }

    #[zbus(property)]
    fn frequency(&self) -> u32 {
        5180
    }

    #[zbus(property)]
    fn hw_address(&self) -> String {
        format!("02:00:00:00:01:{:02}", self.0)
    }

    #[zbus(property)]
    fn flags(&self) -> u32 {
        u32::from(POINTS[self.0].1 != 0)
    }

    #[zbus(property)]
    fn wpa_flags(&self) -> u32 {
        0
    }

    #[zbus(property)]
    fn rsn_flags(&self) -> u32 {
        POINTS[self.0].1
    }
}

struct InUse(Shared, usize);

impl InUse {
    fn get<T>(&self, of: impl FnOnce(&World, &Active) -> T) -> fdo::Result<T> {
        let world = self.0.lock().unwrap();
        let active = world.active.get(self.1).filter(|a| a.state != 4);
        let active = active.ok_or_else(|| fdo::Error::UnknownObject("gone".into()))?;
        Ok(of(&world, active))
    }
}

#[interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
impl InUse {
    #[zbus(property)]
    fn state(&self) -> fdo::Result<u32> {
        self.get(|_, a| a.state)
    }

    #[zbus(property)]
    fn uuid(&self) -> fdo::Result<String> {
        self.get(|w, a| {
            let saved = w.connections[a.connection].as_ref();
            saved.and_then(|s| text(&s.settings, "connection", "uuid")).unwrap_or_default()
        })
    }
}

struct Ip4;

#[interface(name = "org.freedesktop.NetworkManager.IP4Config")]
impl Ip4 {
    #[zbus(property)]
    fn address_data(&self) -> Vec<HashMap<String, OwnedValue>> {
        let pairs = [("address".to_string(), owned("192.168.1.23".to_string())), ("prefix".to_string(), owned(24u32))];
        vec![HashMap::from(pairs)]
    }

    #[zbus(property)]
    fn gateway(&self) -> String {
        "192.168.1.1".into()
    }

    #[zbus(property)]
    fn nameserver_data(&self) -> Vec<HashMap<String, Value<'_>>> {
        vec![HashMap::from([("address".to_string(), Value::from("192.168.1.1"))])]
    }
}

/// The bus and the service on it; both end with this.
pub struct Mock {
    pub world: Shared,
    pub address: String,
    _service: Connection,
    daemon: Child,
}

impl Drop for Mock {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

impl Mock {
    /// With "home" saved, its password right, and nothing connected.
    pub fn start() -> Self {
        let dir = std::env::temp_dir();
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .arg(format!("--address=unix:tmpdir={}", dir.display()))
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("dbus-daemon, for a bus of the test's own");
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().unwrap()).read_line(&mut address).unwrap();
        let address = address.trim().to_string();

        let mut world = World { wireless: true, device_state: 30, ..Default::default() };
        world.connections = (0..SLOTS).map(|_| None).collect();
        let mut home = Dict::new();
        set(&mut home, "connection", "id", "home".to_string());
        set(&mut home, "connection", "type", WIFI.to_string());
        set(&mut home, "connection", "permissions", vec!["user:me:".to_string()]);
        set(&mut home, WIFI, "ssid", b"home".to_vec());
        set(&mut home, SECURITY, "key-mgmt", "wpa-psk".to_string());
        set(&mut home, SECURITY, "psk", RIGHT.to_string());
        world.split(0, home);
        let world = Arc::new(Mutex::new(world));

        let mut builder = connection::Builder::address(address.as_str())
            .unwrap()
            .name(SERVICE)
            .unwrap()
            .serve_at(ROOT, Manager(world.clone()))
            .unwrap()
            .serve_at(SETTINGS, Settings(world.clone()))
            .unwrap()
            .serve_at(device_path(1), Device(world.clone(), 1))
            .unwrap()
            .serve_at(device_path(1), Wireless(world.clone()))
            .unwrap()
            .serve_at(device_path(2), Device(world.clone(), 2))
            .unwrap()
            .serve_at(format!("{ROOT}/IP4Config/1"), Ip4)
            .unwrap();
        for i in 0..SLOTS {
            builder = builder.serve_at(connection_path(i), One(world.clone(), i)).unwrap();
            builder = builder.serve_at(active_path(i), InUse(world.clone(), i)).unwrap();
        }
        for i in 0..POINTS.len() {
            builder = builder.serve_at(point_path(i), Point(i)).unwrap();
        }
        let service = builder.build().unwrap();
        Self { world, address, _service: service, daemon }
    }
}
