//! Pictures sent with the kitty graphics protocol. libghostty speaks the protocol and keeps the images
//! and their places; here they are read off it into the frame and drawn as textures.

use std::{cell::Cell, collections::HashMap, io::Cursor, rc::Rc};

use ghostty_vt::{
    Terminal,
    alloc::{Allocator, Bytes},
    kitty::graphics::{DecodePng, DecodedImage, ImageFormat, PlacementIterator, set_png_decoder},
};
use glow::HasContext;

/// What a screen may hold of images, decoded; the oldest go first. A terminal has two screens.
const STORAGE_BYTES: u64 = 128 * 1024 * 1024;

/// Lets the terminal take images: in the stream, or from a file or shared memory the program names.
pub(crate) fn enable(vt: &mut Terminal) -> ghostty_vt::error::Result<()> {
    thread_local!(static DECODER: Cell<bool> = const { Cell::new(false) });
    // libghostty keeps the decoder by thread.
    if !DECODER.get() {
        set_png_decoder(Some(Box::new(Png)))?;
        DECODER.set(true);
    }
    vt.set_kitty_image_storage_limit(STORAGE_BYTES)?
        .set_kitty_image_from_file_allowed(true)?
        .set_kitty_image_temp_file_dir(std::env::temp_dir().to_str())?
        .set_kitty_image_from_shared_mem_allowed(true)?;
    Ok(())
}

struct Png;

impl DecodePng for Png {
    fn decode_png(&mut self, alloc: &Allocator, data: &[u8]) -> Option<DecodedImage> {
        let (width, height, rgba) = decode(data)?;
        let mut bytes = Bytes::new_with_alloc(alloc, rgba.len()).ok()?;
        bytes.copy_from_slice(&rgba);
        Some(DecodedImage { width, height, data: bytes })
    }
}

/// A PNG as RGBA, unless it is more than could be kept.
fn decode(data: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut decoder = png::Decoder::new(Cursor::new(data));
    decoder.set_transformations(png::Transformations::ALPHA | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = reader.info().size();
    if u64::from(width) * u64::from(height) * 4 > STORAGE_BYTES {
        return None;
    }
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    pixels.truncate(info.buffer_size());
    let format = match info.color_type {
        png::ColorType::Rgba => ImageFormat::Rgba,
        png::ColorType::GrayscaleAlpha => ImageFormat::GrayAlpha,
        _ => return None,
    };
    Some((width, height, rgba(format, pixels.as_slice())?))
}

fn rgba(format: ImageFormat, data: &[u8]) -> Option<Vec<u8>> {
    Some(match format {
        ImageFormat::Rgba => data.to_vec(),
        ImageFormat::Rgb => data.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        ImageFormat::GrayAlpha => data.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        ImageFormat::Gray => data.iter().flat_map(|&v| [v, v, v, 255]).collect(),
        // PNGs are decoded as they arrive.
        _ => return None,
    })
}

/// Where a picture goes among what else is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layer {
    BelowBackground,
    BelowText,
    AboveText,
}

impl Layer {
    fn of(z: i32) -> Self {
        match z {
            z if z < i32::MIN / 2 => Self::BelowBackground,
            z if z < 0 => Self::BelowText,
            _ => Self::AboveText,
        }
    }
}

pub(crate) struct Pixels {
    /// libghostty's stamp: another for every image and every change of one.
    generation: u64,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

/// One picture on the screen.
pub(crate) struct Placement {
    pub layer: Layer,
    /// Its cell; the row is negative when the top has scrolled away.
    pub cell: (i32, i32),
    /// From that cell's corner, in pixels.
    pub offset: (u32, u32),
    pub size: (u32, u32),
    /// The part of the image shown, in its pixels: x, y, width, height.
    source: [u32; 4],
    pixels: Rc<Pixels>,
}

impl Placement {
    /// The shown part in texture coordinates.
    pub fn uv(&self) -> [f32; 4] {
        let (width, height) = (self.pixels.width as f32, self.pixels.height as f32);
        let [x, y, w, h] = self.source.map(|v| v as f32);
        [x / width, y / height, w / width, h / height]
    }
}

/// Reads the placements in view, copying the pixels of those new to it: a frame may be kept while the
/// terminal moves on.
pub(crate) struct Images {
    iterator: PlacementIterator,
    pixels: HashMap<u64, Rc<Pixels>>,
}

impl Images {
    pub fn new() -> ghostty_vt::error::Result<Self> {
        Ok(Self { iterator: PlacementIterator::new()?, pixels: HashMap::new() })
    }

