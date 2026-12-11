use serde::{Deserialize, Serialize};

use crate::event::EventKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// What `run` does: the key actions that act on the session and cannot end it.
/// There is no spawning of arbitrary commands here, on purpose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    Close,
    ToggleMonocle,
    ToggleSplit,
    Focus(Direction),
    Swap(Direction),
    Resize(Direction),
    /// Shows the workspace of that name on the focused monitor.
    Show(String),
    /// Sends the focused window to the workspace of that name.
    MoveTo(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "kebab-case")]
pub enum Command {
    /// Optional. Names the version the client speaks; the reply is [`crate::Hello`].
    Hello {
        v: u32,
    },
    Monitors,
    Workspaces,
    /// The focused window, or `null`.
    Focused,
    Locked,
    Run {
        action: Action,
    },
    /// Locks the screen. Unlocking is never possible from here.
    Lock,
    MonitorEnable {
        name: String,
        enabled: bool,
    },
    /// Quarter turns, 0 to 3.
    MonitorRotate {
        name: String,
        rotation: u8,
    },
    /// Turns this connection into an event stream, for these kinds of event. A
    /// later `subscribe` replaces the earlier one; an empty list ends it.
    Subscribe {
        events: Vec<EventKind>,
    },
}

impl Command {
    /// Every `cmd` value, to tell an unknown command from bad arguments.
    pub(crate) const NAMES: [&str; 10] = [
        "hello",
        "monitors",
        "workspaces",
        "focused",
        "locked",
        "run",
        "lock",
        "monitor-enable",
        "monitor-rotate",
        "subscribe",
    ];
}

/// A command and the number its reply will carry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    #[serde(flatten)]
    pub command: Command,
}
