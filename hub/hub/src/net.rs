//! The hub's network tool behind the screen: NetworkManager over D-Bus (`deskkit::networks` is what is shown).
//!
//! All of it takes a while, so it runs on a thread of its own, which does nothing until asked. While the tool is shown it
//! also reads again every few seconds. A password goes to NetworkManager inside the settings, over the system bus: never
//! into a program's arguments, and into no log.

use std::{
    collections::{HashMap, VecDeque},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    time::{Duration, Instant},
};

use deskkit::networks::{Connectivity, Device, Field, Ip, IpField, Kind, Overview, Profile, Saved, Target};
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

pub use deskkit::networks::{Act, Event, Network};

mod nm;
mod settings;

#[cfg(test)]
mod mock;
#[cfg(test)]
mod tests;

use nm::{Changes, Error, NONE, Nm, Result, Stored, active_state, device_state, device_type, security};
use settings::{Dict, EAP, SECURITY, WIFI};

/// The waits of the thread; the tests shorten them.
#[derive(Clone, Copy)]
struct Pace {
    /// Between two looks at what is being connected.
    tick: Duration,
    /// How long joining may take, and when asked to wait.
    wait: Duration,
    long_wait: Duration,
    /// How long a device may ask for a password before it is taken that nobody has it.
    grace: Duration,
    /// How long a scan may take.
    scan: Duration,
    /// Between two readings while nothing is asked.
    refresh: Duration,
}

const PACE: Pace = Pace {
    tick: Duration::from_millis(200),
    wait: Duration::from_secs(30),
    long_wait: Duration::from_secs(180),
    grace: Duration::from_secs(3),
    scan: Duration::from_secs(10),
    refresh: Duration::from_secs(4),
};

/// The thread, from the outside. Dropping it ends the thread once it is done with what it is doing.
pub struct Picker {
    ask: Sender<Act>,
    got: Receiver<Event>,
}

