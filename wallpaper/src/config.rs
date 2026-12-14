//! The wallpaper and how it is treated, from `~/.config/desk/`: `theme.toml` has it for the whole desktop, and an app's
//! `NAME.toml` overrides it, key by key. Every key is optional.
//!
//! ```toml
//! wallpaper = "~/Pictures/mountains.jpg"   # jpeg or png; without it the screen is black
//! blur = 24                                # radius in pixels on a monitor 1080 high; 0 keeps it sharp
//! dim = 50                                 # percent darker
//! ```
//!
//! In `theme.toml` they are top-level keys, before its first `[section]`; the rest of that file is the look and is not
//! read here. In `NAME.toml` an app may also have keys of its own (`App::others`); any other key is a mistake there, and
//! `wallpaper = ""` leaves that app without one.

use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
};

use serde::Deserialize;

use crate::pictures::Options;

/// The file as written.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct File {
    wallpaper: Option<String>,
    blur: Option<f32>,
    dim: Option<u8>,
}

/// The picture asked for, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub path: PathBuf,
    pub options: Options,
}

/// The picture `desk/theme.toml` and `desk/NAME.toml` ask for; `None` without one in either. `others` are the app's own
/// keys in the latter.
pub(crate) fn load(name: &str, others: &[&str]) -> Result<Option<Picture>, String> {
    let Some(directory) = directory() else { return Ok(None) };
    let named = |path: &Path, err: String| format!("{}: {err}", path.display());
    let mut file = File::default();
    if let Some((text, path, _)) = text("theme")? {
        file = shared(&text).map_err(|err| named(&path, err))?;
    }
    if let Some((text, path, _)) = text(name)? {
        file = own(&text, others).map_err(|err| named(&path, err))?.or(file);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    Ok(picture(file, &directory, home.as_deref()))
}

/// A yes-or-no key of the app's own in the same file; `None` without a config or without the key.
pub(crate) fn switch(name: &str, key: &str) -> Result<Option<bool>, String> {
    let Some((text, path, _)) = text(name)? else { return Ok(None) };
    flag(&text, key).map_err(|err| format!("{}: {err}", path.display()))
}

/// A text key in the same file; `None` without a config or without the key.
pub(crate) fn word(name: &str, key: &str) -> Result<Option<String>, String> {
    let Some((text, path, _)) = text(name)? else { return Ok(None) };
    string(&text, key).map_err(|err| format!("{}: {err}", path.display()))
}

/// A whole number of the app's own in the same file; `None` without a config or without the key.
pub(crate) fn count(name: &str, key: &str) -> Result<Option<u32>, String> {
    let Some((text, path, _)) = text(name)? else { return Ok(None) };
    whole(&text, key).map_err(|err| format!("{}: {err}", path.display()))
}

fn whole(text: &str, key: &str) -> Result<Option<u32>, String> {
    let table: toml::Table = toml::from_str(text).map_err(|err| err.to_string())?;
    let whole = |value: &toml::Value| value.as_integer().and_then(|n| u32::try_from(n).ok());
    table.get(key).map(|value| whole(value).ok_or_else(|| format!("{key} is a whole number"))).transpose()
}

fn string(text: &str, key: &str) -> Result<Option<String>, String> {
    let table: toml::Table = toml::from_str(text).map_err(|err| err.to_string())?;
    let string = |value: &toml::Value| value.as_str().map(str::to_string);
    table.get(key).map(|value| string(value).ok_or_else(|| format!("{key} is a text in quotes"))).transpose()
}

fn flag(text: &str, key: &str) -> Result<Option<bool>, String> {
    let table: toml::Table = toml::from_str(text).map_err(|err| err.to_string())?;
    table.get(key).map(|value| value.as_bool().ok_or_else(|| format!("{key} is true or false"))).transpose()
}

fn directory() -> Option<PathBuf> {
    crate::base("XDG_CONFIG_HOME", ".config").map(|d| d.join("desk"))
}

/// The config's text, its path and its directory; `None` without one.
fn text(name: &str) -> Result<Option<(String, PathBuf, PathBuf)>, String> {
    let Some(directory) = directory() else { return Ok(None) };
    let path = directory.join(format!("{name}.toml"));
    // Only a plain file is read: a pipe would be waited on.
    match std::fs::metadata(&path) {
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Ok(file) if !file.is_file() => return Err(format!("{}: not a file", path.display())),
        _ => {}
    }
    let text = std::fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))?;
    Ok(Some((text, path, directory)))
}

