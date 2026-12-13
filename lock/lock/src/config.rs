//! `~/.config/desk/lock.toml`: the wallpaper and how it is treated. Every key is optional.
//!
//! ```toml
//! wallpaper = "~/Pictures/mountains.jpg"   # jpeg or png; without it the screen is black
//! blur = 24                                # radius in pixels on a monitor 1080 high; 0 keeps it sharp
//! dim = 50                                 # percent darker
//! ```

use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
};

use serde::Deserialize;

use crate::wallpaper::Options;

/// The file as written.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct File {
    wallpaper: Option<String>,
    blur: Option<f32>,
    dim: Option<u8>,
}

/// The picture asked for, and how.
#[derive(Debug, PartialEq)]
pub struct Picture {
    pub path: PathBuf,
    pub options: Options,
}

/// The picture the config asks for; `None` without a config or without one in it.
pub fn load() -> Result<Option<Picture>, String> {
    let Some(directory) = deskkit::file::config_dir().map(|d| d.join("desk")) else { return Ok(None) };
    let path = directory.join("lock.toml");
    // Only a plain file is read: a pipe would be waited on.
    match std::fs::metadata(&path) {
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Ok(file) if !file.is_file() => return Err(format!("{}: not a file", path.display())),
        _ => {}
    }
    let text = std::fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))?;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    parse(&text, &directory, home.as_deref()).map_err(|err| format!("{}: {err}", path.display()))
}

/// Reads the file's text. A picture's path may start with `~`, or be relative to the config's `directory`.
fn parse(text: &str, directory: &Path, home: Option<&Path>) -> Result<Option<Picture>, String> {
    let file: File = toml::from_str(text).map_err(|err| err.to_string())?;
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
        let parse = |text| super::parse(text, Path::new("/c/desk"), Some(Path::new("/home/a")));
        assert_eq!(parse(""), Ok(None));
        assert_eq!(parse("blur = 3"), Ok(None));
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
