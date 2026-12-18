//! org.freedesktop.Notifications 1.2 on the session bus.
//!
//! The methods only turn the call into a message for the main loop and wait for its answer: all the state is there.
//! The signals are sent by the main loop through [`Bus`].

use std::{collections::HashMap, sync::Arc, sync::mpsc::Sender};

use notif_core::{Hints, Image, Notice, RawImage, Signal, Urgency, model::actions_from_pairs};
use zbus::{
    blocking::{Connection, connection},
    fdo,
    zvariant::{OwnedValue, Value},
};

use crate::daemon::Msg;

pub const NAME: &str = "org.freedesktop.Notifications";
pub const PATH: &str = "/org/freedesktop/Notifications";

/// What this daemon really does, for `GetCapabilities`.
pub const CAPABILITIES: [&str; 6] =
    ["actions", "body", "body-markup", "icon-static", "persistence", "x-canonical-private-synchronous"];

struct Server {
    tx: Sender<Msg>,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Server {
    #[allow(clippy::too_many_arguments)]
    async fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> fdo::Result<u32> {
        let notice = Notice {
            app_name,
            replaces_id,
            app_icon,
            summary,
            body,
            actions: actions_from_pairs(actions.iter().map(String::as_str)),
            expire_timeout,
            hints: parse_hints(&hints),
        };
        let (reply, answer) = async_channel::bounded(1);
        self.tx.send(Msg::Notify { notice, reply }).map_err(|_| fdo::Error::Failed("shutting down".into()))?;
        answer.recv().await.map_err(|_| fdo::Error::Failed("shutting down".into()))
    }

    async fn close_notification(&self, id: u32) -> fdo::Result<()> {
        let (reply, answer) = async_channel::bounded(1);
        self.tx.send(Msg::Close { id, reply }).map_err(|_| fdo::Error::Failed("shutting down".into()))?;
        match answer.recv().await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(message)) => Err(fdo::Error::Failed(message)),
            Err(_) => Err(fdo::Error::Failed("shutting down".into())),
        }
    }

    fn get_capabilities(&self) -> Vec<String> {
        CAPABILITIES.iter().map(|c| c.to_string()).collect()
    }

    fn get_server_information(&self) -> (String, String, String, String) {
        ("desk-notify".into(), "desk".into(), env!("CARGO_PKG_VERSION").into(), "1.2".into())
    }
}

/// The connection, to send signals with.
pub struct Bus {
    connection: Connection,
}

impl Bus {
    /// Takes the name on the session bus and serves the interface. Fails with a plain message if somebody else
    /// (mako, dunst, ...) has the name: nothing is replaced.
    pub fn claim(tx: Sender<Msg>) -> Result<Bus, String> {
        let built = connection::Builder::session()
            // zbus asks to replace an owner that allows it, by default: this daemon never does, and nobody may
            // replace it either (the name is what makes it the single instance).
            .map(|b| b.allow_name_replacements(false).replace_existing_names(false))
            .and_then(|b| b.name(NAME))
            .and_then(|b| b.serve_at(PATH, Server { tx }))
            .and_then(|b| b.build());
        match built {
            Ok(connection) => Ok(Bus { connection }),
            Err(zbus::Error::NameTaken) => {
                Err(format!("{NAME} is owned by another notification daemon; stop it first (nothing was replaced)"))
            }
            Err(err) => Err(format!("cannot serve {NAME} on the session bus: {err}")),
        }
    }

    pub fn emit(&self, signal: &Signal) {
        let sent = match signal {
            Signal::Closed { id, reason } => {
                self.connection.emit_signal(None::<&str>, PATH, NAME, "NotificationClosed", &(*id, reason.code()))
            }
            Signal::ActionInvoked { id, key } => {
                self.connection.emit_signal(None::<&str>, PATH, NAME, "ActionInvoked", &(*id, key.as_str()))
            }
        };
        if let Err(err) = sent {
            eprintln!("desk-notify: cannot send a signal: {err}");
        }
    }
}

/// An integer of whatever width the sender used.
fn integer(value: &Value<'_>) -> Option<i64> {
    Some(match value {
        Value::U8(n) => i64::from(*n),
        Value::I16(n) => i64::from(*n),
        Value::U16(n) => i64::from(*n),
        Value::I32(n) => i64::from(*n),
        Value::U32(n) => i64::from(*n),
        Value::I64(n) => *n,
        Value::U64(n) => i64::try_from(*n).ok()?,
        Value::F64(n) => *n as i64,
        Value::Value(inner) => return integer(inner),
        _ => return None,
    })
}

fn text(value: &Value<'_>) -> Option<String> {
    match value {
        Value::Str(s) => Some(s.as_str().to_string()),
        Value::Value(inner) => text(inner),
        _ => None,
    }
}

fn boolean(value: &Value<'_>) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b),
        Value::Value(inner) => boolean(inner),
        // Some senders use 0/1.
        other => integer(other).map(|n| n != 0),
    }
}

