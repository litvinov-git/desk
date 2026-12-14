//! A desktop app's wallpaper: set in `theme.toml` or its own config, prepared once by a process of its own (`NAME wallpaper`), and after that
//! only read. Used by the lock screen, the hub and the compositor.

mod config;
mod monitors;
mod pictures;

use std::{
    path::PathBuf,
    process::{Command, Stdio},
};

pub use config::{Keys, Picture};
pub use pictures::{Options, Wallpaper, clear, prepare, prepared, read, stale};

/// Without a compositor to ask.
const COMMON: (u32, u32) = (1920, 1080);

/// The app whose wallpaper it is. Its program must run `apply` when called as `PROGRAM wallpaper`.
#[derive(Clone, Copy)]
pub struct App {
    /// Names the config, `desk/NAME.toml`, and the pictures, `desk/NAME-wallpaper`.
    pub name: &'static str,
    /// Its buffers are at the monitor's scale, not at the logical size.
    pub scaled: bool,
    /// The app's own keys in the same config, read with `switch`: not a mistake there.
    pub others: &'static [&'static str],
}

impl App {
    /// What the config asks for.
    pub fn config(self) -> Result<Option<Picture>, String> {
        config::load(self.name, self.others)
    }

    /// The app's own config, for its keys (`others`, and `wallpaper` itself: whether it has one of its own).
    pub fn keys(self) -> Result<Keys, String> {
        Keys::load(self.name)
    }

    /// Where the prepared pictures are, under `$XDG_DATA_HOME` or `~/.local/share`.
    pub fn directory(self) -> Option<PathBuf> {
        Some(base::data_home()?.join(format!("desk/{}-wallpaper", self.name)))
    }

    /// Makes what is prepared match the config, for the monitors there are now. What `NAME wallpaper` does: it decodes
    /// the picture, so it is for a process that does nothing else.
    pub fn apply(self) -> Result<(), String> {
        let directory = self.directory().ok_or("no home directory")?;
        let Some(picture) = self.config()? else {
            return clear(&directory).map_err(|err| err.to_string());
        };
        let sizes = monitors::sizes(self.scaled).unwrap_or_else(|| {
            eprintln!("{}: cannot ask for the monitors; preparing for {}x{}", self.name, COMMON.0, COMMON.1);
            vec![COMMON]
        });
        prepare(&picture, &sizes, &directory)
    }

    /// Runs `apply` as a process of its own, and waits for it, if the config asks for something that is not prepared.
    /// `tried` is what was last asked for, so that a picture that cannot be read is not tried over and over. Says
    /// whether it was run. It looks at the picture, which may be on a disk that does not answer: not for a thread that
    /// draws.
    pub fn refresh(self, tried: &mut Option<Picture>) -> Result<bool, String> {
        let Some(asked) = self.config()? else { return Ok(false) };
        let Some(directory) = self.directory() else { return Ok(false) };
        let missing = !pictures::any(&directory);
        let again = tried.as_ref() == Some(&asked);
        if !stale(&asked, &directory) && !missing || again && missing {
            return Ok(false);
        }
        *tried = Some(asked);
        std::env::current_exe()
            .and_then(|program| Command::new(program).arg("wallpaper").stdin(Stdio::null()).status())
            .map_err(|err| format!("cannot prepare the wallpaper: {err}"))?;
        Ok(true)
    }
}
