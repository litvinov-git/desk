//! `desk-notify`: the desktop's notification daemon. [`run`] is the whole program; the popups plug in as a
//! [`popup::Presenter`] (`notif/docs/popup.md`).

pub mod control;
pub mod daemon;
pub mod dbus;
pub mod popup;
pub mod ui;
pub mod view;

use std::{env, path::PathBuf, sync::mpsc};

use notif_core::{Config, wire::socket_path};

/// What the program is given.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// The config file; `~/.config/desk/notif.toml` if absent.
    pub config: Option<PathBuf>,
}

/// The default config file.
pub fn config_path() -> Option<PathBuf> {
    Some(base::config_home()?.join("desk/notif.toml"))
}

/// Claims the bus name, binds the control socket and serves until stopped. `presenter` gets the [`popup::Feedback`]
/// for its way back. Gives an error to print if it cannot start (the name is taken, the config does not parse...).
pub fn run(
    options: Options,
    presenter: impl FnOnce(popup::Feedback) -> Box<dyn popup::Presenter>,
) -> Result<(), String> {
    let config_path = options.config.or_else(config_path).ok_or("no home directory for the config")?;
    let config = Config::load(&config_path).map_err(|e| e.to_string())?;
    let runtime = env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR is not set")?;
    let socket = socket_path(runtime.as_ref(), &env::var_os("WAYLAND_DISPLAY").unwrap_or_default());

    let (tx, rx) = mpsc::channel();
    // The name first: it is what makes this the only instance, and so the one that may replace the socket.
    let bus = dbus::Bus::claim(tx.clone())?;
    let listener = control::bind(&socket).map_err(|e| format!("cannot bind {}: {e}", socket.display()))?;
    control::serve(listener, tx.clone());

    let presenter = presenter(popup::Feedback { tx });
    daemon::Daemon::new(config, config_path, bus, presenter).run(rx);
    let _ = std::fs::remove_file(&socket);
    Ok(())
}
