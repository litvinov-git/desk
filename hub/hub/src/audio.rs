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
    Set(String),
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
                if let Ask::Set(name) = ask {
                    match pactl(&["set-default-sink", &name]) {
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

    /// Makes the device of this name the one sound goes to.
    pub fn set_default(&self, name: &str) {
        let _ = self.ask.send(Ask::Set(name.to_string()));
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
    let sinks = pactl(&["-f", "json", "list", "sinks"])?;
    // An older `pactl` does not say: then none is marked.
    let default = pactl(&["get-default-sink"]).unwrap_or_default();
    parse(&sinks, default.trim()).ok_or_else(|| "pactl: its list of devices cannot be read".to_string())
}

/// The sinks of `pactl -f json list sinks`, `default` marked.
fn parse(json: &str, default: &str) -> Option<Vec<Output>> {
    let sinks: Value = serde_json::from_str(json).ok()?;
    let output = |sink: &Value| {
        let name = sink.get("name")?.as_str()?;
        let description = sink.get("description").and_then(Value::as_str).filter(|d| !d.is_empty()).unwrap_or(name);
        Some(Output { name: name.to_string(), description: description.to_string(), default: name == default })
    };
    Some(sinks.as_array()?.iter().filter_map(output).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sinks_are_listed_and_the_default_marked() {
        let json = r#"[{"name":"a","description":"Speakers","mute":false},{"name":"b"},{"index":3}]"#;
        let output = |name: &str, description: &str, default| Output {
            name: name.into(),
            description: description.into(),
            default,
        };
        assert_eq!(parse(json, "b"), Some(vec![output("a", "Speakers", false), output("b", "b", true)]));
        assert_eq!(parse("not json", "a"), None);
    }
}