impl Picker {
    /// Starts the thread on the system bus. `wake` is called after each event.
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        Self::start(Nm::system, PACE, wake)
    }

    fn start(
        connect: impl FnOnce() -> Result<Nm> + Send + 'static,
        pace: Pace,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        let (ask, asked) = mpsc::channel();
        let (send, got) = mpsc::channel();
        std::thread::spawn(move || {
            let emit: Box<dyn Fn(Event)> = Box::new(move |event| {
                if send.send(event).is_ok() {
                    wake();
                }
            });
            match connect() {
                Ok(nm) => Worker { nm, emit, asked, pace, waiting: VecDeque::new(), told: None }.run(),
                Err(error) => emit(Event::Failed(error.0)),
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

/// An access point.
struct Point {
    path: OwnedObjectPath,
    ssid: Vec<u8>,
    strength: u8,
    frequency: u32,
    address: String,
    flags: u32,
    /// The WPA and RSN flags together.
    keys: u32,
    active: bool,
}

impl Point {
    fn name(&self) -> String {
        String::from_utf8_lossy(&self.ssid).into_owned()
    }

    /// What a connection to it is secured with, as `Field::KeyMgmt` says it.
    fn key_mgmt(&self) -> &'static str {
        let has = |flags| self.keys & flags != 0;
        if has(security::PSK) {
            "wpa-psk"
        } else if has(security::SAE) {
            "sae"
        } else if has(security::EAP_192) {
            "wpa-eap-suite-b-192"
        } else if has(security::EAP) {
            "wpa-eap"
        } else if has(security::OWE | security::OWE_TM) {
            "owe"
        } else if self.flags & security::PRIVACY != 0 {
            "wep"
        } else {
            ""
        }
    }

    /// Joining takes a password or more.
    fn secured(&self) -> bool {
        !matches!(self.key_mgmt(), "" | "owe")
    }
}

/// A device and, for Wi-Fi, what it sees.
struct Seen {
    path: OwnedObjectPath,
    name: String,
    kind: u32,
    state: u32,
    hw_address: String,
    active: Option<OwnedObjectPath>,
    ip4: Option<OwnedObjectPath>,
    ip6: Option<OwnedObjectPath>,
    points: Vec<Point>,
}

/// A connection in use.
struct Up {
    path: OwnedObjectPath,
    uuid: String,
    state: u32,
}

/// All that is read at one go.
struct Snapshot {
    wifi: bool,
    hardware: bool,
    networking: bool,
    connectivity: u32,
    stored: Vec<Stored>,
    devices: Vec<Seen>,
    up: Vec<Up>,
}

impl Snapshot {
    fn read(nm: &Nm) -> Result<Self> {
        let manager = nm.manager()?;
        let stored = nm.connections()?;
        let mut devices = Vec::new();
        for path in nm.devices()? {
            // A device may go away while they are read.
            let Ok(props) = nm.device(&path) else { continue };
            let kind = props.number("DeviceType");
            let mut points = Vec::new();
            if kind == device_type::WIFI {
                let active = nm.wireless(&path)?.path("ActiveAccessPoint");
                for point in nm.access_points(&path).unwrap_or_default() {
                    let Ok(p) = nm.access_point(&point) else { continue };
                    points.push(Point {
                        active: active.as_ref() == Some(&point),
                        ssid: p.bytes("Ssid"),
                        strength: p.byte("Strength"),
                        frequency: p.number("Frequency"),
                        address: p.text("HwAddress"),
                        flags: p.number("Flags"),
                        keys: p.number("WpaFlags") | p.number("RsnFlags"),
                        path: point,
                    });
                }
            }
            devices.push(Seen {
                name: props.text("Interface"),
                kind,
                state: props.number("State"),
                hw_address: props.text("HwAddress"),
                active: props.path("ActiveConnection"),
                ip4: props.path("Ip4Config"),
                ip6: props.path("Ip6Config"),
                points,
                path,
            });
        }
        let up = manager
            .paths("ActiveConnections")
            .into_iter()
            .filter_map(|path| {
                let props = nm.active(&path).ok()?;
                Some(Up { uuid: props.text("Uuid"), state: props.number("State"), path })
            })
            .collect();
        Ok(Self {
            wifi: manager.flag("WirelessEnabled"),
            hardware: manager.flag("WirelessHardwareEnabled"),
            networking: manager.flag("NetworkingEnabled"),
            connectivity: manager.number("Connectivity"),
            stored,
            devices,
            up,
        })
    }

    fn wifi_devices(&self) -> impl Iterator<Item = &Seen> {
        self.devices.iter().filter(|d| d.kind == device_type::WIFI)
    }

    /// The saved connections for a network, the one last used first.
    fn stored_for(&self, ssid: &str) -> Vec<&Stored> {
        let mut found: Vec<&Stored> = self
            .stored
            .iter()
            .filter(|s| s.kind() == WIFI && s.ssid().is_some_and(|b| String::from_utf8_lossy(&b) == ssid))
            .collect();
        found.sort_by_key(|s| std::cmp::Reverse((self.is_up(&s.uuid()), s.last_used())));
        found
    }

    fn by_uuid(&self, uuid: &str) -> Result<&Stored> {
        self.stored.iter().find(|s| s.uuid() == uuid).ok_or_else(|| Error("it is not saved any more".into()))
    }

    fn is_up(&self, uuid: &str) -> bool {
        self.up.iter().any(|u| u.uuid == uuid && u.state == active_state::ACTIVATED)
    }

    /// The device and the strongest access point to join a network with.
    fn point_for(&self, ssid: &str) -> Option<(&Seen, &Point)> {
        self.wifi_devices()
            .flat_map(|d| d.points.iter().map(move |p| (d, p)))
            .filter(|(_, p)| p.name() == ssid)
            .max_by_key(|(_, p)| (p.active, p.strength))
    }

    /// The networks: one for each name, the one in use first, then the strongest.
    fn networks(&self) -> Vec<Network> {
        let mut networks: Vec<Network> = Vec::new();
        for device in self.wifi_devices() {
            for point in device.points.iter().filter(|p| !p.ssid.is_empty()) {
                let ssid = point.name();
                let in_use = point.active && device.state == device_state::ACTIVATED;
                let at = networks.iter().position(|n| n.ssid == ssid).unwrap_or_else(|| {
                    let saved = !self.stored_for(&ssid).is_empty();
                    networks.push(Network { ssid, signal: 0, secured: false, saved, active: false });
                    networks.len() - 1
                });
                let network = &mut networks[at];
                network.secured |= point.secured();
                // The signal of the one in use, else the best.
                if in_use || !network.active && point.strength > network.signal {
                    network.signal = point.strength;
                }
                network.active |= in_use;
            }
        }
        networks.sort_by(|a, b| (b.active, b.signal).cmp(&(a.active, a.signal)).then_with(|| a.ssid.cmp(&b.ssid)));
        networks
    }

    fn overview(&self, nm: &Nm) -> Overview {
        let mut saved: Vec<Saved> = self
            .stored
            .iter()
            .filter(|s| s.kind() != "loopback")
            .map(|s| {
                let p = settings::profile(&s.settings);
                Saved {
                    uuid: s.uuid(),
                    name: s.id(),
                    kind: p.kind,
                    active: self.is_up(&s.uuid()),
                    autoconnect: p.get(&Field::Autoconnect) == "yes",
                }
            })
            .collect();
        saved.sort_by_key(|s| (!s.active, s.name.to_lowercase(), s.uuid.clone()));
        let shown = |d: &&Seen| {
            !matches!(d.kind, device_type::LOOPBACK | device_type::WIFI_P2P) && d.state != device_state::UNMANAGED
        };
        let mut devices: Vec<Device> = self
            .devices
            .iter()
            .filter(shown)
            .map(|d| {
                let in_use = d.active.as_ref().and_then(|path| self.up.iter().find(|u| &u.path == path));
                let connection = in_use.and_then(|u| Some((self.by_uuid(&u.uuid).ok()?.id(), u.uuid.clone())));
                Device {
                    name: d.name.clone(),
                    kind: match d.kind {
                        device_type::ETHERNET => Kind::Wired,
                        device_type::WIFI => Kind::Wifi,
                        device_type::WIREGUARD => Kind::WireGuard,
                        _ => Kind::Other,
                    },
                    state: state_words(d.state).into(),
                    connection,
                    connected: d.state == device_state::ACTIVATED,
                    address: d.ip4.as_ref().and_then(|path| addresses(nm, path, 4).into_iter().next()),
                }
            })
            .collect();
        devices.sort_by(|a, b| (!a.connected, &a.name).cmp(&(!b.connected, &b.name)));
        Overview {
            wifi: self.wifi,
            blocked: !self.hardware,
            networking: self.networking,
            connectivity: match self.connectivity {
                1 => Connectivity::Offline,
                2 => Connectivity::Portal,
                3 => Connectivity::Limited,
                4 => Connectivity::Online,
                _ => Connectivity::Unknown,
            },
            saved,
            devices,
        }
    }

    /// What there is to tell about a connection, or a network in reach that has none.
    fn details(&self, nm: &Nm, uuid: Option<&str>, ssid: Option<&str>) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        let mut tell = |name: &str, value: String| {
            if !value.is_empty() {
                out.push((name.to_string(), value));
            }
        };
        let up = self.up.iter().find(|u| Some(u.uuid.as_str()) == uuid);
        let device = up.and_then(|u| self.devices.iter().find(|d| d.active.as_ref() == Some(&u.path)));
        if let Some(d) = device {
            tell("Device", format!("{}, {}", d.name, state_words(d.state)));
        }
        let point = ssid.and_then(|ssid| self.point_for(ssid));
        if let Some((_, p)) = point {
            tell("Signal", format!("{}%", p.strength));
            tell("Frequency", frequency_words(p.frequency));
            tell("Access point", p.address.clone());
            let security = match p.key_mgmt() {
                "" => "none",
                "owe" => "enhanced open",
                "wep" => "WEP",
                "sae" => "WPA3 personal",
                "wpa-psk" if p.keys & security::SAE != 0 => "WPA2/WPA3 personal",
                "wpa-psk" => "WPA2 personal",
                _ => "enterprise (802.1X)",
            };
            tell("Security", security.into());
        }
        if let Some(d) = device {
            for (version, path) in [(4, &d.ip4), (6, &d.ip6)] {
                let Some(path) = path else { continue };
                tell(&format!("IPv{version} address"), addresses(nm, path, version).join(", "));
                let Ok(props) = nm.ip(path, version) else { continue };
                tell(&format!("IPv{version} gateway"), props.text("Gateway"));
                let servers: Vec<String> = props
                    .maps("NameserverData")
                    .iter()
                    .filter_map(|m| m.get("address")?.downcast_ref::<&str>().ok().map(str::to_string))
                    .collect();
                tell(&format!("IPv{version} DNS"), servers.join(", "));
            }
            tell("Hardware address", d.hw_address.clone());
        }
        out
    }
}

/// The addresses of an IP configuration, each with its prefix.
fn addresses(nm: &Nm, path: &str, version: u8) -> Vec<String> {
    let Ok(props) = nm.ip(path, version) else { return Vec::new() };
    let address = |m: &HashMap<String, OwnedValue>| {
        let text = m.get("address")?.downcast_ref::<&str>().ok()?;
        Some(format!("{text}/{}", m.get("prefix")?.downcast_ref::<u32>().ok()?))
    };
    props.maps("AddressData").iter().filter_map(address).collect()
}

fn state_words(state: u32) -> &'static str {
    match state {
        device_state::UNMANAGED => "unmanaged",
        device_state::UNAVAILABLE => "unavailable",
        device_state::DISCONNECTED => "disconnected",
        device_state::ACTIVATED => "connected",
        device_state::DEACTIVATING => "disconnecting",
        device_state::FAILED => "failed",
        31..100 => "connecting",
        _ => "unknown",
    }
}

fn frequency_words(mhz: u32) -> String {
    let (band, channel) = match mhz {
        2484 => ("2.4 GHz", 14),
        2412..2484 => ("2.4 GHz", (mhz - 2407) / 5),
        5000..5925 => ("5 GHz", (mhz - 5000) / 5),
        5925.. => ("6 GHz", (mhz - 5950) / 5),
        _ => return String::new(),
    };
    format!("{band}, channel {channel}")
}

/// Why NetworkManager gave a connection up, from the device's reason.
fn why(reason: u32) -> &'static str {
    match reason {
        4 | 5 => "the device could not be set up",
        7 => "a password is needed",
        8..=11 => "the network did not let the machine in",
        15..=17 => "no address was given (DHCP)",
        53 => "the network is out of reach",
        _ => "could not connect",
    }
}

