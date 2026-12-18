//! Paints egui on the CPU into a `Xrgb8888` buffer. The lock screen, the grant prompt and the screenshot overlay are a
//! few rectangles and some text, drawn when they change; software rendering keeps them free of GPU and EGL setup, which
//! is one less thing that can fail while the session is locked.

use std::collections::HashMap;

use egui::{
    ClippedPrimitive, Color32, TextureId, TexturesDelta,
    epaint::{ImageData, Primitive, Vertex},
};

struct Texture {
    size: [usize; 2],
    pixels: Vec<Color32>,
}

/// The textures egui has uploaded (the font atlas), and the means to draw with them.
#[derive(Default)]
pub struct Raster {
    textures: HashMap<TextureId, Texture>,
}

impl Raster {
    /// Takes in what egui changed in its textures; call it for every pass before `paint`.
    pub fn update(&mut self, delta: &mut TexturesDelta) {
        for (id, deltas) in &delta.set {
            for delta in deltas {
                let ImageData::Color(image) = &delta.image;
                let [w, h] = image.resolution();
                match delta.pos {
                    None => {
                        self.textures.insert(*id, Texture { size: [w, h], pixels: image.pixels().to_vec() });
                    }
                    Some([x, y]) => {
                        let Some(texture) = self.textures.get_mut(id) else { continue };
                        for row in 0..h {
                            let to = (y + row) * texture.size[0] + x;
                            if y + row < texture.size[1] && x + w <= texture.size[0] {
                                texture.pixels[to..to + w].copy_from_slice(&image.pixels()[row * w..(row + 1) * w]);
                            }
                        }
                    }
                }
            }
        }
        for id in &delta.free {
            self.textures.remove(id);
        }
        // egui insists that every delta is dealt with.
        delta.clear();
    }

    /// One frame of a screen that is drawn only when it changes: `draw` paints it with `egui`, in the points of a screen
    /// 1080 high (larger ones on a higher screen), and it is rasterised into `canvas`, `size` pixels, over `ground`, or
    /// without one over what the canvas holds.
    pub fn frame(
        &mut self,
        egui: &egui::Context,
        canvas: &mut [u8],
        (width, height): (u32, u32),
        ground: Option<Color32>,
        mut draw: impl FnMut(&egui::Painter, egui::Rect),
    ) {
        let scale = (height as f32 / 1080.0).max(1.0);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width as f32, height as f32) / scale);
        let viewport = egui::ViewportInfo { native_pixels_per_point: Some(scale), ..Default::default() };
        let input = egui::RawInput {
            screen_rect: Some(screen),
            viewports: [(egui::ViewportId::ROOT, viewport)].into_iter().collect(),
            ..Default::default()
        };
        let mut output = egui.run_ui(input, |_| draw(&egui.layer_painter(egui::LayerId::background()), screen));
        self.update(&mut output.textures_delta);
        let primitives = egui.tessellate(output.shapes, output.pixels_per_point);
        let size = (width as usize, height as usize);
        match ground {
            Some(ground) => self.paint(canvas, size, output.pixels_per_point, ground, &primitives),
            None => self.draw(canvas, size, output.pixels_per_point, &primitives),
        }
    }

    /// Clears `canvas` (`width` by `height` pixels, 4 bytes each, blue first) to `background` and draws the
    /// primitives, whose coordinates are in points.
    pub fn paint(
        &self,
        canvas: &mut [u8],
        (width, height): (usize, usize),
        scale: f32,
        background: Color32,
        primitives: &[ClippedPrimitive],
    ) {
        if canvas.len() < width * height * 4 {
            return;
        }
        let [r, g, b, _] = background.to_array();
        for pixel in canvas.as_chunks_mut::<4>().0.iter_mut().take(width * height) {
            pixel.copy_from_slice(&[b, g, r, 255]);
        }
        self.draw(canvas, (width, height), scale, primitives);
    }

    /// Draws the primitives over what `canvas` already holds (a picture, say); otherwise as `paint`.
    pub fn draw(&self, canvas: &mut [u8], size: (usize, usize), scale: f32, primitives: &[ClippedPrimitive]) {
        self.draw_over(canvas, size, scale, primitives, false);
    }

    /// Draws the primitives into a canvas of `Argb8888` (blue, green, red, alpha; premultiplied), over what it holds:
    /// for a surface that is transparent where nothing is drawn (a popup). Zero it first for a clean one.
    pub fn draw_argb(&self, canvas: &mut [u8], size: (usize, usize), scale: f32, primitives: &[ClippedPrimitive]) {
        self.draw_over(canvas, size, scale, primitives, true);
    }

    fn draw_over(
        &self,
        canvas: &mut [u8],
        (width, height): (usize, usize),
        scale: f32,
        primitives: &[ClippedPrimitive],
        alpha: bool,
    ) {
        if canvas.len() < width * height * 4 {
            return;
        }
        for primitive in primitives {
            let Primitive::Mesh(mesh) = &primitive.primitive else { continue };
            let Some(texture) = self.textures.get(&mesh.texture_id) else { continue };
            let clip = primitive.clip_rect;
            let clip = (
                (clip.min.x * scale).floor().max(0.0) as usize,
                (clip.min.y * scale).floor().max(0.0) as usize,
                ((clip.max.x * scale).ceil().max(0.0) as usize).min(width),
                ((clip.max.y * scale).ceil().max(0.0) as usize).min(height),
            );
            for triangle in mesh.indices.as_chunks::<3>().0.iter() {
                let vertex = |i: u32| mesh.vertices.get(i as usize);
                if let (Some(a), Some(b), Some(c)) = (vertex(triangle[0]), vertex(triangle[1]), vertex(triangle[2])) {
                    fill(canvas, width, clip, scale, texture, [a, b, c], alpha);
                }
            }
        }
    }
}

