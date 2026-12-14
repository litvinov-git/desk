//! `pic` behind the screen: the pictures of the wallpapers' directory, their small copies, and making one of them the
//! desktop's wallpaper.
//!
//! The directory is `wallpapers` in `hub.toml`. A wallpaper is set in `theme.toml`, the desktop's config, of which only
//! that key is touched; then the programs that show it prepare it anew, as `PROGRAM wallpaper`. The hub notices for
//! itself (`crate::paper`). An app whose own config names a wallpaper keeps it, which is said.
//!
//! No picture is decoded in the hub: the small copies are made by a process of its own (`hub thumbnails`, as
//! `hub wallpaper` prepares the big one) and kept in the cache, from which only those on screen are read.

use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::{BufRead, BufReader, Read, Write},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
};

use deskkit::pictures::overridden;
use egui::ColorImage;
use image::{DynamicImage, ImageDecoder, ImageReader, imageops::FilterType};

use crate::{
    icons,
    paper::{WALLPAPER, WALLPAPERS},
};

pub use deskkit::pictures::{Act, Event, Item};

/// Where the pictures are without a word in the config, under the home.
const FOLDER: &str = "~/Pictures/Wallpapers";
/// How deep in the directory pictures are looked for, and how many are shown.
const DEPTH: usize = 4;
const MOST: usize = 1000;
/// A small copy's size.
const SMALL: (u32, u32) = (320, 200);

/// What comes back from the threads.
#[derive(Debug)]
pub enum Got {
    Pictures(Event),
    /// A picture's small copy has been made: it can be asked for.
    Made(PathBuf),
    /// A small copy that was asked for.
    Small(PathBuf, ColorImage),
}

/// The places the threads work in.
#[derive(Clone)]
struct Places {
    /// `~/.config/desk`.
    config: PathBuf,
    cache: PathBuf,
    home: PathBuf,
}

impl Places {
    fn mine() -> Option<Self> {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let base = |variable: &str, fallback: &str| {
            let set = std::env::var_os(variable).map(PathBuf::from).filter(|p| p.is_absolute());
            set.unwrap_or_else(|| home.join(fallback))
        };
        let config = base("XDG_CONFIG_HOME", ".config").join("desk");
        let cache = base("XDG_CACHE_HOME", ".cache").join("desk/hub-thumbnails");
        Some(Self { config, cache, home })
    }

    /// A path as a config writes it: `~` is the home, and a relative one is the config's.
    fn path(&self, written: &str) -> PathBuf {
        match written.strip_prefix("~/") {
            Some(rest) => self.home.join(rest),
            None if written == "~" => self.home.clone(),
            None => self.config.join(written),
        }
    }

    /// A path as it is shown and written: from `~` where it is under the home.
    fn written(&self, path: &Path) -> Option<String> {
        match path.strip_prefix(&self.home) {
            Ok(rest) => Some(format!("~/{}", rest.to_str()?)),
            Err(_) => path.to_str().map(str::to_string),
        }
    }

    /// The small copy of a picture as it is now; another once the file changes.
    fn small(&self, picture: &Path) -> Option<PathBuf> {
        let file = fs::metadata(picture).ok()?;
        let mut hash = DefaultHasher::new();
        (picture, file.len(), file.modified().ok()?).hash(&mut hash);
        Some(self.cache.join(format!("{:016x}.png", hash.finish())))
    }
}

/// The threads, from the outside. Dropping it ends them once they are done with what they are doing; a wallpaper that
/// was picked is still set.
pub struct Picker {
    load: Sender<PathBuf>,
    set: Sender<PathBuf>,
    got: Receiver<Got>,
}

