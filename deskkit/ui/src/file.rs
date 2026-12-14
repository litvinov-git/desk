//! A theme in a TOML file: loading it, saving it, and reloading it while the app runs, so colours and spacing can be
//! tuned without rebuilding. Every key is optional; what the file leaves out is the desk theme's.

use crate::theme::{Theme, apply};
use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// How often the watcher looks at the file's modification time.
const POLL: Duration = Duration::from_millis(300);

/// The default place of the shared theme: `~/.config/desk/theme.toml`.
pub fn default_path() -> Option<PathBuf> {
    dirs_config().map(|dir| dir.join("desk").join("theme.toml"))
}

/// `$XDG_CONFIG_HOME` or `~/.config`.
fn dirs_config() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
}

/// Reads a theme file. A missing file is the desk theme; a file that does not parse is an error with the reason.
pub fn load(path: &Path) -> Result<Theme, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Theme::desk()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Writes a theme file, creating its folder. Keys of the file that are not the theme's (the wallpaper's) are kept.
pub fn save(path: &Path, theme: &Theme) -> Result<(), String> {
    let mut table: toml::Table =
        std::fs::read_to_string(path).ok().and_then(|text| toml::from_str(&text).ok()).unwrap_or_default();
    table.extend(toml::Table::try_from(theme).map_err(|e| e.to_string())?);
    let text = toml::to_string_pretty(&table).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The file's modification time, if it exists.
fn stamp(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Reapplies the theme in `path` whenever the file changes (a background thread; a frame is asked for only then). A file
/// that does not parse leaves the current look and prints the error to stderr.
pub fn watch(ctx: &egui::Context, path: PathBuf) {
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let mut seen = stamp(&path);
        loop {
            std::thread::sleep(POLL);
            let now = stamp(&path);
            if now == seen {
                continue;
            }
            seen = now;
            match load(&path) {
                Ok(theme) => apply(&ctx, &theme),
                Err(e) => eprintln!("theme: {e}"),
            }
        }
    });
}

/// Installs the shared theme file's look (the desk theme when there is none, or it does not parse) and watches the file.
/// What an app calls instead of `theme::install` to be restyled live.
pub fn install_watched(ctx: &egui::Context) {
    let Some(path) = default_path() else { return crate::theme::install(ctx, &Theme::desk()) };
    let theme = load(&path).unwrap_or_else(|e| {
        eprintln!("theme: {e}");
        Theme::desk()
    });
    crate::theme::install(ctx, &theme);
    watch(ctx, path);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A theme written and read back is the same one.
    #[test]
    fn roundtrip() {
        let mut theme = Theme::desk();
        theme.radius = 6.0;
        theme.metrics.gap = 12.0;
        theme.palette.text = egui::Color32::from_rgb(1, 2, 3);
        let text = toml::to_string_pretty(&theme).unwrap();
        assert!(text.contains("#010203"));
        assert_eq!(toml::from_str::<Theme>(&text).unwrap(), theme);
    }

    /// Saving over a file keeps what else is in it.
    #[test]
    fn saving_keeps_other_keys() {
        let path = std::env::temp_dir().join(format!("deskkit-theme-{}.toml", std::process::id()));
        std::fs::write(&path, "wallpaper = \"a.jpg\"\nradius = 2.0\n").unwrap();
        save(&path, &Theme::desk()).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(text.contains("wallpaper = \"a.jpg\""), "{text}");
        assert_eq!(toml::from_str::<Theme>(&text).unwrap(), Theme::desk());
    }

    /// A file may name only what it changes.
    #[test]
    fn partial_file() {
        let theme: Theme = toml::from_str("radius = 4.0\n[palette]\ntext = \"ff0000\"\n").unwrap();
        assert_eq!(theme.radius, 4.0);
        assert_eq!(theme.palette.text, egui::Color32::from_rgb(255, 0, 0));
        assert_eq!(theme.palette.panel, Theme::desk().palette.panel);
    }

    /// A colour that is not `#rrggbb` is an error, not a black.
    #[test]
    fn bad_colour() {
        assert!(toml::from_str::<Theme>("[palette]\ntext = \"red\"\n").is_err());
    }
}
