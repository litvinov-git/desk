use serde::{Deserialize, Serialize};

/// The layout of a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Dwindle,
    Monocle,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Monitor {
    pub name: String,
    pub enabled: bool,
    /// Has focus.
    pub active: bool,
    /// Quarter turns, 0 to 3.
    pub rotation: u8,
    /// The workspace it shows.
    pub workspace: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    pub name: String,
    pub mode: Mode,
    /// The monitor showing it, if any.
    pub monitor: Option<String>,
    pub windows: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Focused {
    pub workspace: String,
    pub app_id: Option<String>,
    /// The monitor showing the window, and the window's area on it (`[x, y, width, height]`, logical pixels from the
    /// monitor's top left corner, border included). `None` while the window is not shown.
    #[serde(default)]
    pub monitor: Option<String>,
    #[serde(default)]
    pub area: Option<[i32; 4]>,
}

/// A shown window's place, as `window-areas` lists it, bottom to top.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowArea {
    pub monitor: String,
    /// `[x, y, width, height]`, logical pixels from the monitor's top left
    /// corner, border included.
    pub area: [i32; 4],
    /// The window `focused` describes.
    pub focused: bool,
}

/// The reply to `hello`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub v: u32,
    pub name: String,
}
