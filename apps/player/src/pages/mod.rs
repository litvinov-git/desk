pub mod albums;
pub mod help;
pub mod now_playing;
pub mod options;
pub mod prompt;

use crate::{
    covers::{Cover, Covers},
    library::Album,
    player::Track,
};
pub use deskkit::page::{heading, text_size};
use egui::{Response, Sense, Ui};

/// What the pages work from: the library, the queue, the stored playlists and what is playing.
pub struct Env<'a> {
    pub albums: &'a [Album],
    pub queue: &'a [Track],
    pub playlists: &'a [String],
    /// The queue position of the song that is playing.
    pub playing: Option<usize>,
    /// How far into that song playback is.
    pub elapsed: std::time::Duration,
    /// The pointer moved or clicked this frame and may take the focus (config: `mouse_focus`).
    pub pointed: bool,
    /// Now playing's text and spacing relative to the albums page (config: `now_playing_scale`).
    pub np_scale: f32,
}

impl Env<'_> {
    /// The song that is playing.
    pub fn current(&self) -> Option<&Track> {
        self.playing.and_then(|p| self.queue.get(p))
    }
}

/// A square cover `side` points wide from a thumbnail of `px` pixels, keeping its aspect ratio; an empty placeholder
/// until it has loaded.
pub fn draw_cover(ui: &mut Ui, cover: &Cover, side: f32, px: u32, sense: Sense, covers: &mut Covers) -> Response {
    let texture = covers.get(ui.ctx(), cover, px);
    deskkit::page::cover(ui, texture.as_ref(), side, sense)
}

/// A cover with something beside it (`deskkit::page::cover_page`). Now playing and the options pane share it, so the
/// cover is the same size.
pub fn cover_page(ui: &mut Ui, cover: &Cover, covers: &mut Covers, details: impl FnOnce(&mut Ui)) {
    deskkit::page::cover_page(
        ui,
        |ui, side| {
            draw_cover(ui, cover, side, 1024, Sense::hover(), covers);
        },
        details,
    );
}
