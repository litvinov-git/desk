//! The prepared pictures: raw `Xrgb8888` pixels at the monitors' sizes, already cropped, blurred and dimmed, one file for
//! each size. Reading them decodes nothing.

use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use image::{DynamicImage, ImageDecoder, ImageReader, imageops::FilterType};

use crate::config::Picture;

/// The longest side a picture may have, and how many pictures are read.
const LARGEST: u32 = 16384;
const MOST: usize = 16;
/// The height the blur's radius is meant for; it grows with the monitor.
const BLUR_AT: f32 = 1080.0;
/// The file that says what the pictures were made from.
const STAMP: &str = "stamp";

/// How the picture is treated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// The blur's radius (sigma) in pixels on a monitor 1080 high; 0 leaves it sharp.
    pub blur: f32,
    /// How much darker, in percent: 0 leaves it as it is, 100 is black.
    pub dim: u8,
}

impl Default for Options {
    /// Soft and dark enough for the text on it to be read.
    fn default() -> Self {
        Self { blur: 24.0, dim: 50 }
    }
}

/// Prepares `asked` for monitors of these sizes and puts the pictures in `directory`, in place of what was there.
pub fn prepare(asked: &Picture, sizes: &[(u32, u32)], directory: &Path) -> Result<(), String> {
    let source = &asked.path;
    // Taken before the picture is read, so that a change while it is worked on is seen next time.
    let stamp = stamp(asked);
    let picture = decode(source).map_err(|err| format!("cannot read {}: {err}", source.display()))?;
    // Written beside it first, so that a failure leaves the old wallpaper. Two locks may be at it at once.
    let new = directory.with_extension(format!("new-{}", std::process::id()));
    let write = || -> std::io::Result<()> {
        if new.exists() {
            fs::remove_dir_all(&new)?;
        }
        fs::create_dir_all(&new)?;
        for &(width, height) in sizes {
            fs::write(new.join(name((width, height))), treat(&picture, (width, height), asked.options))?;
        }
        if let Some(stamp) = &stamp {
            fs::write(new.join(STAMP), stamp)?;
        }
        clear(directory)?;
        fs::rename(&new, directory)
    };
    write().map_err(|err| format!("cannot write {}: {err}", directory.display()))
}

/// Whether the pictures in `directory` were made from something else than `asked`: another picture, a changed one, or
/// other options. Not while the picture cannot be looked at: what was made of it stays.
pub fn stale(asked: &Picture, directory: &Path) -> bool {
    let path = directory.join(STAMP);
    let made = fs::metadata(&path).ok().filter(|file| file.is_file()).and_then(|_| fs::read_to_string(&path).ok());
    stamp(asked).is_some_and(|wanted| made != Some(wanted))
}

/// What names a picture as it is and as it is to be treated.
fn stamp(asked: &Picture) -> Option<String> {
    let changed = fs::metadata(&asked.path).ok()?.modified().ok()?;
    let changed = changed.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    Some(format!("{}\n{changed}\n{}\n{}\n", asked.path.display(), asked.options.blur, asked.options.dim))
}

