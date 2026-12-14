//! The desktop's screenshot tool. `desk-screenshot [region|screen|window]`: takes the picture with
//! ext-image-copy-capture, saves a PNG and puts it on the Wayland clipboard. See `screenshot/CLAUDE.md`.

mod app;
mod image;
mod ipc;
mod select;

use std::{
    ffi::CStr,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    thread,
};

use deskkit::{
    capture,
    theme::{self, Theme},
};
use smithay_client_toolkit::reexports::calloop::EventLoop;
use wayland_client::{Connection, globals::registry_queue_init};

use self::{
    app::{App, Shot, Start},
    image::{Image, Rect},
    select::Window,
};

type Error = Box<dyn std::error::Error>;

const USAGE: &str = "usage: desk-screenshot [region|screen|window] [--all] [--dir DIR] [--file PATH] [--no-save] \
                     [--no-copy] [--no-notify]

  (none)   an overlay on a frozen picture of the screen, with a key guide: Enter takes the screen, w the focused
           window, a click the window under the pointer, a drag its region (with Shift: kept to adjust); the motion
           keys choose a window, r a region to adjust (taken only when confirmed), Space or Enter takes it;
           Escape or the right button goes back
  region   the same overlay, starting with a region
  screen   the monitor that has the focus; with --all, every monitor side by side
  window   the focused window
  --dir    where the PNG goes (default ~/Pictures/Screenshots, named by date and time)
  --file   the exact file, instead of --dir
  --no-save / --no-copy   do only the other half";

#[derive(PartialEq, Eq, Clone, Copy)]
enum Mode {
    /// The overlay, choosing there.
    Pick,
    Region,
    Screen,
    Window,
}

struct Options {
    mode: Mode,
    all: bool,
    dir: Option<PathBuf>,
    file: Option<PathBuf>,
    save: bool,
    copy: bool,
    notify: bool,
}

fn parse(args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut options =
        Options { mode: Mode::Pick, all: false, dir: None, file: None, save: true, copy: true, notify: true };
    let mut args = args;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "region" => options.mode = Mode::Region,
            "screen" => options.mode = Mode::Screen,
            "window" => options.mode = Mode::Window,
            "--all" => options.all = true,
            "--dir" => options.dir = Some(args.next().ok_or(USAGE)?.into()),
            "--file" => options.file = Some(args.next().ok_or(USAGE)?.into()),
            "--no-save" => options.save = false,
            "--no-copy" => options.copy = false,
            "--no-notify" => options.notify = false,
            _ => return Err(USAGE.into()),
        }
    }
    if !options.save && !options.copy {
        return Err("--no-save and --no-copy leave nothing to do".into());
    }
    Ok(options)
}

fn main() -> ExitCode {
    let options = match parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };
    match run(&options) {
        Ok(Some(message)) => {
            println!("{message}");
            notify(&options, "Screenshot", &message);
            ExitCode::SUCCESS
        }
        // Cancelled.
        Ok(None) => ExitCode::from(1),
        Err(err) => {
            eprintln!("desk-screenshot: {err}");
            notify(&options, "Screenshot failed", &err.to_string());
            ExitCode::from(1)
        }
    }
}

fn run(options: &Options) -> Result<Option<String>, Error> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init(&conn)?;
    let event_loop: EventLoop<App> = EventLoop::try_new()?;
    let mut app = App::new(&globals, &queue.handle(), event_loop.handle())?;
    // Output names and sizes arrive after the first round.
    queue.roundtrip(&mut app)?;
    queue.roundtrip(&mut app)?;

    // The overlay's look, on the side: looking the fonts up can take a moment.
    let look = matches!(options.mode, Mode::Pick | Mode::Region).then(|| thread::spawn(look));
    let shots = app.capture(&mut queue)?;
    let active = || {
        let name = ipc::active_monitor();
        shots.iter().position(|s| Some(&s.name) == name.as_ref()).unwrap_or(0)
    };
    let picture = match options.mode {
        Mode::Pick | Mode::Region => {
            let windows = ipc::window_areas()
                .into_iter()
                .filter_map(|w| {
                    let monitor = shots.iter().position(|s| s.name == w.monitor)?;
                    let [x, y, width, height] = w.area;
                    Some(Window { monitor, rect: Rect::new(x, y, width, height), focused: w.focused })
                })
                .collect();
            let (egui, palette) = look.ok_or("no look")?.join().map_err(|_| "the look could not be set up")?;
            let action = (options.mode == Mode::Region).then_some(capture::Action::Region);
            let start = Start { active: active(), windows, action, egui, palette };
            match app.choose(&conn, queue, event_loop, &shots, start)? {
                Some((index, Some(area))) => cut(&shots[index], area)?,
                Some((index, None)) => shots[index].image.clone(),
                None => return Ok(None),
            }
        }
        Mode::Screen if options.all => stitch(&shots),
        Mode::Screen => shots[active()].image.clone(),
        Mode::Window => {
            let (monitor, [x, y, w, h]) = ipc::focused_window().ok_or("no focused window (or no compositor socket)")?;
            let shot = shots.iter().find(|s| s.name == monitor).ok_or("the window's monitor was not captured")?;
            cut(shot, Rect::new(x, y, w, h))?
        }
    };

    let png = picture.png()?;
    let mut done = Vec::new();
    if options.save {
        let path = match &options.file {
            Some(path) => path.clone(),
            None => free_name(&options.dir.clone().unwrap_or_else(default_dir))?,
        };
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, &png)?;
        done.push(format!("saved {}", path.display()));
    }
    if options.copy {
        match copy(&png) {
            Ok(()) => done.push("copied".into()),
            // The file is already safe; say what did not work.
            Err(err) if options.save => done.push(format!("not copied ({err})")),
            Err(err) => return Err(err),
        }
    }
    Ok(Some(done.join(", ")))
}

