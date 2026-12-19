//! The machine's links and levels (`deskkit::system::Status`): Wi-Fi from the kernel (nl80211), Bluetooth from the
//! kernel and BlueZ, the volume from PipeWire or PulseAudio's command line tools, the screen's brightness from sysfs.
//! Anything a machine does not have, or that does not answer, is left out.
//!
//! Some of this may take a while (a D-Bus call, a program to run), so it is read on its own thread, when asked.

use std::{
    collections::HashMap,
    fs,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::Duration,
};

use deskkit::{
    monitor::Set,
    system::{Bluetooth, Device, DeviceKind, Status},
};
use notif_core::wire::{Level, LevelKind};
use zbus::{
    blocking::{Connection, Proxy, connection},
    proxy::MethodFlags,
    zvariant::{OwnedObjectPath, OwnedValue},
};

pub mod wifi;

use crate::audio;

/// How long BlueZ may take to answer.
const BUS_TIMEOUT: Duration = Duration::from_secs(2);

/// What the thread is asked.
enum Ask {
    Read,
    Set(Set),
    /// A level the desktop has just set (the volume and brightness keys, through `notifctl level`).
    Pushed(Level),
}

/// The reading thread, from the outside.
pub struct Watch {
    ask: Sender<Ask>,
    got: Receiver<Status>,
}