/// The keys of `theme.toml` that are read here; what else is in it is the look's.
const KEYS: [&str; 3] = ["wallpaper", "blur", "dim"];

fn shared(text: &str) -> Result<File, String> {
    let mut table: toml::Table = toml::from_str(text).map_err(|err| err.to_string())?;
    table.retain(|key, _| KEYS.contains(&key));
    checked(table)
}

fn own(text: &str, others: &[&str]) -> Result<File, String> {
    let mut table: toml::Table = toml::from_str(text).map_err(|err| err.to_string())?;
    for &key in others {
        table.remove(key);
    }
    checked(table)
}

fn checked(table: toml::Table) -> Result<File, String> {
    let file: File = table.try_into().map_err(|err: toml::de::Error| err.to_string())?;
    if file.blur.is_some_and(|b| !(0.0..=500.0).contains(&b)) {
        return Err("blur is from 0 to 500".into());
    }
    if file.dim.is_some_and(|d| d > 100) {
        return Err("dim is from 0 to 100".into());
    }
    Ok(file)
}

impl File {
    /// These keys, and `under`'s for those left out.
    fn or(self, under: Self) -> Self {
        Self {
            wallpaper: self.wallpaper.or(under.wallpaper),
            blur: self.blur.or(under.blur),
            dim: self.dim.or(under.dim),
        }
    }
}

/// A picture's path may start with `~`, or be relative to the config's `directory`.
fn picture(file: File, directory: &Path, home: Option<&Path>) -> Option<Picture> {
    let mut options = Options::default();
    options.blur = file.blur.unwrap_or(options.blur);
    options.dim = file.dim.unwrap_or(options.dim);
    file.wallpaper.filter(|w| !w.is_empty()).map(|written| {
        let path = match (written.strip_prefix("~/"), home) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => directory.join(written),
        };
        Picture { path, options }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_read() {
        let read = |file| super::picture(file, Path::new("/c/desk"), Some(Path::new("/home/a")));
        let parse = |text| own(text, &["mine"]).map(read);
        assert_eq!(parse(""), Ok(None));
        assert_eq!(parse("blur = 3"), Ok(None));
        assert_eq!(parse("mine = false"), Ok(None));
        assert_eq!(flag("mine = false\nblur = 3", "mine"), Ok(Some(false)));
        assert_eq!(flag("blur = 3", "mine"), Ok(None));
        assert!(flag("mine = 1", "mine").is_err());
        assert_eq!(string("mine = \"a\"", "mine"), Ok(Some("a".into())));
        assert_eq!(string("blur = 3", "mine"), Ok(None));
        assert!(string("mine = 1", "mine").is_err());
        assert_eq!(whole("mine = 2", "mine"), Ok(Some(2)));
        assert!(whole("mine = -1", "mine").is_err() && whole("mine = true", "mine").is_err());
        let picture = |path: &str, options| Ok(Some(Picture { path: path.into(), options }));
        assert_eq!(parse("wallpaper = \"~/a.jpg\""), picture("/home/a/a.jpg", Options::default()));
        let sharp = Options { blur: 0.0, dim: 30 };
        assert_eq!(parse("wallpaper = \"/p.png\"\nblur = 0\ndim = 30"), picture("/p.png", sharp));
        assert_eq!(parse("wallpaper = \"w.png\""), picture("/c/desk/w.png", Options::default()));
        for wrong in ["dim = 101", "blur = -1", "dimm = 3", "wallpaper = 3", "dim = "] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn an_apps_keys_override_the_themes_one_by_one() {
        let theme = "wallpaper = \"/t.jpg\"\nblur = 10\nradius = 8\n[palette]\ntext = \"#ffffff\"";
        let under = |text| {
            let file = own(text, &[]).unwrap().or(shared(theme).unwrap());
            picture(file, Path::new("/c"), None).map(|p| (p.path, p.options.blur, p.options.dim))
        };
        let dim = Options::default().dim;
        assert_eq!(under(""), Some(("/t.jpg".into(), 10.0, dim)));
        assert_eq!(under("blur = 0"), Some(("/t.jpg".into(), 0.0, dim)));
        assert_eq!(under("wallpaper = \"/a.png\"\ndim = 7"), Some(("/a.png".into(), 10.0, 7)));
        assert_eq!(under("wallpaper = \"\""), None);
        assert!(shared("dim = 101").is_err());
    }
}
