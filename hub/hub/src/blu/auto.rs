//! The devices that are connected by themselves: which they are, kept between runs, and the thread of the running hub
//! that tries each that is not connected, at its start and every minute after, whether or not the tool is open.

use std::{
    collections::BTreeSet,
    fs,
    path::Path,
    sync::{Mutex, MutexGuard},
    time::Duration,
};

use zbus::{
    blocking::{Proxy, connection},
    proxy::MethodFlags,
};

use super::{ADAPTER, BLUEZ, BUS_TIMEOUT, DEVICE, Machine, Objects, blocked, call, flag};

/// Before the first try: the audio server, which a headset needs, is started about when the hub is.
const FIRST: Duration = Duration::from_secs(5);
const EVERY: Duration = Duration::from_secs(60);

/// Those disconnected from the tool, which are left so until they are connected again.
static HELD: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn held() -> MutexGuard<'static, BTreeSet<String>> {
    HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What a device is kept as: the end of its path, which has its address and not the adapter's number.
pub(super) fn key(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub(super) fn hold(path: &str, on: bool) {
    if on {
        held().insert(key(path).to_string());
    } else {
        held().remove(key(path));
    }
}

/// The devices chosen, as their keys.
pub(super) fn chosen(file: Option<&Path>) -> BTreeSet<String> {
    let text = file.and_then(|f| fs::read_to_string(f).ok()).unwrap_or_default();
    text.lines().filter(|l| !l.is_empty()).map(str::to_string).collect()
}

/// Chooses the device, or no longer. The file is replaced whole, so a hub that dies leaves the old one.
pub(super) fn choose(file: Option<&Path>, path: &str, on: bool) -> Result<(), String> {
    let Some(file) = file else { return Err("Nowhere to keep it: no state directory".into()) };
    let mut all = chosen(Some(file));
    let changed = if on { all.insert(key(path).to_string()) } else { all.remove(key(path)) };
    if !changed {
        return Ok(());
    }
    let text: String = all.iter().map(|k| format!("{k}\n")).collect();
    let new = file.with_extension("new");
    let saved = file.parent().map_or(Ok(()), fs::create_dir_all);
    saved.and_then(|()| fs::write(&new, text)).and_then(|()| fs::rename(&new, file)).map_err(|e| e.to_string())
}

/// Starts the thread. Only the hub that runs does.
pub fn keep_connected(machine: Machine) {
    std::thread::spawn(move || {
        std::thread::sleep(FIRST);
        loop {
            // A device that is away or off is no news.
            let _ = round(&machine);
            std::thread::sleep(EVERY);
        }
    });
}

/// One try at each chosen device that is paired, not connected and under an adapter that is on. With none chosen, or the
/// radios blocked, the bus is not even reached.
pub(super) fn round(machine: &Machine) -> zbus::Result<()> {
    let chosen = chosen(machine.auto.as_deref());
    if chosen.is_empty() || blocked(machine).is_some() {
        return Ok(());
    }
    let builder = match &machine.bus {
        Some(address) => connection::Builder::address(address.as_str())?,
        None => connection::Builder::system()?,
    };
    let bus = builder.method_timeout(BUS_TIMEOUT).build()?;
    let proxy = Proxy::new(&bus, BLUEZ, "/", "org.freedesktop.DBus.ObjectManager")?;
    let objects: Objects =
        proxy.call_with_flags("GetManagedObjects", MethodFlags::NoAutoStart.into(), &())?.unwrap_or_default();
    let on: Vec<String> = objects
        .iter()
        .filter(|(_, i)| i.get(ADAPTER).is_some_and(|a| flag(a, "Powered")))
        .map(|(p, _)| format!("{p}/"))
        .collect();
    for (path, interfaces) in &objects {
        let Some(device) = interfaces.get(DEVICE) else { continue };
        let key = key(path);
        if !chosen.contains(key) || !on.iter().any(|a| path.starts_with(a.as_str())) {
            continue;
        }
        if flag(device, "Connected") {
            held().remove(key);
        } else if flag(device, "Paired") && !held().contains(key) {
            let _ = call(&bus, path, DEVICE, "Connect");
        }
    }
    Ok(())
}
