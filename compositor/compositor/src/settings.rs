//! The shape of the configuration. The values are in `config.rs`; the core only
//! sees these types.

use std::time::Duration;

use crate::{
    api::{Api, Event},
    model::layout::{Direction, Mode},
};

pub struct Config {
    /// The first one is shown at startup.
    pub workspaces: &'static [Workspace],
    /// Held with a workspace's key to show it.
    pub show_mods: Mods,
    /// Held with a workspace's key to move the focused window there.
    pub move_mods: Mods,
    pub binds: &'static [Bind],
    /// Called for every event; see `crate::api`.
    pub on_event: fn(&mut dyn Api, &Event),
    /// Run when Super is pressed and released on its own.
    pub super_tap: Option<Action>,
    /// Shell commands run once the compositor is up.
    pub autostart: &'static [&'static str],
    /// Desktop tools the compositor starts itself, each with a grant, and starts again when they die.
    pub tools: &'static [Tool],
    /// A second launch of a workspace app is suppressed for this long.
    pub launch_cooldown: Duration,
    /// How long keys are held for a program started by `Action::Open`, and then forgotten.
    pub typeahead_timeout: Duration,
    pub border: Border,
    /// Pixels between tiles, and between them and the edges; 0 for none.
    pub gap: i32,
    /// A tiled window that is the only one on its workspace gets no gap, no border and square corners.
    pub smart_gaps: bool,
    /// The same for monocle, whatever the number of windows: the one shown gets no gap, no border, square corners.
    pub smart_gaps_monocle: bool,
    /// How round windows' corners are, in pixels, the border's included; 0 keeps them square. A window that fills
    /// its monitor stays square.
    pub corner_radius: i32,
    /// 0xRRGGBBAA, like all colors.
    pub background: u32,
    /// Pixels a divider moves per resize.
    pub resize_step: i32,
    pub keyboard: Keyboard,
    /// Devices that differ from the rest.
    pub devices: &'static [Device],
    pub touchpad: Touchpad,
    pub cursor: Cursor,
    /// The program that locks the screen, found in `PATH` (`lock/` in the desk repository).
    pub lock_command: &'static str,
    /// The password prompt for grants (`compositor/prompt/` in the desk repository): an absolute path, to a file only
    /// root can change, as its answer gives access.
    pub prompt_command: &'static str,
    pub hub: Hub,
    /// Monitors whose name starts with this are placed rightmost.
    pub internal_output_prefix: &'static str,
}

/// What the user's `compositor.toml` may change while the compositor runs: how it looks. It starts as the
/// configuration's values (`Look::of`), and `user.rs` lays the file over them.
#[derive(Clone, Copy)]
pub struct Look {
    pub border: Border,
    pub gap: i32,
    pub smart_gaps: bool,
    pub smart_gaps_monocle: bool,
    pub corner_radius: i32,
    pub background: u32,
    pub resize_step: i32,
}

impl Look {
    pub fn of(config: &Config) -> Self {
        Self {
            border: config.border,
            gap: config.gap,
            smart_gaps: config.smart_gaps,
            smart_gaps_monocle: config.smart_gaps_monocle,
            corner_radius: config.corner_radius,
            background: config.background,
            resize_step: config.resize_step,
        }
    }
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

/// A tool of the desktop, started by absolute path with its grant.
pub struct Tool {
    /// Root owned, in directories only root can change (see `ipc/tools.rs`).
    pub path: &'static str,
    pub args: &'static [&'static str],
    /// What it may do, and no more: a ring holds more than one tool needs.
    pub scopes: &'static [protocol::Scope],
}

#[derive(Clone, Copy)]
pub struct Bind {
    pub mods: Mods,
    pub key: u32,
    pub action: Action,
    /// Also works on the lock screen.
    pub locked: bool,
    /// Acts again and again while held.
    pub repeat: bool,
}

/// The modifiers that must be held, no more and no fewer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Mods {
    pub logo: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

// Complete whether or not the current configuration uses all of it.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub enum Action {
    Spawn(&'static str),
    /// `Spawn`, for a program that takes the keyboard: what is typed until it has it is held for it. It says which it
    /// is by activating its surface with the `XDG_ACTIVATION_TOKEN` it is started with.
    Open(&'static str),
    Close,
    ToggleMonocle,
    /// Locks the screen.
    Lock,
    /// Brings the hub up in the view `Hub` asks for, or puts it away.
    ToggleHub,
    /// Like `ToggleHub`, but always the full hub.
    ToggleFullHub,
    /// Shows the hub's card over the windows, or puts it away (`MiniHub`).
    ToggleCard,
    /// Turns the focused window's dwindle split.
    ToggleSplit,
    Focus(Direction),
    Swap(Direction),
    Resize(Direction),
    /// Index into `Config::workspaces`.
    Show(usize),
    /// Index into `Config::workspaces`.
    MoveTo(usize),
    /// Anything the configuration can express through the API.
    Custom(fn(&mut dyn Api)),
    Quit,
}

pub struct Cursor {
    pub size: u32,
    /// Hide after the mouse has been still this long.
    pub hide_after: Option<Duration>,
    /// Hide while typing, until the mouse moves.
    pub hide_on_key_press: bool,
}

/// The hub: a launcher living on a background layer surface under the windows.
pub struct Hub {
    /// Namespace of the hub's layer surface.
    pub namespace: &'static str,
    /// Keep the hub drawn under the windows, so that it shows through gaps and translucent parts. Showing it is then
    /// marginally quicker. Off, it is there only when a monitor shows no window.
    pub under_windows: bool,
    /// What `ToggleHub` brings up on a workspace with windows.
    pub view: HubView,
    /// What it brings up on an empty one. With `Mini`, the full hub does not show through there by itself either.
    pub empty_view: HubView,
    pub mini: MiniHub,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HubView {
    /// The full hub: the windows of the monitor are hidden to show it.
    Full,
    /// The hub's card over the windows.
    Mini,
}

/// The hub's card over the windows.
pub struct MiniHub {
    /// Namespace of its layer surface; it is up while that takes the keyboard.
    pub namespace: &'static str,
    /// The hub to send the message to itself (`protocol::card_socket`), which is quicker than starting `command`.
    /// `None` for a card that is another program's.
    pub send: bool,
    /// Shows it, or puts it away when it is up: run when the message is not sent.
    pub command: &'static str,
}

#[derive(Clone, Copy)]
pub struct Border {
    pub width: i32,
    pub focused: u32,
    pub unfocused: u32,
}

/// What the keys of a keyboard mean.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Keymap {
    pub layout: &'static str,
    pub options: &'static str,
}

/// Overrides for one input device; `None` keeps the common setting.
pub struct Device {
    /// As libinput names it; the log lists each device as it appears.
    pub name: &'static str,
    pub keymap: Option<Keymap>,
    /// Pointer speed, -1.0 to 1.0.
    pub sensitivity: Option<f64>,
}

pub struct Keyboard {
    /// For keyboards without their own in `Config::devices`.
    pub keymap: Keymap,
    pub repeat_delay: i32,
    pub repeat_rate: i32,
}

pub struct Touchpad {
    pub tap: bool,
    pub natural_scroll: bool,
}