impl Picker {
    /// Starts listing the pictures. `wake` is called after each thing that comes back.
    pub fn new(wake: impl Fn() + Send + Clone + 'static) -> Self {
        let (load, loads) = mpsc::channel::<PathBuf>();
        let (set, sets) = mpsc::channel::<PathBuf>();
        let (send, got) = mpsc::channel();
        let Some(places) = Places::mine() else {
            let _ = send.send(Got::Pictures(Event::Failed("There is no home directory".into())));
            return Self { load, set, got };
        };
        let emit = move |got: Got| {
            let there = send.send(got).is_ok();
            if there {
                wake();
            }
            there
        };
        let (at, tell) = (places.clone(), emit.clone());
        std::thread::spawn(move || list(&at, &tell));
        let (at, tell) = (places.clone(), emit.clone());
        std::thread::spawn(move || {
            while let Ok(picture) = loads.recv() {
                let small = at.small(&picture).and_then(|path| icons::load(&path, SMALL.0));
                if let Some(small) = small {
                    let small = ColorImage::from_rgba_premultiplied(small.size, &small.rgba);
                    tell(Got::Small(picture, small));
                }
            }
        });
        std::thread::spawn(move || {
            while let Ok(mut picture) = sets.recv() {
                // Of those picked while one was prepared, the last is the wallpaper.
                while let Ok(later) = sets.try_recv() {
                    picture = later;
                }
                apply(&places, &picture, &["desk-lock", "compositor"], &|event| {
                    emit(Got::Pictures(event));
                });
            }
        });
        Self { load, set, got }
    }

    /// Asks for a picture's small copy; it comes if it has been made.
    pub fn load(&self, picture: &Path) {
        let _ = self.load.send(picture.to_path_buf());
    }

    pub fn ask(&self, act: Act) {
        let Act::Set(picture) = act;
        let _ = self.set.send(picture);
    }

    /// What has come back and not been taken, oldest first.
    pub fn take(&self) -> Vec<Got> {
        self.got.try_iter().collect()
    }
}

/// Lists the directory's pictures, says so, and has the small copies made.
fn list(places: &Places, emit: &impl Fn(Got) -> bool) {
    let said = |event| emit(Got::Pictures(event));
    let asked = WALLPAPER.text(WALLPAPERS);
    let written = asked.clone().ok().flatten().unwrap_or_else(|| FOLDER.into());
    let folder = places.path(&written);
    let pictures = scan(&folder);
    let current = current(places);
    let same = current.as_ref().and_then(|c| fs::canonicalize(c).ok());
    // The wallpaper in use may be written another way than the directory lists it.
    let current = pictures
        .iter()
        .find(|p| Some(&p.path) == current.as_ref() || same.is_some() && fs::canonicalize(&p.path).ok() == same)
        .map(|p| p.path.clone())
        .or(current);
    let shown = places.written(&folder).unwrap_or_else(|| written.clone());
    said(Event::Listed { pictures: pictures.clone(), folder: shown.clone(), current });
    if let Err(err) = asked {
        said(Event::Failed(err));
    } else if !folder.is_dir() {
        said(Event::Note(format!("No directory {shown}: set `wallpapers` in hub.toml")));
    } else if let Some(note) = overrides() {
        said(Event::Note(note));
    }
    if let Err(err) = make(places, &pictures, emit) {
        said(Event::Failed(format!("Cannot make the small pictures: {err}")));
    }
}

/// The jpg and png files under `folder`, by name; hidden ones are left out.
fn scan(folder: &Path) -> Vec<Item> {
    fn walk(folder: &Path, under: &Path, depth: usize, found: &mut Vec<Item>) {
        let Ok(entries) = fs::read_dir(under) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if found.len() >= MOST || entry.file_name().as_bytes().starts_with(b".") {
                continue;
            }
            // A link to a directory is not followed: it could lead round.
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                if depth > 1 {
                    walk(folder, &path, depth - 1, found);
                }
                continue;
            }
            let extension = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
            if matches!(extension.as_deref(), Some("jpg" | "jpeg" | "png")) && path.is_file() {
                let name = path.strip_prefix(folder).unwrap_or(&path).with_extension("");
                found.push(Item { name: name.to_string_lossy().into_owned(), path });
            }
        }
    }
    let mut found = Vec::new();
    walk(folder, folder, DEPTH, &mut found);
    found.sort_by_cached_key(|item| item.name.to_lowercase());
    found
}

