//! Paints the built in lock screen with egui into a texture per monitor.

use std::{collections::HashMap, sync::Arc, thread::JoinHandle};

use egui_glow::glow;
use fastframe_text::TextRendering;
use smithay::{
    backend::{
        allocator::Fourcc,
        egl,
        renderer::{
            Bind, Color32F, Frame, Offscreen, Renderer,
            element::{
                Kind,
                texture::{TextureRenderBuffer, TextureRenderElement},
            },
            gles::{GlesRenderer, GlesTexture},
        },
    },
    output::Output,
    utils::{Buffer, Physical, Rectangle, Size, Transform},
};

use crate::{
    lockscreen::ui::{self, Content, local_time},
    settings::LockStyle,
    state::State,
};

type Error = Box<dyn std::error::Error>;

/// The desktop's own interface font and how it renders text.
type Fonts = (egui::FontDefinitions, TextRendering);

pub struct LockRenderer {
    egui: egui::Context,
    /// Still being looked up; egui's own font is used until then.
    fonts: Option<JoinHandle<Fonts>>,
    painter: Option<egui_glow::Painter>,
    /// By monitor name.
    screens: HashMap<String, Screen>,
}

struct Screen {
    content: Content,
    size: Size<i32, Physical>,
    buffer: TextureRenderBuffer<GlesTexture>,
}

impl Drop for LockRenderer {
    fn drop(&mut self) {
        // It lasts as long as the compositor, and its OpenGL objects go with
        // the context. Dropping it would only warn about that.
        std::mem::forget(self.painter.take());
    }
}

impl LockRenderer {
    pub fn new() -> Self {
        // On a thread: this asks the desktop portal, which can take a second.
        let fonts = std::thread::spawn(|| {
            let rendering = fastframe_text::detect();
            let mut fonts = fastframe_fonts::FontSetup::default().definitions();
            rendering.apply_to(&mut fonts);
            (fonts, rendering)
        });
        Self {
            egui: egui::Context::default(),
            fonts: Some(fonts),
            painter: None,
            screens: HashMap::new(),
        }
    }

    /// Takes on the fonts once they are there.
    fn use_fonts(&mut self) {
        let Some(found) = self.fonts.take_if(|fonts| fonts.is_finished()) else {
            return;
        };
        if let Ok((fonts, rendering)) = found.join() {
            self.egui.set_fonts(fonts);
            self.egui
                .all_styles_mut(|style| rendering.apply_to_visuals(&mut style.visuals));
        }
    }

    /// Forgets the painted monitors.
    pub fn clear(&mut self) {
        self.screens.clear();
    }

    /// Compiles egui's shaders, once.
    fn set_up(&mut self, renderer: &mut GlesRenderer) -> Result<(), Error> {
        if self.painter.is_some() {
            return Ok(());
        }
        let painter = renderer.with_context(|_| {
            // Safety: the renderer's context is current here.
            let gl = unsafe { glow::Context::from_loader_function(|s| egl::get_proc_address(s)) };
            egui_glow::Painter::new(Arc::new(gl), "", None, false)
        })??;
        self.painter = Some(painter);
        Ok(())
    }

    fn paint(
        &mut self,
        renderer: &mut GlesRenderer,
        size: Size<i32, Physical>,
        content: &Content,
        style: &LockStyle,
        buffer: &mut TextureRenderBuffer<GlesTexture>,
    ) -> Result<(), Error> {
        let Some(painter) = &mut self.painter else {
            return Err("no painter".into());
        };
        let (input, screen) = pass_input(size);
        let context = self.egui.clone();
        let mut output = context.run_ui(input, |_| ui::draw(&context, screen, content, style));
        let primitives = context.tessellate(output.shapes, output.pixels_per_point);

        let whole = Rectangle::from_size(size);
        buffer.render().draw(|texture| {
            let mut target = renderer.bind(texture)?;
            let mut frame = renderer.render(&mut target, size, Transform::Normal)?;
            frame.clear(Color32F::BLACK, &[whole])?;
            frame.with_context(|_| {
                painter.paint_and_update_textures(
                    [size.w as u32, size.h as u32],
                    output.pixels_per_point,
                    &primitives,
                    &mut output.textures_delta,
                );
            })?;
            let _ = frame.finish()?;
            let damage: Rectangle<i32, Buffer> = Rectangle::from_size((size.w, size.h).into());
            Ok::<_, Error>(vec![damage])
        })
    }
}

