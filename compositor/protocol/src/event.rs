use serde::{Deserialize, Serialize};

use crate::types::Mode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Switch {
    /// On means closed.
    Lid,
    /// On means folded into a tablet.
    TabletMode,
}

/// Sent after the change it describes has happened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "kebab-case")]
pub enum Event {
    MonitorAdded {
        name: String,
    },
    MonitorRemoved {
        name: String,
    },
    Switch {
        switch: Switch,
        on: bool,
    },
    /// A monitor shows another workspace.
    Workspace {
        monitor: String,
        from: String,
        to: String,
    },
    Layout {
        workspace: String,
        mode: Mode,
    },
    Focus {
        workspace: String,
        app_id: Option<String>,
    },
    Lock {
        locked: bool,
    },
}

/// What a client asks for with `subscribe`: the `event` names of [`Event`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EventKind {
    MonitorAdded,
    MonitorRemoved,
    Switch,
    Workspace,
    Layout,
    Focus,
    Lock,
}

impl Event {
    pub fn kind(&self) -> EventKind {
        match self {
            Event::MonitorAdded { .. } => EventKind::MonitorAdded,
            Event::MonitorRemoved { .. } => EventKind::MonitorRemoved,
            Event::Switch { .. } => EventKind::Switch,
            Event::Workspace { .. } => EventKind::Workspace,
            Event::Layout { .. } => EventKind::Layout,
            Event::Focus { .. } => EventKind::Focus,
            Event::Lock { .. } => EventKind::Lock,
        }
    }
}
