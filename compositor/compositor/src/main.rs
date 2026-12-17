mod api;
mod backend;
mod config;
mod handlers;
mod input;
mod ipc;
mod model;
mod render;
mod settings;
mod state;
mod user;
mod wm;

use smithay::reexports::{
    calloop::{
        EventLoop,
        signals::{Signal, Signals},
    },
    wayland_server::Display,
};

use crate::{backend::Backend, state::State};

const USAGE: &str = "usage: compositor [--winit | --tty] [-c COMMAND]
       compositor wallpaper    prepare the wallpaper now (the compositor also does, when the config has changed)
The wallpaper, its blur and dimming are set in ~/.config/desk/theme.toml, and
~/.config/desk/compositor.toml overrides them:
    wallpaper = \"~/Pictures/picture.jpg\"
    blur = 24    # radius on a monitor 1080 high; 0 keeps it sharp
    dim = 50     # percent darker
It also has the gaps, border colours, corner radius and some keys (see src/user.rs); it is read again when it changes, and on SIGHUP.";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // A short run of its own: it decodes the picture (`render/paper.rs`).
    if std::env::args().nth(1).as_deref() == Some("wallpaper") && std::env::args().len() == 2 {
        return Ok(render::paper::WALLPAPER.apply()?);
    }

    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "info,smithay=warn".into());
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    // Without a choice, open a window if there is a compositor to open it in.
    let mut nested =
        std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some();
    let mut startup = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--winit" => nested = true,
            "--tty" => nested = false,
            "-c" => startup = Some(args.next().ok_or(USAGE)?),
            _ => return Err(USAGE.into()),
        }
    }

    // `SIGUSR1` locks the screen, `SIGHUP` reads `compositor.toml` again, and `SIGTERM` (what `loginctl
    // terminate-session` sends on logout) and `SIGINT` leave the loop, so that the seat and the DRM device are
    // released and the login manager gets its VT back. Set up before any thread exists, so that all of them leave
    // the signals to the event loop.
    let signals = Signals::new(&[
        Signal::SIGUSR1,
        Signal::SIGHUP,
        Signal::SIGTERM,
        Signal::SIGINT,
    ])?;

    let mut event_loop: EventLoop<'static, State> = EventLoop::try_new()?;
    let handle = event_loop.handle();
    let display = Display::new()?;
    let signal = event_loop.get_signal();

    // The only place that knows where the configuration comes from.
    let config = &config::CONFIG;
    let new_state = |backend| State::new(config, display, handle.clone(), signal, backend);
    let mut state = if nested {
        let (winit, events) = backend::winit::init()?;
        let mut state = new_state(Backend::Winit(Box::new(winit)))?;
        backend::winit::start(&mut state, &handle, events)?;
        state
    } else {
        let (udev, sources) = backend::udev::init()?;
        let mut state = new_state(Backend::Udev(Box::new(udev)))?;
        backend::udev::start(&mut state, &handle, sources)?;
        state
    };
    tracing::info!(socket = ?state.socket_name, "listening");
    state.reload_user();
    if let Err(err) = user::watch(&handle) {
        tracing::warn!(%err, "compositor.toml is not watched; SIGHUP reads it");
    }
    state.start_ipc();
    let socket = state.socket_name.clone();
    if let Err(err) = state.paper.start(&handle, socket) {
        tracing::warn!(%err, "no wallpaper");
    }
    handle.insert_source(signals, |event, _, state| match event.signal() {
        Signal::SIGHUP => state.reload_user(),
        Signal::SIGTERM | Signal::SIGINT => state.loop_signal.stop(),
        _ => state.lock_screen(),
    })?;
    state.start_lock_watchdog();

    state.start_xwayland();
    if !nested {
        // So that D-Bus activated programs (mako) find us.
        state.spawn(
            "dbus-update-activation-environment --systemd WAYLAND_DISPLAY DISPLAY \
             XDG_SESSION_TYPE XDG_CURRENT_DESKTOP",
        );
    }
    // After X11, so that what they start finds it.
    state.start_tools();
    for command in config.autostart.iter().copied().chain(startup.as_deref()) {
        state.spawn(command);
    }

    // Starts the cursor's idle timer, and lets hooks react to the monitors.
    state.pointer_used();
    state.refresh();

    event_loop.run(None, &mut state, |state| {
        state.refresh();
        if !nested {
            backend::udev::render(state);
        } else if std::mem::take(&mut state.needs_redraw) {
            backend::winit::schedule(state);
        }
        if let Err(err) = state.display_handle.flush_clients() {
            tracing::warn!(?err, "failed to flush clients");
        }
    })?;

    state.stop_xwayland();
    Ok(())
}