/// Blends `color` over every pixel of `canvas`, as a rectangle of that colour covering it would; much faster.
pub fn shade(canvas: &mut [u8], color: Color32) {
    for pixel in canvas.as_chunks_mut::<4>().0 {
        blend(pixel, color, false);
    }
}

/// One triangle, with the vertex colors and the texture multiplied, blended over what is there.
fn fill(
    canvas: &mut [u8],
    width: usize,
    (x0, y0, x1, y1): (usize, usize, usize, usize),
    scale: f32,
    texture: &Texture,
    [a, b, c]: [&Vertex; 3],
    alpha: bool,
) {
    let p = |v: &Vertex| (v.pos.x * scale, v.pos.y * scale);
    let (pa, pb, pc) = (p(a), p(b), p(c));
    let area = (pb.0 - pa.0) * (pc.1 - pa.1) - (pb.1 - pa.1) * (pc.0 - pa.0);
    if area.abs() < 1e-6 {
        return;
    }
    let min_x = (pa.0.min(pb.0).min(pc.0).floor().max(x0 as f32)) as usize;
    let min_y = (pa.1.min(pb.1).min(pc.1).floor().max(y0 as f32)) as usize;
    let max_x = (pa.0.max(pb.0).max(pc.0).ceil().min(x1 as f32)) as usize;
    let max_y = (pa.1.max(pb.1).max(pc.1).ceil().min(y1 as f32)) as usize;
    // A triangle with one color and no texture detail (rectangles) skips sampling.
    let flat = a.color == b.color && b.color == c.color && a.uv == b.uv && b.uv == c.uv;
    let flat_color = if flat { Some(modulate(sample(texture, a.uv.x, a.uv.y), a.color)) } else { None };

    for y in min_y..max_y {
        for x in min_x..max_x {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let w0 = ((pb.0 - px) * (pc.1 - py) - (pb.1 - py) * (pc.0 - px)) / area;
            let w1 = ((pc.0 - px) * (pa.1 - py) - (pc.1 - py) * (pa.0 - px)) / area;
            let w2 = 1.0 - w0 - w1;
            // Half a pixel of slack so that neighbours of a shared edge leave no seam.
            let slack = -0.0005;
            if w0 < slack || w1 < slack || w2 < slack {
                continue;
            }
            let source = match flat_color {
                Some(color) => color,
                None => {
                    let u = w0 * a.uv.x + w1 * b.uv.x + w2 * c.uv.x;
                    let v = w0 * a.uv.y + w1 * b.uv.y + w2 * c.uv.y;
                    let mix = |f: fn(Color32) -> u8| {
                        (w0 * f(a.color) as f32 + w1 * f(b.color) as f32 + w2 * f(c.color) as f32).round() as u8
                    };
                    let color = Color32::from_rgba_premultiplied(
                        mix(|c| c.r()),
                        mix(|c| c.g()),
                        mix(|c| c.b()),
                        mix(|c| c.a()),
                    );
                    modulate(sample(texture, u, v), color)
                }
            };
            blend(&mut canvas[(y * width + x) * 4..][..4], source, alpha);
        }
    }
}

