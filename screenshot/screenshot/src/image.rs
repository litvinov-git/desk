//! Pixels: the captured picture, cutting and joining pieces of it, and PNG.

use std::io::Write;

/// RGB, 3 bytes a pixel, rows from the top. Screenshots are opaque.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

/// A rectangle in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// The part inside `0..w` by `0..h`, if any is left.
    pub fn clipped(self, w: i32, h: i32) -> Option<Rect> {
        let (x0, y0) = (self.x.max(0), self.y.max(0));
        let (x1, y1) = ((self.x + self.w).min(w), (self.y + self.h).min(h));
        (x1 > x0 && y1 > y0).then(|| Rect::new(x0, y0, x1 - x0, y1 - y0))
    }
}

impl Image {
    /// From a shared memory buffer of `Xrgb8888` or `Argb8888` (blue first in memory), whose rows are `stride` apart.
    pub fn from_bgrx(width: u32, height: u32, stride: usize, data: &[u8]) -> Option<Image> {
        let row = width as usize * 4;
        if stride < row || data.len() < stride * height as usize {
            return None;
        }
        let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
        for line in data.chunks(stride).take(height as usize) {
            for pixel in line[..row].as_chunks::<4>().0 {
                rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
            }
        }
        Some(Image { width, height, rgb })
    }

    /// Turned counter-clockwise by this many quarter turns, as an output's transform asks.
    pub fn rotated(self, quarter_turns: u32) -> Image {
        let (w, h) = (self.width as usize, self.height as usize);
        let at = |x: usize, y: usize| &self.rgb[(y * w + x) * 3..][..3];
        let (nw, nh) = if quarter_turns % 2 == 1 { (h, w) } else { (w, h) };
        let mut rgb = Vec::with_capacity(self.rgb.len());
        for y in 0..nh {
            for x in 0..nw {
                // Where the pixel came from, in the unturned picture.
                let (sx, sy) = match quarter_turns % 4 {
                    0 => (x, y),
                    // A counter-clockwise turn brings the right edge to the top.
                    1 => (nh - 1 - y, x),
                    2 => (nw - 1 - x, nh - 1 - y),
                    _ => (y, nw - 1 - x),
                };
                rgb.extend_from_slice(at(sx, sy));
            }
        }
        Image { width: nw as u32, height: nh as u32, rgb }
    }

    /// The part inside `rect`, which is clipped to the picture.
    pub fn cut(&self, rect: Rect) -> Option<Image> {
        let rect = rect.clipped(self.width as i32, self.height as i32)?;
        let mut rgb = Vec::with_capacity(rect.w as usize * rect.h as usize * 3);
        for y in rect.y..rect.y + rect.h {
            let start = (y as usize * self.width as usize + rect.x as usize) * 3;
            rgb.extend_from_slice(&self.rgb[start..start + rect.w as usize * 3]);
        }
        Some(Image { width: rect.w as u32, height: rect.h as u32, rgb })
    }

    /// A picture of `width` by `height` with every piece (a picture and where its top left goes) put in place, the
    /// rest black.
    pub fn compose(width: u32, height: u32, pieces: &[(i32, i32, &Image)]) -> Image {
        let mut out = Image { width, height, rgb: vec![0; width as usize * height as usize * 3] };
        for &(px, py, piece) in pieces {
            for y in 0..piece.height as i32 {
                let ty = py + y;
                if ty < 0 || ty >= height as i32 {
                    continue;
                }
                let from = (y as usize * piece.width as usize) * 3;
                let skip = (-px).max(0);
                let end = (piece.width as i32).min(width as i32 - px);
                if end <= skip {
                    continue;
                }
                let to = (ty as usize * width as usize + (px + skip) as usize) * 3;
                let count = (end - skip) as usize * 3;
                out.rgb[to..to + count].copy_from_slice(&piece.rgb[from + skip as usize * 3..][..count]);
            }
        }
        out
    }

    /// Nearest neighbour; for the overlay and for joining monitors of different scales.
    pub fn scaled(&self, width: u32, height: u32) -> Image {
        let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
        for y in 0..height as usize {
            let sy = (y * self.height as usize / height as usize).min(self.height as usize - 1);
            for x in 0..width as usize {
                let sx = (x * self.width as usize / width as usize).min(self.width as usize - 1);
                rgb.extend_from_slice(&self.rgb[(sy * self.width as usize + sx) * 3..][..3]);
            }
        }
        Image { width, height, rgb }
    }

    pub fn png(&self) -> Result<Vec<u8>, png::EncodingError> {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_compression(png::Compression::Fast);
            let mut writer = encoder.write_header()?;
            writer.write_image_data(&self.rgb)?;
            writer.finish()?;
        }
        out.flush().ok();
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(w: u32, h: u32) -> Image {
        let mut rgb = Vec::new();
        for y in 0..h {
            for x in 0..w {
                rgb.extend_from_slice(&[x as u8, y as u8, 0]);
            }
        }
        Image { width: w, height: h, rgb }
    }

    #[test]
    fn cutting_clips_to_the_picture() {
        let image = gradient(4, 3);
        let part = image.cut(Rect::new(2, 1, 5, 5)).unwrap();
        assert_eq!((part.width, part.height), (2, 2));
        assert_eq!(&part.rgb[..3], &[2, 1, 0]);
        assert!(image.cut(Rect::new(4, 0, 2, 2)).is_none());
    }

    #[test]
    fn four_quarter_turns_are_the_identity() {
        let image = gradient(5, 3);
        let mut turned = image.clone();
        for _ in 0..4 {
            turned = turned.rotated(1);
        }
        assert_eq!(turned, image);
        let once = image.rotated(1);
        assert_eq!((once.width, once.height), (3, 5));
        // The right edge is on top after a counter-clockwise turn.
        assert_eq!(&once.rgb[..3], &[4, 0, 0]);
    }

    #[test]
    fn composing_places_and_clips() {
        let a = gradient(2, 2);
        let out = Image::compose(3, 2, &[(2, 0, &a), (-1, 1, &a)]);
        // The second piece, cut off on the left, starts one row down with its second column.
        assert_eq!(&out.rgb[3 * 3..3 * 3 + 3], &[1, 0, 0]);
        // The first piece, cut off on the right, has its second row's first pixel here.
        assert_eq!(&out.rgb[(3 + 2) * 3..(3 + 2) * 3 + 3], &[0, 1, 0]);
    }

    #[test]
    fn png_has_its_signature() {
        let bytes = gradient(2, 2).png().unwrap();
        assert_eq!(&bytes[..4], b"\x89PNG");
    }
}
