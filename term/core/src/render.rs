//! The grid as textured quads: one shader, one buffer, one glyph atlas.

use std::collections::HashMap;

use ghostty_vt::{
    render::CursorVisualStyle,
    style::{RgbColor, Underline},
};
use glow::HasContext;
use swash::scale::image::{Content, Image};

use crate::{
    Term, boxes,
    font::{Fonts, Metrics},
    image::{Layer, Placement, Textures},
    runs::{self, Run},
    underline::{self, Pattern, Span},
};

const ATLAS: i32 = 1024;
/// Position, texture coordinate, colour, kind.
const FLOATS: usize = 9;
const SOLID: f32 = 0.0;
const MASK: f32 = 1.0;
const COLOR: f32 = 2.0;

const VERTEX: &str = r"#version 300 es
layout(location = 0) in vec2 pos;
layout(location = 1) in vec2 uv;
layout(location = 2) in vec4 color;
layout(location = 3) in float kind;
uniform vec2 size;
out vec2 v_uv;
out vec4 v_color;
flat out int v_kind;
void main() {
    gl_Position = vec4((pos / size * 2.0 - 1.0) * vec2(1.0, -1.0), 0.0, 1.0);
    v_uv = uv;
    v_color = color;
    v_kind = int(kind);
}
";

const FRAGMENT: &str = r"#version 300 es
precision highp float;
uniform sampler2D atlas;
in vec2 v_uv;
in vec4 v_color;
flat in int v_kind;
out vec4 frag;
void main() {
    if (v_kind == 0) frag = v_color;
    else if (v_kind == 1) frag = vec4(v_color.rgb, v_color.a * texture(atlas, v_uv).a);
    else frag = texture(atlas, v_uv);
}
";

#[derive(Clone, Copy)]
struct Glyph {
    /// Place in the atlas.
    at: [i32; 2],
    size: [i32; 2],
    /// From the pen: right and up.
    bearing: [i32; 2],
    color: bool,
}

/// What a glyph in the atlas was made from.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    /// A character drawn alone, in a style.
    Char(char, usize),
    /// A glyph a face's shaping gave.
    Shaped(usize, u16),
}

/// Glyphs packed in rows, left to right.
#[derive(Default)]
struct Atlas {
    glyphs: HashMap<Key, Option<Glyph>>,
    /// Which pixels of a glyph have anything, row by row: the underline leaves them free.
    inks: HashMap<Key, Vec<bool>>,
    next: [i32; 2],
    row_height: i32,
}

impl Atlas {
    /// A free place, or `None` when the atlas is full.
    fn place(&mut self, w: i32, h: i32) -> Option<[i32; 2]> {
        if self.next[0] + w > ATLAS {
            self.next = [0, self.next[1] + self.row_height];
            self.row_height = 0;
        }
        if w > ATLAS || self.next[1] + h > ATLAS {
            return None;
        }
        let at = self.next;
        self.next[0] += w;
        self.row_height = self.row_height.max(h);
        Some(at)
    }
}

/// Quads collected for a frame: backgrounds are drawn before anything on them.
#[derive(Default)]
struct Batch {
    back: Vec<f32>,
    front: Vec<f32>,
    /// The underlines, drawn over the text once its glyphs are known.
    spans: Vec<Span>,
    /// The span and the cell of it that a cell of the grid, `(row, column)`, belongs to.
    spans_at: HashMap<(u32, u32), (usize, u32)>,
}

fn quad(out: &mut Vec<f32>, [x, y, w, h]: [f32; 4], [u, v, uw, vh]: [f32; 4], color: RgbColor, alpha: f32, kind: f32) {
    let [r, g, b] = [color.r, color.g, color.b].map(|c| f32::from(c) / 255.0);
    for (i, j) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (0.0, 1.0), (1.0, 0.0), (1.0, 1.0)] {
        out.extend([x + i * w, y + j * h, u + i * uw, v + j * vh, r, g, b, alpha, kind]);
    }
}

fn solid(out: &mut Vec<f32>, rect: [f32; 4], color: RgbColor) {
    quad(out, rect, [0.0; 4], color, 1.0, SOLID);
}

pub struct Renderer {
    program: glow::Program,
    size: glow::UniformLocation,
    vao: glow::VertexArray,
    buffer: glow::Buffer,
    texture: glow::Texture,
    fonts: Fonts,
    metrics: Metrics,
    /// The underline of each style over a cell, by `underline::slot`.
    patterns: Vec<Pattern>,
    /// The first row any underline takes: glyphs above it cannot reach one.
    first_row: u32,
    atlas: Atlas,
    images: Textures,
    /// The longest side a texture may have.
    limit: u32,
}

