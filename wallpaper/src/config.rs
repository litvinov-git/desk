//! An app's `~/.config/desk/NAME.toml`: the wallpaper and how it is treated. Every key is optional.
//!
//! ```toml
//! wallpaper = "~/Pictures/mountains.jpg"   # jpeg or png; without it the screen is black
//! blur = 24                                # radius in pixels on a monitor 1080 high; 0 keeps it sharp
//! dim = 50                                 # percent darker
//! ```
//!
//! An app may have keys of its own in the same file (`App::others`); any other key is a mistake.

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

/// The picture the config `desk/NAME.toml` asks for; `None` without a config or without one in it. `others` are the
/// app's own keys there.
pub(crate) fn load(name: &str, others: &[&str]) -> Result<Option<Picture>, String> {
    let Some((text, path, directory)) = text(name)? else { return Ok(None) };
    let home = std::env::var_os("HOME").map(PathBuf::from);
    parse(&text, others, &directory, home.as_deref()).map_err(|err| format!("{}: {err}", path.display()))
}

/// A yes-or-no key of the app's own in the same file; `None` without a config or without the key.
pub(crate) fn switch(name: &str, key: &str) -> Result<Option<bool>, String> {
    let Some((text, path, _)) = text(name)? else { return Ok(None) };
    flag(&text, key).map_err(|err| format!("{}: {err}", path.display()))
}

fn flag(text: &str, key: &str) -> Result<Option<bool>, String> {
    let table: toml::Table = toml::from_str(text).map_err(|err| err.to_string())?;
    table.get(key).map(|value| value.as_bool().ok_or_else(|| format!("{key} is true or false"))).transpose()
}

/// The config's text, its path and its directory; `None` without one.
fn text(name: &str) -> Result<Option<(String, PathBuf, PathBuf)>, String> {
    let Some(directory) = crate::base("XDG_CONFIG_HOME", ".config").map(|d| d.join("desk")) else { return Ok(None) };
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

/// Reads the file's text. A picture's path may start with `~`, or be relative to the config's `directory`.
fn parse(text: &str, others: &[&str], directory: &Path, home: Option<&Path>) -> Result<Option<Picture>, String> {
    let mut table: toml::Table = toml::from_str(text).map_err(|err| err.to_string())?;
    for &key in others {
        table.remove(key);
    }
    let file: File = table.try_into().map_err(|err: toml::de::Error| err.to_string())?;
    let mut options = Options::default();
    if let Some(blur) = file.blur {
        options.blur = Some(blur).filter(|b| (0.0..=500.0).contains(b)).ok_or("blur is from 0 to 500")?;
    }
    if let Some(dim) = file.dim {
        options.dim = Some(dim).filter(|&d| d <= 100).ok_or("dim is from 0 to 100")?;
    }
    Ok(file.wallpaper.filter(|w| !w.is_empty()).map(|written| {
        let path = match (written.strip_prefix("~/"), home) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => directory.join(written),
        };
        Picture { path, options }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_read() {
        let parse = |text| super::parse(text, &["mine"], Path::new("/c/desk"), Some(Path::new("/home/a")));
        assert_eq!(parse(""), Ok(None));
        assert_eq!(parse("blur = 3"), Ok(None));
        assert_eq!(parse("mine = false"), Ok(None));
        assert_eq!(flag("mine = false\nblur = 3", "mine"), Ok(Some(false)));
        assert_eq!(flag("blur = 3", "mine"), Ok(None));
        assert!(flag("mine = 1", "mine").is_err());
        let picture = |path: &str, options| Ok(Some(Picture { path: path.into(), options }));
        assert_eq!(parse("wallpaper = \"~/a.jpg\""), picture("/home/a/a.jpg", Options::default()));
        let sharp = Options { blur: 0.0, dim: 30 };
        assert_eq!(parse("wallpaper = \"/p.png\"\nblur = 0\ndim = 30"), picture("/p.png", sharp));
        assert_eq!(parse("wallpaper = \"w.png\""), picture("/c/desk/w.png", Options::default()));
        for wrong in ["dim = 101", "blur = -1", "dimm = 3", "wallpaper = 3", "dim = "] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
    }
}
