//! The control socket's messages, shared by the daemon, `notifctl` and the hub's center (`docs/protocol.md`).
//!
//! One JSON value per line over a stream socket. A client sends a [`Request`] and gets a [`Reply`] with the same
//! `id`. After `subscribe` it also gets [`Event`]s, which have no `id` and an `event` key. Unknown fields are
//! ignored, so either side may grow.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{Action, CloseReason, Urgency};

/// The longest line the daemon reads.
pub const MAX_LINE: usize = 64 * 1024;

/// The daemon's control socket for the Wayland display `display`, in the runtime directory.
pub fn socket_path(runtime_dir: &Path, display: &std::ffi::OsStr) -> PathBuf {
    let display = display.to_string_lossy().replace('/', "_");
    runtime_dir.join(format!("desk-notify-{display}.sock"))
}

/// What `dismiss` closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Target {
    /// This one (shown or waiting).
    Id(u32),
    /// The one on top of what is shown: what `makoctl dismiss` does.
    Latest,
    /// All that are in the group of this one (only itself without `group-by`).
    Group(u32),
    /// Everything that is on screen or waiting.
    All,
}

/// What `mode` does to the set of modes that are on. `default` is on from the start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModeOp {
    Get,
    /// Exactly these (none: only `default`).
    Set(Vec<String>),
    Add(String),
    Remove(String),
    Toggle(String),
}

/// What a [`Level`] is the level of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LevelKind {
    /// The sound output.
    Volume,
    /// The microphone.
    Input,
    Brightness,
}

/// A level: the volume, the microphone or the brightness, as a slider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Level {
    pub kind: LevelKind,
    /// 0 to 100; more is shown as 100.
    pub percent: u8,
    #[serde(default)]
    pub muted: bool,
}

/// A card of the system's own UI, shown for a moment by the popups (the `ui` command): the level of a key press now,
/// later a device or a network coming up. Not a notification, so it never enters the queue, the history, the center or
/// D-Bus; the card takes no focus and no click, and the next replaces it. A new kind is a new variant here, its card in
/// deskkit's `notification::SystemCard` and one line in each place that matches on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ui", rename_all = "kebab-case")]
pub enum Ui {
    Level(Level),
}

/// The requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "kebab-case")]
pub enum Command {
    /// Answers `null`.
    Ping,
    /// Shows a card of the system's UI for a moment, replacing the one shown. Answers `null`. Not a notification:
    /// nothing is kept.
    Ui(Ui),
    /// Closes with reason 2. Answers the ids closed.
    Dismiss {
        target: Target,
    },
    /// Runs an action, which tells the application and then dismisses (unless it is resident): `notification` absent is the
    /// latest shown, `action` absent is `default`.
    Invoke {
        notification: Option<u32>,
        action: Option<String>,
    },
    /// What is on screen or waiting, newest first: `[Info]`.
    List,
    /// What was closed, newest first: `[Info]`.
    History,
    /// Brings a notification back from the history (the newest if `notification` is absent) as a new arrival with its id.
    Restore {
        notification: Option<u32>,
    },
    /// Marks notifications read (all if `notification` is absent), the active ones and the history's.
    MarkRead {
        notification: Option<u32>,
    },
    ClearHistory,
    /// Removes one notification from the history, and closes it first if it is still active (no history entry is
    /// made): what the center's "dismiss" means. Answers its id; `not-found` if it is in neither.
    Forget {
        notification: u32,
    },
    /// Answers the modes that are on afterwards: `[String]`.
    Mode {
        op: ModeOp,
    },
    /// Reads the config file again; on an error the old one stays and the error is the answer.
    Reload,
    /// A notification's picture as [`ImageData`].
    Image {
        notification: u32,
    },
    /// Answers a [`Snapshot`], taken at the instant the connection starts to get events.
    Subscribe,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    #[serde(flatten)]
    pub command: Command,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ErrorCode {
    BadJson,
    BadArguments,
    TooLong,
    NotFound,
    /// The daemon could not (the config does not parse, ...).
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Error {
    pub code: ErrorCode,
    pub msg: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Ok(Value),
    Err(Error),
}

/// `{"id":1,"ok":…}` or `{"id":1,"err":{"code":…,"msg":…}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    pub id: u64,
    #[serde(flatten)]
    pub outcome: Outcome,
}

impl Reply {
    pub fn ok<T: Serialize>(id: u64, value: &T) -> Reply {
        let value = serde_json::to_value(value).expect("wire types serialize");
        Reply { id, outcome: Outcome::Ok(value) }
    }

