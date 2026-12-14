//! The hub's picker of the sound's output behind the screen: the devices, and making one the default, through `pactl`
//! (PulseAudio's, which PipeWire answers too).
//!
//! It runs on a thread of its own, which does nothing until asked.

use std::{
    process::Command,
    sync::mpsc::{self, Receiver, Sender},
};

use serde_json::Value;

pub use deskkit::outputs::{Event, Output};

enum Ask {
    List,
    /// The device's name, and whether it is an input.
    Set(String, bool),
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
                if let Ask::Set(name, input) = ask {
                    let set = if input { "set-default-source" } else { "set-default-sink" };
                    match pactl(&[set, &name]) {
                        Ok(_) => emit(Event::Done(name)),
                        Err(error) => emit(Event::Failed(error)),
                    }
                }
                match list() {
                    Ok(outputs) => emit(Event::Listed(outputs)),
                    Err(error) => emit(Event::Failed(error)),
                }
            }
        });
        Self { ask, got }
    }

    /// Asks for the devices.
    pub fn list(&self) {
        let _ = self.ask.send(Ask::List);
    }

    /// Makes the device of this name the default one, an input or an output.
    pub fn set_default(&self, name: &str, input: bool) {
        let _ = self.ask.send(Ask::Set(name.to_string(), input));
    }

    /// The events that have not been taken, oldest first.
    pub fn take(&self) -> Vec<Event> {
        self.got.try_iter().collect()
    }
}

/// The output of `pactl`, or what it said went wrong.
fn pactl(args: &[&str]) -> Result<String, String> {
    // In the C locale its JSON has numbers as JSON does; UTF-8 keeps the devices' names whole.
    let output =
        Command::new("pactl").args(args).env("LC_ALL", "C.UTF-8").output().map_err(|err| match err.kind() {
            std::io::ErrorKind::NotFound => "pactl is not installed".to_string(),
            _ => format!("pactl: {err}"),
        })?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(format!("pactl: {}", stderr.lines().next().unwrap_or("failed").trim()))
}

fn list() -> Result<Vec<Output>, String> {
    let mut all = Vec::new();
    for (kind, default, input) in [("sinks", "get-default-sink", false), ("sources", "get-default-source", true)] {
        let json = pactl(&["-f", "json", "list", kind])?;
        // An older `pactl` does not say: then none is marked.
        let default = pactl(&[default]).unwrap_or_default();
        let found = parse(&json, default.trim(), input);
        all.extend(found.ok_or_else(|| "pactl: its list of devices cannot be read".to_string())?);
    }
    Ok(all)
}

/// The devices of `pactl -f json list sinks` (or `sources`), `default` marked. What only listens in on an output (its
/// monitor) is not an input.
fn parse(json: &str, default: &str, input: bool) -> Option<Vec<Output>> {
    let devices: Value = serde_json::from_str(json).ok()?;
    let output = |device: &Value| {
        let name = device.get("name")?.as_str()?;
        if input && name.ends_with(".monitor") {
            return None;
        }
        let description = device.get("description").and_then(Value::as_str).filter(|d| !d.is_empty()).unwrap_or(name);
        // The first channel's, as `"74%"`.
        let level = device.get("volume").and_then(Value::as_object).and_then(|channels| {
            let percent = channels.values().next()?.get("value_percent")?.as_str()?;
            Some(percent.trim_end_matches('%').trim().parse::<f32>().ok()? / 100.0)
        });
        Some(Output {
            name: name.to_string(),
            description: description.to_string(),
            default: name == default,
            input,
            level,
            muted: device.get("mute").and_then(Value::as_bool).unwrap_or(false),
        })
    };
    Some(devices.as_array()?.iter().filter_map(output).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_devices_are_listed_with_the_default_and_the_level() {
        let json = r#"[{"name":"a","description":"Speakers","mute":true,"volume":{"front-left":{"value_percent":"74%"}}},
            {"name":"b"},{"index":3},{"name":"a.monitor"}]"#;
        let found = parse(json, "b", false).unwrap();
        assert_eq!(
            found.iter().map(|d| (d.name.as_str(), d.default)).collect::<Vec<_>>(),
            [("a", false), ("b", true), ("a.monitor", false)]
        );
        assert_eq!((found[0].description.as_str(), found[0].level, found[0].muted), ("Speakers", Some(0.74), true));
        assert_eq!(parse(json, "a", true).unwrap().len(), 2, "a monitor is no input");
        assert_eq!(parse("not json", "a", false), None);
    }
}