    /// Fills `out` in the order of drawing.
    pub fn read(&mut self, vt: &Terminal, out: &mut Vec<Placement>) -> ghostty_vt::error::Result<()> {
        out.clear();
        let mut kept = HashMap::new();
        let mut order = Vec::new();
        let graphics = vt.kitty_graphics()?;
        let mut placements = self.iterator.update(&graphics)?;
        while let Some(placement) = placements.next() {
            let id = placement.image_id()?;
            let Some(image) = graphics.image(id) else { continue };
            let info = placement.placement_render_info(&image, vt)?;
            if !info.viewport_visible || info.pixel_width == 0 || info.pixel_height == 0 {
                continue;
            }
            let generation = image.generation()?;
            let known = kept.get(&generation).or_else(|| self.pixels.get(&generation)).cloned();
            let pixels = match known {
                Some(pixels) => pixels,
                None => {
                    let (width, height) = (image.width()?, image.height()?);
                    // Nothing yet while the image is still being sent.
                    let Some(rgba) = rgba(image.format()?, image.data()?) else { continue };
                    if rgba.is_empty() || rgba.len() as u64 != u64::from(width) * u64::from(height) * 4 {
                        continue;
                    }
                    Rc::new(Pixels { generation, width, height, rgba })
                }
            };
            kept.insert(generation, pixels.clone());
            let z = placement.z()?;
            order.push((
                (z, id),
                Placement {
                    layer: Layer::of(z),
                    cell: (info.viewport_col, info.viewport_row),
                    offset: (placement.x_offset()?, placement.y_offset()?),
                    size: (info.pixel_width, info.pixel_height),
                    source: [info.source_x, info.source_y, info.source_width, info.source_height],
                    pixels,
                },
            ));
        }
        order.sort_by_key(|&(key, _)| key);
        out.extend(order.into_iter().map(|(_, placement)| placement));
        self.pixels = kept;
        Ok(())
    }
}

/// The textures of the pictures last drawn, by generation.
#[derive(Default)]
pub(crate) struct Textures(HashMap<u64, glow::Texture>);

impl Textures {
    /// Uploads what is new among `placements` and frees what is not among them. An image larger than
    /// `limit` on a side gets no texture.
    pub fn keep(&mut self, gl: &glow::Context, placements: &[Placement], limit: u32) {
        self.0.retain(|&generation, &mut texture| {
            let used = placements.iter().any(|p| p.pixels.generation == generation);
            if !used {
                // SAFETY: the context is current, and the texture is one made here.
                unsafe { gl.delete_texture(texture) };
            }
            used
        });
        for pixels in placements.iter().map(|p| &p.pixels) {
            if self.0.contains_key(&pixels.generation) || pixels.width > limit || pixels.height > limit {
                continue;
            }
            // SAFETY: the context is current and `rgba` holds `width * height` pixels.
            unsafe {
                let Ok(texture) = gl.create_texture() else { continue };
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                gl.tex_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    glow::RGBA8 as i32,
                    pixels.width as i32,
                    pixels.height as i32,
                    0,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(&pixels.rgba)),
                );
                // A large image shown small would shimmer and break up without the smaller levels.
                gl.generate_mipmap(glow::TEXTURE_2D);
                for (name, value) in [
                    (glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR),
                    (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                    (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                    (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                ] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
                }
                self.0.insert(pixels.generation, texture);
            }
        }
    }

    pub fn of(&self, placement: &Placement) -> Option<glow::Texture> {
        self.0.get(&placement.pixels.generation).copied()
    }

    pub fn delete(self, gl: &glow::Context) {
        for texture in self.0.into_values() {
            // SAFETY: as in `keep`.
            unsafe { gl.delete_texture(texture) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Term;

    fn term() -> Term {
        let mut term = Term::new(20, 5).unwrap();
        term.resize(20, 5, (10, 20)).unwrap();
        term
    }

    fn encode(color: png::ColorType, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, 1, 1);
        encoder.set_color(color);
        encoder.write_header().unwrap().write_image_data(data).unwrap();
        out
    }

    #[test]
    fn a_query_is_answered() {
        let out = term().feed(b"\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\");
        assert_eq!(out.reply, b"\x1b_Gi=31;OK\x1b\\");
    }

    #[test]
    fn a_picture_is_in_the_frame_and_scrolls_with_the_text() {
        let mut term = term();
        // One red pixel, shown over two columns and one row.
        term.feed(b"\x1b_Ga=T,f=24,s=1,v=1,c=2,r=1;/wAA\x1b\\");
        {
            let frame = term.frame().unwrap();
            let [placement] = &frame.images[..] else { panic!("{} pictures", frame.images.len()) };
            assert_eq!((placement.cell, placement.size), ((0, 0), (20, 20)));
            assert_eq!(placement.layer, Layer::AboveText);
            assert_eq!(placement.pixels.rgba, [255, 0, 0, 255]);
            assert_eq!(placement.uv(), [0.0, 0.0, 1.0, 1.0]);
        }
        term.feed(b"\x1b[5;1H\n\n");
        assert!(term.frame().unwrap().images.is_empty());
        term.page(true);
        assert_eq!(term.frame().unwrap().images.len(), 1);
    }

    #[test]
    fn a_png_of_any_colour_becomes_rgba() {
        assert_eq!(decode(&encode(png::ColorType::Rgb, &[1, 2, 3])).unwrap().2, [1, 2, 3, 255]);
        assert_eq!(decode(&encode(png::ColorType::Grayscale, &[7])).unwrap().2, [7, 7, 7, 255]);
    }

    #[test]
    fn layers_follow_z() {
        assert_eq!(Layer::of(0), Layer::AboveText);
        assert_eq!(Layer::of(-1), Layer::BelowText);
        assert_eq!(Layer::of(i32::MIN), Layer::BelowBackground);
    }
}