/// The desktop's theme and fonts, on a context of its own.
fn look() -> (egui::Context, deskkit::theme::Palette) {
    let theme = deskkit::file::default_path()
        .and_then(|path| deskkit::file::load(&path).map_err(|err| eprintln!("theme: {err}")).ok())
        .unwrap_or_else(Theme::desk);
    let egui = egui::Context::default();
    // Its few words are all Latin, and the overlay should be up at once.
    theme::install_latin(&egui, &theme);
    (egui, theme.palette)
}

/// A region of a monitor given in logical pixels, from the monitor's picture.
fn cut(shot: &Shot, region: Rect) -> Result<Image, Error> {
    let scale = shot.scale();
    let physical = |v: i32| (v as f64 * scale).round() as i32;
    let rect = Rect::new(physical(region.x), physical(region.y), physical(region.w), physical(region.h));
    shot.image.cut(rect).ok_or_else(|| "the area is outside the screen".into())
}

/// Every monitor at its place, at the finest scale among them.
fn stitch(shots: &[Shot]) -> Image {
    let scale = shots.iter().map(|s| s.scale()).fold(1.0, f64::max).ceil() as i32;
    let left = shots.iter().map(|s| s.position.0).min().unwrap_or(0);
    let top = shots.iter().map(|s| s.position.1).min().unwrap_or(0);
    let right = shots.iter().map(|s| s.position.0 + s.logical.0).max().unwrap_or(0);
    let bottom = shots.iter().map(|s| s.position.1 + s.logical.1).max().unwrap_or(0);
    let scaled: Vec<_> = shots
        .iter()
        .map(|s| {
            let image = s.image.scaled((s.logical.0 * scale) as u32, (s.logical.1 * scale) as u32);
            ((s.position.0 - left) * scale, (s.position.1 - top) * scale, image)
        })
        .collect();
    let pieces: Vec<_> = scaled.iter().map(|(x, y, image)| (*x, *y, image)).collect();
    Image::compose(((right - left) * scale) as u32, ((bottom - top) * scale) as u32, &pieces)
}

fn default_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join("Pictures").join("Screenshots")
}

/// `dir/2025-01-31_14-05-09.png`, or with `-2`, `-3` ... if that is taken.
fn free_name(dir: &Path) -> Result<PathBuf, Error> {
    let stamp = local_time(c"%Y-%m-%d_%H-%M-%S");
    let first = dir.join(format!("{stamp}.png"));
    if !first.exists() {
        return Ok(first);
    }
    (2..1000)
        .map(|n| dir.join(format!("{stamp}-{n}.png")))
        .find(|p| !p.exists())
        .ok_or_else(|| "too many screenshots in a second".into())
}

fn local_time(format: &CStr) -> String {
    let mut buffer = [0u8; 64];
    // Safety: the buffer's length is passed along with it.
    let length = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut local = std::mem::zeroed();
        libc::localtime_r(&now, &mut local);
        libc::strftime(buffer.as_mut_ptr().cast(), buffer.len(), format.as_ptr(), &local)
    };
    String::from_utf8_lossy(&buffer[..length]).into_owned()
}

/// Hands the PNG to `wl-copy`, which keeps serving it from the background until something else is copied.
fn copy(png: &[u8]) -> Result<(), Error> {
    let mut child = Command::new("wl-copy")
        .args(["--type", "image/png"])
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|err| format!("cannot run wl-copy: {err}"))?;
    child.stdin.take().ok_or("no stdin")?.write_all(png)?;
    let status = child.wait()?;
    if status.success() { Ok(()) } else { Err(format!("wl-copy failed: {status}").into()) }
}

/// Best effort: a notification, if there is a notification daemon.
fn notify(options: &Options, title: &str, body: &str) {
    if options.notify {
        let _ = Command::new("notify-send").args(["-t", "2500", title, body]).status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(args: &[&str]) -> Result<Options, String> {
        parse(args.iter().map(|a| a.to_string()))
    }

    #[test]
    fn the_overlay_is_the_default_and_nothing_to_do_is_refused() {
        assert!(options(&[]).unwrap().mode == Mode::Pick);
        assert!(options(&["region"]).unwrap().mode == Mode::Region);
        assert!(options(&["screen", "--all"]).unwrap().all);
        assert!(options(&["--no-save", "--no-copy"]).is_err());
        assert!(options(&["bogus"]).is_err());
    }
}
