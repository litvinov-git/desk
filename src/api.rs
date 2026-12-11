//! What code in the configuration may ask of the compositor, and what it is
//! told about. Key actions and event hooks are written against this alone.

// The API is complete whether or not the current configuration uses all of it.
#![allow(dead_code)]

use crate::settings::Action;

/// Passed to `Config::on_event` after the change it describes has happened.
#[derive(Debug, Clone)]
pub enum Event {
    /// A monitor was plugged in or enabled, including those found at startup.
    MonitorAdded { name: String },
    /// A monitor was unplugged or disabled.
    MonitorRemoved { name: String },
    /// A hardware switch was flipped.
    Switch { switch: Switch, on: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    /// On means closed.
    Lid,
    /// On means folded into a tablet.
    TabletMode,
}

/// A connected monitor.
#[derive(Debug, Clone)]
pub struct Monitor {
    pub name: String,
    pub enabled: bool,
    /// Has focus.
    pub active: bool,
    /// Quarter turns, 0 to 3, as in `wl_output.transform`.
    pub rotation: u8,
}

pub trait Api {
    /// Runs a shell command.
    fn spawn(&mut self, command: &str);
    /// Does what a key bound to the action would.
    fn run(&mut self, action: Action);
    /// Locks the screen with the built in lock screen.
    fn lock(&mut self);
    fn monitors(&self) -> Vec<Monitor>;
    /// Turns a connected monitor off or back on. Lasts until changed again.
    fn set_monitor_enabled(&mut self, name: &str, enabled: bool);
    /// Quarter turns, as `Monitor::rotation`. Lasts until changed again.
    fn set_monitor_rotation(&mut self, name: &str, rotation: u8);
}
