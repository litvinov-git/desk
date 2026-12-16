//! What all the windows draw with: one GL context, and a renderer for each font size in use. It needs
//! no window, so a server has it ready before the first is asked for.

use std::ffi::CString;

use glutin::{
    api::egl::{config::Config, context::PossiblyCurrentContext, display::Display, surface::Surface},
    config::ConfigTemplateBuilder,
    context::{ContextApi, ContextAttributesBuilder, Version},
    prelude::*,
    surface::{SurfaceAttributesBuilder, SwapInterval, WindowSurface},
};
use term_core::{Renderer, Term};
use winit::raw_window_handle::{RawDisplayHandle, RawWindowHandle};

/// In logical pixels.
const FONT_SIZE: f64 = 19.0;

pub struct Gpu {
    /// By the size in pixels: windows on screens of one scale share their glyphs.
    renderers: Vec<(f32, Renderer)>,
    pub gl: glow::Context,
    context: PossiblyCurrentContext,
    config: Config,
    display: Display,
}

fn text(error: glutin::error::Error) -> String {
    error.to_string()
}

impl Gpu {
    /// # Safety
    /// The display must outlive this.
    pub unsafe fn new(display: RawDisplayHandle) -> Result<Self, String> {
        // SAFETY: the caller keeps the display, and no window's handle is used here.
        let (display, config, context) = unsafe {
            let display = Display::new(display).map_err(text)?;
            let template = ConfigTemplateBuilder::new().build();
            let config = display.find_configs(template).map_err(text)?.next().ok_or("no GL config")?;
            let attributes = ContextAttributesBuilder::new()
                .with_context_api(ContextApi::Gles(Some(Version::new(3, 0))))
                .build(None);
            let context = display.create_context(&config, &attributes).map_err(text)?;
            (display, config, context.make_current_surfaceless().map_err(text)?)
        };
        // SAFETY: the context is current on this thread, the only one that draws.
        let gl = unsafe {
            glow::Context::from_loader_function(|name| {
                CString::new(name).map_or(std::ptr::null(), |name| display.get_proc_address(&name))
            })
        };
        Ok(Self { renderers: Vec::new(), gl, context, config, display })
    }

    /// The renderer for a screen of this scale, made if it is the first of it.
    pub fn renderer(&mut self, scale: f64) -> Result<&mut Renderer, String> {
        let at = self.at(scale)?;
        Ok(&mut self.renderers[at].1)
    }

    fn at(&mut self, scale: f64) -> Result<usize, String> {
        let size = (FONT_SIZE * scale) as f32;
        if let Some(at) = self.renderers.iter().position(|(s, _)| *s == size) {
            return Ok(at);
        }
        self.renderers.push((size, Renderer::new(&self.gl, size)?));
        Ok(self.renderers.len() - 1)
    }

    /// Draws a terminal on the current surface, which is `size` pixels of a screen of this scale.
    pub fn draw(&mut self, scale: f64, term: &mut Term, size: (u32, u32)) -> Result<(), String> {
        let at = self.at(scale)?;
        self.renderers[at].1.draw(&self.gl, term, size).map_err(|e| e.to_string())
    }

    /// A surface on a window, current from here on.
    ///
    /// # Safety
    /// The window must outlive the surface.
    pub unsafe fn surface(
        &self,
        window: RawWindowHandle,
        width: std::num::NonZeroU32,
        height: std::num::NonZeroU32,
    ) -> Result<Surface<WindowSurface>, String> {
        let attributes = SurfaceAttributesBuilder::<WindowSurface>::new().build(window, width, height);
        // SAFETY: the caller keeps the window.
        let surface = unsafe { self.display.create_window_surface(&self.config, &attributes) }.map_err(text)?;
        self.draw_on(&surface)?;
        // Frames are paced by the compositor's callbacks; a swap must not wait for a hidden window.
        surface.set_swap_interval(&self.context, SwapInterval::DontWait).map_err(text)?;
        Ok(surface)
    }

    pub fn draw_on(&self, surface: &Surface<WindowSurface>) -> Result<(), String> {
        self.context.make_current(surface).map_err(text)
    }

    /// Lets go of the current surface, before its window is destroyed.
    pub fn release(&self) -> Result<(), String> {
        self.context.make_current_surfaceless().map_err(text)
    }

    pub fn resize(&self, surface: &Surface<WindowSurface>, width: std::num::NonZeroU32, height: std::num::NonZeroU32) {
        surface.resize(&self.context, width, height);
    }

    pub fn present(&self, surface: &Surface<WindowSurface>) -> Result<(), String> {
        surface.swap_buffers(&self.context).map_err(text)
    }
}
