//! The hub's config (`~/.config/desk/hub.toml`, the `wallpaper` crate): the wallpaper, and whether there is a processes'
//! column. A thread of its own follows it, has the pictures prepared by `hub wallpaper` when it asks for others, and says
//! when something changed; the frame reads the picture for its screen and keeps it as a texture.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::{Receiver, Sender, channel},
    time::SystemTime,
};

use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};

/// The key that leaves the processes' column out.
const PROCESSES: &str = "processes";
/// The key that names the directory `pic` picks wallpapers from.
pub const WALLPAPERS: &str = "wallpapers";
pub const WALLPAPER: wallpaper::App =
    wallpaper::App { name: "hub", scaled: true, others: &[PROCESSES, WALLPAPERS, crate::clips::SAVE] };

/// Which pictures are to be shown: when they were prepared, or none.
type Version = Option<SystemTime>;

pub struct Paper {
    ask: Sender<()>,
    answer: Receiver<(Version, bool)>,
    directory: Option<PathBuf>,
    version: Version,
    processes: bool,
    /// By the screen's size in pixels.
    textures: HashMap<[u32; 2], Option<TextureHandle>>,
}

/// The version to show as things are now. `None` for a config with a mistake in it, which changes nothing.
fn version() -> Option<Version> {
    let asked = WALLPAPER.config().ok()?;
    Some(asked.and_then(|_| wallpaper::prepared(&WALLPAPER.directory()?)))
}

/// Whether the config asks for the processes' column; without a word on it, it does not.
fn processes() -> Result<bool, String> {
    Ok(WALLPAPER.switch(PROCESSES)?.unwrap_or(false))
}

impl Paper {
    /// `ctx` is asked to repaint when there is something else to show.
    pub fn new(ctx: &Context) -> Self {
        let (ask, asked) = channel::<()>();
        let (tell, answer) = channel();
        // What is prepared already is in the first frame.
        let first = version().flatten();
        let column = processes().unwrap_or(false);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let (mut tried, mut told, mut complaint) = (None, (first, column), String::new());
            while asked.recv().is_ok() {
                // Those that piled up while a picture was prepared are one.
                while asked.try_recv().is_ok() {}
                let mut trouble = WALLPAPER.refresh(&mut tried).err().unwrap_or_default();
                let column = processes().unwrap_or_else(|err| {
                    trouble = err;
                    told.1
                });
                if trouble != complaint && !trouble.is_empty() {
                    eprintln!("hub: {trouble}");
                }
                complaint = trouble;
                let now = (version().unwrap_or(told.0), column);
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
        Self { ask, answer, directory, version: first, processes: column, textures: HashMap::new() }
    }

    /// Has the thread look again.
    pub fn ask(&self) {
        let _ = self.ask.send(());
    }

    /// Whether there is something else to show since last asked.
    pub fn changed(&mut self) -> bool {
        let Some((version, processes)) = self.answer.try_iter().last() else { return false };
        if version != self.version {
            self.version = version;
            self.textures.clear();
        }
        self.processes = processes;
        true
    }

    /// Whether the processes have a column.
    pub fn processes(&self) -> bool {
        self.processes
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
