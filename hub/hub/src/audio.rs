//! The hub's sound, through `pactl` (PulseAudio's, which PipeWire answers too): the devices behind the sound settings,
//! making one the default, their volumes and muting; the cards' profiles; and the volumes of the two in use, for `status`.
//!
//! The settings run on a thread of their own, which does nothing until asked.

use std::{
    process::Command,
    sync::mpsc::{self, Receiver, Sender},
};

use deskkit::system::Volume;
use serde_json::Value;

pub use deskkit::outputs::{Event, Output, Profile};

enum Ask {
    List,
    /// The device's name, and whether it is an input.
    Set(String, bool),
    /// The device's name, whether it is an input, and its volume, 0 to 1.
    Level(String, bool, f32),
    /// Mute or unmute the device of this name.
    Mute(String, bool),
    /// The card's name, and the profile's.
    Profile(String, String),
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
            while let Ok(first) = asked.recv() {
                // All that waits is taken at once: a dragged slider asks faster than a program runs.
                for ask in latest(std::iter::once(first).chain(asked.try_iter())) {
                    let done = match &ask {
                        Ask::List => continue,
                        Ask::Set(name, input) => {
                            let set = if *input { "set-default-source" } else { "set-default-sink" };
                            pactl(&[set, name]).map(|_| emit(Event::Done(name.clone())))
                        }
                        Ask::Level(name, input, level) => set_volume(name, *input, *level),
                        Ask::Mute(name, input) => toggle_mute(name, *input),
                        Ask::Profile(card, profile) => {
                            pactl(&["set-card-profile", card, profile]).map(|_| emit(Event::Done(profile.clone())))
                        }
                    };
                    if let Err(error) = done {
                        emit(Event::Failed(error));
                    }
                }
                match list() {
                    Ok(outputs) => emit(Event::Listed(outputs)),
                    Err(error) => emit(Event::Failed(error)),
                }
                match cards() {
                    Ok(profiles) => emit(Event::Profiles(profiles)),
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

    pub fn set_volume(&self, name: &str, input: bool, level: f32) {
        let _ = self.ask.send(Ask::Level(name.to_string(), input, level));
    }

    /// Mutes the device, or unmutes it.
    pub fn mute(&self, name: &str, input: bool) {
        let _ = self.ask.send(Ask::Mute(name.to_string(), input));
    }

    /// Puts the card of this name in a profile.
    pub fn set_profile(&self, card: &str, profile: &str) {
        let _ = self.ask.send(Ask::Profile(card.to_string(), profile.to_string()));
    }

    /// The events that have not been taken, oldest first.
    pub fn take(&self) -> Vec<Event> {
        self.got.try_iter().collect()
    }
}

/// What `pactl` calls a device that plays, or records.
fn kind(input: bool) -> &'static str {
    if input { "source" } else { "sink" }
}

/// Sets the volume of a device, by its name or as `default_name` has it.
pub fn set_volume(name: &str, input: bool, level: f32) -> Result<(), String> {
    let percent = format!("{:.0}%", level * 100.0);
    pactl(&[&format!("set-{}-volume", kind(input)), name, &percent]).map(drop)
}

/// Mutes a device, or unmutes it.
pub fn toggle_mute(name: &str, input: bool) -> Result<(), String> {
    pactl(&[&format!("set-{}-mute", kind(input)), name, "toggle"]).map(drop)
}

/// The name that stands for the output in use, or the input.
pub fn default_name(input: bool) -> &'static str {
    if input { "@DEFAULT_SOURCE@" } else { "@DEFAULT_SINK@" }
}

/// The volume of the output in use, or of the input.
pub fn default_volume(input: bool) -> Option<Volume> {
    let ask = |what: &str| pactl(&[&format!("get-{}-{what}", kind(input)), default_name(input)]).ok();
    Some(Volume { level: parse_level(&ask("volume")?)?, muted: ask("mute")?.contains("yes") })
}

/// The first percentage of `Volume: front-left: 48497 /  74% / ...`.
fn parse_level(text: &str) -> Option<f32> {
    let percent = text.split('/').nth(1)?.trim().strip_suffix('%')?;
    Some(percent.parse::<f32>().ok()? / 100.0)
}