/// `image-data`: `(iiibiiay)`.
fn image(value: &Value<'_>) -> Option<Image> {
    let Value::Structure(s) = value else {
        return match value {
            Value::Value(inner) => image(inner),
            _ => None,
        };
    };
    let f = s.fields();
    let int = |i: usize| integer(f.get(i)?).and_then(|n| i32::try_from(n).ok());
    let Value::Array(bytes) = f.get(6)? else { return None };
    let data = bytes
        .iter()
        .map(|b| match b {
            Value::U8(b) => Some(*b),
            _ => None,
        })
        .collect::<Option<Vec<u8>>>()?;
    let raw = RawImage {
        width: int(0)?,
        height: int(1)?,
        rowstride: int(2)?,
        has_alpha: boolean(f.get(3)?)?,
        bits_per_sample: int(4)?,
        channels: int(5)?,
        data,
    };
    Image::from_raw(&raw)
}

/// The hints that are understood; the rest is ignored.
pub fn parse_hints(map: &HashMap<String, OwnedValue>) -> Hints {
    let get = |key: &str| map.get(key).map(|v| &**v);
    let mut hints = Hints::default();
    if let Some(n) = get("urgency").and_then(integer) {
        hints.urgency = Urgency::from_hint(n.clamp(0, 255) as u8);
    }
    hints.category = get("category").and_then(text);
    hints.desktop_entry = get("desktop-entry").and_then(text).map(|e| e.trim_end_matches(".desktop").to_string());
    hints.transient = get("transient").and_then(boolean).unwrap_or(false);
    hints.resident = get("resident").and_then(boolean).unwrap_or(false);
    hints.value = get("value").and_then(integer).map(|n| n.clamp(0, 100) as u8);
    hints.synchronous = ["x-canonical-private-synchronous", "synchronous", "private-synchronous"]
        .iter()
        .find_map(|k| get(k).and_then(text));
    hints.image = ["image-data", "image_data", "icon_data"].iter().find_map(|k| get(k).and_then(image)).map(Arc::new);
    hints.image_path = ["image-path", "image_path"].iter().find_map(|k| get(k).and_then(text));
    hints
}

#[cfg(test)]
mod tests {
    use zbus::zvariant::{Array, Structure};

    use super::*;

    fn owned(v: impl Into<Value<'static>>) -> OwnedValue {
        OwnedValue::try_from(v.into()).unwrap()
    }

    #[test]
    fn plain_hints() {
        let mut m = HashMap::new();
        m.insert("urgency".into(), owned(2u8));
        m.insert("category".into(), owned("email.arrived"));
        m.insert("desktop-entry".into(), owned("org.foo.Bar.desktop"));
        m.insert("transient".into(), owned(true));
        m.insert("resident".into(), owned(1i32));
        m.insert("value".into(), owned(250i32));
        m.insert("x-canonical-private-synchronous".into(), owned("volume"));
        m.insert("image-path".into(), owned("/tmp/a.png"));
        let h = parse_hints(&m);
        assert_eq!(h.urgency, Urgency::Critical);
        assert_eq!(h.category.as_deref(), Some("email.arrived"));
        assert_eq!(h.desktop_entry.as_deref(), Some("org.foo.Bar"));
        assert!(h.transient && h.resident);
        assert_eq!(h.value, Some(100));
        assert_eq!(h.synchronous.as_deref(), Some("volume"));
        assert_eq!(h.image_path.as_deref(), Some("/tmp/a.png"));
        assert_eq!(parse_hints(&HashMap::new()), Hints::default());
    }

    #[test]
    fn urgency_of_any_width() {
        for value in [owned(0u32), owned(0i64), owned(0u8)] {
            let mut m = HashMap::new();
            m.insert("urgency".into(), value);
            assert_eq!(parse_hints(&m).urgency, Urgency::Low);
        }
    }

    #[test]
    fn image_data() {
        let bytes = Array::from(vec![1u8, 2, 3, 255, 4, 5, 6, 255]);
        let s = Structure::from((2i32, 1i32, 8i32, true, 8i32, 4i32, bytes));
        let mut m = HashMap::new();
        m.insert("image-data".into(), owned(Value::Structure(s)));
        let image = parse_hints(&m).image.unwrap();
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.rgba, [1, 2, 3, 255, 4, 5, 6, 255]);
    }

    #[test]
    fn bad_image_data_is_dropped() {
        let bytes = Array::from(vec![1u8, 2, 3]);
        let s = Structure::from((2i32, 1i32, 8i32, true, 8i32, 4i32, bytes));
        let mut m = HashMap::new();
        m.insert("image-data".into(), owned(Value::Structure(s)));
        m.insert("urgency".into(), owned(0u8));
        let h = parse_hints(&m);
        assert!(h.image.is_none());
        assert_eq!(h.urgency, Urgency::Low);
    }
}