/// How an activation ended.
enum Outcome {
    Up,
    /// A password is missing or wrong.
    NoPassword,
    Failed(String),
    Cancelled,
}

/// What is being joined.
struct Joining {
    active: OwnedObjectPath,
    device: Option<OwnedObjectPath>,
    /// The devices' changes since before it was asked for.
    changes: Changes,
}

struct Worker {
    nm: Nm,
    emit: Box<dyn Fn(Event)>,
    asked: Receiver<Act>,
    pace: Pace,
    /// What was asked while something else was being done.
    waiting: VecDeque<Act>,
    /// The lists as last told.
    told: Option<(Vec<Network>, Overview)>,
}

impl Worker {
    fn run(mut self) {
        loop {
            let act = match self.waiting.pop_front() {
                Some(act) => Ok(act),
                None => self.asked.recv_timeout(self.pace.refresh),
            };
            match act {
                Ok(act) => self.work(act),
                // Only once something was asked: an idle thread reads nothing.
                Err(RecvTimeoutError::Timeout) if self.told.is_some() => self.tell(false),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    }

    /// Reads and tells the lists; with `anyway` also when they are as last told.
    fn tell(&mut self, anyway: bool) {
        match Snapshot::read(&self.nm) {
            Ok(snapshot) => self.tell_of(&snapshot, false, anyway),
            Err(error) if anyway => (self.emit)(Event::Failed(error.0)),
            Err(_) => {}
        }
    }

    fn tell_of(&mut self, snapshot: &Snapshot, scanning: bool, anyway: bool) {
        let now = (snapshot.networks(), snapshot.overview(&self.nm));
        if anyway || self.told.as_ref() != Some(&now) {
            (self.emit)(Event::Overview(now.1.clone()));
            (self.emit)(Event::Listed { networks: now.0.clone(), scanning });
            self.told = Some(now);
        }
    }

    fn work(&mut self, act: Act) {
        match act {
            Act::Rescan => return self.scan(),
            Act::Cancel => return,
            _ => {}
        }
        let event = match self.carry_out(act) {
            Ok(event) => event,
            Err(error) => Some(Event::Failed(error.0)),
        };
        if let Some(event) = event {
            (self.emit)(event);
        }
        // How things are now.
        self.tell(true);
    }

    /// What is already known at once, then the result of a new scan.
    fn scan(&mut self) {
        let snapshot = match Snapshot::read(&self.nm) {
            Ok(snapshot) => snapshot,
            Err(error) => return (self.emit)(Event::Failed(error.0)),
        };
        let devices: Vec<OwnedObjectPath> = snapshot.wifi_devices().map(|d| d.path.clone()).collect();
        let scanning = snapshot.wifi && !devices.is_empty();
        self.tell_of(&snapshot, scanning, true);
        if !scanning {
            return;
        }
        let last = |nm: &Nm, device: &str| nm.wireless(device).ok().and_then(|w| w.number_i64("LastScan")).unwrap_or(0);
        let before: Vec<i64> = devices.iter().map(|d| last(&self.nm, d)).collect();
        for device in &devices {
            // Refused when one was asked for moments ago: the list is fresh then.
            if self.nm.request_scan(device).is_err() {
                return self.tell(true);
            }
        }
        let until = Instant::now() + self.pace.scan;
        while Instant::now() < until {
            // Anything asked for comes before waiting for a scan.
            match self.asked.recv_timeout(self.pace.tick) {
                Ok(act) => {
                    self.waiting.push_back(act);
                    break;
                }
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if devices.iter().zip(&before).all(|(d, &before)| last(&self.nm, d) != before) {
                break;
            }
        }
        self.tell(true);
    }

    fn carry_out(&mut self, act: Act) -> Result<Option<Event>> {
        let snapshot = Snapshot::read(&self.nm)?;
        Ok(Some(match act {
            Act::Connect { ssid, password } => {
                let password = password.map(deskkit::fields::Secret::new);
                self.join(&snapshot, &ssid, password, self.pace.wait)?
            }
            Act::Wait(ssid) => self.join(&snapshot, &ssid, None, self.pace.long_wait)?,
            Act::Disconnect(ssid) => {
                let mine = snapshot.stored_for(&ssid);
                let up = snapshot.up.iter().find(|u| mine.iter().any(|s| s.uuid() == u.uuid));
                match up {
                    Some(up) => self.nm.deactivate(&up.path)?,
                    None => {
                        let device = snapshot.point_for(&ssid).filter(|(_, p)| p.active);
                        let device = device.ok_or_else(|| Error(format!("not connected to {ssid}")))?.0;
                        self.nm.disconnect_device(&device.path)?;
                    }
                }
                Event::Done(ssid)
            }
            Act::Forget(ssid) => {
                let mine = snapshot.stored_for(&ssid);
                if mine.is_empty() {
                    return Err(Error(format!("{ssid} is not saved")));
                }
                for stored in mine {
                    self.nm.delete(&stored.path)?;
                }
                Event::Done(ssid)
            }
            Act::Up(uuid) => self.up(&snapshot, &uuid)?,
            Act::Down(uuid) => {
                let up = snapshot.up.iter().find(|u| u.uuid == uuid);
                self.nm.deactivate(&up.ok_or_else(|| Error("it is not connected".into()))?.path)?;
                Event::Done(uuid)
            }
            Act::Delete(uuid) => {
                self.nm.delete(&snapshot.by_uuid(&uuid)?.path)?;
                Event::Done(uuid)
            }
            Act::Edit(target) => Event::Edit(Box::new(self.profile(&snapshot, target)?)),
            Act::Save { profile, connect } => return self.save(&snapshot, &profile, connect),
            Act::Radio(on) => {
                self.nm.set_wireless(on)?;
                Event::Done("radio".into())
            }
            Act::Networking(on) => {
                self.nm.enable(on)?;
                Event::Done("networking".into())
            }
            Act::Device { name, up } => {
                let device = snapshot.devices.iter().find(|d| d.name == name);
                let device = device.ok_or_else(|| Error(format!("there is no {name}")))?;
                if up {
                    let changes = self.nm.changes()?;
                    let active = self.nm.activate(NONE, &device.path, NONE)?;
                    let joining = Joining { active, device: Some(device.path.clone()), changes };
                    match self.watch(joining, self.pace.wait) {
                        Outcome::Up | Outcome::Cancelled => Event::Done(name),
                        Outcome::NoPassword => Event::Failed(format!("{name}: a password is needed")),
                        Outcome::Failed(why) => Event::Failed(format!("{name}: {why}")),
                    }
                } else {
                    self.nm.disconnect_device(&device.path)?;
                    Event::Done(name)
                }
            }
            Act::Import(path) => {
                import(&path)?;
                Event::Done(path)
            }
            Act::Rescan | Act::Cancel => return Ok(None),
        }))
    }

    /// Joins a network: a saved one as it was saved, unless a `password` is given.
    fn join(
        &mut self,
        snapshot: &Snapshot,
        ssid: &str,
        password: Option<deskkit::fields::Secret>,
        wait: Duration,
    ) -> Result<Event> {
        let seen = snapshot.point_for(ssid);
        let device = seen.map(|s| s.0.path.clone()).or_else(|| snapshot.wifi_devices().next().map(|d| d.path.clone()));
        let device = device.ok_or_else(|| Error("there is no Wi-Fi device".into()))?;
        let point = seen.map_or_else(|| NONE.to_string(), |s| s.1.path.to_string());
        let ask = |rejected| Event::Password { ssid: ssid.to_string(), rejected };
        let had_password = password.is_some();

        let changes;
        let (active, made) = if let Some(stored) = snapshot.stored_for(ssid).first() {
            if let Some(password) = password {
                self.keep_password(stored, password)?;
            }
            changes = self.nm.changes()?;
            (self.nm.activate(&stored.path, &device, &point)?, None)
        } else {
            let (_, seen) = seen.ok_or_else(|| Error(format!("{ssid} is out of reach")))?;
            let key = seen.key_mgmt();
            if key.starts_with("wpa-eap") {
                return Ok(Event::Edit(Box::new(new_profile(seen))));
            }
            if seen.secured() && password.is_none() {
                return Ok(ask(false));
            }
            let mut profile = new_profile(seen);
            if let Some(password) = password {
                profile.set_secret(Field::Password, password);
            }
            let mut dict = Dict::new();
            // A password that will not do is asked for again.
            if settings::apply(&mut dict, &profile).is_err() {
                return Ok(ask(true));
            }
            changes = self.nm.changes()?;
            let (made, active) = self.nm.add_and_activate(&dict, &device, &point)?;
            (active, Some(made))
        };
        let joining = Joining { active, device: Some(device), changes };
        Ok(match self.watch(joining, wait) {
            Outcome::Up => Event::Done(ssid.to_string()),
            Outcome::NoPassword => {
                // With the wrong password in it: the next try starts afresh.
                if let Some(made) = made {
                    self.nm.delete(&made)?;
                }
                ask(had_password || !snapshot.stored_for(ssid).is_empty())
            }
            Outcome::Cancelled => {
                if let Some(made) = made {
                    self.nm.delete(&made)?;
                }
                Event::Done(ssid.to_string())
            }
            Outcome::Failed(error) => Event::Refused { ssid: ssid.to_string(), error },
        })
    }

    /// Writes a new password into a saved connection.
    fn keep_password(&self, stored: &Stored, password: deskkit::fields::Secret) -> Result<()> {
        let mut dict = self.with_secrets(stored)?;
        let mut profile = settings::profile(&dict);
        let enterprise = settings::text(&dict, SECURITY, "key-mgmt").is_some_and(|k| k.starts_with("wpa-eap"));
        let field = match enterprise {
            true if settings::texts(&dict, EAP, "eap").iter().any(|m| m == "tls") => Field::KeyPassword,
            true => Field::EapPassword,
            false => Field::Password,
        };
        profile.set_secret(field, password);
        settings::apply(&mut dict, &profile).map_err(|(_, why)| Error(why))?;
        self.nm.update(&stored.path, &dict)
    }

    /// The settings with the secrets in them: saving without them would drop them.
    fn with_secrets(&self, stored: &Stored) -> Result<Dict> {
        let mut dict = self.nm.settings(&stored.path)?;
        for setting in settings::WITH_SECRETS {
            if !dict.contains_key(setting) {
                continue;
            }
            let secrets = self.nm.secrets(&stored.path, setting);
            let secrets = secrets.map_err(|error| Error(format!("its secrets cannot be read: {error}")))?;
            settings::merge_secrets(&mut dict, setting, secrets);
        }
        Ok(dict)
    }

    /// Brings a saved connection up.
    fn up(&mut self, snapshot: &Snapshot, uuid: &str) -> Result<Event> {
        let stored = snapshot.by_uuid(uuid)?;
        let kind = settings::kind(&stored.kind());
        let ssid = stored.ssid().filter(|_| kind == Kind::Wifi).map(|b| String::from_utf8_lossy(&b).into_owned());
        let name = stored.id();
        let (mut device, mut object) = (NONE.to_string(), NONE.to_string());
        if let Some(ssid) = &ssid
            && let Some((seen, point)) = snapshot.point_for(ssid)
        {
            (device, object) = (seen.path.to_string(), point.path.to_string());
        }
        let changes = self.nm.changes()?;
        let active = self.nm.activate(&stored.path, &device, &object)?;
        // A device of its own shows it asking for a password; a VPN only fails.
        let device = OwnedObjectPath::try_from(device).ok().filter(|d| d.as_str() != NONE);
        Ok(match self.watch(Joining { active, device, changes }, self.pace.wait) {
            Outcome::Up | Outcome::Cancelled => Event::Done(uuid.to_string()),
            Outcome::NoPassword => match ssid {
                Some(ssid) => Event::Password { ssid, rejected: true },
                None => Event::Failed(format!("{name} needs a password: set it under Edit")),
            },
            Outcome::Failed(error) => match ssid {
                Some(ssid) => Event::Refused { ssid, error },
                None => Event::Failed(format!("{name}: {error}")),
            },
        })
    }

    /// Waits for an activation to succeed or fail, and takes it down unless it succeeded.
    fn watch(&mut self, mut joining: Joining, wait: Duration) -> Outcome {
        let outcome = self.wait_for(&mut joining, wait);
        if !matches!(outcome, Outcome::Up) {
            // Gone already where it failed by itself.
            let _ = self.nm.deactivate(&joining.active);
        }
        outcome
    }

    fn wait_for(&mut self, joining: &mut Joining, wait: Duration) -> Outcome {
        let until = Instant::now() + wait;
        let mut asking: Option<Instant> = None;
        let mut gone = false;
        // What the device last gave as a reason.
        let mut reason = 0;
        loop {
            for (device, why) in joining.changes.take() {
                if why != 0 && joining.device.as_ref().is_some_and(|d| d.as_str() == device) {
                    // No one had the secrets it asked for.
                    if why == 7 {
                        return Outcome::NoPassword;
                    }
                    reason = why;
                }
            }
            match self.nm.active(&joining.active).map(|a| a.number("State")) {
                Ok(active_state::ACTIVATED) => return Outcome::Up,
                Ok(active_state::DEACTIVATED) | Err(_) => break,
                Ok(_) => {}
            }
            let device = joining.device.as_ref().and_then(|d| self.nm.device(d).ok());
            if device.is_some_and(|d| d.number("State") == device_state::NEED_AUTH)
                && asking.get_or_insert_with(Instant::now).elapsed() >= self.pace.grace
            {
                return Outcome::NoPassword;
            }
            if Instant::now() >= until {
                return match asking {
                    Some(_) => Outcome::NoPassword,
                    None => Outcome::Failed("it took too long".into()),
                };
            }
            if gone {
                std::thread::sleep(self.pace.tick);
                continue;
            }
            match self.asked.recv_timeout(self.pace.tick) {
                Ok(Act::Cancel) => return Outcome::Cancelled,
                Ok(act) => self.waiting.push_back(act),
                // The tool was closed: what was asked is still done.
                Err(RecvTimeoutError::Disconnected) => gone = true,
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
        // The signals that came with the end.
        std::thread::sleep(self.pace.tick);
        for (device, why) in joining.changes.take() {
            if why != 0 && joining.device.as_ref().is_some_and(|d| d.as_str() == device) {
                reason = if reason == 7 { reason } else { why };
            }
        }
        if reason == 0 {
            reason = joining.device.as_ref().and_then(|d| self.nm.device(d).ok()).map_or(0, |d| d.state_reason());
        }
        if reason == 7 || asking.is_some() { Outcome::NoPassword } else { Outcome::Failed(why(reason).into()) }
    }

    fn profile(&self, snapshot: &Snapshot, target: Target) -> Result<Profile> {
        let (stored, ssid) = match target {
            Target::Saved(uuid) => {
                let stored = snapshot.by_uuid(&uuid)?;
                let ssid = stored.ssid().map(|b| String::from_utf8_lossy(&b).into_owned());
                (Some(stored), ssid)
            }
            Target::Network(ssid) => (snapshot.stored_for(&ssid).first().copied(), Some(ssid)),
        };
        let mut profile = match stored {
            Some(stored) => settings::profile(&stored.settings),
            None => {
                let ssid = ssid.as_deref().unwrap_or_default();
                let (_, point) = snapshot.point_for(ssid).ok_or_else(|| Error(format!("{ssid} is out of reach")))?;
                new_profile(point)
            }
        };
        let uuid = profile.uuid.clone();
        profile.details = snapshot.details(&self.nm, uuid.as_deref(), ssid.as_deref());
        Ok(profile)
    }

    /// Saves the settings of the form. Tells of it at once, and then of the connecting.
    fn save(&mut self, snapshot: &Snapshot, profile: &Profile, connect: bool) -> Result<Option<Event>> {
        let invalid = |(field, error): settings::Wrong| Ok(Some(Event::Invalid { field, error }));
        let uuid = match &profile.uuid {
            Some(uuid) => {
                let stored = snapshot.by_uuid(uuid)?;
                let mut dict = self.with_secrets(stored)?;
                if let Err(wrong) = settings::apply(&mut dict, profile) {
                    return invalid(wrong);
                }
                self.nm.update(&stored.path, &dict)?;
                uuid.clone()
            }
            None => {
                let mut dict = Dict::new();
                if let Err(wrong) = settings::apply(&mut dict, profile) {
                    return invalid(wrong);
                }
                let path = self.nm.add(&dict)?;
                let made = self.nm.settings(&path)?;
                settings::text(&made, "connection", "uuid").unwrap_or_default()
            }
        };
        (self.emit)(Event::Saved);
        if !connect {
            return Ok(Some(Event::Done(uuid)));
        }
        let snapshot = Snapshot::read(&self.nm)?;
        self.up(&snapshot, &uuid).map(Some)
    }
}

/// A connection to be made for a network in reach.
fn new_profile(point: &Point) -> Profile {
    let mut p = Profile::new(Kind::Wifi);
    p.set(Field::Ssid, point.name());
    p.set(Field::KeyMgmt, point.key_mgmt());
    p.load(Field::Ip(Ip::V4, IpField::Method), "auto");
    p
}

/// Takes a VPN's or WireGuard's settings from a file, which `nmcli` knows how to read. Only the file's path is on its
/// command line.
fn import(path: &str) -> Result<()> {
    let kind = match path.rsplit_once('.').map(|p| p.1) {
        Some("ovpn") => "openvpn",
        Some("conf") => "wireguard",
        _ => return Err(Error("give an .ovpn or a .conf file".into())),
    };
    if !path.starts_with('/') {
        return Err(Error("give the file's full path".into()));
    }
    let output = Command::new("nmcli")
        .args(["connection", "import", "type", kind, "file", path])
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .output()
        .map_err(|err| Error(format!("nmcli: {err}")))?;
    if output.status.success() {
        return Ok(());
    }
    // Its complaint can quote the file, keys and all: only that it failed is said.
    Err(Error(format!("nmcli could not import it (exit {})", output.status.code().unwrap_or(-1))))
}