/// The wallpaper `theme.toml` names, or else the one the hub shows.
fn current(places: &Places) -> Option<PathBuf> {
    let theme = fs::read_to_string(places.config.join("theme.toml")).ok();
    let theme = theme.and_then(|text| text.parse::<toml_edit::DocumentMut>().ok());
    let named = theme.as_ref().and_then(|doc| doc.get("wallpaper")?.as_str()).filter(|w| !w.is_empty());
    match named {
        Some(written) => Some(places.path(written)),
        None => Some(WALLPAPER.config().ok()??.path),
    }
}

/// Which apps keep a wallpaper of their own, as a line to show.
fn overrides() -> Option<String> {
    let app = |name| wallpaper::App { name, scaled: false, others: &[] };
    let files: Vec<_> = [("hub.toml", WALLPAPER), ("lock.toml", app("lock")), ("compositor.toml", app("compositor"))]
        .into_iter()
        .filter(|(_, app)| matches!(app.text("wallpaper"), Ok(Some(_))))
        .map(|(file, _)| file)
        .collect();
    overridden(&files)
}

/// `theme.toml`'s text with `wallpaper` set to `picture`, and everything else as it was.
fn with_wallpaper(text: &str, picture: &str) -> Result<String, toml_edit::TomlError> {
    let mut doc = text.parse::<toml_edit::DocumentMut>()?;
    let mut value = toml_edit::Value::from(picture);
    // A comment after the old value stays.
    if let Some(old) = doc.get("wallpaper").and_then(|item| item.as_value()) {
        *value.decor_mut() = old.decor().clone();
    }
    match doc.get_mut("wallpaper") {
        // In place, so that a comment over the key stays too.
        Some(item) => *item = toml_edit::Item::Value(value),
        None => {
            doc.insert("wallpaper", toml_edit::Item::Value(value));
        }
    }
    Ok(doc.to_string())
}

/// Writes `picture` into `theme.toml` in `config`: whole or not at all, through a link to where the file is, and with
/// the file's permissions.
fn write_theme(config: &Path, picture: &str) -> Result<(), String> {
    let failed = |err: std::io::Error| format!("Cannot write theme.toml: {err}");
    let named = config.join("theme.toml");
    let path = match fs::canonicalize(&named) {
        Ok(path) => path,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound && !named.is_symlink() => named,
        Err(err) => return Err(failed(err)),
    };
    let (text, permissions) = match fs::metadata(&path) {
        Ok(file) if file.is_file() => (fs::read_to_string(&path).map_err(failed)?, Some(file.permissions())),
        Ok(_) => return Err("theme.toml is not a file".into()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => (String::new(), None),
        Err(err) => return Err(failed(err)),
    };
    let text = with_wallpaper(&text, picture)
        .map_err(|_| "theme.toml has a mistake in it, so it was left as it is".to_string())?;
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory).map_err(failed)?;
    }
    let new = path.with_extension(format!("toml.new-{}", std::process::id()));
    let write = || -> std::io::Result<()> {
        fs::write(&new, &text)?;
        if let Some(permissions) = permissions {
            fs::set_permissions(&new, permissions)?;
        }
        fs::rename(&new, &path)
    };
    write().inspect_err(|_| drop(fs::remove_file(&new))).map_err(failed)
}

/// Makes `picture` the desktop's wallpaper and has `programs` prepare it. One that is not installed is left out.
fn apply(places: &Places, picture: &Path, programs: &[&str], emit: &impl Fn(Event)) {
    emit(Event::Busy);
    let decoded = picture.is_file() && ImageReader::open(picture).and_then(|r| r.with_guessed_format()).is_ok();
    let Some(written) = places.written(picture).filter(|_| decoded) else {
        return emit(Event::Failed("That picture cannot be read".into()));
    };
    if let Err(err) = write_theme(&places.config, &written) {
        return emit(Event::Failed(err));
    }
    emit(Event::Done { current: picture.to_path_buf(), note: overrides() });
    for program in programs {
        let run = Command::new(program).arg("wallpaper").stdin(Stdio::null()).stdout(Stdio::null()).output();
        match run {
            Ok(out) if out.status.success() => {}
            Ok(out) => {
                let said = String::from_utf8_lossy(&out.stderr);
                let line = said.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("it failed");
                emit(Event::Failed(format!("{program} wallpaper: {}", line.trim())));
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => emit(Event::Failed(format!("{program} wallpaper: {err}"))),
        }
    }
}

/// Has `hub thumbnails` make the small copies that are not there, and passes on each as it is made.
fn make(places: &Places, pictures: &[Item], emit: &impl Fn(Got) -> bool) -> std::io::Result<()> {
    if pictures.is_empty() {
        return Ok(());
    }
    let mut child = Command::new(std::env::current_exe()?)
        .arg("thumbnails")
        .arg(&places.cache)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut list = Vec::new();
    for picture in pictures {
        list.extend_from_slice(picture.path.as_os_str().as_bytes());
        list.push(0);
    }
    // It reads the whole list before it starts.
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(&list)?;
    }
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines() {
            let made = line?.parse::<usize>().ok().and_then(|i| pictures.get(i));
            if let Some(picture) = made
                && !emit(Got::Made(picture.path.clone()))
            {
                // Nobody is looking any more.
                let _ = child.kill();
                break;
            }
        }
    }
    child.wait()?;
    Ok(())
}

