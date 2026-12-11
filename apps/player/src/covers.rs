//! The cover textures the pages draw: `mpdgrid_core::covers::Loader` loads and decodes, this turns the pictures into
//! egui textures and keeps them.

use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use mpdgrid_core::covers::Loader;
pub use mpdgrid_core::covers::{Art, Cover};
use std::collections::HashMap;

/// A cover at one thumbnail size.
type Key = (Cover, u32);

/// The cover cache the pages draw from.
pub struct Covers {
    loader: Loader,
    cache: HashMap<Key, Option<TextureHandle>>, // None = failed to load
}

impl Covers {
    /// Makes an empty cache; `art` is for covers embedded in the music files, a repaint is asked for when one loads.
    pub fn new(art: Art, ctx: Context) -> Self {
        Self { loader: Loader::new(art, move || ctx.request_repaint()), cache: HashMap::new() }
    }

    /// Returns the texture if loaded; otherwise queues it for loading and returns None.
    /// `size` is the max edge in pixels of the stored thumbnail.
    pub fn get(&mut self, ctx: &Context, cover: &Cover, size: u32) -> Option<TextureHandle> {
        for (cover, size, image) in self.loader.finished() {
            let texture = image.map(|i| {
                let image = ColorImage::from_rgba_unmultiplied([i.width() as _, i.height() as _], i.as_raw());
                ctx.load_texture(cover.track.as_str(), image, TextureOptions::LINEAR)
            });
            self.cache.insert((cover, size), texture);
        }
        let key = (cover.clone(), size);
        if let Some(texture) = self.cache.get(&key) {
            return texture.clone();
        }
        self.loader.request(cover, size);
        None
    }
}
