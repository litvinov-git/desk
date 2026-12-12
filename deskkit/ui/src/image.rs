//! A picture for a tile or a cover: a texture the app made, anything egui can load (an icon from bytes or a file), or
//! nothing yet. Apps pick what fits (album covers are textures, a launcher's icons may be sources).

use egui::{Color32, Image, ImageSource, Rect, Response, Sense, TextureHandle, Ui, Vec2, pos2};

/// What to draw in the image's place.
#[derive(Clone)]
pub enum Picture<'a> {
    /// A texture. Kept aspect ratio.
    Texture(&'a TextureHandle),
    /// An image egui loads itself (`include_image!`, a `file://` URI).
    Source(ImageSource<'a>),
    /// An icon of that side in the middle of a flat box; a stand-in square where there is none.
    Icon(Option<&'a TextureHandle>, f32),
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
        Picture::Icon(texture, side) => {
            ui.painter().rect_filled(rect, 0.0, ui.visuals().widgets.inactive.weak_bg_fill);
            let side = side.min(size.x).min(size.y);
            match texture {
                Some(texture) => {
                    let has = texture.resolution_vec2();
                    let at = Rect::from_center_size(rect.center(), has * (side / has.max_elem()));
                    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    ui.painter().image(texture.id(), at, uv, Color32::WHITE);
                }
                None => {
                    let at = Rect::from_center_size(rect.center(), Vec2::splat(side));
                    ui.painter().rect_filled(at, 0.0, ui.visuals().widgets.active.bg_fill);
                }
            }
        }
        Picture::Blank => {
            ui.painter().rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
        }
    }
    response
}