/// What `hub thumbnails CACHE` does: makes the small copy of each picture named on standard input (paths, each ended by
/// a zero byte) that has none, says the number of each that is there, and removes the copies of pictures that are not
/// named.
pub fn thumbnails(cache: &Path) -> Result<(), String> {
    let mut list = Vec::new();
    std::io::stdin().read_to_end(&mut list).map_err(|err| err.to_string())?;
    let pictures: Vec<PathBuf> = list
        .split(|&b| b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| std::ffi::OsString::from_vec(p.to_vec()).into())
        .collect();
    // Safety: nice takes a number. The desktop comes first.
    unsafe { libc::nice(10) };
    let places = Places { config: PathBuf::new(), cache: cache.to_path_buf(), home: PathBuf::new() };
    let mut out = std::io::stdout();
    make_small(&places, &pictures, |i| writeln!(out, "{i}").and_then(|()| out.flush()).is_ok())
        .map_err(|err| format!("cannot write {}: {err}", cache.display()))
}

fn make_small(places: &Places, pictures: &[PathBuf], mut made: impl FnMut(usize) -> bool) -> std::io::Result<()> {
    fs::create_dir_all(&places.cache)?;
    let mut kept = Vec::new();
    for (i, picture) in pictures.iter().enumerate() {
        let Some(small) = places.small(picture) else { continue };
        kept.push(small.clone());
        if !small.is_file() {
            // A picture that cannot be read keeps an empty tile.
            let Ok(copy) = shrink(picture) else { continue };
            let new = small.with_extension(format!("new-{}", std::process::id()));
            copy.save_with_format(&new, image::ImageFormat::Png).map_err(std::io::Error::other)?;
            fs::rename(new, &small)?;
        }
        if !made(i) {
            return Ok(());
        }
    }
    for entry in fs::read_dir(&places.cache)?.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "png") && !kept.contains(&path) {
            let _ = fs::remove_file(path);
        }
    }
    Ok(())
}

