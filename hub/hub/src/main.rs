//! The hub: a launcher, a clock and quiet system stats on a background layer surface, always there under the
//! windows. The compositor hides the windows (Super tapped) or an empty workspace shows it, and gives it the keyboard.
//! See `CLAUDE.md` and `docs/`.

mod apps;
mod audio;
mod clock;
mod icons;
mod input;
mod menu;
mod net;
mod paper;
mod status;
mod ui;
mod usage;
mod wl;
mod zoom;

const USAGE: &str = "usage: hub [--list]
       hub wallpaper    prepare the wallpaper now (the hub also does, when the config has changed)
The wallpaper, its blur and dimming are set in ~/.config/desk/theme.toml, and ~/.config/desk/hub.toml overrides them:
    wallpaper = \"~/Pictures/picture.jpg\"
    blur = 24
    dim = 50
and `processes = true` there gives the processes a column of their own.";

fn main() {
    match std::env::args().nth(1).as_deref() {
        // The applications as the hub sees them, for checking the desktop files.
        Some("--list") => {
            for app in apps::load() {
                println!("{}\t{}\t{}\t{}", app.id, app.name, app.icon, app.command());
            }
            return;
        }
        Some("wallpaper") if std::env::args().len() == 2 => {
            if let Err(err) = paper::WALLPAPER.apply() {
                eprintln!("hub: {err}");
                std::process::exit(1);
            }
            return;
        }
        Some(_) => exit(USAGE),
        None => {}
    }
    // One hub per display; a second one leaves quietly (`hub-session` then stops too).
    let Some(_lock) = single_instance() else { return };
    if let Err(err) = wl::run() {
        eprintln!("hub: {err}");
        // 3: the compositor is gone, which `hub-session` takes as the end of the session.
        std::process::exit(if wl::compositor_gone() { 3 } else { 1 });
    }
}

fn exit(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(2)
}

/// Takes the lock of this display's hub; `None` if another process holds it. Held until the process ends.
fn single_instance() -> Option<std::fs::File> {
    use std::os::fd::AsRawFd;
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, Into::into);
    let display = std::env::var("WAYLAND_DISPLAY").unwrap_or_default().replace('/', "_");
    let file = std::fs::File::create(dir.join(format!("hub-{display}.lock"))).ok()?;
    // Safety: flock on a file descriptor we own.
    (unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0).then_some(file)
}
