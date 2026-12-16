//! The grid as textured quads: one shader, one buffer, one glyph atlas.

use std::collections::HashMap;

use ghostty_vt::{
    render::CursorVisualStyle,
    screen::CellWide,
    style::{RgbColor, Underline},
};
use glow::HasContext;
use swash::scale::image::{Content, Image};

use crate::{
    Term, boxes,
    font::{Fonts, Metrics},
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
precision mediump float;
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

/// Glyphs packed in rows, left to right.
#[derive(Default)]
struct Atlas {
    glyphs: HashMap<(char, usize), Option<Glyph>>,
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
    atlas: Atlas,
}

impl Renderer {
    /// `font_size` is in pixels. The context must be GLES 3 or later and current.
    pub fn new(gl: &glow::Context, font_size: f32) -> Result<Self, String> {
        let fonts = Fonts::new(font_size).ok_or("fontconfig found no usable monospace font")?;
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
            Ok(Self { program, size, vao, buffer, texture, fonts, metrics, atlas: Atlas::default() })
        }
    }

    /// Width and height of a cell in pixels.
    pub fn cell(&self) -> (u32, u32) {
        (self.metrics.width as u32, self.metrics.height as u32)
    }

    /// Draws the terminal over the whole current viewport, which is `size` pixels.
    pub fn draw(&mut self, gl: &glow::Context, term: &mut Term, size: (u32, u32)) -> ghostty_vt::error::Result<()> {
        let snapshot = term.state.update(&term.vt)?;
        let colors = snapshot.colors()?;
        let cursor = snapshot.cursor()?;
        let m = self.metrics;
        let size = [size.0 as f32, size.1 as f32];
        let mut batch = Batch::default();
        solid(&mut batch.back, [0.0, 0.0, size[0], size[1]], colors.background);

        let mut rows = term.rows.update(&snapshot)?;
        let mut row_index = 0u16;
        while let Some(row) = rows.next() {
            let selected = row.selection()?.map(|s| s.start_x..=s.end_x);
            let mut cells = term.cells.update(row)?;
            let mut column = 0u16;
            while let Some(cell) = cells.next() {
                let x = f32::from(column) * m.width;
                let y = f32::from(row_index) * m.height;
                let at_cursor = cursor
                    .viewport
                    .filter(|_| cursor.visible)
                    .is_some_and(|c| c.y == row_index && c.x - u16::from(c.at_wide_tail) == column);
                let selected = selected.as_ref().is_some_and(|s| s.contains(&column));
                column += 1;

                let wide = cell.raw_cell()?.wide()?;
                if matches!(wide, CellWide::SpacerTail | CellWide::SpacerHead) {
                    continue;
                }
                let width = if wide == CellWide::Wide { 2.0 * m.width } else { m.width };
                let style = cell.style()?;
                let mut fg = cell.fg_color()?.unwrap_or(colors.foreground);
                let mut bg = cell.bg_color()?;
                // A selection shows as inverse video, undoing that of the cell.
                if style.inverse != selected {
                    (fg, bg) = (bg.unwrap_or(colors.background), Some(fg));
                }
                if let Some(bg) = bg {
                    solid(&mut batch.back, [x, y, width, m.height], bg);
                }
                if at_cursor {
                    let color = colors.cursor.unwrap_or(colors.foreground);
                    let line = m.stroke.max(2.0);
                    match cursor.visual_style {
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
                        _ => {
                            solid(&mut batch.back, [x, y, width, m.height], color);
                            fg = bg.unwrap_or(colors.background);
                        }
                    }
                }
                if style.invisible {
                    continue;
                }
                let alpha = if style.faint { 0.5 } else { 1.0 };
                let face = usize::from(style.bold) | usize::from(style.italic) << 1;
                if cell.graphemes_len()? > 0 {
                    for c in cell.graphemes()?.into_iter().filter(|&c| c != ' ') {
                        let Some(glyph) = self.glyph(gl, &mut batch, size, c, face) else { continue };
                        let [w, h] = glyph.size.map(|v| v as f32);
                        // Bitmap emoji may come larger than the cell.
                        let scale = if glyph.color { (m.height / h).min(width / w).min(1.0) } else { 1.0 };
                        let rect = [
                            x + glyph.bearing[0] as f32 * scale,
                            y + m.baseline - glyph.bearing[1] as f32 * scale,
                            w * scale,
                            h * scale,
                        ];
                        let atlas = ATLAS as f32;
                        let uv = [glyph.at[0] as f32, glyph.at[1] as f32, w, h].map(|v| v / atlas);
                        quad(&mut batch.front, rect, uv, fg, alpha, if glyph.color { COLOR } else { MASK });
                    }
                }
                if style.underline != Underline::None {
                    solid(&mut batch.front, [x, y + m.underline.min(m.height - m.stroke), width, m.stroke], fg);
                }
                if style.strikethrough {
                    solid(&mut batch.front, [x, y + m.strikeout, width, m.stroke], fg);
                }
            }
            row_index += 1;
        }
        self.flush(gl, &mut batch, size);
        Ok(())
    }

    /// The glyph from the atlas, rasterized into it first if it is new. A full atlas is emptied,
    /// after drawing what already refers to it.
    fn glyph(&mut self, gl: &glow::Context, batch: &mut Batch, size: [f32; 2], c: char, face: usize) -> Option<Glyph> {
        if let Some(&glyph) = self.atlas.glyphs.get(&(c, face)) {
            return glyph;
        }
        let glyph = self.image(c, face).and_then(|image| {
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
            let bearing = [image.placement.left, image.placement.top];
            Some(Glyph { at, size: [w, h], bearing, color })
        });
        self.atlas.glyphs.insert((c, face), glyph);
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
        self.fonts.rasterize(c, face).filter(|i| i.placement.width > 0 && i.placement.height > 0)
    }

    fn flush(&self, gl: &glow::Context, batch: &mut Batch, size: [f32; 2]) {
        batch.back.append(&mut batch.front);
        let bytes: Vec<u8> = batch.back.iter().flat_map(|f| f.to_ne_bytes()).collect();
        // SAFETY: the context is current, and the buffer layout is the one set up in `new`.
        unsafe {
            gl.use_program(Some(self.program));
            gl.uniform_2_f32(Some(&self.size), size[0], size[1]);
            gl.enable(glow::BLEND);
            gl.blend_func_separate(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.buffer));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &bytes, glow::STREAM_DRAW);
            gl.draw_arrays(glow::TRIANGLES, 0, (batch.back.len() / FLOATS) as i32);
            gl.bind_vertex_array(None);
        }
        batch.back.clear();
    }
}