/// The picture upright, its middle cut to the small copy's shape and scaled to it.
fn shrink(source: &Path) -> image::ImageResult<DynamicImage> {
    let mut decoder = ImageReader::open(source)?.with_guessed_format()?.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    Ok(picture.resize_to_fill(SMALL.0, SMALL.1, FilterType::Triangle).to_rgb8().into())
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, os::unix::fs::PermissionsExt};

    use super::*;

    /// A home of its own for one test.
    fn home(name: &str) -> Places {
        let home = std::env::temp_dir().join(format!("hub-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(&home).unwrap();
        Places { config: home.join(".config/desk"), cache: home.join(".cache/thumbnails"), home }
    }

    fn picture(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        image::RgbImage::from_pixel(64, 64, image::Rgb([9, 8, 7])).save(path).unwrap();
    }

    #[test]
    fn only_the_wallpaper_changes_in_the_theme() {
        let theme = "# Mine\n# the picture\nwallpaper = \"/old.jpg\" # for now\nblur = 10\n\n# look\n[palette]\n\
                     text = \"#ffffff\" # white\n";
        let new = with_wallpaper(theme, "~/a \"b\".jpg").unwrap();
        assert_eq!(new, theme.replace("\"/old.jpg\"", "'~/a \"b\".jpg'"));
        // Without the key it goes before the first section.
        let theme = "blur = 3\n\n[palette]\ntext = \"#ffffff\"\n";
        let new = with_wallpaper(theme, "/a.png").unwrap();
        assert_eq!(new, theme.replace("blur = 3\n", "blur = 3\nwallpaper = \"/a.png\"\n"));
        let new = with_wallpaper("[palette]\nx = 1\n", "/a.png").unwrap();
        assert_eq!(new.parse::<toml_edit::DocumentMut>().unwrap()["wallpaper"].as_str(), Some("/a.png"));
        assert_eq!(with_wallpaper("", "/a.png").unwrap(), "wallpaper = \"/a.png\"\n");
        assert!(with_wallpaper("blur = ", "/a.png").is_err());
    }

    #[test]
    fn the_theme_is_written_through_a_link_and_left_alone_with_a_mistake_in_it() {
        let places = home("theme");
        write_theme(&places.config, "/a.png").unwrap();
        let theme = places.config.join("theme.toml");
        assert_eq!(fs::read_to_string(&theme).unwrap(), "wallpaper = \"/a.png\"\n");
        // Kept elsewhere and linked, as dotfiles are.
        let real = places.home.join("theme.toml");
        fs::rename(&theme, &real).unwrap();
        std::os::unix::fs::symlink(&real, &theme).unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
        write_theme(&places.config, "/b.png").unwrap();
        assert!(theme.is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "wallpaper = \"/b.png\"\n");
        assert_eq!(fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o600);
        fs::write(&real, "blur =").unwrap();
        assert!(write_theme(&places.config, "/c.png").is_err());
        assert_eq!(fs::read_to_string(&real).unwrap(), "blur =");
        fs::remove_dir_all(places.home).unwrap();
    }

    #[test]
    fn a_picked_picture_is_written_and_prepared_by_those_installed() {
        let places = home("apply");
        let file = places.home.join("Pictures/a.png");
        picture(&file);
        let said = RefCell::new(Vec::new());
        apply(&places, &file, &["true", "no-such-program-here", "false"], &|event| said.borrow_mut().push(event));
        let theme = fs::read_to_string(places.config.join("theme.toml")).unwrap();
        assert_eq!(theme, "wallpaper = \"~/Pictures/a.png\"\n");
        let said = said.into_inner();
        assert_eq!(said[0], Event::Busy);
        assert!(matches!(&said[1], Event::Done { current, .. } if current == &file));
        assert_eq!(said[2..], [Event::Failed("false wallpaper: it failed".into())]);
        fs::remove_dir_all(places.home).unwrap();
    }

    #[test]
    fn pictures_are_listed_by_name_and_get_small_copies() {
        let places = home("scan");
        let folder = places.home.join("w");
        for name in ["sea.PNG", "Dark/rock.jpg", ".hidden.png"] {
            picture(&folder.join(name.replace("PNG", "png")));
        }
        fs::rename(folder.join("sea.png"), folder.join("sea.PNG")).unwrap();
        fs::write(folder.join("notes.txt"), "x").unwrap();
        fs::write(folder.join("broken.jpg"), "x").unwrap();
        let found = scan(&folder);
        assert_eq!(found.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["broken", "Dark/rock", "sea"]);
        let paths: Vec<_> = found.into_iter().map(|i| i.path).collect();
        fs::create_dir_all(&places.cache).unwrap();
        fs::write(places.cache.join("gone.png"), "x").unwrap();
        let mut made = Vec::new();
        make_small(&places, &paths, |i| {
            made.push(i);
            true
        })
        .unwrap();
        assert_eq!(made, [1, 2]);
        assert!(!places.cache.join("gone.png").exists());
        let small = icons::load(&places.small(&paths[1]).unwrap(), SMALL.0).unwrap();
        assert_eq!(small.size, [320, 200]);
        assert_eq!(places.written(&paths[2]).unwrap(), "~/w/sea.PNG");
        assert_eq!(places.path("~/w/sea.PNG"), paths[2]);
        fs::remove_dir_all(places.home).unwrap();
    }
}