/// What waits to be done, in order, with only the newest volume of each device.
fn latest(asked: impl Iterator<Item = Ask>) -> Vec<Ask> {
    let mut asks: Vec<Ask> = Vec::new();
    for ask in asked {
        if let Ask::Level(name, input, _) = &ask {
            asks.retain(|old| !matches!(old, Ask::Level(n, i, _) if n == name && i == input));
        }
        asks.push(ask);
    }
    asks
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

fn cards() -> Result<Vec<Profile>, String> {
    let json = pactl(&["-f", "json", "list", "cards"])?;
    parse_cards(&json).ok_or_else(|| "pactl: its list of cards cannot be read".to_string())
}

/// The profiles that can be chosen of `pactl -f json list cards`: Bluetooth's cards first, as theirs are what one turns
/// over, each card's in the server's own order of preference.
fn parse_cards(json: &str) -> Option<Vec<Profile>> {
    let cards: Value = serde_json::from_str(json).ok()?;
    let mut cards: Vec<&Value> = cards.as_array()?.iter().collect();
    cards.sort_by_key(|c| !c.get("name").and_then(Value::as_str).is_some_and(|n| n.starts_with("bluez_")));
    let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
    let profiles = cards.into_iter().filter_map(|card| {
        let name = text(card, "name")?;
        let device = card.get("properties").and_then(|p| text(p, "device.description")).unwrap_or(name.clone());
        let active = text(card, "active_profile").unwrap_or_default();
        let mut found: Vec<(i64, Profile)> = card
            .get("profiles")?
            .as_object()?
            .iter()
            .filter(|(_, p)| p.get("available").and_then(Value::as_bool).unwrap_or(true))
            .map(|(profile, p)| {
                let priority = p.get("priority").and_then(Value::as_i64).unwrap_or(0);
                let found = Profile {
                    card: name.clone(),
                    name: profile.clone(),
                    device: device.clone(),
                    description: text(p, "description").unwrap_or_else(|| profile.clone()),
                    active: *profile == active,
                };
                (priority, found)
            })
            .collect();
        found.sort_by_key(|(priority, _)| std::cmp::Reverse(*priority));
        Some(found.into_iter().map(|(_, p)| p))
    });
    Some(profiles.flatten().collect())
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
    fn a_volume_is_read() {
        assert_eq!(parse_level("Volume: front-left: 48497 /  74% / -7.85 dB\n"), Some(0.74));
        assert_eq!(parse_level("nothing"), None);
    }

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

    #[test]
    fn the_profiles_are_listed_with_bluetooths_first() {
        let json = r#"[{"name":"alsa_card.a","active_profile":"off","profiles":{"off":{"description":"Off"}}},
            {"name":"bluez_card.b","active_profile":"a2dp","properties":{"device.description":"Headset"},
             "profiles":{"head":{"description":"Calls","priority":1},"a2dp":{"description":"Music","priority":40},
                         "gone":{"available":false}}}]"#;
        let found = parse_cards(json).unwrap();
        let said: Vec<_> = found.iter().map(|p| (p.device.as_str(), p.description.as_str(), p.active)).collect();
        assert_eq!(said, [("Headset", "Music", true), ("Headset", "Calls", false), ("alsa_card.a", "Off", true)]);
        assert_eq!(parse_cards("{}"), None);
    }

    #[test]
    fn a_dragged_volume_is_set_once_and_every_mute_counts() {
        let level = |name: &str, level| Ask::Level(name.into(), false, level);
        let asked = [level("a", 0.1), Ask::Mute("a".into(), false), level("b", 0.2), level("a", 0.4)];
        let kept = latest(asked.into_iter());
        let said: Vec<_> = kept
            .iter()
            .map(|ask| match ask {
                Ask::Level(name, _, level) => format!("{name} {level}"),
                Ask::Mute(name, _) => format!("mute {name}"),
                _ => "other".into(),
            })
            .collect();
        assert_eq!(said, ["mute a", "b 0.2", "a 0.4"]);
    }
}
