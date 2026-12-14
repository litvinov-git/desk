//! The compositor's socket, for what the tool asks it: which monitor is active, where the focused window is, and where
//! all the shown ones are. All optional: without the compositor's socket the tool still works, with the first monitor
//! and no window to choose.

use std::time::Duration;

use protocol::{Command, Focused, Monitor, WindowArea, client};

fn ask<T: serde::de::DeserializeOwned>(command: Command) -> Option<T> {
    client::ask(command, Duration::from_secs(2))
}

/// The monitor that has the focus.
pub fn active_monitor() -> Option<String> {
    let monitors: Vec<Monitor> = ask(Command::Monitors)?;
    monitors.into_iter().find(|m| m.active && m.enabled).map(|m| m.name)
}

/// The focused window: the monitor showing it and its area on that monitor, in logical pixels.
pub fn focused_window() -> Option<(String, [i32; 4])> {
    let focused: Option<Focused> = ask(Command::Focused)?;
    let focused = focused?;
    Some((focused.monitor?, focused.area?))
}

/// Every shown window, bottom to top. A compositor from before `window-areas` gives the focused one only.
pub fn window_areas() -> Vec<WindowArea> {
    ask(Command::WindowAreas).unwrap_or_else(|| {
        focused_window().into_iter().map(|(monitor, area)| WindowArea { monitor, area, focused: true }).collect()
    })
}
