//! The hub: a launcher, a clock and quiet system stats on a background layer surface, always there under the
//! windows. The compositor hides the windows (Super tapped) or an empty workspace shows it, and gives it the keyboard.
//! See `CLAUDE.md` and `docs/`.

mod apps;
mod audio;
mod blu;
mod clips;
mod icons;
mod input;
mod memory;
mod menu;
mod mini;
mod net;
mod notifs;
mod pages;
mod paper;
mod status;
mod tools;
mod toplevels;
mod ui;
mod usage;
mod wallpapers;
mod wl;
mod zoom;

const USAGE: &str = "usage: hub [--list]
       hub mini [apps|menu|top|net|blu|aud|clp|wrk|pic|mus]
                        show the running hub's mini card, or put it away
       hub wallpaper    prepare the wallpaper now (the hub also does, when the config has changed)
The wallpaper, its blur and dimming are set in ~/.config/desk/theme.toml, and ~/.config/desk/hub.toml overrides them:
    wallpaper = \"~/Pictures/picture.jpg\"
    blur = 24
    dim = 50
and `processes = true` there gives the processes a column of their own; `notifications = false` leaves out
the notification center's.
The card's figures are read also while it is away, to be current as it comes up, unless `background_stats = false`.
The clipboard's history (clp) is in memory only; `clipboard_save = true` in hub.toml also keeps it on disk.";

fn main() {
    // The compositor runs the file it checked (`/proc/self/fd/N`), which would name the process after the number.
    // Safety: the name is a C string that outlives the call.
    unsafe { libc::prctl(libc::PR_SET_NAME, c"hub".as_ptr()) };
    match std::env::args().nth(1).as_deref() {
        // The applications as the hub sees them, for checking the desktop files.
        Some("--list") => {
            for app in apps::load() {
                println!("{}\t{}\t{}\t{}", app.id, app.name, app.icon, app.command());
            }
            return;
        }
        Some("mini") if std::env::args().len() <= 3 => {
            let pane = std::env::args().nth(2);
            if pane.as_deref().is_some_and(|name| menu::Pane::named(name).is_none()) {
                exit(USAGE);
            }
            if let Err(err) = mini::send(pane.as_deref()) {
                eprintln!("hub: no hub to ask: {err}");
                std::process::exit(1);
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
        // The small pictures of `pic`, in a process of their own (`wallpapers.rs`).
        Some("thumbnails") if std::env::args_os().len() == 3 => {
            let cache = std::env::args_os().nth(2).unwrap_or_default();
            if let Err(err) = wallpapers::thumbnails(cache.as_ref()) {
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
    // Without the socket the hub works and `hub mini` does not.
    let socket = mini::listen().inspect_err(|err| eprintln!("hub: no socket for `hub mini`: {err}")).ok();
    if let Err(err) = wl::run(socket) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usage_names_every_pane() {
        let listed = USAGE.split_once("mini [").and_then(|(_, rest)| rest.split_once(']')).unwrap().0;
        assert!(listed.split('|').all(|name| menu::Pane::named(name).is_some()));
        let widgets = deskkit::actions::ACTIONS.iter().filter(|a| menu::Pane::of(a.0).is_some()).count();
        assert_eq!(listed.split('|').count(), 2 + widgets);
    }
}
