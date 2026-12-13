//! The machine's links and levels (`deskkit::system::Status`): Wi-Fi from the kernel (nl80211), Bluetooth from the
//! kernel and BlueZ, the volume from PipeWire or PulseAudio's command line tools, the screen's brightness from sysfs.
//! Anything a machine does not have, or that does not answer, is left out.
//!
//! Some of this may take a while (a D-Bus call, a program to run), so it is read on its own thread, when asked.

use std::{
    collections::HashMap,
    fs,
    path::Path,
    process::Command,
    sync::mpsc::{self, Receiver, SyncSender},
    time::Duration,
};

use deskkit::system::{Bluetooth, Device, DeviceKind, Status, Volume};
use zbus::{
    blocking::{Connection, Proxy, connection},
    proxy::MethodFlags,
    zvariant::{OwnedObjectPath, OwnedValue},
};

mod wifi;

/// How long BlueZ may take to answer.
const BUS_TIMEOUT: Duration = Duration::from_secs(2);

/// The reading thread, from the outside.
pub struct Watch {
    ask: SyncSender<()>,
    got: Receiver<Status>,
}

impl Watch {
    /// Starts the thread. `wake` is called when what it read differs from the time before.
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let (ask, asked) = mpsc::sync_channel(1);
        let (send, got) = mpsc::channel();
        std::thread::spawn(move || {
            let mut bus = None;
            let mut last = Status::default();
            while asked.recv().is_ok() {
                let status = read(&mut bus);
                if status != last {
                    last = status.clone();
                    if send.send(status).is_err() {
                        break;
                    }
                    wake();
                }
            }
        });
        Self { ask, got }
    }

    /// Asks for a reading; one already asked for is enough.
    pub fn ask(&self) {
        let _ = self.ask.try_send(());
    }

    /// The newest reading that has not been taken.
    pub fn take(&self) -> Option<Status> {
        self.got.try_iter().last()
    }
}

fn read(bus: &mut Option<Connection>) -> Status {
    Status {
        wifi: wifi::read(),
        bluetooth: bluetooth(bus),
        output: volume("@DEFAULT_AUDIO_SINK@", "@DEFAULT_SINK@", "sink"),
        input: volume("@DEFAULT_AUDIO_SOURCE@", "@DEFAULT_SOURCE@", "source"),
        brightness: brightness(Path::new("/sys/class/backlight")),
    }
}

/// Whether the radios of this kind (`wlan`, `bluetooth`) are blocked, by a switch or by software.
fn blocked(kind: &str) -> bool {
    let switches = fs::read_dir("/sys/class/rfkill").into_iter().flatten().flatten();
    let mut found = switches
        .filter(|s| fs::read_to_string(s.path().join("type")).is_ok_and(|t| t.trim() == kind))
        .map(|s| ["soft", "hard"].iter().any(|f| fs::read_to_string(s.path().join(f)).is_ok_and(|v| v.trim() == "1")))
        .peekable();
    found.peek().is_some() && found.all(|b| b)
}

fn brightness(dir: &Path) -> Option<f32> {
    let device = fs::read_dir(dir).ok()?.flatten().next()?.path();
    let number = |name: &str| fs::read_to_string(device.join(name)).ok()?.trim().parse::<f32>().ok();
    let max = number("max_brightness").filter(|&m| m > 0.0)?;
    Some((number("brightness")? / max).clamp(0.0, 1.0))
}

/// The output of a program that succeeded, in the C locale.
fn run(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).env("LC_ALL", "C").output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The default device's volume: `wpctl` (PipeWire) where there is one, else `pactl`.
fn volume(wpctl: &str, pactl: &str, kind: &str) -> Option<Volume> {
    if let Some(text) = run("wpctl", &["get-volume", wpctl]) {
        return parse_wpctl(&text);
    }
    let level = parse_pactl(&run("pactl", &[&format!("get-{kind}-volume"), pactl])?)?;
    let muted = run("pactl", &[&format!("get-{kind}-mute"), pactl])?.contains("yes");
    Some(Volume { level, muted })
}

/// `Volume: 0.74` or `Volume: 0.74 [MUTED]`.
fn parse_wpctl(text: &str) -> Option<Volume> {
    let level = text.strip_prefix("Volume:")?.split_whitespace().next()?.parse().ok()?;
    Some(Volume { level, muted: text.contains("[MUTED]") })
}

/// The first percentage of `Volume: front-left: 48497 /  74% / ...`.
fn parse_pactl(text: &str) -> Option<f32> {
    let before = text.split('%').next().filter(|_| text.contains('%'))?;
    before.rsplit(|c: char| !c.is_ascii_digit()).next()?.parse::<f32>().ok().map(|p| p / 100.0)
}

type Objects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>;

/// BlueZ's objects, without starting it where it is not running.
fn bluez(bus: &mut Option<Connection>) -> Option<Objects> {
    if bus.is_none() {
        *bus = connection::Builder::system().ok()?.method_timeout(BUS_TIMEOUT).build().ok();
    }
    let proxy = Proxy::new(bus.as_ref()?, "org.bluez", "/", "org.freedesktop.DBus.ObjectManager").ok()?;
    proxy.call_with_flags("GetManagedObjects", MethodFlags::NoAutoStart.into(), &()).ok().flatten()
}

/// `None` on a machine without an adapter.
fn bluetooth(bus: &mut Option<Connection>) -> Option<Bluetooth> {
    fs::read_dir("/sys/class/bluetooth").ok()?.next()?.ok()?;
    let mut found = Bluetooth { on: !blocked("bluetooth"), devices: Vec::new() };
    let Some(objects) = bluez(bus) else { return Some(found) };
    let mut powered = false;
    for interfaces in objects.values() {
        if let Some(adapter) = interfaces.get("org.bluez.Adapter1") {
            powered |= adapter.get("Powered").is_some_and(|v| v.downcast_ref::<bool>().is_ok_and(|p| p));
        }
        let Some(device) = interfaces.get("org.bluez.Device1") else { continue };
        if !device.get("Connected").is_some_and(|v| v.downcast_ref::<bool>().is_ok_and(|c| c)) {
            continue;
        }
        let name = device.get("Alias").and_then(|v| v.downcast_ref::<&str>().ok()).unwrap_or("Device");
        let battery = interfaces
            .get("org.bluez.Battery1")
            .and_then(|b| b.get("Percentage"))
            .and_then(|v| v.downcast_ref::<u8>().ok());
        let icon = device.get("Icon").and_then(|v| v.downcast_ref::<&str>().ok()).unwrap_or_default();
        found.devices.push(Device { name: name.to_string(), battery, kind: DeviceKind::from_icon(icon) });
    }
    found.on &= powered;
    found.devices.sort();
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volumes_are_read() {
        assert_eq!(parse_wpctl("Volume: 0.74\n"), Some(Volume { level: 0.74, muted: false }));
        assert_eq!(parse_wpctl("Volume: 1.10 [MUTED]\n"), Some(Volume { level: 1.1, muted: true }));
        assert_eq!(parse_pactl("Volume: front-left: 48497 /  74% / -7.85 dB\n"), Some(0.74));
        assert_eq!(parse_pactl("nothing"), None);
    }
}