impl Renderer {
    /// `font` names a family for fontconfig, `font_size` is in pixels. The context must be GLES 3 or later and current.
    pub fn new(gl: &glow::Context, font: &str, font_size: f32) -> Result<Self, String> {
        let fonts = Fonts::new(font, font_size).ok_or("fontconfig found no usable monospace font")?;
        let metrics = fonts.metrics();
        // SAFETY: the caller's context is current, and every object used here is created here.
        unsafe {
            let program = gl.create_program()?;
            for (kind, source) in [(glow::VERTEX_SHADER, VERTEX), (glow::FRAGMENT_SHADER, FRAGMENT)] {
                let shader = gl.create_shader(kind)?;
                gl.shader_source(shader, source);
                gl.compile_shader(shader);
                if !gl.get_shader_compile_status(shader) {
                    return Err(gl.get_shader_info_log(shader));
                }
                gl.attach_shader(program, shader);
                gl.delete_shader(shader);
            }
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                return Err(gl.get_program_info_log(program));
            }
            let size = gl.get_uniform_location(program, "size").ok_or("no size uniform")?;

            let vao = gl.create_vertex_array()?;
            let buffer = gl.create_buffer()?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer));
            let mut offset = 0;
            for (location, count) in [2, 2, 4, 1].into_iter().enumerate() {
                let location = location as u32;
                gl.enable_vertex_attrib_array(location);
                gl.vertex_attrib_pointer_f32(location, count, glow::FLOAT, false, (FLOATS * 4) as i32, offset);
                offset += count * 4;
            }
            gl.bind_vertex_array(None);

            let texture = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_storage_2d(glow::TEXTURE_2D, 1, glow::RGBA8, ATLAS, ATLAS);
            for filter in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, filter, glow::LINEAR as i32);
            }
            let limit = u32::try_from(gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE)).unwrap_or(0);
            let (atlas, images) = (Atlas::default(), Textures::default());
            let patterns = underline::patterns(&metrics);
            let first_row = patterns.iter().map(|p| p.top).min().unwrap_or(0);
            Ok(Self { program, size, vao, buffer, texture, fonts, metrics, patterns, first_row, atlas, images, limit })
        }
    }

    /// Frees what it holds in the context, which must be the current one it was made in.
    pub fn delete(self, gl: &glow::Context) {
        self.images.delete(gl);
        // SAFETY: the objects are this renderer's own, and it is gone with them.
        unsafe {
            gl.delete_program(self.program);
            gl.delete_vertex_array(self.vao);
            gl.delete_buffer(self.buffer);
            gl.delete_texture(self.texture);
        }
    }

    /// Width and height of a cell in pixels.
    pub fn cell(&self) -> (u32, u32) {
        (self.metrics.width as u32, self.metrics.height as u32)
    }

    /// Draws the terminal over the whole current viewport, which is `size` pixels.
    pub fn draw(&mut self, gl: &glow::Context, term: &mut Term, size: (u32, u32)) -> ghostty_vt::error::Result<()> {
        let link = term.link.as_ref().map(|link| link.cells.clone()).unwrap_or_default();
        let frame = term.frame()?;
        let m = self.metrics;
        let size = [size.0 as f32, size.1 as f32];
        let mut batch = Batch::default();
        solid(&mut batch.back, [0.0, 0.0, size[0], size[1]], frame.background);
        self.images.keep(gl, &frame.images, self.limit);
        // Pictures go between the parts of the text, so what is under them is drawn first.
        if !frame.images.is_empty() {
            self.submit(gl, &mut batch.back, self.texture, size);
            self.pictures(gl, &frame.images, Layer::BelowBackground, size);
        }

        for cell in &frame.cells {
            let x = f32::from(cell.column) * m.width;
            let y = f32::from(cell.row) * m.height;
            let width = if cell.wide { 2.0 * m.width } else { m.width };
            let fg = runs::foreground(&frame, cell);
            if let Some(bg) = cell.bg {
                solid(&mut batch.back, [x, y, width, m.height], bg);
            }
            if let Some(cursor) = frame.cursor.as_ref().filter(|c| (c.column, c.row) == (cell.column, cell.row)) {
                let color = cursor.color;
                let line = m.stroke.max(2.0);
                match cursor.style {
                    CursorVisualStyle::Bar => solid(&mut batch.back, [x, y, line, m.height], color),
                    CursorVisualStyle::Underline => {
                        solid(&mut batch.back, [x, y + m.height - line, width, line], color);
                    }
                    CursorVisualStyle::BlockHollow => {
                        let l = m.stroke;
                        for rect in [
                            [x, y, width, l],
                            [x, y + m.height - l, width, l],
                            [x, y, l, m.height],
                            [x + width - l, y, l, m.height],
                        ] {
                            solid(&mut batch.back, rect, color);
                        }
                    }
                    _ => solid(&mut batch.back, [x, y, width, m.height], color),
                }
            }
            let linked = link.contains(&(cell.column, cell.row));
            if cell.underline != Underline::None || linked {
                let style = if linked { Underline::Single } else { cell.underline };
                let color = cell.underline_color.filter(|_| !linked).unwrap_or(fg);
                let cells = if cell.wide { 2 } else { 1 };
                let index = batch.spans.len();
                batch.spans.push(Span::new(&m, [x, y], cells, underline::slot(style), color));
                for k in 0..cells {
                    batch.spans_at.insert((u32::from(cell.row), u32::from(cell.column) + k), (index, k));
                }
            }
            if cell.strikethrough {
                solid(&mut batch.front, [x, y + m.strikeout, width, m.stroke], fg);
            }
        }
        if !frame.images.is_empty() {
            self.submit(gl, &mut batch.back, self.texture, size);
            self.pictures(gl, &frame.images, Layer::BelowText, size);
        }
        for run in runs::cut(&frame, |c, style| self.fonts.face_of(c, style)) {
            self.text(gl, &mut batch, size, &run);
        }
        for span in &batch.spans {
            span.paint(&self.patterns[span.shape], &m, |rect, alpha| {
                quad(&mut batch.front, rect, [0.0; 4], span.color, alpha, SOLID)
            });
        }
        self.flush(gl, &mut batch, size);
        self.pictures(gl, &frame.images, Layer::AboveText, size);
        Ok(())
    }

    fn pictures(&self, gl: &glow::Context, images: &[Placement], layer: Layer, size: [f32; 2]) {
        let m = self.metrics;
        let mut quads = Vec::new();
        for image in images.iter().filter(|image| image.layer == layer) {
            let Some(texture) = self.images.of(image) else { continue };
            let x = image.cell.0 as f32 * m.width + image.offset.0 as f32;
            let y = image.cell.1 as f32 * m.height + image.offset.1 as f32;
            let rect = [x, y, image.size.0 as f32, image.size.1 as f32];
            quad(&mut quads, rect, image.uv(), RgbColor::default(), 1.0, COLOR);
            self.submit(gl, &mut quads, texture, size);
        }
    }

    /// The glyphs of a run: shaped together if there is more than one character to join.
    fn text(&mut self, gl: &glow::Context, batch: &mut Batch, size: [f32; 2], run: &Run) {
        let m = self.metrics;
        let pen = [f32::from(run.column) * m.width, f32::from(run.row) * m.height + m.baseline];
        let width = if run.wide { 2.0 * m.width } else { m.width };
        match run.face {
            Some(face) if run.text.chars().nth(1).is_some() => {
                for shaped in self.fonts.shape(&run.text, face).iter() {
                    let key = Key::Shaped(face, shaped.glyph);
                    if let Some(glyph) = self.glyph(gl, batch, size, key) {
                        let [right, up] = shaped.offset;
                        let pen = [pen[0] + shaped.cell as f32 * m.width + right, pen[1] - up];
                        self.place(batch, glyph, key, pen, width, run);
                    }
                }
            }
            _ => {
                for c in run.text.chars() {
                    let key = Key::Char(c, run.style);
                    if let Some(glyph) = self.glyph(gl, batch, size, key) {
                        self.place(batch, glyph, key, pen, width, run);
                    }
                }
            }
        }
    }

    fn place(&self, batch: &mut Batch, glyph: Glyph, key: Key, [x, y]: [f32; 2], width: f32, run: &Run) {
        let [w, h] = glyph.size.map(|v| v as f32);
        // Bitmap emoji may come larger than the cell.
        let scale = if glyph.color { (self.metrics.height / h).min(width / w).min(1.0) } else { 1.0 };
        let rect = [x + glyph.bearing[0] as f32 * scale, y - glyph.bearing[1] as f32 * scale, w * scale, h * scale];
        let atlas = ATLAS as f32;
        let uv = [glyph.at[0] as f32, glyph.at[1] as f32, w, h].map(|v| v / atlas);
        let alpha = if run.faint { 0.5 } else { 1.0 };
        quad(&mut batch.front, rect, uv, run.fg, alpha, if glyph.color { COLOR } else { MASK });
        self.mark_ink(batch, glyph, key, rect, scale);
    }

    /// Notes the pixels of a placed glyph in the underlined cells it lies on.
    fn mark_ink(&self, batch: &mut Batch, glyph: Glyph, key: Key, rect: [f32; 4], scale: f32) {
        let Some(ink) = self.atlas.inks.get(&key).filter(|_| !batch.spans.is_empty()) else { return };
        let (cw, ch) = (self.metrics.width as i32, self.metrics.height as i32);
        let [gw, gh] = glyph.size;
        let (left, top) = (rect[0].round() as i32, rect[1].round() as i32);
        let (cols, rows) = (rect[2].round() as i32, rect[3].round() as i32);
        for dy in 0..rows {
            let py = top + dy;
            if py < 0 || py % ch < self.first_row as i32 {
                continue;
            }
            let (row, line) = (py / ch, py % ch);
            let sy = ((dy as f32 / scale) as i32).min(gh - 1);
            for dx in 0..cols {
                let px = left + dx;
                let sx = ((dx as f32 / scale) as i32).min(gw - 1);
                if px < 0 || !ink[(sy * gw + sx) as usize] {
                    continue;
                }
                let column = px / cw;
                if let Some(&(index, k)) = batch.spans_at.get(&(row as u32, column as u32)) {
                    let span = &mut batch.spans[index];
                    let stride = span.cells as i32 * cw;
                    span.ink[(line * stride + k as i32 * cw + px % cw) as usize] = true;
                }
            }
        }
    }

    /// The glyph from the atlas, rasterized into it first if it is new. A full atlas is emptied,
    /// after drawing what already refers to it.
    fn glyph(&mut self, gl: &glow::Context, batch: &mut Batch, size: [f32; 2], key: Key) -> Option<Glyph> {
        if let Some(&glyph) = self.atlas.glyphs.get(&key) {
            return glyph;
        }
        let image = match key {
            Key::Char(c, style) => self.image(c, style),
            Key::Shaped(face, glyph) => self.fonts.rasterize_glyph(face, glyph).filter(visible),
        };
        let glyph = image.and_then(|image| {
            let (w, h) = (image.placement.width as i32, image.placement.height as i32);
            // A pixel of space keeps the filtering from reaching the neighbour.
            let at = self.atlas.place(w + 1, h + 1).or_else(|| {
                self.flush(gl, batch, size);
                self.atlas = Atlas::default();
                self.atlas.place(w + 1, h + 1)
            })?;
            let color = image.content == Content::Color;
            let rgba = match image.content {
                Content::Color => image.data,
                _ => image.data.iter().flat_map(|&a| [255, 255, 255, a]).collect(),
            };
            // SAFETY: the context is current and `rgba` holds `w * h` pixels.
            unsafe {
                gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
                gl.tex_sub_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    at[0],
                    at[1],
                    w,
                    h,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(Some(&rgba)),
                );
            }
            let ink = rgba.as_chunks::<4>().0.iter().map(|pixel| pixel[3] > 0).collect();
            self.atlas.inks.insert(key, ink);
            let bearing = [image.placement.left, image.placement.top];
            Some(Glyph { at, size: [w, h], bearing, color })
        });
        self.atlas.glyphs.insert(key, glyph);
        glyph
    }

    /// A character's picture: ours for lines and blocks, the font's for the rest.
    fn image(&mut self, c: char, face: usize) -> Option<Image> {
        let m = self.metrics;
        let (width, height) = (m.width as usize, m.height as usize);
        if let Some(data) = boxes::draw(c, width, height, m.stroke as usize) {
            let mut image = Image::new();
            image.content = Content::Mask;
            // Over the whole cell: from the pen at its left and baseline.
            image.placement.top = m.baseline as i32;
            image.placement.width = width as u32;
            image.placement.height = height as u32;
            image.data = data;
            return Some(image);
        }
        self.fonts.rasterize(c, face).filter(visible)
    }

    fn flush(&self, gl: &glow::Context, batch: &mut Batch, size: [f32; 2]) {
        batch.back.append(&mut batch.front);
        self.submit(gl, &mut batch.back, self.texture, size);
    }

    /// Draws the quads with one texture and empties the list.
    fn submit(&self, gl: &glow::Context, quads: &mut Vec<f32>, texture: glow::Texture, size: [f32; 2]) {
        let bytes: Vec<u8> = quads.iter().flat_map(|f| f.to_ne_bytes()).collect();
        // SAFETY: the context is current, and the buffer layout is the one set up in `new`.
        unsafe {
            gl.use_program(Some(self.program));
            gl.uniform_2_f32(Some(&self.size), size[0], size[1]);
            gl.enable(glow::BLEND);
            gl.blend_func_separate(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.buffer));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &bytes, glow::STREAM_DRAW);
            gl.draw_arrays(glow::TRIANGLES, 0, (quads.len() / FLOATS) as i32);
            gl.bind_vertex_array(None);
        }
        quads.clear();
    }
}

fn visible(image: &Image) -> bool {
    image.placement.width > 0 && image.placement.height > 0
}
