//! The monospace font, found through fontconfig, with fallbacks for what it lacks.

use std::{collections::HashMap, process::Command};

use swash::{
    FontRef,
    scale::{Render, ScaleContext, Source, StrikeWith, image::Image},
    zeno::Format,
};

struct Face {
    data: Vec<u8>,
    index: usize,
}

impl Face {
    /// The best match for a fontconfig pattern.
    fn matching(pattern: &str) -> Option<Self> {
        let out = Command::new("fc-match").args(["-f", "%{index}\n%{file}", pattern]).output().ok()?;
        let out = String::from_utf8(out.stdout).ok()?;
        let (index, file) = out.split_once('\n')?;
        let face = Self { data: std::fs::read(file).ok()?, index: index.parse().ok()? };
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
    /// Regular, bold, italic, bold italic, then the fallbacks as they are needed.
    faces: Vec<Face>,
    fallbacks: HashMap<char, Option<usize>>,
    context: ScaleContext,
    size: f32,
}

impl Fonts {
    pub fn new(size: f32) -> Option<Self> {
        let styles = ["", ":bold", ":italic", ":bold:italic"];
        let faces = styles.iter().map(|s| Face::matching(&format!("monospace{s}"))).collect::<Option<_>>()?;
        Some(Self { faces, fallbacks: HashMap::new(), context: ScaleContext::new(), size })
    }

    pub fn set_size(&mut self, size: f32) {
        self.size = size;
    }

    pub fn metrics(&self) -> Metrics {
        let font = self.faces[0].font().expect("checked on load");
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
        let (face, glyph) = match self.faces[style].glyph(c) {
            Some(glyph) => (style, glyph),
            None => {
                let face = self.fallback(c)?;
                (face, self.faces[face].glyph(c)?)
            }
        };
        let font = self.faces[face].font()?;
        let mut scaler = self.context.builder(font).size(self.size).hint(true).build();
        Render::new(&[Source::ColorOutline(0), Source::ColorBitmap(StrikeWith::BestFit), Source::Outline])
            .format(Format::Alpha)
            .render(&mut scaler, glyph)
    }

    fn fallback(&mut self, c: char) -> Option<usize> {
        if let Some(&face) = self.fallbacks.get(&c) {
            return face;
        }
        // A face already loaded for another character often has this one too.
        let face = self.faces.iter().position(|f| f.glyph(c).is_some()).or_else(|| {
            let face = Face::matching(&format!("monospace:charset={:x}", u32::from(c)))?;
            face.glyph(c)?;
            self.faces.push(face);
            Some(self.faces.len() - 1)
        });
        self.fallbacks.insert(c, face);
        face
    }
}
