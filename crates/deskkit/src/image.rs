//! A picture for a tile or a cover: a texture the app made, anything egui can load (an icon from bytes or a file), or
//! nothing yet. Apps pick what fits (album covers are textures, a launcher's icons may be sources).

use egui::{Image, ImageSource, Response, Sense, TextureHandle, Ui, Vec2};

/// What to draw in the image's place.
#[derive(Clone)]
pub enum Picture<'a> {
    /// A texture. Kept aspect ratio.
    Texture(&'a TextureHandle),
    /// An image egui loads itself (`include_image!`, a `file://` URI).
    Source(ImageSource<'a>),
    /// Not there (yet): an empty placeholder.
    Blank,
}

impl<'a> From<&'a TextureHandle> for Picture<'a> {
    fn from(texture: &'a TextureHandle) -> Self {
        Picture::Texture(texture)
    }
}

impl<'a> From<Option<&'a TextureHandle>> for Picture<'a> {
    fn from(texture: Option<&'a TextureHandle>) -> Self {
        texture.map_or(Picture::Blank, Picture::Texture)
    }
}

/// Draws the picture in a box of `size`, keeping its aspect ratio; a blank is an empty placeholder. The response senses
/// what `sense` asks for.
pub fn show(ui: &mut Ui, picture: Picture, size: Vec2, sense: Sense) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, sense);
    match picture {
        Picture::Texture(texture) => {
            ui.put(rect, Image::new(texture).fit_to_exact_size(size));
        }
        Picture::Source(source) => {
            ui.put(rect, Image::new(source).fit_to_exact_size(size));
        }
        Picture::Blank => {
            ui.painter().rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
        }
    }
    response
}