    pub fn err(id: u64, code: ErrorCode, msg: impl Into<String>) -> Reply {
        Reply { id, outcome: Outcome::Err(Error { code, msg: msg.into() }) }
    }
}

/// A notification as clients see it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Info {
    pub id: u32,
    pub app_name: String,
    /// The icon name or path the application gave.
    pub app_icon: String,
    pub summary: String,
    /// As sent, markup included: read it with `markup::parse` (or `plain`).
    pub body: String,
    pub urgency: Urgency,
    pub category: Option<String>,
    pub desktop_entry: Option<String>,
    pub actions: Vec<Action>,
    /// Unix seconds of the first arrival.
    pub time: u64,
    pub read: bool,
    /// Progress, 0 to 100.
    pub value: Option<u8>,
    /// The group it is in (an opaque string equal for the members), with `group-by` only.
    pub group: Option<String>,
    /// There is a picture to ask for with `image`.
    pub has_image: bool,
    pub image_path: Option<String>,
    pub transient: bool,
    pub resident: bool,
    /// Shown now (an active one only: false for waiting ones, hidden ones and the history's).
    pub visible: bool,
    /// Why it closed, for the history's.
    pub reason: Option<CloseReason>,
}

/// What `subscribe` answers, so that no event falls between asking and listening.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub active: Vec<Info>,
    pub history: Vec<Info>,
    pub modes: Vec<String>,
}

/// A picture, RGBA, `width * height * 4` bytes, in base64 (`rgba` as the standard alphabet with padding).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageData {
    pub width: u32,
    pub height: u32,
    pub rgba: String,
}

/// What a subscriber hears.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "kebab-case")]
pub enum Event {
    /// A new notification, or one restored from the history.
    Added {
        notification: Info,
    },
    /// The same id with new content (and a fresh timer, and unread again).
    Replaced {
        notification: Info,
    },
    /// It left the active ones. It is in the history, if it was kept: the next `history` has it.
    Closed {
        id: u32,
        reason: CloseReason,
    },
    /// These were marked read (`all` when everything was).
    Read {
        ids: Vec<u32>,
        all: bool,
    },
    /// An action was invoked (the closing follows).
    Invoked {
        id: u32,
        action: String,
    },
    /// The modes that are on changed.
    Mode {
        modes: Vec<String>,
    },
    /// What is shown changed: the ids on screen, in order, and how many are waiting.
    Shown {
        ids: Vec<u32>,
        waiting: usize,
    },
    HistoryCleared,
    /// One was removed from the history (`forget`). An active one that was forgotten is first `closed`.
    Forgotten {
        id: u32,
    },
    /// The config was read again.
    Reloaded,
    /// A level was shown (`ui level`, as the volume and brightness keys do): the machine has this level now, so a
    /// subscriber that shows levels (the hub's sliders) need not read it back.
    Level(Level),
}

