//! The monospace font, found through fontconfig, with fallbacks for what it lacks. A face is looked up
//! and mapped when something first needs it, so a window waits only for the regular one.

use std::{collections::HashMap, fs::File};

use memmap2::Mmap;
use swash::{
    FontRef,
    scale::{Render, ScaleContext, Source, StrikeWith, image::Image},
    zeno::Format,
};

use crate::discover;

/// As rio is set up; the desktop's theme is to say this later.
const FAMILY: &str = "JetBrainsMono Nerd Font";
/// Regular, bold, italic, bold italic.
const STYLES: [&str; 4] = [":semibold", ":bold", ":semibold:italic", ":bold:italic"];
const REGULAR: usize = 0;

struct Face {
    data: Mmap,
    index: usize,
}

impl Face {
    /// The best match for a fontconfig pattern.
    fn matching(pattern: &str) -> Option<Self> {
        let (file, index) = discover::best(pattern)?;
        let file = File::open(file).ok()?;
        // SAFETY: an installed font is replaced by renaming over it, not rewritten, so the bytes under
        // the mapping do not change.
        let data = unsafe { Mmap::map(&file) }.ok()?;
        let face = Self { data, index };
        face.font().is_some().then_some(face)
    }

    fn font(&self) -> Option<FontRef<'_>> {
        FontRef::from_index(&self.data, self.index)
    }

    fn glyph(&self, c: char) -> Option<u16> {
        self.font().map(|font| font.charmap().map(c)).filter(|&id| id != 0)
    }
}

/// In pixels, from the top of the cell.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Metrics {
    pub width: f32,
    pub height: f32,
    pub baseline: f32,
    pub underline: f32,
    pub strikeout: f32,
    pub stroke: f32,
}

pub(crate) struct Fonts {
    regular: Face,
    /// Bold, italic and bold italic, once asked for; `None` inside if the lookup failed.
    styles: [Option<Option<Face>>; 3],
    /// Faces for the characters the family lacks.
    fallbacks: Vec<Face>,
    /// Which of the fallbacks has a character, if any.
    found: HashMap<char, Option<usize>>,
    context: ScaleContext,
    size: f32,
}

impl Fonts {
    pub fn new(size: f32) -> Option<Self> {
        let regular = Face::matching(&format!("{FAMILY}{}", STYLES[REGULAR]))?;
        Some(Self {
            regular,
            styles: [None, None, None],
            fallbacks: Vec::new(),
            found: HashMap::new(),
            context: ScaleContext::new(),
            size,
        })
    }

    pub fn set_size(&mut self, size: f32) {
        self.size = size;
    }

    pub fn metrics(&self) -> Metrics {
        let font = self.regular.font().expect("checked on load");
        let m = font.metrics(&[]).scale(self.size);
        let advance = font.glyph_metrics(&[]).scale(self.size).advance_width(font.charmap().map('M'));
        let baseline = (m.ascent + m.leading / 2.0).round();
        Metrics {
            width: advance.round().max(1.0),
            height: (m.ascent + m.descent + m.leading).ceil().max(1.0),
            baseline,
            underline: (baseline - m.underline_offset).round(),
            strikeout: (baseline - m.strikeout_offset).round(),
            stroke: m.stroke_size.round().max(1.0),
        }
    }

    /// The image of a character in a style (bit 0 bold, bit 1 italic).
    pub fn rasterize(&mut self, c: char, style: usize) -> Option<Image> {
        if style != REGULAR {
            self.styles[style - 1].get_or_insert_with(|| Face::matching(&format!("{FAMILY}{}", STYLES[style])));
        }
        let styled = match style {
            REGULAR => Some(&self.regular),
            _ => self.styles[style - 1].as_ref().and_then(Option::as_ref),
        };
        // The style's face, else the regular one, else another font's.
        let (face, glyph) = match styled.into_iter().chain([&self.regular]).find_map(|f| Some((f, f.glyph(c)?))) {
            Some(found) => found,
            None => {
                let at = fallback(&mut self.fallbacks, &mut self.found, c)?;
                let face = &self.fallbacks[at];
                (face, face.glyph(c)?)
            }
        };
        let font = face.font()?;
        let mut scaler = self.context.builder(font).size(self.size).hint(false).build();
        Render::new(&[Source::ColorOutline(0), Source::ColorBitmap(StrikeWith::BestFit), Source::Outline])
            .format(Format::Alpha)
            .render(&mut scaler, glyph)
    }
}

fn fallback(faces: &mut Vec<Face>, found: &mut HashMap<char, Option<usize>>, c: char) -> Option<usize> {
    *found.entry(c).or_insert_with(|| {
        // A face already loaded for another character often has this one too.
        faces.iter().position(|f| f.glyph(c).is_some()).or_else(|| {
            let face = Face::matching(&format!("monospace:charset={:x}", u32::from(c)))?;
            face.glyph(c)?;
            faces.push(face);
            Some(faces.len() - 1)
        })
    })
}
