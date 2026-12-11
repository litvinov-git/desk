//! The shape of the configuration. The values are in `config.rs`; the core only
//! sees these types.

use std::time::Duration;

use crate::model::layout::{Direction, Mode};

pub struct Config {
    /// The first one is shown at startup.
    pub workspaces: &'static [Workspace],
    /// Held with a workspace's key to show it.
    pub show_mods: Mods,
    /// Held with a workspace's key to move the focused window there.
    pub move_mods: Mods,
    pub binds: &'static [Bind],
    /// Run when Super is pressed and released on its own.
    pub super_tap: Option<Action>,
    /// Shell commands run once the compositor is up.
    pub autostart: &'static [&'static str],
    /// A second launch of a workspace app is suppressed for this long.
    pub launch_cooldown: Duration,
    pub border: Border,
    /// 0xRRGGBBAA, like all colors.
    pub background: u32,
    /// Pixels a divider moves per resize.
    pub resize_step: i32,
    pub keyboard: Keyboard,
    pub touchpad: Touchpad,
    pub cursor_size: u32,
    /// Monitors whose name starts with this are placed rightmost.
    pub internal_output_prefix: &'static str,
}

pub struct Workspace {
    pub name: &'static str,
    /// An XKB keysym of the Latin layout.
    pub key: u32,
    pub mode: Mode,
    /// Started when the workspace is selected and the app has no window; its
    /// windows open on this workspace.
    pub app: Option<App>,
}

pub struct App {
    /// `app_id` (X11: class) of the application's windows.
    pub app_id: &'static str,
    pub command: &'static str,
}

#[derive(Clone, Copy)]
pub struct Bind {
    pub mods: Mods,
    pub key: u32,
    pub action: Action,
}

/// The modifiers that must be held, no more and no fewer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Mods {
    pub logo: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum Action {
    Spawn(&'static str),
    Close,
    ToggleMonocle,
    Focus(Direction),
    Swap(Direction),
    Resize(Direction),
    /// Index into `Config::workspaces`.
    Show(usize),
    /// Index into `Config::workspaces`.
    MoveTo(usize),
    Quit,
}

pub struct Border {
    pub width: i32,
    pub focused: u32,
    pub unfocused: u32,
}

pub struct Keyboard {
    pub layout: &'static str,
    pub options: &'static str,
    pub repeat_delay: i32,
    pub repeat_rate: i32,
}

pub struct Touchpad {
    pub tap: bool,
    pub natural_scroll: bool,
}
