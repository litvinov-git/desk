//! Grants: what a process may do beyond the safe commands, and the shapes
//! `docs/control.md` describes. Plain data, as the rest of this crate.

use serde::{Deserialize, Serialize};

/// One kind of power a grant carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Scope {
    /// The window list, with titles and geometry.
    Inspect,
    /// Screenshots.
    Capture,
    /// Key presses.
    Input,
    /// Focusing, closing and moving windows.
    Windows,
    /// Starting programs.
    Spawn,
}

impl Scope {
    pub const ALL: [Scope; 5] = [
        Scope::Inspect,
        Scope::Capture,
        Scope::Input,
        Scope::Windows,
        Scope::Spawn,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Scope::Inspect => "inspect",
            Scope::Capture => "capture",
            Scope::Input => "input",
            Scope::Windows => "windows",
            Scope::Spawn => "spawn",
        }
    }

    pub fn parse(word: &str) -> Option<Scope> {
        Scope::ALL.into_iter().find(|s| s.name() == word)
    }
}

/// A named bundle of scopes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Ring {
    Observe,
    Interact,
    Control,
}

impl Ring {
    pub fn scopes(self) -> &'static [Scope] {
        match self {
            Ring::Observe => &[Scope::Inspect],
            Ring::Interact => &[Scope::Inspect, Scope::Windows, Scope::Input],
            Ring::Control => &Scope::ALL,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Ring::Observe => "observe",
            Ring::Interact => "interact",
            Ring::Control => "control",
        }
    }

    pub fn parse(word: &str) -> Option<Ring> {
        [Ring::Observe, Ring::Interact, Ring::Control]
            .into_iter()
            .find(|r| r.name() == word)
    }
}

/// A live grant, as `grants` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantInfo {
    pub id: u64,
    /// The grant it was delegated from.
    pub parent: Option<u64>,
    pub pid: u32,
    /// What the process was running when the grant was made.
    pub exe: String,
    pub scopes: Vec<Scope>,
    /// Applies to everything the process starts as well.
    pub descendants: bool,
    /// Seconds left; `None` is until the process exits or the grant is revoked.
    pub expires_in: Option<u64>,
    /// Made by the compositor's configuration, not on request.
    pub startup: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Geometry {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// A window, as `windows` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowInfo {
    /// Stays the same for the window's life; unique within a compositor run.
    pub id: u64,
    pub app_id: Option<String>,
    pub title: Option<String>,
    pub workspace: String,
    pub focused: bool,
    /// Its workspace is on a monitor.
    pub shown: bool,
    /// In global coordinates; only for windows that are shown.
    pub geometry: Option<Geometry>,
}
