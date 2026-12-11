//! TOML configuration: `~/.config/mpdgrid/config.toml` (or the path given as the first argument).

use deskkit_core::keys::{Bind, Keymap};
use serde::Deserialize;
use std::path::PathBuf;

/// mpdgrid's config, state and cache folders (`~/.config/mpdgrid`, `~/.local/state/mpdgrid`, `~/.cache/mpdgrid` on Linux).
pub fn dirs() -> Option<fastframe_dirs::Dirs> {
    fastframe_dirs::Dirs::platform("", "", "mpdgrid")
}

/// The keybinds: the desktop's (`deskkit_core::keys::Keymap`, reachable through `Deref`) and the player's own.
#[derive(Clone, Deserialize)]
#[serde(default)]
pub struct Keys {
    #[serde(flatten)]
    kit: Keymap,
    /// Play the next or the previous song.
    pub next: Bind,
    pub previous: Bind,
}

impl std::ops::Deref for Keys {
    type Target = Keymap;

    fn deref(&self) -> &Keymap {
        &self.kit
    }
}

impl Default for Keys {
    fn default() -> Self {
        let key = |k: &str| k.parse().expect("a default key");
        Self { kit: Keymap::default(), next: key("n"), previous: key("p") }
    }
}

impl Keys {
    /// What every key does, for the list of keybinds: the key as shown, and what it does.
    pub fn guide(&self) -> Vec<(String, &'static str)> {
        let motion = self.motion_label();
        [
            (self.search.label(), "Search the albums or the songs"),
            (self.sort.label(), "Sort the albums or the songs"),
            (self.options.label(), "Options for the highlighted item (or the playing one)"),
            (self.view.label(), "Switch the view (split / single)"),
            (self.help.label(), "Show or close this list"),
            (motion.clone(), "Move: up, left, down, right"),
            (format!("Shift + {motion}"), "Focus the page that way"),
            (self.next.label(), "Next song"),
            (self.previous.label(), "Previous song"),
            ("Left arrow".into(), "Back 5 seconds"),
            ("Right arrow".into(), "Forward 5 seconds"),
            ("Enter".into(), "Play the selected"),
            ("Space".into(), "Play / pause"),
            ("Esc".into(), "Close, then clear the highlight"),
            ("Ctrl +".into(), "Zoom in"),
            ("Ctrl -".into(), "Zoom out"),
        ]
        .into()
    }

    /// No two binds may be the same, and none may be a key that is taken.
    fn check(&self) -> Result<(), String> {
        self.kit.check(&[("next", &self.next), ("previous", &self.previous)])
    }
}

/// The settings from `config.toml`. Every field has a default, and unknown keys (such as the old `layouts`) are ignored.
#[derive(Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Must be the same directory as `music_directory` in mpd.conf (used to find cover images).
    pub music_dir: PathBuf,
    pub mpd_addr: String,
    /// Whole-UI scale (1.0 = normal). When unset, the last scale used (Ctrl +/-) is remembered.
    pub ui_scale: Option<f32>,
    /// Size of the Now playing text and spacing relative to the albums page (1.0 = same as now).
    pub now_playing_scale: f32,
    /// Whether the pointer focuses the panel and highlights the item it moves over. Off, only the keys do.
    pub mouse_focus: bool,
    /// In a wide window the split view puts Now playing on the right, not the left.
    pub now_playing_right: bool,
    /// In a tall window the split view puts Now playing at the bottom, not the top.
    pub now_playing_bottom: bool,
    pub keys: Keys,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            music_dir: dirs::audio_dir().unwrap_or_else(|| "~/Music".into()),
            mpd_addr: "127.0.0.1:6600".into(),
            ui_scale: None,
            now_playing_scale: 1.0,
            mouse_focus: true,
            now_playing_right: false,
            now_playing_bottom: false,
            keys: Keys::default(),
        }
    }
}