impl State {
    /// The lock screen of a monitor. Without it the monitor stays blank.
    pub fn lock_element(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
    ) -> Option<TextureRenderElement<GlesTexture>> {
        let content = self.lock_content();
        let size = self.output_rect(output).size;
        let size: Size<i32, Physical> = (size.w, size.h).into();
        let style = &self.config.lock_screen;
        let name = output.name();
        let lock = &mut self.lock_renderer;

        let painted = (|| -> Result<(), Error> {
            lock.set_up(renderer)?;
            lock.use_fonts();
            let mut screen = match lock.screens.remove(&name) {
                Some(screen) if screen.size == size => screen,
                _ => {
                    let texture: GlesTexture =
                        renderer.create_buffer(Fourcc::Abgr8888, (size.w, size.h).into())?;
                    // GL draws bottom up.
                    let buffer = TextureRenderBuffer::from_texture(
                        renderer,
                        texture,
                        1,
                        Transform::Flipped180,
                        None,
                    );
                    Screen {
                        content: Content::default(),
                        size,
                        buffer,
                    }
                }
            };
            if screen.content != content {
                lock.paint(renderer, size, &content, style, &mut screen.buffer)?;
                screen.content = content;
            }
            lock.screens.insert(name.clone(), screen);
            Ok(())
        })();
        if let Err(err) = painted {
            tracing::warn!(%err, "failed to draw the lock screen");
        }

        let screen = self.lock_renderer.screens.get(&name)?;
        Some(TextureRenderElement::from_texture_render_buffer(
            (0.0, 0.0),
            &screen.buffer,
            None,
            None,
            None,
            Kind::Unspecified,
        ))
    }

    fn lock_content(&mut self) -> Content {
        let keyboard = self.keyboard.clone();
        let layout = keyboard.with_xkb_state(self, |context| {
            let xkb = context.xkb().lock().unwrap();
            xkb.layout_name(xkb.active_layout()).to_string()
        });
        Content {
            time: local_time(c"%H:%M"),
            date: local_time(c"%A, %-d %B"),
            battery: self.lockscreen.battery,
            layout,
            caps_lock: keyboard.modifier_state().caps_lock,
            typed: self.lockscreen.prompt.typed(),
            checking: self.lockscreen.prompt.checking(),
            message: self.lockscreen.prompt.message().map(String::from),
        }
    }
}

/// What egui is told about a monitor for one pass, and the area it covers in
/// points. Everything grows with monitors taller than 1080 pixels.
///
/// The scale is the pass's own, not a zoom factor: egui answers a changed zoom
/// by resizing the previous pass's screen, which would clip the next monitor.
fn pass_input(size: Size<i32, Physical>) -> (egui::RawInput, egui::Rect) {
    let scale = (size.h as f32 / 1080.0).max(1.0);
    let screen = egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(size.w as f32, size.h as f32) / scale,
    );
    let viewport = egui::ViewportInfo {
        native_pixels_per_point: Some(scale),
        ..Default::default()
    };
    let input = egui::RawInput {
        screen_rect: Some(screen),
        viewports: [(egui::ViewportId::ROOT, viewport)].into_iter().collect(),
        ..Default::default()
    };
    (input, screen)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One egui context paints every monitor, whatever their sizes: each pass
    /// must cover its own monitor, or the painter clips the background.
    #[test]
    fn every_pass_covers_its_monitor() {
        let context = egui::Context::default();
        let monitors: [Size<i32, Physical>; 3] = [
            (1920, 1080).into(),
            (2560, 1440).into(),
            (3840, 2160).into(),
        ];
        for round in 0..12 {
            let size = monitors[round % monitors.len()];
            let (input, screen) = pass_input(size);
            let mut covered = None;
            let mut output = context.run_ui(input, |_| covered = Some(context.content_rect()));
            output.textures_delta.clear();
            let scale = (size.h as f32 / 1080.0).max(1.0);
            assert_eq!(covered, Some(screen), "pass {round} at {size:?}");
            assert_eq!(output.pixels_per_point, scale, "pass {round} at {size:?}");
        }
    }
}