/// Standard base64 with padding.
pub fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(A[(n >> 18) as usize & 63] as char);
        out.push(A[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { A[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { A[n as usize & 63] as char } else { '=' });
    }
    out
}

/// The inverse of [`base64`]; `None` for anything that is not standard padded base64.
pub fn unbase64(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for (i, chunk) in bytes.chunks(4).enumerate() {
        let last = (i + 1) * 4 == bytes.len();
        let pad = chunk.iter().rev().take_while(|&&c| c == b'=').count();
        if pad > 2 || (pad > 0 && !last) {
            return None;
        }
        let mut n = 0u32;
        for &c in &chunk[..4 - pad] {
            n = (n << 6) | u32::from(value(c)?);
        }
        n <<= 6 * pad as u32;
        out.push((n >> 16) as u8);
        if pad < 2 {
            out.push((n >> 8) as u8);
        }
        if pad < 1 {
            out.push(n as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trip_and_known_values() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        for len in 0..40u8 {
            let data: Vec<u8> = (0..len).map(|i| i.wrapping_mul(37)).collect();
            assert_eq!(unbase64(&base64(&data)).unwrap(), data);
        }
        assert_eq!(unbase64("Zg=").as_deref(), None);
        assert_eq!(unbase64("Z!==").as_deref(), None);
        assert_eq!(unbase64("Zg==Zg==").as_deref(), None);
    }

    #[test]
    fn a_ui_card_is_a_request_and_a_level_needs_no_muted() {
        let line = r#"{"id":1,"cmd":"ui","ui":"level","kind":"input","percent":30}"#;
        let r: Request = serde_json::from_str(line).unwrap();
        let level = Level { kind: LevelKind::Input, percent: 30, muted: false };
        assert_eq!(r.command, Command::Ui(Ui::Level(level)));
        let level = Level { kind: LevelKind::Brightness, percent: 5, muted: true };
        let line = serde_json::to_string(&Command::Ui(Ui::Level(level)));
        assert_eq!(line.unwrap(), r#"{"cmd":"ui","ui":"level","kind":"brightness","percent":5,"muted":true}"#);
        assert!(serde_json::from_str::<Request>(r#"{"id":1,"cmd":"ui","ui":"nope"}"#).is_err());
    }

    #[test]
    fn requests_have_the_documented_shape() {
        let r: Request = serde_json::from_str(r#"{"id":3,"cmd":"dismiss","target":{"group":4}}"#).unwrap();
        assert_eq!(r, Request { id: 3, command: Command::Dismiss { target: Target::Group(4) } });
        let r: Request = serde_json::from_str(r#"{"id":1,"cmd":"dismiss","target":"all"}"#).unwrap();
        assert_eq!(r.command, Command::Dismiss { target: Target::All });
        let r: Request = serde_json::from_str(r#"{"id":1,"cmd":"mode","op":{"toggle":"do-not-disturb"}}"#).unwrap();
        assert_eq!(r.command, Command::Mode { op: ModeOp::Toggle("do-not-disturb".into()) });
        let r: Request = serde_json::from_str(r#"{"id":1,"cmd":"invoke","action":"x"}"#).unwrap();
        assert_eq!(r.command, Command::Invoke { notification: None, action: Some("x".into()) });
        let r: Request = serde_json::from_str(r#"{"id":9,"cmd":"history","future":true}"#).unwrap();
        assert_eq!(r.command, Command::History);
        assert!(serde_json::from_str::<Request>(r#"{"id":1,"cmd":"nope"}"#).is_err());
        let line = serde_json::to_string(&Request { id: 2, command: Command::Ping }).unwrap();
        assert_eq!(line, r#"{"id":2,"cmd":"ping"}"#);
    }

    #[test]
    fn replies_and_events_have_the_documented_shape() {
        assert_eq!(serde_json::to_string(&Reply::ok(1, &vec![1, 2])).unwrap(), r#"{"id":1,"ok":[1,2]}"#);
        let e = serde_json::to_string(&Reply::err(1, ErrorCode::NotFound, "no 5")).unwrap();
        assert_eq!(e, r#"{"id":1,"err":{"code":"not-found","msg":"no 5"}}"#);
        let ev = serde_json::to_string(&Event::Closed { id: 4, reason: CloseReason::Dismissed }).unwrap();
        assert_eq!(ev, r#"{"event":"closed","id":4,"reason":"dismissed"}"#);
        let back: Event = serde_json::from_str(&ev).unwrap();
        assert_eq!(back, Event::Closed { id: 4, reason: CloseReason::Dismissed });
    }

    #[test]
    fn socket_names_follow_the_display() {
        let p = socket_path(Path::new("/run/user/1"), "wayland-1".as_ref());
        assert_eq!(p, Path::new("/run/user/1/desk-notify-wayland-1.sock"));
        assert_eq!(socket_path(Path::new("/r"), "a/b".as_ref()), Path::new("/r/desk-notify-a_b.sock"));
    }
}