impl Watch {
    /// Starts the thread. `wake` is called when what it read differs from the time before.
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let (ask, asked) = mpsc::channel();
        let (send, got) = mpsc::channel();
        let pushes = ask.clone();
        std::thread::spawn(move || {
            let mut bus = None;
            let mut last = Some(Status::default());
            let mut now = Status::default();
            let listening = Arc::new(AtomicBool::new(false));
            while let Ok(first) = asked.recv() {
                // All that waits is taken at once: a dragged slider asks faster than a program runs.
                let batch: Vec<Ask> = std::iter::once(first).chain(asked.try_iter()).collect();
                let pushed_levels: Vec<Level> =
                    batch.iter().filter_map(|a| if let Ask::Pushed(l) = a { Some(*l) } else { None }).collect();
                if !pushed_levels.is_empty() {
                    pushed_levels.into_iter().for_each(|level| pushed(&mut now, level));
                    last = Some(now.clone());
                    if send.send(now.clone()).is_err() {
                        break;
                    }
                    wake();
                    if batch.iter().all(|a| matches!(a, Ask::Pushed(_))) {
                        continue;
                    }
                }
                // The keys tell of their changes through the notification daemon: listen to it, when it is there. It
                // is looked for again at every reading, which the hub makes anyway, so nothing polls for it.
                if batch.iter().any(|a| matches!(a, Ask::Read)) && !listening.load(Ordering::Relaxed) {
                    listen(&pushes, &listening);
                }
                let sets = latest(batch.into_iter());
                if !sets.is_empty() {
                    sets.iter().for_each(|&set| apply(&mut bus, set));
                    // What was asked for is already on the screen: it is corrected even by the same reading.
                    last = None;
                }
                let status = read(&mut bus);
                now = status.clone();
                if last.as_ref() != Some(&status) {
                    last = Some(status.clone());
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
        let _ = self.ask.send(Ask::Read);
    }

    /// Changes the machine, then reads it.
    pub fn set(&self, set: Set) {
        let _ = self.ask.send(Ask::Set(set));
    }

    /// The newest reading that has not been taken.
    pub fn take(&self) -> Option<Status> {
        self.got.try_iter().last()
    }
}

/// Follows the notification daemon's levels on a thread of its own, if the daemon is there: each is sent as `Pushed`.
/// The thread ends with the connection, and `listening` says whether it lives.
fn listen(to: &Sender<Ask>, listening: &Arc<AtomicBool>) {
    let (Some(dir), display) = (std::env::var_os("XDG_RUNTIME_DIR"), std::env::var_os("WAYLAND_DISPLAY")) else {
        return;
    };
    let path = notif_core::wire::socket_path(dir.as_ref(), &display.unwrap_or_default());
    let Ok(client) = notif_core::client::Client::connect(&path) else { return };
    let _ = client.set_timeout(Some(BUS_TIMEOUT));
    let Ok((_, events)) = client.subscribe() else { return };
    let _ = events.set_timeout(None);
    listening.store(true, Ordering::Relaxed);
    let (to, listening) = (to.clone(), listening.clone());
    std::thread::spawn(move || {
        for event in events {
            match event {
                Ok(notif_core::wire::Event::Level(level)) if to.send(Ask::Pushed(level)).is_err() => break,
                Ok(_) => {}
                Err(_) => break,
            }
        }
        listening.store(false, Ordering::Relaxed);
    });
}

/// What the status is after the daemon was told of `level`.
fn pushed(status: &mut Status, level: Level) {
    let value = f32::from(level.percent) / 100.0;
    match level.kind {
        LevelKind::Brightness => status.brightness = Some(value),
        LevelKind::Volume | LevelKind::Input => {
            let volume = if level.kind == LevelKind::Volume { &mut status.output } else { &mut status.input };
            if let Some(v) = volume {
                v.level = value;
                v.muted = level.muted;
            }
        }
    }
}

fn read(bus: &mut Option<Connection>) -> Status {
    Status {
        wifi: wifi::read(),
        bluetooth: bluetooth(bus),
        output: audio::default_volume(false),
        input: audio::default_volume(true),
        brightness: brightness(Path::new("/sys/class/backlight")),
    }
}

/// The changes among what was asked: of each level only the newest, and every mute, which toggles.
fn latest(asked: impl Iterator<Item = Ask>) -> Vec<Set> {
    let mut sets: Vec<Set> = Vec::new();
    for ask in asked {
        let Ask::Set(set) = ask else { continue };
        if !matches!(set, Set::MuteOutput | Set::MuteInput) {
            sets.retain(|old| std::mem::discriminant(old) != std::mem::discriminant(&set));
        }
        sets.push(set);
    }
    sets
}

/// Makes one change: the sound through `audio`, the brightness through logind, which may be asked by the session's user.
fn apply(bus: &mut Option<Connection>, set: Set) {
    let volume = |input, level: f32| audio::set_volume(audio::default_name(input), input, level.clamp(0.0, 1.0));
    let mute = |input| audio::toggle_mute(audio::default_name(input), input);
    let done = match set {
        Set::Brightness(level) => set_brightness(bus, Path::new("/sys/class/backlight"), level),
        Set::Output(level) => volume(false, level).ok(),
        Set::Input(level) => volume(true, level).ok(),
        Set::MuteOutput => mute(false).ok(),
        Set::MuteInput => mute(true).ok(),
    };
    if done.is_none() {
        eprintln!("hub: could not do {set:?}");
    }
}

/// The value written for a brightness of `level`, never so low that the screen goes dark.
fn raw_brightness(level: f32, max: u32) -> u32 {
    let least = (max / 100).max(1);
    ((level.clamp(0.0, 1.0) * max as f32).round() as u32).clamp(least, max.max(least))
}

fn set_brightness(bus: &mut Option<Connection>, dir: &Path, level: f32) -> Option<()> {
    let device = fs::read_dir(dir).ok()?.flatten().next()?;
    let max = fs::read_to_string(device.path().join("max_brightness")).ok()?.trim().parse().ok()?;
    let name = device.file_name().into_string().ok()?;
    let proxy = Proxy::new(
        system_bus(bus)?,
        "org.freedesktop.login1",
        "/org/freedesktop/login1/session/auto",
        "org.freedesktop.login1.Session",
    )
    .ok()?;
    let value = raw_brightness(level, max);
    proxy.call::<_, _, ()>("SetBrightness", &("backlight", name.as_str(), value)).ok()
}

fn system_bus(bus: &mut Option<Connection>) -> Option<&Connection> {
    if bus.is_none() {
        *bus = connection::Builder::system().ok()?.method_timeout(BUS_TIMEOUT).build().ok();
    }
    bus.as_ref()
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

type Objects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>;

/// BlueZ's objects, without starting it where it is not running.
fn bluez(bus: &mut Option<Connection>) -> Option<Objects> {
    let proxy = Proxy::new(system_bus(bus)?, "org.bluez", "/", "org.freedesktop.DBus.ObjectManager").ok()?;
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
    fn a_dragged_level_is_set_once_and_every_mute_counts() {
        let asked = [Set::Output(0.1), Set::MuteInput, Set::Output(0.4), Set::MuteInput].map(Ask::Set);
        let sets = latest(asked.into_iter().chain([Ask::Read]));
        assert_eq!(sets, [Set::MuteInput, Set::Output(0.4), Set::MuteInput]);
    }

    #[test]
    fn the_screen_is_never_set_dark() {
        assert_eq!([0.0, 0.5, 2.0].map(|l| raw_brightness(l, 1000)), [10, 500, 1000]);
        assert_eq!(raw_brightness(0.0, 7), 1);
    }
}
