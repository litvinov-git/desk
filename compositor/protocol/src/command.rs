use serde::{Deserialize, Serialize};

use crate::{event::EventKind, grant::Scope};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// A mouse button, for `click` and `drag`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Button {
    #[default]
    Left,
    Right,
    Middle,
}

fn once() -> u8 {
    1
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
    /// Where the windows that are shown are, as a list of [`crate::WindowArea`]:
    /// rectangles only, for choosing one on the screen. Which program or title
    /// each is stays with `windows`.
    WindowAreas,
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
    /// The live grants, as a list of [`crate::GrantInfo`].
    Grants,
    /// Asks for a grant for a process: the requester itself, one it started or
    /// one it was started by. Needs the user's approval; see `docs/control.md`.
    Grant {
        scopes: Vec<Scope>,
        /// Seconds; none is until the process exits.
        #[serde(default)]
        ttl: Option<u64>,
        pid: u32,
        /// The grant covers what the process starts later too.
        #[serde(default)]
        descendants: bool,
        /// What the requester says it will run as that process, for the prompt
        /// (`cctl allow`). It cannot be checked and is shown as a claim.
        #[serde(default)]
        command: Vec<String>,
    },
    /// Passes some of the requester's own grant to one of its descendants.
    Delegate {
        pid: u32,
        scopes: Vec<Scope>,
        #[serde(default)]
        ttl: Option<u64>,
        #[serde(default)]
        descendants: bool,
    },
    /// Ends a grant and every grant made from it. Without `grant`, the
    /// requester's own. Ending grants is open to every connection: it can only
    /// take power away.
    Revoke {
        #[serde(default)]
        grant: Option<u64>,
    },
    /// Whether the requester holds this scope; an error if not.
    Can {
        scope: Scope,
    },
    /// Needs `inspect`.
    Windows,
    /// Needs `windows`. Shows the window's workspace and focuses the window.
    FocusWindow {
        window: u64,
    },
    /// Needs `windows`. Asks the window to close.
    CloseWindow {
        window: u64,
    },
    /// Needs `windows`. Shows the window's workspace, focuses the window and
    /// sends it to the workspace of that name.
    MoveWindow {
        window: u64,
        workspace: String,
    },
    /// Needs `spawn`. A program and its arguments, never a shell line.
    Spawn {
        argv: Vec<String>,
    },
    /// Needs `input`. Presses the keys (Linux evdev codes) in order and
    /// releases them in reverse, to the focused window only: the compositor's
    /// own key bindings never see them.
    Key {
        keys: Vec<u32>,
    },
    /// Needs `input`, as the other pointer commands. Moves the pointer. `x` and
    /// `y` are global coordinates (a screenshot's pixels on a single monitor),
    /// or, with `window`, relative to that window's content; then the point must
    /// be on that window and nothing may cover it. The compositor's own pointer
    /// bindings never see any of these.
    PointerMove {
        x: i32,
        y: i32,
        #[serde(default)]
        window: Option<u64>,
    },
    /// Moves there and clicks, `count` times (1 to 3).
    Click {
        x: i32,
        y: i32,
        #[serde(default)]
        button: Button,
        #[serde(default = "once")]
        count: u8,
        #[serde(default)]
        window: Option<u64>,
    },
    /// Moves there and turns the wheel by whole notches; positive `dy` is down.
    Scroll {
        x: i32,
        y: i32,
        #[serde(default)]
        dx: i32,
        #[serde(default)]
        dy: i32,
        #[serde(default)]
        window: Option<u64>,
    },
    /// Presses at the first point, goes through the others in straight lines and
    /// releases at the last. Takes time; the reply comes when the button is up.
    /// The user touching the keyboard or mouse stops it.
    Drag {
        points: Vec<[i32; 2]>,
        #[serde(default)]
        button: Button,
        #[serde(default)]
        window: Option<u64>,
    },
}

impl Command {
    /// Every `cmd` value, to tell an unknown command from bad arguments.
    pub(crate) const NAMES: [&str; 26] = [
        "hello",
        "monitors",
        "workspaces",
        "focused",
        "window-areas",
        "locked",
        "run",
        "lock",
        "monitor-enable",
        "monitor-rotate",
        "subscribe",
        "grants",
        "grant",
        "delegate",
        "revoke",
        "can",
        "windows",
        "focus-window",
        "close-window",
        "move-window",
        "spawn",
        "key",
        "pointer-move",
        "click",
        "scroll",
        "drag",
    ];
}

/// A command and the number its reply will carry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    #[serde(flatten)]
    pub command: Command,
}