/// Premultiplied colors multiplied.
fn modulate(t: Color32, v: Color32) -> Color32 {
    let m = |a: u8, b: u8| ((a as u16 * b as u16 + 127) / 255) as u8;
    Color32::from_rgba_premultiplied(m(t.r(), v.r()), m(t.g(), v.g()), m(t.b(), v.b()), m(t.a(), v.a()))
}

/// Premultiplied `source` over the pixel (blue, green, red, and the alpha if `alpha`, else unused: opaque).
fn blend(pixel: &mut [u8], source: Color32, alpha: bool) {
    let inverse = 255 - source.a() as u16;
    let over = |dst: u8, src: u8| (src as u16 + (dst as u16 * inverse + 127) / 255).min(255) as u8;
    pixel[0] = over(pixel[0], source.b());
    pixel[1] = over(pixel[1], source.g());
    pixel[2] = over(pixel[2], source.r());
    if alpha {
        pixel[3] = over(pixel[3], source.a());
    }
}

/// Bilinear, like the GPU's linear filter, clamped at the edges.
fn sample(texture: &Texture, u: f32, v: f32) -> Color32 {
    let [w, h] = texture.size;
    if w == 0 || h == 0 {
        return Color32::TRANSPARENT;
    }
    let x = (u * w as f32 - 0.5).clamp(0.0, (w - 1) as f32);
    let y = (v * h as f32 - 0.5).clamp(0.0, (h - 1) as f32);
    let (xi, yi) = (x as usize, y as usize);
    let (xj, yj) = ((xi + 1).min(w - 1), (yi + 1).min(h - 1));
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let at = |x: usize, y: usize| texture.pixels[y * w + x];
    let lerp = |f: fn(Color32) -> u8| {
        let top = f(at(xi, yi)) as f32 * (1.0 - fx) + f(at(xj, yi)) as f32 * fx;
        let bottom = f(at(xi, yj)) as f32 * (1.0 - fx) + f(at(xj, yj)) as f32 * fx;
        (top * (1.0 - fy) + bottom * fy).round() as u8
    };
    Color32::from_rgba_premultiplied(lerp(|c| c.r()), lerp(|c| c.g()), lerp(|c| c.b()), lerp(|c| c.a()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Pos2, RawInput, Rect, vec2};

    /// A filled rectangle covers exactly its pixels.
    #[test]
    fn a_rectangle_is_filled() {
        let context = Context::default();
        let input =
            RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(20.0, 20.0))), ..Default::default() };
        let mut output = context.run_ui(input, |_| {
            let painter = context.layer_painter(egui::LayerId::background());
            painter.rect_filled(Rect::from_min_max(Pos2::new(5.0, 5.0), Pos2::new(15.0, 15.0)), 0.0, Color32::WHITE);
        });
        let primitives = context.tessellate(output.shapes, output.pixels_per_point);
        let mut raster = Raster::default();
        raster.update(&mut output.textures_delta);
        let mut canvas = vec![0u8; 20 * 20 * 4];
        raster.paint(&mut canvas, (20, 20), 1.0, Color32::BLACK, &primitives);
        let at = |x: usize, y: usize| canvas[(y * 20 + x) * 4];
        assert_eq!(at(10, 10), 255);
        assert_eq!(at(2, 2), 0);
        assert_eq!(at(17, 10), 0);
    }

    /// On an alpha canvas what is not drawn stays clear, and what is drawn is opaque.
    #[test]
    fn an_argb_canvas_keeps_its_alpha() {
        let context = Context::default();
        let input =
            RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(20.0, 20.0))), ..Default::default() };
        let mut output = context.run_ui(input, |_| {
            let painter = context.layer_painter(egui::LayerId::background());
            painter.rect_filled(Rect::from_min_max(Pos2::new(5.0, 5.0), Pos2::new(15.0, 15.0)), 0.0, Color32::WHITE);
        });
        let primitives = context.tessellate(output.shapes, output.pixels_per_point);
        let mut raster = Raster::default();
        raster.update(&mut output.textures_delta);
        let mut canvas = vec![0u8; 20 * 20 * 4];
        raster.draw_argb(&mut canvas, (20, 20), 1.0, &primitives);
        assert_eq!(canvas[(10 * 20 + 10) * 4..][..4], [255, 255, 255, 255]);
        assert_eq!(canvas[(2 * 20 + 2) * 4..][..4], [0, 0, 0, 0]);
    }
}