/// The file written on the first run (commented, with the defaults).
const DEFAULT_FILE: &str = "\
# Same directory as music_directory in mpd.conf
music_dir = \"~/Music\"
mpd_addr = \"127.0.0.1:6600\"

# Whole-UI scale. Leave unset to remember the last scale used (Ctrl + / Ctrl -).
# ui_scale = 1.0

# Moving the mouse over a panel or an item focuses it. Set to false to focus with the keys only (clicks still play).
# mouse_focus = true

# The side Now playing takes in the split view: left or (true) right in a wide window, top or (true) bottom in a tall one.
# now_playing_right = false
# now_playing_bottom = false

# Size of the Now playing text and spacing relative to the albums page.
now_playing_scale = 1.0

# A key (\"f\", \";\", \"F1\"), alone or with ctrl, alt or shift (\"ctrl+f\"). Fixed: Enter, Escape, Space, the arrows (left and right seek).
[keys]
search = \"f\"  # search the focused page
sort = \"s\"    # sort the focused page
help = \"?\"    # list the keybinds
view = \"v\"    # switch between the split view and one page at a time
options = \";\" # add the highlighted album or song to a playlist or the queue
# Move up, left, down, right (or [\"w\", \"a\", \"s\", \"d\"], with another sort key). With Shift: focus the page that way.
motion = [\"i\", \"j\", \"k\", \"l\"]
next = \"n\"
previous = \"p\"
";

impl Config {
    /// Loads the file at `explicit`, which must exist, or the default one, which is created if missing.
    pub fn load(explicit: Option<PathBuf>) -> Result<Self, String> {
        let path = match explicit {
            Some(path) if !path.exists() => return Err(format!("{}: no such file", path.display())),
            Some(path) => path,
            None => {
                let path = dirs().map(|d| d.config).unwrap_or_default().join("config.toml");
                if !path.exists() {
                    if let Some(dir) = path.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    let _ = std::fs::write(&path, DEFAULT_FILE);
                }
                path
            }
        };
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut cfg: Config = toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        cfg.music_dir = expand_home(cfg.music_dir);
        cfg.keys.check().map_err(|e| format!("{}: {e}", path.display()))?;
        cfg.ui_scale = cfg.ui_scale.map(|s| s.clamp(0.5, 4.0));
        cfg.now_playing_scale = cfg.now_playing_scale.clamp(0.25, 4.0);
        Ok(cfg)
    }
}

/// Replaces a leading `~` with the home folder.
fn expand_home(p: PathBuf) -> PathBuf {
    match (p.strip_prefix("~"), dirs::home_dir()) {
        (Ok(rest), Some(home)) => home.join(rest),
        _ => p,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_file_is_valid() {
        let cfg: Config = toml::from_str(DEFAULT_FILE).unwrap();
        assert!(cfg.keys.check().is_ok());
        assert_eq!((cfg.keys.search.label(), cfg.keys.help.label()), ("F".into(), "?".into()));
    }

    #[test]
    fn keys_must_be_distinct_and_free() {
        let with = |keys: &str| {
            toml::from_str::<Config>(&format!("[keys]\n{keys}"))
                .map_err(drop)
                .and_then(|c| c.keys.check().map_err(drop))
        };
        assert!(with("search = \"ctrl+f\"\nsort = \"f\"").is_ok());
        assert!(with("motion = [\"w\", \"a\", \"s\", \"d\"]\nsort = \"o\"").is_ok());
        for bad in [
            "search = \"ff\"",
            "sort = \"f\"",
            "motion = [\"v\", \"j\", \"k\", \"l\"]",
            "view = \"space\"",
            "view = \"ctrl+v\"",
            "view = \"shift+i\"",
            "motion = [\"w\", \"a\", \"s\", \"d\"]",
        ] {
            assert!(with(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_old_config_with_layouts_still_loads() {
        let cfg: Config = toml::from_str("layouts = [\"albums\", \"split\"]\nnow_playing_scale = 1.2\n").unwrap();
        assert_eq!(cfg.now_playing_scale, 1.2);
    }
}