/// Takes the wallpaper away.
pub fn clear(directory: &Path) -> std::io::Result<()> {
    match fs::remove_dir_all(directory) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

/// The picture upright, as its camera meant it.
fn decode(source: &Path) -> image::ImageResult<DynamicImage> {
    let mut decoder = ImageReader::open(source)?.with_guessed_format()?.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    Ok(picture)
}

/// The picture covering a monitor of this size, blurred and dimmed, as `Xrgb8888`.
fn treat(picture: &DynamicImage, (width, height): (u32, u32), options: Options) -> Vec<u8> {
    let mut picture = picture.resize_to_fill(width, height, FilterType::CatmullRom);
    if options.blur > 0.0 {
        picture = picture.fast_blur(options.blur * height as f32 / BLUR_AT);
    }
    let left = u16::from(100 - options.dim.min(100));
    let dim = |channel: u8| ((u16::from(channel) * left + 50) / 100) as u8;
    let rgb = picture.to_rgb8();
    rgb.pixels().flat_map(|p| [dim(p[2]), dim(p[1]), dim(p[0]), 0xff]).collect()
}

/// A picture's file name, which says its size.
fn name((width, height): (u32, u32)) -> String {
    format!("{width}x{height}.xrgb")
}

/// The size a file name says, if it is a picture's.
fn size_of(name: &str) -> Option<(u32, u32)> {
    let (width, height) = name.strip_suffix(".xrgb")?.split_once('x')?;
    let side = |s: &str| s.parse().ok().filter(|&n| (1..=LARGEST).contains(&n));
    Some((side(width)?, side(height)?))
}

/// The sizes there is a picture for in `directory`: plain files exactly as long as their names say. Only such a file is
/// opened: a pipe would be waited on.
fn listed(directory: &Path) -> Vec<((u32, u32), PathBuf)> {
    let Ok(entries) = fs::read_dir(directory) else { return Vec::new() };
    let whole = |entry: fs::DirEntry| {
        let size = size_of(entry.file_name().to_str()?)?;
        let file = fs::metadata(entry.path()).ok()?;
        (file.is_file() && file.len() == length(size)).then(|| (size, entry.path()))
    };
    entries.filter_map(|entry| whole(entry.ok()?)).take(MOST).collect()
}

/// Whether there is a whole picture in `directory`.
pub(crate) fn any(directory: &Path) -> bool {
    !listed(directory).is_empty()
}

/// The bytes a picture of this size has.
fn length((width, height): (u32, u32)) -> u64 {
    u64::from(width) * u64::from(height) * 4
}

/// The pixels of one listed picture, if they are still all there.
fn pixels((size, path): &((u32, u32), PathBuf)) -> Option<((u32, u32), Vec<u8>)> {
    let pixels = fs::read(path).ok()?;
    (pixels.len() as u64 == length(*size)).then_some((*size, pixels))
}

fn area((width, height): (u32, u32)) -> u64 {
    u64::from(width) * u64::from(height)
}

/// The one picture for a monitor of this size, or the largest if none was prepared for it: its size and its pixels as
/// `Xrgb8888`. For a program that scales it itself.
pub fn read(directory: &Path, size: (u32, u32)) -> Option<((u32, u32), Vec<u8>)> {
    let listed = listed(directory);
    let found = listed.iter().find(|p| p.0 == size);
    pixels(found.or_else(|| listed.iter().max_by_key(|p| area(p.0)))?)
}

/// When the prepared pictures were put in `directory`; `None` while there are none.
pub fn prepared(directory: &Path) -> Option<SystemTime> {
    fs::metadata(directory).and_then(|d| d.modified()).ok()
}

/// All the prepared pictures, read at once.
pub struct Wallpaper {
    pictures: Vec<((u32, u32), Vec<u8>)>,
}

impl Wallpaper {
    /// The pictures in `directory`; `None` if there is none that is whole.
    pub fn load(directory: &Path) -> Option<Self> {
        let pictures: Vec<_> = listed(directory).iter().filter_map(pixels).collect();
        (!pictures.is_empty()).then_some(Self { pictures })
    }

    /// The picture for a monitor of this size. A monitor none was prepared for gets the largest one scaled over it,
    /// once.
    pub fn at(&mut self, size: (u32, u32)) -> &[u8] {
        let found = self.pictures.iter().position(|p| p.0 == size);
        let index = found.unwrap_or_else(|| {
            // `load` leaves at least one.
            let largest = self.pictures.iter().max_by_key(|p| area(p.0)).expect("a picture");
            let scaled = cover(&largest.1, largest.0, size);
            self.pictures.push((size, scaled));
            self.pictures.len() - 1
        });
        &self.pictures[index].1
    }
}

/// `from` scaled to cover `to`, its middle kept, with bilinear sampling.
fn cover(from: &[u8], (w, h): (u32, u32), (to_w, to_h): (u32, u32)) -> Vec<u8> {
    let scale = (to_w as f32 / w as f32).max(to_h as f32 / h as f32);
    let start = |from: u32, to: u32| (from as f32 - to as f32 / scale) / 2.0;
    let (left, top) = (start(w, to_w), start(h, to_h));
    let at = |x: u32, y: u32, channel: usize| f32::from(from[((y * w + x) * 4) as usize + channel]);
    let mut out = Vec::with_capacity((to_w * to_h * 4) as usize);
    for y in 0..to_h {
        let fy = (top + (y as f32 + 0.5) / scale - 0.5).clamp(0.0, (h - 1) as f32);
        let (y0, y1, ty) = (fy as u32, (fy as u32 + 1).min(h - 1), fy.fract());
        for x in 0..to_w {
            let fx = (left + (x as f32 + 0.5) / scale - 0.5).clamp(0.0, (w - 1) as f32);
            let (x0, x1, tx) = (fx as u32, (fx as u32 + 1).min(w - 1), fx.fract());
            for channel in 0..3 {
                let row = |y| at(x0, y, channel) * (1.0 - tx) + at(x1, y, channel) * tx;
                out.push((row(y0) * (1.0 - ty) + row(y1) * ty).round() as u8);
            }
            out.push(0xff);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory of its own for one test.
    fn scratch(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("desk-wallpaper-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn a_picture_is_prepared_once_and_read_back_dimmed() {
        let dir = scratch("prepare");
        let source = dir.join("source.png");
        image::RgbImage::from_pixel(40, 20, image::Rgb([200, 100, 50])).save(&source).unwrap();
        let out = dir.join("wallpaper");
        let mut asked = Picture { path: source, options: Options { blur: 4.0, dim: 50 } };
        assert!(stale(&asked, &out));
        prepare(&asked, &[(16, 16), (8, 4)], &out).unwrap();
        assert!(!stale(&asked, &out));
        asked.options.dim = 20;
        assert!(stale(&asked, &out));
        asked.options.dim = 50;
        let mut read = Wallpaper::load(&out).unwrap();
        // Blue first; a plain picture stays plain under the blur.
        assert_eq!(read.at((16, 16))[..4], [25, 50, 100, 255]);
        assert_eq!(read.at((8, 4)).len(), 8 * 4 * 4);
        // A monitor it was not prepared for.
        assert_eq!(read.at((30, 10)).len(), 30 * 10 * 4);
        assert_eq!(read.at((30, 10))[..4], [25, 50, 100, 255]);
        // One picture alone: the one for the monitor, else the largest.
        assert_eq!(super::read(&out, (8, 4)).unwrap().0, (8, 4));
        assert_eq!(super::read(&out, (30, 10)).unwrap().0, (16, 16));
        assert!(prepared(&out).is_some());
        // A new one takes its place; a source that cannot be read leaves it.
        prepare(&asked, &[(8, 4)], &out).unwrap();
        assert!(!out.join(name((16, 16))).exists());
        asked.path = dir.join("missing.png");
        assert!(prepare(&asked, &[(8, 4)], &out).is_err());
        assert!(!stale(&asked, &out));
        assert!(Wallpaper::load(&out).is_some());
        clear(&out).unwrap();
        clear(&out).unwrap();
        assert!(Wallpaper::load(&out).is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_whole_pictures_are_read() {
        let dir = scratch("broken");
        fs::write(dir.join("4x4.xrgb"), [0; 63]).unwrap();
        fs::write(dir.join("99999x4.xrgb"), [0; 16]).unwrap();
        fs::write(dir.join("notes.txt"), "x").unwrap();
        fs::create_dir(dir.join("2x2.xrgb")).unwrap();
        assert!(Wallpaper::load(&dir).is_none());
        fs::remove_dir_all(dir).unwrap();
    }
}
