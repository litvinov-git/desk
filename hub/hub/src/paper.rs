//! The hub's config (`~/.config/desk/hub.toml`, the `wallpaper` crate): the wallpaper, whether there is a processes'
//! column, and how typing opens a tool. A thread of its own follows it, has the pictures prepared by `hub wallpaper` when it asks for others, and says
//! when something changed; the frame reads the picture for its screen and keeps it as a texture.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::{Receiver, Sender, channel},
    time::SystemTime,
};

use deskkit::actions::Opening;
use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};

/// The key that leaves the processes' column out.
const PROCESSES: &str = "processes";
/// The key that leaves the notification center out.
const NOTIFICATIONS: &str = "notifications";
/// The key that says whether the machine is read for the card also while nothing is shown; it is, unless this is false.
const BACKGROUND: &str = "background_stats";
/// The key that says how fast a touchpad scrolls, in per cent of the speed of the desktop's other apps.
const TOUCHPAD: &str = "touchpad_speed";
/// What a touchpad scrolls at without the key, in per cent: Wayland's deltas as they come, 1.8 times (GTK's 2.5 felt
/// too fast here).
pub const TOUCHPAD_DEFAULT: u32 = 180;
/// The key that names the directory `pic` picks wallpapers from.
pub const WALLPAPERS: &str = "wallpapers";
/// The keys of how typing in the actions opens one: without Enter, from how many letters, with slips forgiven.
const AT_ONCE: &str = "open_at_once";
const LETTERS: &str = "open_letters";
const TYPOS: &str = "open_typos";
pub const WALLPAPER: wallpaper::App = wallpaper::App {
    name: "hub",
    scaled: true,
    others: &[
        PROCESSES,
        NOTIFICATIONS,
        BACKGROUND,
        TOUCHPAD,
        WALLPAPERS,
        AT_ONCE,
        LETTERS,
        TYPOS,
        crate::clips::SAVE,
        crate::clips::SIZE,
    ],
};

/// What the config says of the hub itself.
#[derive(Clone, Copy, PartialEq)]
pub struct Settings {
    /// The processes have a column.
    pub processes: bool,
    /// The notification center has one (on unless the config says otherwise).
    pub notifications: bool,
    pub opening: Opening,
    /// The card's figures are kept read, to be current as it comes up.
    pub background: bool,
    /// The touchpad's speed in per cent; `None` for the default.
    pub touchpad: Option<u32>,
}

impl Default for Settings {
    /// What a config with none of the keys says.
    fn default() -> Self {
        Self { processes: false, notifications: true, opening: Opening::default(), background: true, touchpad: None }
    }
}

/// Which pictures are to be shown: when they were prepared, or none.
type Version = Option<SystemTime>;

pub struct Paper {
    ask: Sender<()>,
    answer: Receiver<(Version, Settings)>,
    directory: Option<PathBuf>,
    version: Version,
    settings: Settings,
    /// By the screen's size in pixels.
    textures: HashMap<[u32; 2], Option<TextureHandle>>,
}

/// The version to show as things are now. `None` for a config with a mistake in it, which changes nothing.
fn version() -> Option<Version> {
    let asked = WALLPAPER.config().ok()?;
    Some(asked.and_then(|_| wallpaper::prepared(&WALLPAPER.directory()?)))
}

/// The settings as the config has them; what it says nothing of is the default.
pub fn settings() -> Result<Settings, String> {
    let default = Opening::default();
    let keys = WALLPAPER.keys()?;
    let opening = Opening {
        at_once: keys.switch(AT_ONCE)?.unwrap_or(default.at_once),
        letters: keys.number(LETTERS)?.map_or(default.letters, |n| n as usize),
        typos: keys.switch(TYPOS)?.unwrap_or(default.typos),
    };
    Ok(Settings {
        processes: keys.switch(PROCESSES)?.unwrap_or(false),
        notifications: keys.switch(NOTIFICATIONS)?.unwrap_or(true),
        opening,
        background: keys.switch(BACKGROUND)?.unwrap_or(true),
        touchpad: keys.number(TOUCHPAD)?.map(|percent| percent.clamp(10, 1000)),
    })
}

impl Paper {
    /// `ctx` is asked to repaint when there is something else to show.
    pub fn new(ctx: &Context) -> Self {
        let (ask, asked) = channel::<()>();
        let (tell, answer) = channel();
        // What is prepared already is in the first frame.
        let first = version().flatten();
        let start = settings().unwrap_or_default();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let (mut tried, mut told, mut complaint) = (None, (first, start), String::new());
            while asked.recv().is_ok() {
                // Those that piled up while a picture was prepared are one.
                while asked.try_recv().is_ok() {}
                let mut trouble = WALLPAPER.refresh(&mut tried).err().unwrap_or_default();
                let read = settings().unwrap_or_else(|err| {
                    trouble = err;
                    told.1
                });
                if trouble != complaint && !trouble.is_empty() {
                    eprintln!("hub: {trouble}");
                }
                complaint = trouble;
                let now = (version().unwrap_or(told.0), read);
                if now != told {
                    told = now;
                    if tell.send(now).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            }
        });
        let _ = ask.send(());
        let directory = WALLPAPER.directory();
        Self { ask, answer, directory, version: first, settings: start, textures: HashMap::new() }
    }

    /// Has the thread look again.
    pub fn ask(&self) {
        let _ = self.ask.send(());
    }

    /// Whether there is something else to show since last asked.
    pub fn changed(&mut self) -> bool {
        let Some((version, settings)) = self.answer.try_iter().last() else { return false };
        if version != self.version {
            self.version = version;
            self.textures.clear();
        }
        self.settings = settings;
        true
    }

    pub fn settings(&self) -> Settings {
        self.settings
    }

    /// The picture for a screen of `size` pixels.
    pub fn picture(&mut self, ctx: &Context, size: [u32; 2]) -> Option<TextureHandle> {
        self.changed();
        self.version?;
        let directory = self.directory.as_deref()?;
        let load = || {
            let ((width, height), pixels) = wallpaper::read(directory, (size[0], size[1]))?;
            let size = [width as usize, height as usize];
            // Larger than a texture can be: black rather than a panic.
            if size.iter().any(|&side| side > ctx.input(|i| i.max_texture_side)) {
                return None;
            }
            let pixels = pixels.as_chunks::<4>().0.iter().map(|p| Color32::from_rgb(p[2], p[1], p[0])).collect();
            Some(ctx.load_texture("wallpaper", ColorImage::new(size, pixels), TextureOptions::LINEAR))
        };
        self.textures.entry(size).or_insert_with(load).clone()
    }
}
