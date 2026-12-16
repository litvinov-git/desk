//! The monospace font, found through fontconfig, with fallbacks for what it lacks. A face is looked up
//! and mapped when something first needs it, so a window waits only for the regular one.

use std::{collections::HashMap, fs::File, rc::Rc};

use memmap2::Mmap;
use swash::{
    FontRef,
    scale::{Render, ScaleContext, Source, StrikeWith, image::Image},
    shape::ShapeContext,
    text::Script,
    zeno::Format,
};

use crate::discover;

/// Regular, bold, italic, bold italic.
const STYLES: [&str; 4] = [":semibold", ":bold", ":semibold:italic", ":bold:italic"];
const REGULAR: usize = 0;
/// How many shaped runs are remembered before starting over.
const SHAPED: usize = 4096;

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

/// A glyph of a shaped run.
pub(crate) struct Shaped {
    /// The cell of the run it belongs to.
    pub cell: usize,
    pub glyph: u16,
    /// From that cell's pen: right and up.
    pub offset: [f32; 2],
}

pub(crate) struct Fonts {
    /// The family's name, as a fontconfig pattern has it.
    family: String,
    regular: Face,
    /// Bold, italic and bold italic, once asked for; `None` inside if the lookup failed.
    styles: [Option<Option<Face>>; 3],
    /// Faces for the characters the family lacks.
    fallbacks: Vec<Face>,
    /// Which of the fallbacks has a character, if any.
    found: HashMap<char, Option<usize>>,
    context: ScaleContext,
    shaper: ShapeContext,
    /// Runs already shaped, for each face.
    shaped: [HashMap<String, Rc<[Shaped]>>; 4],
    size: f32,
}

impl Fonts {
    pub fn new(family: &str, size: f32) -> Option<Self> {
        // These would end the name in a pattern.
        let family = family.replace('\\', "\\\\").replace(':', "\\:").replace(',', "\\,").replace('-', "\\-");
        let regular = Face::matching(&format!("{family}{}", STYLES[REGULAR]))?;
        Some(Self {
            family,
            regular,
            styles: [None, None, None],
            fallbacks: Vec::new(),
            found: HashMap::new(),
            context: ScaleContext::new(),
            shaper: ShapeContext::new(),
            shaped: Default::default(),
            size,
        })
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

    /// The face of the family that draws a character in a style (bit 0 bold, bit 1 italic): the
    /// style's, else the regular one. `None` if neither has it.
    pub fn face_of(&mut self, c: char, style: usize) -> Option<usize> {
        if style != REGULAR {
            self.styles[style - 1].get_or_insert_with(|| Face::matching(&format!("{}{}", self.family, STYLES[style])));
        }
        [style, REGULAR].into_iter().find(|&face| self.face(face).is_some_and(|f| f.glyph(c).is_some()))
    }

    fn face(&self, face: usize) -> Option<&Face> {
        match face {
            REGULAR => Some(&self.regular),
            _ => self.styles[face - 1].as_ref().and_then(Option::as_ref),
        }
    }

    /// The image of a character in a style, from another font if the family lacks it.
    pub fn rasterize(&mut self, c: char, style: usize) -> Option<Image> {
        match self.face_of(c, style) {
            Some(face) => {
                let glyph = self.face(face)?.glyph(c)?;
                self.rasterize_glyph(face, glyph)
            }
            None => {
                let at = fallback(&mut self.fallbacks, &mut self.found, c)?;
                let face = &self.fallbacks[at];
                render(&mut self.context, face, face.glyph(c)?, self.size)
            }
        }
    }

    /// The image of a glyph of a face that [`Fonts::face_of`] named.
    pub fn rasterize_glyph(&mut self, face: usize, glyph: u16) -> Option<Image> {
        let face = match face {
            REGULAR => &self.regular,
            _ => self.styles[face - 1].as_ref()?.as_ref()?,
        };
        render(&mut self.context, face, glyph, self.size)
    }

    /// The glyphs a face draws for a run of one character to a cell, ligatures and all. Each stays at
    /// its own cell, so the grid holds whatever the font's advances are.
    pub fn shape(&mut self, text: &str, face: usize) -> Rc<[Shaped]> {
        if let Some(shaped) = self.shaped[face].get(text) {
            return shaped.clone();
        }
        let font = match face {
            REGULAR => Some(&self.regular),
            _ => self.styles[face - 1].as_ref().and_then(Option::as_ref),
        };
        let mut glyphs = Vec::new();
        if let Some(font) = font.and_then(Face::font) {
            let mut shaper = self.shaper.builder(font).script(Script::Latin).size(self.size).build();
            shaper.add_str(text);
            shaper.shape_with(|cluster| {
                let cell = text[..cluster.source.start as usize].chars().count();
                let mut pen = 0.0;
                for glyph in cluster.glyphs {
                    glyphs.push(Shaped { cell, glyph: glyph.id, offset: [pen + glyph.x, glyph.y] });
                    pen += glyph.advance;
                }
            });
        }
        let shaped: Rc<[Shaped]> = glyphs.into();
        if self.shaped[face].len() >= SHAPED {
            self.shaped[face].clear();
        }
        self.shaped[face].insert(text.to_owned(), shaped.clone());
        shaped
    }
}

fn render(context: &mut ScaleContext, face: &Face, glyph: u16, size: f32) -> Option<Image> {
    let mut scaler = context.builder(face.font()?).size(size).hint(false).build();
    Render::new(&[Source::ColorOutline(0), Source::ColorBitmap(StrikeWith::BestFit), Source::Outline])
        .format(Format::Alpha)
        .render(&mut scaler, glyph)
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
